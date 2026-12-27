//! Formes découvertes dans une partie : extraites, fabriquées ou livrées au hub.

use shapez_core::{ShapeDef, ShapeId, ShapeRegistry};

use crate::{editing::blueprint_shape, hub_goals::HubGoals, marks::Marks};

/// Formes découvertes, dans l'ordre où la partie les a rencontrées.
///
/// Le registre garde toutes les formes rencontrées, mais aussi celles que le jeu a
/// seulement nommées : l'objectif en cours, la forme des plans et les formes épinglées
/// ne comptent qu'une fois livrées ou produites.
pub fn discovered_shapes(registry: &ShapeRegistry, hub: &HubGoals, marks: &Marks) -> Vec<ShapeDef> {
    let blueprint = blueprint_shape();
    let only_named = |id: ShapeId, def: &ShapeDef| {
        (id == hub.goal().shape || *def == blueprint || marks.pinned.contains(&id))
            && !hub.stored_shapes().contains_key(&id)
            && !hub.analytics.has_seen(id)
    };
    registry
        .iter()
        .filter(|&(id, def)| !def.is_empty() && !only_named(id, def))
        .map(|(_, def)| *def)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimWorld;

    fn keys(world: &SimWorld) -> Vec<String> {
        discovered_shapes(&world.registry, &world.hub, &world.marks)
            .iter()
            .map(ShapeDef::short_key)
            .collect()
    }

    #[test]
    fn named_shapes_count_once_made_or_delivered() {
        let mut world = SimWorld::new_game(1);
        world.registry.intern(blueprint_shape());
        let pinned = world.registry.intern("SgSgSgSg".parse().unwrap());
        world.marks.pinned.push(pinned);
        world.registry.intern(ShapeDef::EMPTY);
        assert_eq!(keys(&world), Vec::<String>::new());

        // Un résultat intermédiaire, jamais livré.
        world.registry.intern("Cu------".parse().unwrap());
        assert_eq!(keys(&world), ["Cu------"]);

        // L'objectif, livré ; la forme épinglée, produite.
        world
            .hub
            .deliver(world.hub.goal().shape, &mut world.registry);
        world.hub.analytics.on_produced(pinned);
        assert_eq!(keys(&world), ["CuCuCuCu", "SgSgSgSg", "Cu------"]);
    }
}
