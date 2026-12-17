//! Assets importés par `cargo xtask import-assets`, intégrés au binaire à la compilation
//! (voir `build.rs`) : l'exécutable affiche textures, polices et traductions même lancé
//! seul, loin du dossier `assets/`. La musique n'en fait pas partie.

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// Contenu du fichier `path` (relatif à `assets/`, séparé par `/`), s'il est intégré.
pub fn get(path: &str) -> Option<&'static [u8]> {
    FILES
        .binary_search_by(|(p, _)| (*p).cmp(path))
        .ok()
        .map(|i| FILES[i].1)
}

/// Vrai si `path` est un fichier intégré ou un dossier qui en contient.
pub fn contains(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    get(path).is_some()
        || FILES.iter().any(|(p, _)| {
            p.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// Vrai si aucun asset n'a été intégré (assets non importés à la compilation, ou
/// `SHAPEZ_EMBED_ASSETS=0`).
pub fn is_empty() -> bool {
    FILES.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_triee_et_sans_musique() {
        assert!(FILES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(!FILES.iter().any(|(p, _)| p.starts_with("sounds/music/")));
        for (path, bytes) in FILES {
            assert_eq!(get(path), Some(*bytes));
            assert!(contains(path));
        }
        assert!(get("inexistant.png").is_none());
    }

    #[test]
    fn dossiers() {
        if FILES.iter().any(|(p, _)| p.starts_with("sprites/")) {
            assert!(contains("sprites"));
            assert!(contains("sprites/"));
        }
        assert!(!contains("sprit"));
    }
}
