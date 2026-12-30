//! Plan sous forme de chaîne de caractères, au format du mod « Blueprint Strings » de
//! shapez (identifiant `bp-string`) : `>>>`, un chiffre de version, les données, `<<<`. Les
//! retours à la ligne et les espaces n'y comptent pas.
//!
//! | Chiffre | Contenu |
//! |---|---|
//! | `0`, `1` | première version : signaux à la suite de leur émetteur, leviers oubliés |
//! | `2`, `3` | avec une table de noms, pour les bâtiments des mods |
//! | `4`, `5` | le nombre de bâtiments d'un bloc est écrit moins un |
//! | `6`, `7` | version actuelle (mod 1.10.0) : signaux et leviers dans des tables |
//!
//! Un chiffre pair annonce du base64, un impair du LZ-String « sûr pour les URL », celui des
//! sauvegardes du jeu. [`parse`] lit toutes les versions ; [`format()`] écrit la dernière.
//!
//! Les données sont une table de noms, puis des blocs de 16 × 16 tuiles : colonne et ligne du
//! bloc, nombre de bâtiments, les bâtiments, une table d'états et une table de signaux. Un
//! bâtiment est sa position dans le bloc (4 bits pour x, 4 pour y), sa rotation et sa rotation
//! d'origine (4 bits chacune, en quarts de tour), son code (0 puis un rang dans la table de
//! noms pour celui d'un mod), le nombre de ses réglages, et pour chacun le rang du nom de son
//! composant et sa valeur : 0 ou 1 pour un levier, un rang dans la table des signaux pour un
//! émetteur constant, un rang dans la table d'états (en JSON) pour le reste. Une table est
//! précédée de sa longueur, sur deux octets ; ses textes sont séparés par un caractère nul.
//!
//! Un signal est :
//!
//! - un booléen : `0000000b` ;
//! - une couleur : `00001rgb` (r, g et b dans l'ordre des couleurs du mod, voir `COLORS`) ;
//! - une forme : un bit par quart présent, sur un octet pour les couches 1 et 2, plus un autre
//!   pour les couches 3 et 4 si la couche 2 n'est pas vide ; puis 5 bits par quart présent
//!   (3 de couleur, 2 de forme), complétés à l'octet ;
//! - autre chose, comme un émetteur sans valeur : `00000010` et un rang dans la table d'états.
//!
//! La version 1.0.0 du mod lit le second octet des couches décrit ci-dessus, mais ne l'écrit
//! pas pour une forme de deux couches. [`parse`] accepte les deux écritures.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use shapez_core::{
    Color, Rotation, ShapeDef, SubShape, TilePos,
    shape::{Layer, MAX_LAYERS, Quadrant},
};
use shapez_sim::building::BuildingKind;

use super::{SavedBlueprint, SavedBuilding, Signal};
use crate::legacy::lz::{compress_x64, decompress_x64_up_to};

const PREFIX: &str = ">>>";
const SUFFIX: &str = "<<<";
/// Tuiles par côté d'un bloc.
const CHUNK: i32 = 16;
/// Bâtiments par bloc : au-delà, un second bloc reprend la même position. Le nombre moins un
/// tient ainsi toujours sur un octet.
const MAX_PER_CHUNK: usize = 256;
/// Code d'un émetteur constant.
const CONSTANT_SIGNAL: u16 = 31;
/// Composants dont le réglage est gardé, sous leur nom du jeu d'origine.
const SIGNAL_COMPONENT: &str = "ConstantSignal";
const LEVER_COMPONENT: &str = "Lever";
/// Séparateur des textes d'une table.
const SEPARATOR: char = '\0';
/// Début d'un signal décrit dans la table d'états.
const SIGNAL_IN_STATES: u16 = 2;
/// Plafond des données décodées, contre les bombes de décompression.
const MAX_UNITS: usize = 1 << 22;

/// Couleurs dans l'ordre du mod.
const COLORS: [Color; 8] = [
    Color::Uncolored,
    Color::Blue,
    Color::Green,
    Color::Cyan,
    Color::Red,
    Color::Purple,
    Color::Yellow,
    Color::White,
];

/// Formes dans l'ordre du mod.
const SHAPES: [SubShape; 4] = [
    SubShape::Circle,
    SubShape::Rect,
    SubShape::Windmill,
    SubShape::Star,
];

