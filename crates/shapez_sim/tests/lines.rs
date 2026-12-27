//! Sélection d'une ligne entière : convoyeurs d'un même tracé et câbles reliés.

use std::collections::BTreeSet;

use shapez_core::{Rotation, TilePos};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Layer, Variant, tunnel_variant},
    placement::{Placement, SimCommand},
};

fn place(world: &mut SimWorld, p: Placement) {
    world.apply(SimCommand::Place(p)).expect("pose possible");
}

fn put(world: &mut SimWorld, kind: BuildingKind, x: i32, y: i32, rotation: Rotation) {
    place(world, Placement::new(kind, TilePos::new(x, y), rotation));
}

/// Tuiles de la ligne qui passe par (x, y).
fn line(world: &SimWorld, x: i32, y: i32, layer: Layer) -> BTreeSet<(i32, i32)> {
    let ids = world.buildings.line_at(TilePos::new(x, y), layer);
    let tiles: BTreeSet<_> = ids
        .iter()
        .map(|&id| world.buildings.get(id).expect("bâtiment posé").origin)
        .map(|t| (t.x, t.y))
        .collect();
    assert_eq!(tiles.len(), ids.len(), "bâtiment en double");
    tiles
}

fn row(xs: impl IntoIterator<Item = i32>, y: i32) -> BTreeSet<(i32, i32)> {
    xs.into_iter().map(|x| (x, y)).collect()
}

/// Entrée ou sortie de tunnel vers la droite.
fn tunnel(world: &mut SimWorld, x: i32, y: i32, mode: u8, variant: Variant) {
    let mut p = Placement::new(
        BuildingKind::UndergroundBelt,
        TilePos::new(x, y),
        Rotation::R90,
    )
    .with_variant(variant);
    p.rotation_variant = mode;
    place(world, p);
}

#[test]
fn a_belt_line_follows_turns_and_stops_at_machines() {
    use BuildingKind::{Belt, Rotater};
    let mut world = SimWorld::new(0);
    for x in 10..13 {
        put(&mut world, Belt, x, 20, Rotation::R90);
    }
    // Virage vers le bas, puis une machine et un convoyeur derrière elle.
    for y in 20..23 {
        put(&mut world, Belt, 13, y, Rotation::R180);
    }
    put(&mut world, Rotater, 13, 23, Rotation::R180);
    put(&mut world, Belt, 13, 24, Rotation::R180);
    // Voisins sans lien : parallèle, et qui bute sur le côté de la ligne.
    put(&mut world, Belt, 11, 21, Rotation::R90);
    put(&mut world, Belt, 14, 22, Rotation::R270);

    let mut expected = row(10..14, 20);
    expected.extend([(13, 21), (13, 22)]);
    for (x, y) in [(10, 20), (12, 20), (13, 22)] {
        assert_eq!(line(&world, x, y, Layer::Regular), expected);
    }
    assert_eq!(line(&world, 13, 24, Layer::Regular), [(13, 24)].into());
    assert!(line(&world, 13, 23, Layer::Regular).is_empty(), "machine");
    assert!(line(&world, 40, 40, Layer::Regular).is_empty(), "vide");
}

#[test]
fn a_belt_loop_is_selected_once() {
    use BuildingKind::Belt;
    let mut world = SimWorld::new(0);
    put(&mut world, Belt, 10, 20, Rotation::R90);
    put(&mut world, Belt, 11, 20, Rotation::R180);
    put(&mut world, Belt, 11, 21, Rotation::R270);
    put(&mut world, Belt, 10, 21, Rotation::R0);
    assert_eq!(line(&world, 11, 21, Layer::Regular).len(), 4);
}

#[test]
fn a_belt_line_goes_through_its_tunnels_only() {
    use BuildingKind::Belt;
    use tunnel_variant::{RECEIVER, SENDER};
    let mut world = SimWorld::new(0);
    put(&mut world, Belt, 10, 20, Rotation::R90);
    tunnel(&mut world, 11, 20, SENDER, Variant::Default);
    // Sous le tunnel : un tunnel d'un autre niveau et un convoyeur qui croise.
    tunnel(&mut world, 12, 20, SENDER, Variant::Tier2);
    put(&mut world, Belt, 13, 20, Rotation::R0);
    tunnel(&mut world, 14, 20, RECEIVER, Variant::Default);
    put(&mut world, Belt, 15, 20, Rotation::R90);

    let expected = row([10, 11, 14, 15], 20);
    for x in [10, 11, 14, 15] {
        assert_eq!(line(&world, x, 20, Layer::Regular), expected, "x = {x}");
    }
    assert_eq!(line(&world, 13, 20, Layer::Regular), row([13], 20));

    // Hors de portée, l'entrée et la sortie sont deux lignes.
    tunnel(&mut world, 10, 30, SENDER, Variant::Default);
    tunnel(&mut world, 16, 30, RECEIVER, Variant::Default);
    assert_eq!(line(&world, 10, 30, Layer::Regular), row([10], 30));
    assert_eq!(line(&world, 16, 30, Layer::Regular), row([16], 30));
}

#[test]
fn a_wire_line_keeps_its_color_and_crosses_tunnels_straight() {
    use BuildingKind::{Belt, Wire, WireTunnel};
    let mut world = SimWorld::new(0);
    // Câble horizontal à travers un tunnel, avec une branche, sans aucun émetteur.
    for x in [10, 11, 13, 14] {
        put(&mut world, Wire, x, 20, Rotation::R0);
    }
    put(&mut world, WireTunnel, 12, 20, Rotation::R0);
    put(&mut world, Wire, 14, 21, Rotation::R0);
    // Câble vertical qui croise dans le même tunnel.
    put(&mut world, Wire, 12, 19, Rotation::R0);
    put(&mut world, Wire, 12, 21, Rotation::R0);
    // Autre couleur au contact, et convoyeur sous le câble.
    let second = Placement::new(Wire, TilePos::new(9, 20), Rotation::R0);
    place(&mut world, second.with_variant(Variant::Second));
    put(&mut world, Belt, 10, 20, Rotation::R90);

    let mut expected = row(10..15, 20);
    expected.insert((14, 21));
    for (x, y) in [(10, 20), (13, 20), (14, 21)] {
        assert_eq!(line(&world, x, y, Layer::Wires), expected);
    }
    let vertical: BTreeSet<_> = [(12, 19), (12, 20), (12, 21)].into();
    assert_eq!(line(&world, 12, 19, Layer::Wires), vertical);
    assert_eq!(line(&world, 9, 20, Layer::Wires), row([9], 20));
    // Depuis le tunnel, les deux câbles qui s'y croisent.
    let both: BTreeSet<_> = expected.union(&vertical).copied().collect();
    assert_eq!(line(&world, 12, 20, Layer::Wires), both);
    assert_eq!(line(&world, 10, 20, Layer::Regular), row([10], 20));
}
