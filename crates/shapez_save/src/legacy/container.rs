//! Enveloppe des fichiers `.bin` du jeu d'origine (`ReadWriteProxy.serializeObject` et
//! `deserializeObject`, `savegame_compressor.js`) :
//!
//! 1. un caractère de préfixe (`\u{1}`, ou une espace si le stockage le refuse) ;
//! 2. le reste est compressé par [`super::lz::compress_x64`] ;
//! 3. une fois décompressé : 40 caractères de somme de contrôle (`crc32` suivi de tirets
//!    et de 8 chiffres hexadécimaux, ou un SHA-1 pour les très vieux fichiers), puis le
//!    JSON ;
//! 4. ce JSON est `{ keys, values, data }` : les clés des objets et les chaînes sont
//!    remplacées par des indices encodés dans un alphabet de 146 caractères.

use serde_json::{Map, Value};

use super::lz::{compress_x64, decompress_x64};

/// Préfixe écrit par le jeu d'origine (`compressionPrefix`).
const PREFIX: char = '\u{1}';
/// Sel de la somme de contrôle (`globalConfig.info.file`).
const SALT: &str = "Ec'])@^+*9zMevK3uMV4432x9%iK'=";
/// `CRC_PREFIX` : `"crc32"` complété par des tirets jusqu'à 32 caractères.
const CRC_PREFIX: &str = "crc32---------------------------";
const CHECKSUM_LEN: usize = 40;

/// Échec de lecture de l'enveloppe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerError {
    /// Pas du texte compressé par le jeu d'origine.
    NotCompressed,
    /// La décompression LZ a échoué (fichier tronqué ou modifié).
    Decompression,
    /// Contenu trop court pour porter une somme de contrôle.
    TooSmall,
    /// La somme de contrôle ne correspond pas : fichier modifié ou abîmé.
    Checksum,
    /// JSON invalide.
    Json(String),
    /// Table de clés ou de valeurs incohérente.
    BadIndex,
}

/// Caractères de `compressInt` : `!#%&'()*+,-./:;<=>?@[]^_\`{|}~`, U+00A5 à U+00FF, A à Z.
fn charmap() -> &'static [char] {
    static MAP: std::sync::OnceLock<Vec<char>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        "!#%&'()*+,-./:;<=>?@[]^_`{|}~"
            .chars()
            .chain((0xa5..=0xff).filter_map(char::from_u32))
            .chain('A'..='Z')
            .collect()
    })
}

fn compress_int(i: usize) -> String {
    let map = charmap();
    let mut i = i + 1;
    let mut out = String::new();
    loop {
        out.push(map[i % map.len()]);
        i /= map.len();
        if i == 0 {
            return out;
        }
    }
}

fn decompress_int(s: &str) -> Option<usize> {
    let map = charmap();
    let mut result: usize = 0;
    for c in s.chars().rev() {
        let digit = map.iter().position(|&m| m == c)?;
        result = result.checked_mul(map.len())?.checked_add(digit)?;
    }
    result.checked_sub(1)
}

fn expand(value: &Value, keys: &[String], values: &[Value]) -> Result<Value, ContainerError> {
    Ok(match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| expand(v, keys, values))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                let key = decompress_int(k)
                    .and_then(|i| keys.get(i))
                    .ok_or(ContainerError::BadIndex)?;
                out.insert(key.clone(), expand(v, keys, values)?);
            }
            Value::Object(out)
        }
        Value::String(s) => decompress_int(s)
            .and_then(|i| values.get(i))
            .cloned()
            .ok_or(ContainerError::BadIndex)?,
        other => other.clone(),
    })
}

/// `decompressObject` : un objet sans `keys`/`values`/`data` est rendu tel quel.
fn decompress_object(value: Value) -> Result<Value, ContainerError> {
    let Value::Object(map) = &value else {
        return Ok(value);
    };
    let (Some(Value::Array(keys)), Some(Value::Array(values)), Some(data)) =
        (map.get("keys"), map.get("values"), map.get("data"))
    else {
        return Ok(value);
    };
    let keys: Vec<String> = keys
        .iter()
        .map(|k| {
            k.as_str()
                .map(str::to_owned)
                .ok_or(ContainerError::BadIndex)
        })
        .collect::<Result<_, _>>()?;
    expand(data, &keys, values)
}

#[derive(Default)]
struct Tables {
    keys: Vec<String>,
    key_index: std::collections::HashMap<String, usize>,
    values: Vec<String>,
    value_index: std::collections::HashMap<String, usize>,
}