/// Pourquoi une chaîne n'a pas pu être lue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareError {
    /// Le texte ne contient pas de chaîne de plan.
    NotABlueprint,
    /// Chaîne tronquée, modifiée, ou d'un encodage inconnu.
    Damaged,
    /// Bâtiment absent de ce jeu (ajouté par un mod, par exemple), avec son code.
    UnknownBuilding(String),
}

fn index_of<T: PartialEq>(list: &[T], value: &T) -> u16 {
    list.iter()
        .position(|v| v == value)
        .expect("toutes les valeurs sont dans la table") as u16
}

fn quarter_turns(rotation: Rotation) -> u16 {
    rotation.degrees() / 90
}

/// Chaîne du plan : le plus court des deux encodages.
pub fn format(blueprint: &SavedBlueprint) -> String {
    let units = encode(blueprint);
    let compressed = compress_x64(&units);
    // Le base64 porte des octets : un bloc très lointain n'y tient pas.
    let bytes: Option<Vec<u8>> = units.iter().map(|&u| u8::try_from(u).ok()).collect();
    match bytes.map(|bytes| STANDARD.encode(bytes)) {
        Some(plain) if plain.len() <= compressed.len() => format!("{PREFIX}6{plain}{SUFFIX}"),
        _ => format!("{PREFIX}7{compressed}{SUFFIX}"),
    }
}

/// Lit la première chaîne de plan de `text`, qui peut contenir autre chose autour.
pub fn parse(text: &str) -> Result<SavedBlueprint, ShareError> {
    let start = text.find(PREFIX).ok_or(ShareError::NotABlueprint)? + PREFIX.len();
    let end = text[start..]
        .find(SUFFIX)
        .ok_or(ShareError::NotABlueprint)?;
    // Le mod coupe ses chaînes en lignes, et une messagerie peut en ajouter.
    let body: String = text[start..start + end].split_whitespace().collect();
    let version = body
        .chars()
        .next()
        .and_then(|c| c.to_digit(8))
        .ok_or(ShareError::Damaged)?;
    let data = &body[1..];
    let units: Vec<u16> = if version % 2 == 0 {
        let bytes = STANDARD.decode(data).map_err(|_| ShareError::Damaged)?;
        if bytes.len() > MAX_UNITS {
            return Err(ShareError::Damaged);
        }
        bytes.into_iter().map(u16::from).collect()
    } else {
        decompress_x64_up_to(data, MAX_UNITS).ok_or(ShareError::Damaged)?
    };
    let layout = Layout {
        names: version >= 2,
        count_minus_one: version >= 4,
        states: version >= 6,
        second_byte: SecondByte::AfterSecondLayer,
    };
    // En cas d'échec des deux lectures, la première donne la raison.
    decode(&units, layout).or_else(|e| {
        if layout.states {
            return Err(e);
        }
        let layout = Layout {
            second_byte: SecondByte::AfterThirdLayer,
            ..layout
        };
        decode(&units, layout).map_err(|_| e)
    })
}

/// Rang de `value` dans `table`, où elle est ajoutée si elle n'y est pas.
fn rank<T: PartialEq>(table: &mut Vec<T>, value: T) -> u16 {
    let i = table.iter().position(|v| *v == value).unwrap_or_else(|| {
        table.push(value);
        table.len() - 1
    });
    i as u16
}

/// Longueur d'une table, puis son contenu.
fn push_table(out: &mut Vec<u16>, content: &[u16]) {
    out.extend([content.len() as u16 >> 8, content.len() as u16 & 0xFF]);
    out.extend(content);
}

