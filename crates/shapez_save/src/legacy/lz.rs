//! LZ-String 1.4.4 (`src/js/core/lzstring.js`), variante « base64 sûre pour les URL »
//! (`compressX64` / `decompressX64`) qu'utilisent les sauvegardes du jeu d'origine.
//!
//! Les chaînes JavaScript sont des suites d'unités UTF-16 : on travaille donc sur des
//! `u16`, et c'est à l'appelant de les convertir en texte.

use std::collections::HashMap;

/// Alphabet de `keyStrUriSafe`.
const ALPHABET: &[u8; 65] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-$";

/// Plafond de la sortie décompressée (en unités UTF-16), contre les bombes de
/// décompression : bien au-delà des plus grosses usines connues.
const MAX_OUTPUT: usize = 1 << 29;

fn alphabet_value(c: u8) -> Option<u32> {
    // `decompressX64` remplace les espaces par des `+` avant de décoder.
    let c = if c == b' ' { b'+' } else { c };
    ALPHABET.iter().position(|&a| a == c).map(|i| i as u32)
}

/// Lecteur de bits : `resetValue` vaut 32 (6 bits par caractère, poids fort d'abord).
struct BitReader<'a> {
    input: &'a [u8],
    val: u32,
    position: u32,
    index: usize,
}

impl BitReader<'_> {
    const RESET: u32 = 32;

    fn value_at(&self, i: usize) -> Option<u32> {
        // `charAt` hors de la chaîne renvoie "", dont la valeur est traitée comme 0.
        self.input.get(i).map_or(Some(0), |&c| alphabet_value(c))
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut bits = 0;
        for i in 0..n {
            let bit = self.val & self.position != 0;
            self.position >>= 1;
            if self.position == 0 {
                self.position = Self::RESET;
                self.val = self.value_at(self.index)?;
                self.index += 1;
            }
            bits |= u32::from(bit) << i;
        }
        Some(bits)
    }
}

/// `decompressX64` : `None` si la chaîne est vide, contient un caractère hors de
/// l'alphabet, est tronquée ou référence une entrée inexistante du dictionnaire.
pub fn decompress_x64(input: &str) -> Option<Vec<u16>> {
    decompress_x64_up_to(input, MAX_OUTPUT)
}

/// [`decompress_x64`] qui abandonne (`None`) dès que la sortie dépasse `max_output` unités.
pub fn decompress_x64_up_to(input: &str, max_output: usize) -> Option<Vec<u16>> {
    let input = input.as_bytes();
    if input.is_empty() {
        return None;
    }
    let mut reader = BitReader {
        input,
        val: alphabet_value(input[0])?,
        position: BitReader::RESET,
        index: 1,
    };
    let length = input.len();
    // Les entrées du dictionnaire sont toujours des sous-chaînes de la sortie : on ne
    // garde que (début, longueur). Les codes 0 à 2 sont réservés.
    let mut dictionary: Vec<(usize, usize)> = vec![(0, 0); 3];
    let mut result: Vec<u16> = Vec::new();
    let mut enlarge_in: u32 = 4;
    let mut num_bits: u32 = 3;

    let first = match reader.bits(2)? {
        0 => reader.bits(8)?,
        1 => reader.bits(16)?,
        _ => return None,
    };
    result.push(first as u16);
    dictionary.push((0, 1));
    let mut w = (0, 1);

    loop {
        if reader.index > length {
            return None;
        }
        let mut c = reader.bits(num_bits)? as usize;
        let mut literal = None;
        match c {
            0 | 1 => {
                let value = reader.bits(if c == 0 { 8 } else { 16 })? as u16;
                // Le littéral sera émis juste après, à la fin de la sortie.
                dictionary.push((result.len(), 1));
                c = dictionary.len() - 1;
                enlarge_in -= 1;
                literal = Some(value);
            }
            2 => return Some(result),
            _ => {}
        }
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
        let start = result.len();
        if let Some(value) = literal {
            result.push(value);
        } else if let Some(&(s, len)) = dictionary.get(c) {
            if len == 0 {
                return None;
            }
            result.extend_from_within(s..s + len);
        } else if c == dictionary.len() {
            // `w + w[0]`.
            let (s, len) = w;
            result.extend_from_within(s..s + len);
            result.push(result[s]);
        } else {
            return None;
        }
        let entry = (start, result.len() - start);
        // `w + entry[0]` : `w` précède immédiatement `entry` dans la sortie.
        dictionary.push((w.0, w.1 + 1));
        enlarge_in -= 1;
        w = entry;
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
        if result.len() > max_output {
            return None;
        }
    }
}

/// Écrivain de bits (6 bits par caractère).
struct BitWriter {
    out: String,
    val: u32,
    position: u32,
}

impl BitWriter {
    const BITS_PER_CHAR: u32 = 6;

    fn push_bit(&mut self, bit: u32) {
        self.val = (self.val << 1) | bit;
        if self.position == Self::BITS_PER_CHAR - 1 {
            self.position = 0;
            self.out.push(ALPHABET[self.val as usize] as char);
            self.val = 0;
        } else {
            self.position += 1;
        }
    }