fn index_of(
    s: &str,
    list: &mut Vec<String>,
    index: &mut std::collections::HashMap<String, usize>,
) -> usize {
    if let Some(&i) = index.get(s) {
        return i;
    }
    list.push(s.to_owned());
    index.insert(s.to_owned(), list.len() - 1);
    list.len() - 1
}

fn shrink(value: &Value, t: &mut Tables) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(|v| shrink(v, t)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let i = index_of(k, &mut t.keys, &mut t.key_index);
                    (compress_int(i), shrink(v, t))
                })
                .collect(),
        ),
        Value::String(s) => {
            Value::String(compress_int(index_of(s, &mut t.values, &mut t.value_index)))
        }
        other => other.clone(),
    }
}

/// `compressObject`.
fn compress_object(value: &Value) -> Value {
    let mut tables = Tables::default();
    let data = shrink(value, &mut tables);
    serde_json::json!({
        "keys": tables.keys,
        "values": tables.values,
        "data": data,
    })
}

fn crc_checksum(json: &str) -> String {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(json.as_bytes());
    hasher.update(SALT.as_bytes());
    format!("{CRC_PREFIX}{:08x}", hasher.finalize())
}

fn sha1_checksum(json: &str) -> String {
    let mut hasher = sha1_smol::Sha1::new();
    hasher.update(json.as_bytes());
    hasher.update(SALT.as_bytes());
    hasher.digest().to_string()
}

/// Lit un fichier `.bin` du jeu d'origine : renvoie l'objet JSON décompressé.
pub fn decode(bytes: &[u8]) -> Result<Value, ContainerError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ContainerError::NotCompressed)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim_end();
    let body = text
        .strip_prefix(PREFIX)
        .or_else(|| text.strip_prefix(' '))
        .ok_or(ContainerError::NotCompressed)?;
    let units = decompress_x64(body).ok_or(ContainerError::Decompression)?;
    if units.len() < CHECKSUM_LEN {
        return Err(ContainerError::TooSmall);
    }
    let checksum =
        String::from_utf16(&units[..CHECKSUM_LEN]).map_err(|_| ContainerError::Checksum)?;
    let json = String::from_utf16(&units[CHECKSUM_LEN..])
        .map_err(|_| ContainerError::Json("UTF-16 invalide".to_owned()))?;
    let expected = if checksum.starts_with(CRC_PREFIX) {
        crc_checksum(&json)
    } else {
        sha1_checksum(&json)
    };
    if expected != checksum {
        return Err(ContainerError::Checksum);
    }
    let parsed: Value =
        serde_json::from_str(&json).map_err(|e| ContainerError::Json(e.to_string()))?;
    decompress_object(parsed)
}

/// Écrit un objet JSON au format `.bin` du jeu d'origine.
pub fn encode(value: &Value) -> Vec<u8> {
    let json = compress_object(value).to_string();
    let payload: Vec<u16> = crc_checksum(&json)
        .encode_utf16()
        .chain(json.encode_utf16())
        .collect();
    let mut out = String::new();
    out.push(PREFIX);
    out.push_str(&compress_x64(&payload));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_ints_match_the_js() {
        assert_eq!(charmap().len(), 146);
        assert_eq!(compress_int(0), "#");
        assert_eq!(compress_int(144), "Z");
        assert_eq!(compress_int(145), "!#");
        for i in [0, 1, 145, 146, 5000, 1_000_000] {
            assert_eq!(decompress_int(&compress_int(i)), Some(i));
        }
    }

    #[test]
    fn roundtrips_and_detects_damage() {
        let value = serde_json::json!({
            "version": 1010,
            "dump": { "entities": [{ "uid": 1, "label": "é😀" }], "x": null, "y": 1.5 },
            "values": ["a", "a", "b"],
        });
        let bytes = encode(&value);
        assert_eq!(bytes[0], 1);
        assert_eq!(decode(&bytes).unwrap(), value);
        let mut damaged = bytes.clone();
        let i = damaged.len() / 2;
        damaged[i] = if damaged[i] == b'A' { b'B' } else { b'A' };
        assert!(decode(&damaged).is_err());
        assert_eq!(decode(b"SHAPEZRS"), Err(ContainerError::NotCompressed));
        assert_eq!(decode(&[0xff, 0xfe]), Err(ContainerError::NotCompressed));
    }
}