fn encode(blueprint: &SavedBlueprint) -> Vec<u16> {
    let origins = || blueprint.buildings().iter().map(|b| b.placement.origin);
    let min_x = origins().map(|o| o.x).min().unwrap_or(0);
    let min_y = origins().map(|o| o.y).min().unwrap_or(0);
    // Blocs dans l'ordre des lignes, et bâtiments dans leur ordre : la chaîne d'un plan est
    // toujours la même.
    let mut chunks: std::collections::BTreeMap<(i32, i32), Vec<(TilePos, &SavedBuilding)>> =
        std::collections::BTreeMap::new();
    for building in blueprint.buildings() {
        let origin = building.placement.origin;
        let (x, y) = (origin.x - min_x, origin.y - min_y);
        chunks
            .entry((y / CHUNK, x / CHUNK))
            .or_default()
            .push((TilePos::new(x % CHUNK, y % CHUNK), building));
    }
    let mut names: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for ((row, column), buildings) in chunks {
        for part in buildings.chunks(MAX_PER_CHUNK) {
            out.extend([column as u16, row as u16, part.len() as u16 - 1]);
            let mut signals: Vec<Vec<u16>> = Vec::new();
            for (tile, building) in part {
                let p = &building.placement;
                out.push((tile.x as u16) << 4 | tile.y as u16);
                out.push(quarter_turns(p.rotation) << 4 | quarter_turns(p.original_rotation));
                out.push(building.code() as u16);
                // Sans réglage, le mod laisse au bâtiment celui qu'il a à la pose.
                let state = match (p.kind, building.signal) {
                    (BuildingKind::ConstantSignal, Some(signal)) => {
                        Some((SIGNAL_COMPONENT, rank(&mut signals, encode_signal(signal))))
                    }
                    (BuildingKind::Lever, Some(Signal::Bool(on))) => {
                        Some((LEVER_COMPONENT, u16::from(on)))
                    }
                    _ => None,
                };
                out.push(u16::from(state.is_some()));
                if let Some((name, value)) = state {
                    out.extend([rank(&mut names, name), value]);
                }
            }
            // Aucun état en JSON : les deux réglages connus ont leur propre écriture.
            push_table(&mut out, &[]);
            push_table(&mut out, &signals.concat());
        }
    }
    let names: Vec<u16> = names.join(&SEPARATOR.to_string()).encode_utf16().collect();
    let mut units = Vec::new();
    push_table(&mut units, &names);
    units.extend(out);
    units
}

fn encode_signal(signal: Signal) -> Vec<u16> {
    let mut out = Vec::new();
    match signal {
        Signal::Bool(on) => out.push(u16::from(on)),
        Signal::Color(color) => out.push(0b1000 | index_of(&COLORS, &color)),
        Signal::Shape(def) => {
            let mut present = 0u16;
            let mut bits = BitWriter::default();
            for layer in 0..MAX_LAYERS {
                for quadrant in 0..4 {
                    let quad = def.layers().get(layer).and_then(|l| l[quadrant]);
                    present = present << 1 | u16::from(quad.is_some());
                    if let Some(quad) = quad {
                        bits.push(
                            index_of(&COLORS, &quad.color) << 2 | index_of(&SHAPES, &quad.sub),
                        );
                    }
                }
            }
            out.push(present >> 8);
            if present & 0x0F00 != 0 {
                out.push(present & 0xFF);
            }
            out.extend(bits.finish());
        }
    }
    out
}

/// Groupes de 5 bits, poids fort d'abord, rangés dans des octets.
#[derive(Default)]
struct BitWriter {
    bytes: Vec<u16>,
    used: usize,
}

impl BitWriter {
    fn push(&mut self, value: u16) {
        for i in (0..5).rev() {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if let Some(last) = self.bytes.last_mut() {
                *last |= (value >> i & 1) << (7 - self.used % 8);
            }
            self.used += 1;
        }
    }

    fn finish(self) -> Vec<u16> {
        self.bytes
    }
}

/// Quand une forme a un second octet de présence (couches 3 et 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SecondByte {
    /// Dès que la couche 2 n'est pas vide : ce que le mod lit.
    AfterSecondLayer,
    /// Seulement s'il y a une troisième couche, donc jamais annoncé : ce que le mod 1.0.0
    /// écrit pour une forme de deux couches.
    AfterThirdLayer,
}

/// Ce qui change d'une version du format à l'autre.
#[derive(Debug, Clone, Copy)]
struct Layout {
    /// Table de noms en tête.
    names: bool,
    /// Nombre de bâtiments écrit moins un.
    count_minus_one: bool,
    /// Réglages dans des tables, à la fin de chaque bloc.
    states: bool,
    second_byte: SecondByte,
}

/// Réglage de l'émetteur constant en JSON, comme dans une sauvegarde du jeu d'origine.
#[derive(Deserialize)]
struct SignalState {
    signal: Option<SignalValue>,
}

