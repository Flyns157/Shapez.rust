//! Formes découvertes dans toutes les parties, pour la page « Formes » du menu.

use std::collections::BTreeSet;

use serde::Deserialize;
use shapez_core::{ShapeDef, ShapeRegistry};
use shapez_sim::{discovered::discovered_shapes, hub_goals::HubGoals, marks::Marks};

use crate::{SaveError, read_state, split, storage::SaveDir};

/// Partie de l'état du monde qui dit quelles formes ont été découvertes. Les autres
/// champs, dont les bâtiments et leurs items, sont sautés à la lecture.
#[derive(Deserialize)]
struct ShapeState {
    registry: ShapeRegistry,
    hub: HubGoals,
    #[serde(default)]
    marks: Marks,
}

/// Résultat de la lecture de toutes les sauvegardes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discoveries {
    /// Formes sans doublon, des plus simples (une couche) aux plus hautes.
    pub shapes: Vec<ShapeDef>,
    /// Sauvegardes lues.
    pub saves: usize,
    /// Sauvegardes illisibles, ignorées.
    pub unreadable: usize,
}

/// Formes découvertes dans une sauvegarde.
pub fn read_discovered(bytes: &[u8]) -> Result<Vec<ShapeDef>, SaveError> {
    let state: ShapeState = read_state(&split(bytes)?)?;
    Ok(discovered_shapes(&state.registry, &state.hub, &state.marks))
}

/// Lit toutes les sauvegardes de `dir`, l'une après l'autre. Peut prendre du temps : à
/// appeler en tâche de fond.
pub fn discover_all(dir: &SaveDir) -> Discoveries {
    let mut found = BTreeSet::new();
    let mut out = Discoveries::default();
    for name in dir.names() {
        match dir.read(&name).and_then(|bytes| read_discovered(&bytes)) {
            Ok(shapes) => {
                found.extend(shapes);
                out.saves += 1;
            }
            Err(_) => out.unreadable += 1,
        }
    }
    out.shapes = found.into_iter().collect();
    // Tri stable : à hauteur égale, l'ordre du `BTreeSet` reste.
    out.shapes.sort_by_key(ShapeDef::layer_count);
    out
}

#[cfg(test)]
mod tests {
    use shapez_sim::SimWorld;

    use super::*;
    use crate::{SaveMeta, encode};

    #[test]
    fn shapes_of_every_save_are_merged() {
        let root = std::env::temp_dir().join(format!("shapez-discovered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = SaveDir::new(&root);
        assert_eq!(discover_all(&dir), Discoveries::default());

        for (name, keys) in [
            ("a", ["CuCuCuCu:RrRrRrRr", "RuRuRuRu"]),
            ("b", ["RuRuRuRu", "Cu------"]),
        ] {
            let mut world = SimWorld::new_game(1);
            for key in keys {
                world.registry.intern(key.parse().unwrap());
            }
            let bytes = encode(&world, &SaveMeta::of(&world)).unwrap();
            dir.write(name, &bytes).unwrap();
        }
        dir.write("abime", b"rien").unwrap();

        let all = discover_all(&dir);
        assert_eq!((all.saves, all.unreadable), (2, 1));
        let mut keys: Vec<_> = all.shapes.iter().map(ShapeDef::short_key).collect();
        // La forme à deux couches vient en dernier.
        assert_eq!(keys.pop().as_deref(), Some("CuCuCuCu:RrRrRrRr"));
        keys.sort();
        assert_eq!(keys, ["Cu------", "RuRuRuRu"]);
        let _ = std::fs::remove_dir_all(root);
    }
}