    /// `n` bits de `value`, poids faible d'abord.
    fn write(&mut self, mut value: u32, n: u32) {
        for _ in 0..n {
            self.push_bit(value & 1);
            value >>= 1;
        }
    }

    fn finish(mut self) -> String {
        loop {
            self.val <<= 1;
            if self.position == Self::BITS_PER_CHAR - 1 {
                self.out.push(ALPHABET[self.val as usize] as char);
                return self.out;
            }
            self.position += 1;
        }
    }
}

/// Préfixe courant `w` du compresseur.
#[derive(Clone, Copy)]
struct Prefix {
    code: u32,
    /// Caractère, si `w` n'en contient qu'un.
    single: Option<u16>,
}

/// `compressX64`.
pub fn compress_x64(input: &[u16]) -> String {
    let mut chars: HashMap<u16, u32> = HashMap::new();
    let mut to_create: std::collections::HashSet<u16> = std::collections::HashSet::new();
    // Chaînes de plus d'un caractère : (code du préfixe, caractère suivant) → code.
    let mut children: HashMap<(u32, u16), u32> = HashMap::new();
    let mut dict_size: u32 = 3;
    let mut num_bits: u32 = 2;
    let mut enlarge_in: u32 = 2;
    let mut out = BitWriter {
        out: String::with_capacity(input.len() / 3),
        val: 0,
        position: 0,
    };
    let mut w: Option<Prefix> = None;

    // Émet `w` : littéral au premier usage d'un caractère, code sinon.
    let emit = |w: Prefix,
                out: &mut BitWriter,
                to_create: &mut std::collections::HashSet<u16>,
                num_bits: &mut u32,
                enlarge_in: &mut u32| {
        match w.single.filter(|c| to_create.contains(c)) {
            Some(c) => {
                if c < 256 {
                    out.write(0, *num_bits);
                    out.write(u32::from(c), 8);
                } else {
                    out.write(1, *num_bits);
                    out.write(u32::from(c), 16);
                }
                *enlarge_in -= 1;
                if *enlarge_in == 0 {
                    *enlarge_in = 1 << *num_bits;
                    *num_bits += 1;
                }
                to_create.remove(&c);
            }
            None => out.write(w.code, *num_bits),
        }
        *enlarge_in -= 1;
        if *enlarge_in == 0 {
            *enlarge_in = 1 << *num_bits;
            *num_bits += 1;
        }
    };

    for &c in input {
        let c_code = *chars.entry(c).or_insert_with(|| {
            to_create.insert(c);
            dict_size += 1;
            dict_size - 1
        });
        let Some(prefix) = w else {
            w = Some(Prefix {
                code: c_code,
                single: Some(c),
            });
            continue;
        };
        if let Some(&code) = children.get(&(prefix.code, c)) {
            w = Some(Prefix { code, single: None });
            continue;
        }
        emit(
            prefix,
            &mut out,
            &mut to_create,
            &mut num_bits,
            &mut enlarge_in,
        );
        children.insert((prefix.code, c), dict_size);
        dict_size += 1;
        w = Some(Prefix {
            code: c_code,
            single: Some(c),
        });
    }
    if let Some(prefix) = w {
        emit(
            prefix,
            &mut out,
            &mut to_create,
            &mut num_bits,
            &mut enlarge_in,
        );
    }
    // Fin de flux.
    out.write(2, num_bits);
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn matches_the_js_output() {
        // Valeurs produites par `compressX64` du jeu d'origine.
        assert_eq!(compress_x64(&utf16("hello")), "BYUwNmD2Q");
        assert_eq!(decompress_x64("BYUwNmD2Q").unwrap(), utf16("hello"));
        // Chaîne cachée de `sensitive_utils.encrypt.js`.
        assert_eq!(
            decompress_x64("DYewxghgLgliB2Q").unwrap(),
            utf16("location")
        );
    }

    #[test]
    fn roundtrips() {
        for text in [
            "a",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "abababababababababcabcabcabcabcabc",
            "{\"keys\":[\"version\",\"dump\"],\"values\":[\"é😀\"]}",
            "TOBEORNOTTOBEORTOBEORNOT#",
        ] {
            let compressed = compress_x64(&utf16(text));
            assert_eq!(decompress_x64(&compressed).unwrap(), utf16(text), "{text}");
        }
        let long: String = (0..20_000)
            .map(|i| format!("{}:{};", i % 97, i % 13))
            .collect();
        assert_eq!(
            decompress_x64(&compress_x64(&utf16(&long))).unwrap(),
            utf16(&long)
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(decompress_x64("").is_none());
        assert!(decompress_x64("!!!!").is_none());
        let compressed = compress_x64(&utf16("une chaîne assez longue pour être tronquée"));
        assert!(decompress_x64(&compressed[..compressed.len() / 2]).is_none());
    }
}