#[derive(Deserialize)]
struct SignalValue {
    data: serde_json::Value,
}

/// Signal décrit en JSON : `None` pour un émetteur sans valeur.
fn signal_of_json(text: &str) -> Result<Option<Signal>, ShareError> {
    let state: SignalState = serde_json::from_str(text).map_err(|_| ShareError::Damaged)?;
    let Some(value) = state.signal else {
        return Ok(None);
    };
    let signal = match value.data.as_str() {
        Some("0") => Some(Signal::Bool(false)),
        Some("1") => Some(Signal::Bool(true)),
        Some(text) => Signal::from_text(text),
        None => value.data.as_u64().map(|n| Signal::Bool(n != 0)),
    };
    signal.map(Some).ok_or(ShareError::Damaged)
}

struct Reader<'a> {
    units: std::slice::Iter<'a, u16>,
}

impl Reader<'_> {
    fn unit(&mut self) -> Result<u16, ShareError> {
        self.units.next().copied().ok_or(ShareError::Damaged)
    }

    fn is_empty(&self) -> bool {
        self.units.as_slice().is_empty()
    }

    /// Contenu d'une table, retiré de la suite.
    fn table(&mut self) -> Result<Self, ShareError> {
        let len = usize::from(self.byte()? << 8 | self.byte()?);
        let (table, rest) = self
            .units
            .as_slice()
            .split_at_checked(len)
            .ok_or(ShareError::Damaged)?;
        self.units = rest.iter();
        Ok(Self {
            units: table.iter(),
        })
    }

    /// Textes d'une table.
    fn texts(&mut self) -> Result<Vec<String>, ShareError> {
        let table = self.table()?;
        let text = String::from_utf16(table.units.as_slice()).map_err(|_| ShareError::Damaged)?;
        Ok(text.split(SEPARATOR).map(str::to_owned).collect())
    }

    /// Unité qui doit tenir sur un octet.
    fn byte(&mut self) -> Result<u16, ShareError> {
        self.unit().and_then(|u| {
            if u <= 0xFF {
                Ok(u)
            } else {
                Err(ShareError::Damaged)
            }
        })
    }

    fn signal(&mut self, second_byte: SecondByte) -> Result<Signal, ShareError> {
        let head = self.byte()?;
        if head < 0b1000 {
            return Ok(Signal::Bool(head != 0));
        }
        if head < 0b1_0000 {
            return Ok(Signal::Color(COLORS[usize::from(head & 0b111)]));
        }
        let mut present = head << 8;
        if head & 0x0F != 0 && second_byte == SecondByte::AfterSecondLayer {
            present |= self.byte()?;
        }
        let (mut buffer, mut available) = (0u32, 0);
        let mut layers = [Layer::default(); MAX_LAYERS];
        for i in 0..4 * MAX_LAYERS {
            if present >> (15 - i) & 1 == 0 {
                continue;
            }
            if available < 5 {
                buffer = buffer << 8 | u32::from(self.byte()?);
                available += 8;
            }
            available -= 5;
            let value = (buffer >> available) as usize;
            layers[i / 4][i % 4] = Some(Quadrant::new(
                SHAPES[value & 0b11],
                COLORS[value >> 2 & 0b111],
            ));
        }
        // Pas de couche vide sous une couche pleine : ce ne serait pas une forme.
        let count = layers
            .iter()
            .take_while(|l| l.iter().any(Option::is_some))
            .count();
        if layers[count..]
            .iter()
            .any(|l| l.iter().any(Option::is_some))
        {
            return Err(ShareError::Damaged);
        }
        Ok(Signal::Shape(ShapeDef::from_layers(&layers[..count])))
    }
}

/// Réglage d'un bâtiment lu avant les tables qui en donnent la valeur.
enum Setting {
    None,
    Lever(bool),
    /// Rang dans la table des signaux.
    Table(u16),
    Signal(Signal),
}

fn at<T>(table: &[T], rank: u16) -> Result<&T, ShareError> {
    table.get(usize::from(rank)).ok_or(ShareError::Damaged)
}

