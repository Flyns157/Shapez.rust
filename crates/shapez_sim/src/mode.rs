//! Mode de jeu d'une partie et options choisies à sa création.

use serde::{Deserialize, Serialize};

/// Mode de jeu, enregistré avec la partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GameMode {
    /// Le jeu d'origine : progression par les livraisons, sans contrôle du temps. C'est
    /// aussi le mode des sauvegardes écrites avant l'arrivée des modes.
    #[default]
    Survival,
    /// Bac à sable : niveau, améliorations, stockages et temps au choix du joueur, et
    /// producteur de formes.
    Creative,
}

impl GameMode {
    pub const ALL: [Self; 2] = [Self::Survival, Self::Creative];

    /// Identifiant des textes traduits.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
        }
    }

    pub const fn is_creative(self) -> bool {
        matches!(self, Self::Creative)
    }
}

/// Options d'une nouvelle partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameOptions {
    /// Graine de la carte et des formes du mode libre.
    pub seed: u32,
    pub mode: GameMode,
    /// Génère les gisements de formes et de couleurs, y compris ceux du départ.
    pub resources: bool,
}

impl GameOptions {
    /// Partie de survie avec ses gisements.
    pub const fn new(seed: u32) -> Self {
        Self {
            seed,
            mode: GameMode::Survival,
            resources: true,
        }
    }

    pub const fn creative(seed: u32) -> Self {
        Self {
            mode: GameMode::Creative,
            ..Self::new(seed)
        }
    }
}
