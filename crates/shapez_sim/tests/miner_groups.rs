//! Groupes d'extracteurs chaînés (`HUDMinerHighlight.findConnectedMiners`).

use shapez_core::{Rotation, TilePos};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Variant},
    placement::{BuildingId, Placement, SimCommand},
};

/// Graine et coin d'un carré de 3 × 3 tuiles toutes couvertes de ressources, loin du hub.
fn find_patch() -> (u32, i32, i32) {
    for seed in 0..500 {
        let mut world = SimWorld::new(seed);
        for y in -20..20 {
            for x in 8..40 {
                let full = (0..3).all(|dx| {
                    (0..3).all(|dy| {
                        world
                            .map
                            .resource_at(TilePos::new(x + dx, y + dy))
                            .is_some()
                    })
                });
                if full {
                    return (seed, x, y);
                }
            }
        }
    }
    panic!("aucune graine ne convient");
}

fn chain_miner(world: &mut SimWorld, x: i32, y: i32, rot: Rotation) -> BuildingId {
    let tile = TilePos::new(x, y);
    let p = Placement::new(BuildingKind::Miner, tile, rot).with_variant(Variant::Chainable);
    world
        .apply(SimCommand::Place(p))
        .unwrap_or_else(|e| panic!("extracteur en {tile:?} : {e:?}"));
    world.buildings.building_at(tile).expect("posé").0
}

/// Le carré de l'exemple : trois rangées qui éjectent vers la droite, dans une colonne
/// qui remonte. Renvoie le monde et les neuf extracteurs, ligne par ligne.
fn square() -> (SimWorld, Vec<BuildingId>) {
    let (seed, x, y) = find_patch();
    let mut world = SimWorld::new(seed);
    let mut ids = Vec::new();
    for dy in 0..3 {
        for dx in 0..3 {
            let rot = if dx == 2 { Rotation::R0 } else { Rotation::R90 };
            ids.push(chain_miner(&mut world, x + dx, y + dy, rot));
        }
    }
    (world, ids)
}

#[test]
fn a_chained_square_is_one_group() {
    let (mut world, ids) = square();
    let w = &mut world;
    let groups = w.factory.miner_groups(&w.buildings, &mut w.map);
    assert_eq!(groups.len(), 1);
    let mut group = groups[0].clone();
    group.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(group, want);
    for &id in &ids {
        assert_eq!(
            w.factory
                .connected_miners(id, &w.buildings, &mut w.map)
                .len(),
            9
        );
    }
}

#[test]
fn miners_that_do_not_feed_each_other_are_separate_groups() {
    let (seed, x, y) = find_patch();
    let mut world = SimWorld::new(seed);
    // Deux extracteurs côte à côte qui éjectent vers le haut : aucun ne nourrit l'autre.
    let a = chain_miner(&mut world, x, y + 1, Rotation::R0);
    let b = chain_miner(&mut world, x + 1, y + 1, Rotation::R0);
    let w = &mut world;
    let groups = w.factory.miner_groups(&w.buildings, &mut w.map);
    assert_eq!(groups, vec![vec![a], vec![b]]);
    assert_eq!(
        w.factory.connected_miners(a, &w.buildings, &mut w.map),
        vec![a]
    );
}