/// Tables d'états et de signaux de la fin d'un bloc, réduites à ses signaux.
fn signal_table(reader: &mut Reader) -> Result<Vec<Option<Signal>>, ShareError> {
    let states = reader.texts()?;
    let mut table = reader.table()?;
    let mut signals = Vec::new();
    while !table.is_empty() {
        signals.push(
            if table.units.as_slice().first() == Some(&SIGNAL_IN_STATES) {
                table.unit()?;
                signal_of_json(at(&states, table.unit()?)?)?
            } else {
                Some(table.signal(SecondByte::AfterSecondLayer)?)
            },
        );
    }
    Ok(signals)
}

fn decode(units: &[u16], layout: Layout) -> Result<SavedBlueprint, ShareError> {
    let mut reader = Reader {
        units: units.iter(),
    };
    let names = if layout.names {
        reader.texts()?
    } else {
        Vec::new()
    };
    let mut buildings = Vec::new();
    while !reader.is_empty() {
        let (column, row, count) = (reader.unit()?, reader.unit()?, reader.unit()?);
        let mut chunk = Vec::new();
        for _ in 0..u32::from(count) + u32::from(layout.count_minus_one) {
            let (tile, turns, code) = (reader.byte()?, reader.byte()?, reader.unit()?);
            if layout.names && code == 0 {
                // Seuls les bâtiments des mods ont un code en texte.
                let name = at(&names, reader.unit()?)?;
                return Err(ShareError::UnknownBuilding(name.clone()));
            }
            let mut setting = Setting::None;
            if layout.states {
                for _ in 0..reader.unit()? {
                    let (name, value) = (reader.unit()?, reader.unit()?);
                    // Le réglage d'un composant inconnu vient d'un mod : il est ignoré.
                    match at(&names, name)?.as_str() {
                        SIGNAL_COMPONENT => setting = Setting::Table(value),
                        LEVER_COMPONENT => setting = Setting::Lever(value == 1),
                        _ => {}
                    }
                }
            } else if code == CONSTANT_SIGNAL {
                setting = Setting::Signal(reader.signal(layout.second_byte)?);
            }
            chunk.push((tile, turns, code, setting));
        }
        let signals = if layout.states {
            signal_table(&mut reader)?
        } else {
            Vec::new()
        };
        for (tile, turns, code, setting) in chunk {
            let rotation =
                |quarters: u16| Rotation::from_degrees(quarters * 90).ok_or(ShareError::Damaged);
            let origin = TilePos::new(
                i32::from(column) * CHUNK + i32::from(tile >> 4),
                i32::from(row) * CHUNK + i32::from(tile & 0xF),
            );
            let signal = match setting {
                Setting::None => None,
                Setting::Lever(on) => Some(Signal::Bool(on)),
                Setting::Table(rank) => *at(&signals, rank)?,
                Setting::Signal(signal) => Some(signal),
            };
            buildings.push(
                SavedBuilding::from_code(
                    u32::from(code),
                    origin,
                    rotation(turns >> 4)?,
                    rotation(turns & 0xF)?,
                    signal,
                )
                .ok_or_else(|| ShareError::UnknownBuilding(code.to_string()))?,
            );
        }
    }
    SavedBlueprint::new(buildings).map_err(|_| ShareError::Damaged)
}

#[cfg(test)]
mod tests {
    use super::{super::tests::sample, *};

    fn building(code: u32, x: i32, y: i32, signal: Option<Signal>) -> SavedBuilding {
        SavedBuilding::from_code(
            code,
            TilePos::new(x, y),
            Rotation::R90,
            Rotation::R0,
            signal,
        )
        .unwrap()
    }

    fn blueprint(buildings: Vec<SavedBuilding>) -> SavedBlueprint {
        SavedBlueprint::new(buildings).unwrap()
    }

    fn string_of(version: char, units: &[u8]) -> String {
        format!(">>>{version}{}<<<", STANDARD.encode(units))
    }

    #[test]
    fn every_building_survives_the_string() {
        let (world, original) = sample();
        let mut saved = SavedBlueprint::of_blueprint(&original, &world.registry).unwrap();
        let text = format(&saved);
        assert!(text.starts_with(">>>") && text.ends_with("<<<"), "{text}");
        assert!(saved.buildings.iter().any(|b| {
            b.placement.kind == BuildingKind::Lever && b.signal == Some(Signal::Bool(true))
        }));
        let mut back = parse(&text).unwrap();
        let key = |b: &SavedBuilding| (b.placement.origin.x, b.placement.origin.y);
        saved.buildings.sort_by_key(key);
        back.buildings.sort_by_key(key);
        assert_eq!(back, saved);
    }

