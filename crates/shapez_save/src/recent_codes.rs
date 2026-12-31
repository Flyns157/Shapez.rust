//! Dernières valeurs choisies pour les signaux constants, sous forme de codes (`1`, `red`,
//! `CuCuCuCu`…), dans un petit fichier JSON à côté des sauvegardes, que toutes les parties
//! partagent.

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::disk;

/// Nom du fichier dans le dossier des sauvegardes ; il n'a pas leur extension et n'apparaît
/// donc pas dans leur liste.
pub const FILE_NAME: &str = "recent-codes.json";
/// Nombre de codes gardés, quel que soit le nombre affiché.
pub const MAX_CODES: usize = 30;

/// Contenu du fichier.
#[derive(Debug, Default, Serialize, Deserialize)]
struct RecentFile {
    codes: Vec<String>,
}

/// Codes récents, du dernier choisi au plus ancien, sans doublon.
#[derive(Debug, Clone, Default)]
pub struct RecentCodes {
    codes: Vec<String>,
    /// `None` : la liste ne vit qu'en mémoire.
    path: Option<PathBuf>,
}

impl RecentCodes {
    /// Lit la liste de `path`. Un fichier absent donne une liste vide ; un fichier
    /// illisible aussi, avec un message d'erreur, et le prochain choix le remplace.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let mut recent = Self {
            codes: Vec::new(),
            path: Some(path.to_owned()),
        };
        if !disk::exists(path) {
            return (recent, None);
        }
        let file = disk::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<RecentFile>(&bytes).map_err(|e| e.to_string())
            });
        match file {
            Ok(file) => {
                for code in file.codes.into_iter().rev() {
                    recent.push(code);
                }
                (recent, None)
            }
            Err(e) => (recent, Some(e)),
        }
    }

    pub fn codes(&self) -> &[String] {
        &self.codes
    }

    fn push(&mut self, code: String) {
        self.codes.retain(|c| *c != code);
        self.codes.insert(0, code);
        self.codes.truncate(MAX_CODES);
    }

    /// Met `code` en tête et écrit la liste si elle change. Si l'écriture échoue, la liste
    /// reste à jour en mémoire.
    pub fn record(&mut self, code: String) -> io::Result<()> {
        if self.codes.first() == Some(&code) {
            return Ok(());
        }
        self.push(code);
        let Some(path) = &self.path else {
            return Ok(());
        };
        let file = RecentFile {
            codes: self.codes.clone(),
        };
        disk::write_atomic(path, &serde_json::to_vec(&file)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_code_comes_first_without_duplicates() {
        let mut recent = RecentCodes::default();
        for code in ["red", "CuCuCuCu", "1", "red"] {
            recent.record(code.into()).unwrap();
        }
        assert_eq!(recent.codes(), ["red", "1", "CuCuCuCu"]);
        for i in 0..MAX_CODES + 5 {
            recent.record(i.to_string()).unwrap();
        }
        assert_eq!(recent.codes().len(), MAX_CODES);
        assert_eq!(recent.codes()[0], (MAX_CODES + 4).to_string());
    }

    #[test]
    fn the_list_survives_a_restart_and_a_damaged_file() {
        let dir = std::env::temp_dir().join(format!("shapez-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE_NAME);
        let (mut recent, problem) = RecentCodes::load(&path);
        assert_eq!((recent.codes().len(), problem), (0, None));
        recent.record("red".into()).unwrap();
        recent.record("CuCuCuCu".into()).unwrap();
        assert_eq!(RecentCodes::load(&path).0.codes(), ["CuCuCuCu", "red"]);

        std::fs::write(&path, "pas du json").unwrap();
        let (mut recent, problem) = RecentCodes::load(&path);
        assert!(problem.is_some() && recent.codes().is_empty());
        recent.record("blue".into()).unwrap();
        assert_eq!(RecentCodes::load(&path).0.codes(), ["blue"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
