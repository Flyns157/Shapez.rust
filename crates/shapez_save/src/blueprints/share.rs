//! Plan sous forme de chaîne de caractères, au format du mod « Blueprint Strings » de
//! shapez (identifiant `bp-string`) : `>>>`, un chiffre d'encodage, les données, `<<<`.
//!
//! | Chiffre | Encodage des données |
//! |---|---|
//! | `0` | base64 |
//! | `1` | LZ-String « sûr pour les URL », celui des sauvegardes du jeu |
//!
//! Les données sont une suite de blocs de 16 × 16 tuiles : colonne et ligne du bloc, nombre
//! de bâtiments, puis pour chacun la position dans le bloc (4 bits pour x, 4 pour y), la
//! rotation et la rotation d'origine (4 bits chacune, en quarts de tour) et le code du
//! bâtiment. Un émetteur constant est suivi de sa valeur :
//!
//! - booléen : `0000000b` ;
//! - couleur : `00001rgb` (r, g et b dans l'ordre des couleurs du mod, voir `COLORS`) ;
//! - forme : un bit par quart présent, sur un octet pour les couches 1 et 2, plus un autre
//!   pour les couches 3 et 4 si la couche 2 n'est pas vide ; puis 5 bits par quart présent
//!   (3 de couleur, 2 de forme), complétés à l'octet.
//!
//! Le format ne garde pas la position des leviers, et n'a rien pour un émetteur sans valeur :
//! il est écrit comme un émetteur de 0.
//!
//! La version 1.0.0 du mod lit le second octet des couches décrit ci-dessus, mais ne l'écrit
//! pas pour une forme de deux couches. [`parse`] accepte les deux écritures.

use base64::{Engine, engine::general_purpose::STANDARD};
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
/// Bâtiments par bloc : au-delà, un second bloc reprend la même position. Le nombre tient
/// ainsi toujours sur un octet.
const MAX_PER_CHUNK: usize = 255;
/// Code d'un émetteur constant.
const CONSTANT_SIGNAL: u16 = 31;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareError {
    /// Le texte ne contient pas de chaîne de plan.
    NotABlueprint,
    /// Chaîne tronquée, modifiée, ou d'un encodage inconnu.
    Damaged,
    /// Bâtiment absent de ce jeu (ajouté par un mod, par exemple).
    UnknownBuilding(u16),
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
        Some(plain) if plain.len() <= compressed.len() => format!("{PREFIX}0{plain}{SUFFIX}"),
        _ => format!("{PREFIX}1{compressed}{SUFFIX}"),
    }
}

/// Lit la première chaîne de plan de `text`, qui peut contenir autre chose autour.
pub fn parse(text: &str) -> Result<SavedBlueprint, ShareError> {
    let start = text.find(PREFIX).ok_or(ShareError::NotABlueprint)? + PREFIX.len();
    let end = text[start..]
        .find(SUFFIX)
        .ok_or(ShareError::NotABlueprint)?;
    let body = &text[start..start + end];
    let units: Vec<u16> = if let Some(data) = body.strip_prefix('0') {
        let bytes = STANDARD.decode(data).map_err(|_| ShareError::Damaged)?;
        if bytes.len() > MAX_UNITS {
            return Err(ShareError::Damaged);
        }
        bytes.into_iter().map(u16::from).collect()
    } else if let Some(data) = body.strip_prefix('1') {
        decompress_x64_up_to(data, MAX_UNITS).ok_or(ShareError::Damaged)?
    } else {
        return Err(ShareError::Damaged);
    };
    // En cas d'échec des deux lectures, la première donne la raison.
    decode(&units, SecondByte::AfterSecondLayer)
        .or_else(|e| decode(&units, SecondByte::AfterThirdLayer).map_err(|_| e))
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
    let mut out = Vec::new();
    for ((row, column), buildings) in chunks {
        for part in buildings.chunks(MAX_PER_CHUNK) {
            out.extend([column as u16, row as u16, part.len() as u16]);
            for (tile, building) in part {
                let p = &building.placement;
                out.push((tile.x as u16) << 4 | tile.y as u16);
                out.push(quarter_turns(p.rotation) << 4 | quarter_turns(p.original_rotation));
                out.push(building.code() as u16);
                if p.kind == BuildingKind::ConstantSignal {
                    encode_signal(building.signal.unwrap_or(Signal::Bool(false)), &mut out);
                }
            }
        }
    }
    out
}

fn encode_signal(signal: Signal, out: &mut Vec<u16>) {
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

struct Reader<'a> {
    units: std::slice::Iter<'a, u16>,
}