    /// Octets calculés à la main d'après le code du mod 1.10.0.
    #[test]
    fn the_bytes_are_those_of_the_mod() {
        let saved = blueprint(vec![
            building(1, 3, 2, None),
            building(31, 4, 2, Some(Signal::Color(Color::Red))),
            building(33, 5, 2, Some(Signal::Bool(true))),
            building(31, 6, 2, Some(Signal::Color(Color::Red))),
            building(20, 21, 2, None),
        ]);
        let mut expected = vec![0, 20];
        expected.extend(b"ConstantSignal\0Lever".map(u16::from));
        // Premier bloc : quatre bâtiments, aucun état, un signal pour les deux émetteurs.
        expected.extend([0, 0, 3]);
        expected.extend([0x00, 0x10, 1, 0]);
        expected.extend([0x10, 0x10, 31, 1, 0, 0]);
        expected.extend([0x20, 0x10, 33, 1, 1, 1]);
        expected.extend([0x30, 0x10, 31, 1, 0, 0]);
        expected.extend([0, 0, 0, 1, 0b1100]);
        // Second bloc.
        expected.extend([1, 0, 0, 0x20, 0x10, 20, 0, 0, 0, 0, 0]);
        assert_eq!(encode(&saved), expected);
        let bytes: Vec<u8> = expected.iter().map(|&u| u as u8).collect();
        assert_eq!(parse(&string_of('6', &bytes)), Ok(saved));
    }

    #[test]
    fn older_versions_are_read() {
        let saved = blueprint(vec![
            building(1, 0, 0, None),
            building(31, 1, 0, Some(Signal::Color(Color::Red))),
        ]);
        let buildings = [0x00, 0x10, 1, 0x10, 0x10, 31, 0b1100];
        for (version, head) in [
            ('0', &[0, 0, 2][..]),
            ('2', &[0, 0, 0, 0, 2]),
            ('4', &[0, 0, 0, 0, 1]),
        ] {
            let text = string_of(version, &[head, &buildings].concat());
            assert_eq!(parse(&text), Ok(saved.clone()), "{version}");
        }
    }

