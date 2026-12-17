//! Les items d'un rectangle (`visible_items_in`, utilisé par le rendu) sont exactement
//! ceux de l'usine entière (`visible_items`) dont le convoyeur ou le bâtiment est dans
//! le rectangle.

use shapez_core::{Color, Item, Rotation, TilePos};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Variant},
    factory::VisibleItem,
    placement::{Placement, SimCommand},
};

fn place(world: &mut SimWorld, kind: BuildingKind, x: i32, y: i32, rot: Rotation) {
    let tile = TilePos::new(x, y);
    let mut p = Placement::new(kind, tile, rot).with_variant(Variant::Default);
    if kind == BuildingKind::Belt {
        (p.rotation, p.rotation_variant) = world.buildings.optimal_belt(tile, rot);
    }
    world.apply(SimCommand::Place(p)).unwrap();
}

/// Un anneau de 40 convoyeurs avec des virages, et une ligne qui traverse un pivoteur.
fn world() -> SimWorld {
    let mut world = SimWorld::new(3);
    for i in 0..10 {
        place(&mut world, BuildingKind::Belt, 100 + i, 100, Rotation::R90);
        place(&mut world, BuildingKind::Belt, 110, 100 + i, Rotation::R180);
        place(&mut world, BuildingKind::Belt, 110 - i, 110, Rotation::R270);
        place(&mut world, BuildingKind::Belt, 100, 110 - i, Rotation::R0);
    }
    for x in 0..8 {
        place(&mut world, BuildingKind::Belt, 120 + x, 105, Rotation::R90);
    }
    place(&mut world, BuildingKind::Rotater, 128, 105, Rotation::R90);
    for _ in 0..600 {
        world.inject_item(TilePos::new(101, 100), Item::Color(Color::Red));
        world.inject_item(TilePos::new(120, 105), Item::Color(Color::Blue));
        world.tick();
    }
    world
}

fn key(v: &VisibleItem) -> (i64, i64, String) {
    (
        (v.x * 1000.0).round() as i64,
        (v.y * 1000.0).round() as i64,
        format!("{:?}", v.item),
    )
}

#[test]
fn rect_query_matches_the_whole_factory() {
    let world = world();
    let all = world.factory.visible_items(&world.buildings);
    assert!(all.len() > 20, "{} items seulement", all.len());

    let mut everything: Vec<_> = world
        .factory
        .visible_items_in(
            &world.buildings,
            TilePos::new(90, 90),
            TilePos::new(140, 120),
        )
        .iter()
        .map(key)
        .collect();
    let mut expected: Vec<_> = all.iter().map(key).collect();
    everything.sort();
    expected.sort();
    assert_eq!(everything, expected);

    // Moitié gauche de l'anneau : chaque item est à moins d'une tuile de son convoyeur.
    let (min, max) = (TilePos::new(100, 100), TilePos::new(104, 110));
    let part = world.factory.visible_items_in(&world.buildings, min, max);
    assert!(!part.is_empty() && part.len() < all.len());
    for v in &part {
        assert!(
            v.x >= 99.0 && v.x <= 106.0 && v.y >= 99.0 && v.y <= 112.0,
            "{v:?}"
        );
        assert!(all.iter().any(|a| key(a) == key(v)));
    }
}

/// Convoyeurs simplifiés : seuls les items du chemin survolé, sans ceux des autres
/// chemins ni ceux en sortie de bâtiment.
#[test]
fn path_query_keeps_only_the_hovered_path() {
    let world = world();
    let (min, max) = (TilePos::new(90, 90), TilePos::new(140, 120));
    let ring = world.buildings.at(TilePos::new(105, 100)).unwrap();
    let line = world.buildings.at(TilePos::new(123, 105)).unwrap();
    let rotater = world.buildings.at(TilePos::new(128, 105)).unwrap();

    let on_ring = world
        .factory
        .path_items_in(&world.buildings, ring, min, max);
    let on_line = world
        .factory
        .path_items_in(&world.buildings, line, min, max);
    assert!(!on_ring.is_empty() && !on_line.is_empty());
    assert!(on_ring.iter().all(|v| v.x <= 111.5), "{on_ring:?}");
    assert!(
        on_line.iter().all(|v| v.x >= 119.5 && v.y < 106.0),
        "{on_line:?}"
    );
    assert!(
        world
            .factory
            .path_items_in(&world.buildings, rotater, min, max)
            .is_empty()
    );

    // Tous viennent de la requête complète, qui en montre davantage.
    let all: Vec<_> = world
        .factory
        .visible_items_in(&world.buildings, min, max)
        .iter()
        .map(key)
        .collect();
    assert!(on_ring.len() + on_line.len() <= all.len());
    for v in on_ring.iter().chain(&on_line) {
        assert!(all.contains(&key(v)));
    }
}

/// Le rendu dessine les items dans l'ordre de la liste, le dernier devant : sur un
/// convoyeur bloqué, où ils se chevauchent, chaque item doit venir après celui qui le
/// précède, comme dans `BeltPath.draw` du JS (l'item en aval passe devant).
#[test]
fn blocked_belt_lists_items_from_upstream_to_downstream() {
    let mut world = SimWorld::new(3);
    // Ligne vers la droite qui débouche sur le vide : les items s'y entassent.
    for x in 0..6 {
        place(&mut world, BuildingKind::Belt, 200 + x, 200, Rotation::R90);
    }
    for _ in 0..1200 {
        world.inject_item(TilePos::new(200, 200), Item::Color(Color::Red));
        world.tick();
    }
    let (min, max) = (TilePos::new(190, 190), TilePos::new(210, 210));
    for items in [
        world.factory.visible_items_in(&world.buildings, min, max),
        world.factory.visible_items(&world.buildings),
    ] {
        assert!(items.len() >= 10, "{} items seulement", items.len());
        for pair in items.windows(2) {
            assert!(pair[0].x < pair[1].x, "{pair:?}");
        }
    }
}