impl Reader<'_> {
    fn unit(&mut self) -> Result<u16, ShareError> {
        self.units.next().copied().ok_or(ShareError::Damaged)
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

fn decode(units: &[u16], second_byte: SecondByte) -> Result<SavedBlueprint, ShareError> {
    let mut reader = Reader {
        units: units.iter(),
    };
    let mut buildings = Vec::new();
    while !reader.units.as_slice().is_empty() {
        let (column, row, count) = (reader.unit()?, reader.unit()?, reader.unit()?);
        for _ in 0..count {
            let (tile, turns, code) = (reader.byte()?, reader.byte()?, reader.unit()?);
            let rotation =
                |quarters: u16| Rotation::from_degrees(quarters * 90).ok_or(ShareError::Damaged);
            let origin = TilePos::new(
                i32::from(column) * CHUNK + i32::from(tile >> 4),
                i32::from(row) * CHUNK + i32::from(tile & 0xF),
            );
            let signal = (code == CONSTANT_SIGNAL)
                .then(|| reader.signal(second_byte))
                .transpose()?;
            buildings.push(
                SavedBuilding::from_code(
                    u32::from(code),
                    origin,
                    rotation(turns >> 4)?,
                    rotation(turns & 0xF)?,
                    signal,
                )
                .ok_or(ShareError::UnknownBuilding(code))?,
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

    fn string_of(units: &[u8]) -> String {
        format!(">>>0{}<<<", STANDARD.encode(units))
    }

    #[test]
    fn every_building_survives_the_string() {
        let (world, original) = sample();
        let mut saved = SavedBlueprint::of_blueprint(&original, &world.registry).unwrap();
        let text = format(&saved);
        assert!(text.starts_with(">>>") && text.ends_with("<<<"), "{text}");
        // Le format n'a pas de place pour l'état d'un levier.
        for building in &mut saved.buildings {
            if building.placement.kind == BuildingKind::Lever {
                building.signal = None;
            }
        }
        let mut back = parse(&text).unwrap();
        let key = |b: &SavedBuilding| (b.placement.origin.x, b.placement.origin.y);
        saved.buildings.sort_by_key(key);
        back.buildings.sort_by_key(key);
        assert_eq!(back, saved);
    }

    /// Octets calculés à la main d'après le format du mod.
    #[test]
    fn the_bytes_are_those_of_the_mod() {
        let saved = blueprint(vec![
            building(1, 3, 2, None),
            building(31, 4, 2, Some(Signal::Color(Color::Red))),
            building(31, 5, 2, Some(Signal::Bool(true))),
            building(20, 21, 2, None),
        ]);
        let expected = [
            0, 0, 3, 0x00, 0x10, 1, 0x10, 0x10, 31, 0b1100, 0x20, 0x10, 31,
            1, // Premier bloc.
            1, 0, 1, 0x20, 0x10, 20,
        ];
        assert_eq!(encode(&saved), expected);
        let bytes = expected.map(|u| u as u8);
        assert_eq!(parse(&string_of(&bytes)), Ok(saved));
    }

    #[test]
    fn shapes_are_packed_five_bits_per_quadrant() {
        let shape = |key| Signal::Shape(ShapeDef::from_const_key(key));
        let units = |key| {
            let mut out = Vec::new();
            encode_signal(shape(key), &mut out);
            out
        };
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
            parse(&string_of(&units)),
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
        assert_eq!(units[2], 255);
        let text = format(&saved);
        assert!(text.starts_with(">>>1"));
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
        for damaged in [">>><<<", ">>>0<<<", ">>>1<<<", ">>>1!!<<<", ">>>7AAAA<<<"] {
            assert_eq!(parse(damaged), Err(ShareError::Damaged), "{damaged}");
        }
        let one = |bytes: &[u8]| parse(&string_of(bytes));
        assert_eq!(one(&[0, 0, 1, 0, 0]), Err(ShareError::Damaged));
        assert_eq!(
            one(&[0, 0, 1, 0, 0, 200]),
            Err(ShareError::UnknownBuilding(200))
        );
        // Le hub ne se pose pas.
        assert_eq!(
            one(&[0, 0, 1, 0, 0, 26]),
            Err(ShareError::UnknownBuilding(26))
        );
        // Deux bâtiments au même endroit.
        assert_eq!(one(&[0, 0, 2, 0, 0, 1, 0, 0, 1]), Err(ShareError::Damaged));
    }
}
