//! Sauvegardes du jeu d'origine (fichiers `.bin` de shapez 1) : lecture, validation,
//! conversion vers le format natif, et export dans l'autre sens.
//!
//! [`import_file`] accepte aussi un fichier natif : il est alors seulement vérifié.

pub mod container;
pub mod convert;
pub mod lz;

use shapez_sim::SimWorld;

pub use container::ContainerError;

use crate::{SaveError, SaveMeta, decode, encode};

/// Extension des fichiers du jeu d'origine.
pub const EXTENSION: &str = "bin";

/// Raison pour laquelle un fichier ne peut pas être importé.
#[derive(Debug)]
pub enum ImportError {
    /// Fichier natif refusé (abîmé, trop récent…).
    Native(SaveError),
    /// Enveloppe du `.bin` illisible.
    Container(ContainerError),
    /// JSON valide, mais pas une sauvegarde (pas de `version`).
    NotASavegame,
    /// Sauvegarde sans partie (`dump` absent).
    EmptySavegame,
    /// Écrite par une version du jeu d'origine antérieure au format pris en charge.
    TooOld { version: u64 },
    /// Écrite par une version plus récente que shapez 1.5.
    TooNew { version: u64 },
    /// Contenu incohérent ; le détail est technique (en anglais, comme dans le JS).
    Invalid(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Native(e) => e.fmt(f),
            Self::Container(e) => write!(f, "fichier .bin illisible : {e:?}"),
            Self::NotASavegame => f.write_str("ce fichier n'est pas une sauvegarde"),
            Self::EmptySavegame => f.write_str("la sauvegarde ne contient pas de partie"),
            Self::TooOld { version } => write!(
                f,
                "sauvegarde au format {version}, antérieur à {}",
                convert::OLDEST_VERSION
            ),
            Self::TooNew { version } => write!(
                f,
                "sauvegarde au format {version}, plus récent que {}",
                convert::CURRENT_VERSION
            ),
            Self::Invalid(detail) => write!(f, "sauvegarde invalide : {detail}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Ce qui n'a pas pu être repris d'une sauvegarde du jeu d'origine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportWarning {
    /// Mods actifs dans la partie d'origine (leurs noms).
    Mods(Vec<String>),
    /// Bâtiments absents du portage (mods, bâtiments du mode puzzle), par code.
    UnsupportedBuildings(Vec<(String, usize)>),
    /// Bâtiments ignorés parce qu'une tuile était déjà prise.
    Overlapping(usize),
    /// Items sur les convoyeurs et dans les machines, non repris.
    ItemsInTransit(usize),
    /// Formes illisibles (stock du hub, formes épinglées).
    UnknownShapes(usize),
    /// Familles d'améliorations inconnues (mods).
    UnknownUpgrades(Vec<String>),
    /// La partie n'avait pas de hub : il a été posé à sa place habituelle.
    HubAdded,
}

/// Format d'un fichier de sauvegarde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFormat {
    /// Format natif du portage (`.shapezsave`).
    Native,
    /// `.bin` du jeu d'origine.
    Original,
}

/// Résultat d'un import réussi.
#[derive(Debug)]
pub struct Imported {
    pub format: SaveFormat,
    /// Fichier natif, prêt à écrire dans le dossier des sauvegardes.
    pub bytes: Vec<u8>,
    pub meta: SaveMeta,
    pub warnings: Vec<ImportWarning>,
}

/// Lit une sauvegarde du jeu d'origine.
pub fn read_original(bytes: &[u8]) -> Result<(SimWorld, Vec<ImportWarning>), ImportError> {
    let data = container::decode(bytes).map_err(ImportError::Container)?;
    convert::to_world(&data)
}

/// Écrit le monde au format `.bin` du jeu d'origine.
pub fn write_original(world: &SimWorld) -> Vec<u8> {
    let now_ms = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    container::encode(&convert::from_world(world, now_ms))
}

/// Vérifie un fichier choisi par le joueur et le met au format natif : un fichier natif
/// est décodé entièrement puis gardé tel quel, un `.bin` est converti.
pub fn import_file(bytes: &[u8]) -> Result<Imported, ImportError> {
    if bytes.starts_with(crate::MAGIC) {
        let (meta, _) = decode(bytes).map_err(ImportError::Native)?;
        return Ok(Imported {
            format: SaveFormat::Native,
            bytes: bytes.to_vec(),
            meta,
            warnings: Vec::new(),
        });
    }
    let (world, warnings) = read_original(bytes)?;
    let meta = SaveMeta::of(&world);
    let bytes = encode(&world, &meta).map_err(ImportError::Native)?;
    Ok(Imported {
        format: SaveFormat::Original,
        bytes,
        meta,
        warnings,
    })
}

/// Fichier à écrire pour exporter une sauvegarde native dans `format`.
pub fn export_as(native: &[u8], format: SaveFormat) -> Result<Vec<u8>, SaveError> {
    match format {
        SaveFormat::Native => {
            // Refuse d'exporter un fichier abîmé.
            decode(native)?;
            Ok(native.to_vec())
        }
        SaveFormat::Original => Ok(write_original(&decode(native)?.1)),
    }
}