    /// Un émetteur sans valeur est en JSON, et le réglage d'un mod est ignoré.
    #[test]
    fn states_written_as_json_are_read() {
        let read = |json: &str| {
            let mut bytes = b"\0\x12ConstantSignal\0Mod".to_vec();
            bytes.extend([0, 0, 0, 0x00, 0x10, 31, 2, 1, 0, 0, 0]);
            bytes.extend([0, json.len() as u8]);
            bytes.extend(json.bytes());
            bytes.extend([0, 2, 2, 0]);
            parse(&string_of('6', &bytes))
        };
        let emitter = |signal| Ok(blueprint(vec![building(31, 0, 0, signal)]));
        assert_eq!(read(r#"{"signal":null}"#), emitter(None));
        assert_eq!(
            read(r#"{"signal":{"$":"color","data":"red"}}"#),
            emitter(Some(Signal::Color(Color::Red)))
        );
        assert_eq!(
            read(r#"{"signal":{"$":"boolean_item","data":1}}"#),
            emitter(Some(Signal::Bool(true)))
        );
        assert_eq!(
            read(r#"{"signal":{"$":"mod","data":"?"}}"#),
            Err(ShareError::Damaged)
        );
    }

    #[test]
    fn a_building_of_a_mod_is_named() {
        let mut bytes = b"\0\x03abc".to_vec();
        bytes.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            parse(&string_of('6', &bytes)),
            Err(ShareError::UnknownBuilding("abc".into()))
        );
    }

    /// Le mod coupe ses chaînes toutes les 64 colonnes.
    #[test]
    fn line_breaks_are_ignored() {
        let saved = blueprint((0..40).map(|x| building(1, x, 3 * x, None)).collect());
        let text = format(&saved);
        assert!(text.len() > 128);
        let lines: Vec<&str> = (0..text.len())
            .step_by(64)
            .map(|i| &text[i..text.len().min(i + 64)])
            .collect();
        let back = parse(&lines.join("\r\n")).unwrap();
        assert_eq!(back.buildings().len(), 40);
        assert_eq!(back, parse(&text).unwrap());
    }

    #[test]
    fn shapes_are_packed_five_bits_per_quadrant() {
        let shape = |key| Signal::Shape(ShapeDef::from_const_key(key));
        let units = |key| encode_signal(shape(key));
        // Cercle incolore : 00000 ; carré rouge : 100 01.
        assert_eq!(units("CuRr----"), [0b1100_0000, 0b0000_0100, 0b0100_0000]);
        // Deux couches : le second octet de présence est là, vide.
        let two = units("Cu------:Rr------");
        assert_eq!(two, [0b1000_1000, 0, 0b0000_0100, 0b0100_0000]);
        for key in [
            "CuCuCuCu",
            "Cu------:Rr------",
            "SwWyRpCc:--Cb--Sg:WrWrWrWr",
            "SwWyRpCc:--Cb--Sg:WrWrWrWr:------Cu",
        ] {
            let saved = blueprint(vec![building(31, 0, 0, Some(shape(key)))]);
            assert_eq!(parse(&format(&saved)), Ok(saved), "{key}");
        }
    }

    #[test]
    fn two_layer_shapes_written_by_the_first_version_of_the_mod_are_read() {
        let units = [
            0,
            0,
            2,
            0x00,
            0x10,
            31,
            0b1000_1000,
            0b0000_0100,
            0b0100_0000,
            0x10,
            0x10,
            1,
        ];
        let signal = Signal::Shape(ShapeDef::from_const_key("Cu------:Rr------"));
        assert_eq!(
            parse(&string_of('0', &units)),
            Ok(blueprint(vec![
                building(31, 0, 0, Some(signal)),
                building(1, 1, 0, None)
            ]))
        );
    }

    #[test]
    fn full_and_distant_chunks_stay_readable() {
        // 256 convoyeurs et 256 câbles dans un même bloc, et un bâtiment très loin.
        let mut buildings = Vec::new();
        for i in 0..256 {
            buildings.push(building(1, i % 16, i / 16, None));
            buildings.push(building(27, i % 16, i / 16, None));
        }
        buildings.push(building(1, 16 * 300, 0, None));
        let saved = blueprint(buildings);
        let units = encode(&saved);
        // Table de noms vide, puis le nombre moins un du premier bloc.
        assert_eq!(units[4], 255);
        let text = format(&saved);
        assert!(text.starts_with(">>>7"));
        let back = parse(&text).unwrap();
        assert_eq!(back.buildings().len(), 513);
        assert_eq!(back.size(), saved.size());
    }

    #[test]
    fn the_string_is_found_in_a_message() {
        let saved = blueprint(vec![building(1, 0, 0, None)]);
        let text = format!("Mon plan :\n{} bon jeu", format(&saved));
        assert_eq!(parse(&text), Ok(saved));
    }

    #[test]
    fn bad_strings_give_a_reason() {
        assert_eq!(parse(""), Err(ShareError::NotABlueprint));
        assert_eq!(parse(">>>0AAAA"), Err(ShareError::NotABlueprint));
        assert_eq!(parse("CuCuCuCu"), Err(ShareError::NotABlueprint));
        for damaged in [">>><<<", ">>>0<<<", ">>>1<<<", ">>>1!!<<<", ">>>8AAAA<<<"] {
            assert_eq!(parse(damaged), Err(ShareError::Damaged), "{damaged}");
        }
        let one = |bytes: &[u8]| parse(&string_of('0', bytes));
        assert_eq!(one(&[0, 0, 1, 0, 0]), Err(ShareError::Damaged));
        assert_eq!(
            one(&[0, 0, 1, 0, 0, 200]),
            Err(ShareError::UnknownBuilding("200".into()))
        );
        // Le hub ne se pose pas.
        assert_eq!(
            one(&[0, 0, 1, 0, 0, 26]),
            Err(ShareError::UnknownBuilding("26".into()))
        );
        // Deux bâtiments au même endroit.
        assert_eq!(one(&[0, 0, 2, 0, 0, 1, 0, 0, 1]), Err(ShareError::Damaged));
    }
}
