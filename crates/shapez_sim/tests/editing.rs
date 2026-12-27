//! Annulation, sélection de masse et plans.

use shapez_core::{Alea, Color, Item, Rotation, TilePos};
use shapez_sim::mode::GameOptions;
use shapez_sim::{
    SimWorld,
    building::{Building, BuildingKind, Layer, Variant, wire_type},
    editing::{BLUEPRINT_SHAPE, Blueprint, History, Transaction, blueprint_cost, blueprint_shape},
    placement::{CommandError, Placement, SimCommand},
    upgrades::UpgradeKind,
};

fn placement(kind: BuildingKind, x: i32, y: i32, rot: Rotation) -> SimCommand {
    SimCommand::Place(Placement::new(kind, TilePos::new(x, y), rot).with_variant(Variant::Default))
}

/// Bâtiments du monde, sous une forme comparable.
fn layout(world: &SimWorld) -> Vec<String> {
    let mut out: Vec<String> = world
        .buildings
        .iter()
        .map(|(_, b)| format!("{b:?}"))
        .collect();
    out.sort();
    out
}

fn line(world: &mut SimWorld, history: &mut History) {
    let commands = (5..10).map(|x| placement(BuildingKind::Belt, x, 5, Rotation::R90));
    let tx = world.apply_all(commands);
    assert_eq!(tx.placed.len(), 5);
    history.record(tx);
}

#[test]
fn undo_and_redo_a_placement() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    let empty = layout(&world);
    line(&mut world, &mut history);
    let built = layout(&world);
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), empty);
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), built);
    assert!(!history.redo(&mut world));
    assert!(history.undo(&mut world));
    assert!(!history.undo(&mut world));
    assert_eq!(layout(&world), empty);
}

#[test]
fn undoing_a_building_restores_the_belts_it_replaced() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    line(&mut world, &mut history);
    let belts = layout(&world);
    let tx = world.apply_all([placement(BuildingKind::Trash, 7, 5, Rotation::R0)]);
    assert_eq!((tx.placed.len(), tx.removed.len()), (1, 1));
    history.record(tx);
    history.undo(&mut world);
    assert_eq!(layout(&world), belts);
}

#[test]
fn mass_delete_and_undo() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    line(&mut world, &mut history);
    world.apply_all([placement(BuildingKind::Cutter, 6, 7, Rotation::R0)]);
    let before = layout(&world);
    // Le rectangle touche aussi le hub, qui n'est jamais sélectionné.
    let selection =
        world.buildings_in_rect(TilePos::new(10, 8), TilePos::new(-1, 5), Layer::Regular);
    assert_eq!(selection.len(), 6);
    let tx = world.remove_all(&selection);
    assert_eq!(tx.removed.len(), 6);
    assert_eq!(world.buildings.len(), 1);
    history.record(tx);
    history.undo(&mut world);
    assert_eq!(layout(&world), before);
}

#[test]
fn blueprint_cost_follows_the_js_formula() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    line(&mut world, &mut history);
    let one = world.buildings_in_rect(TilePos::new(5, 5), TilePos::new(5, 5), Layer::Regular);
    assert_eq!(
        Blueprint::from_buildings(&world, &one)
            .unwrap()
            .cost(&world),
        4
    );
    let five = world.buildings_in_rect(TilePos::new(5, 5), TilePos::new(9, 5), Layer::Regular);
    assert_eq!(
        Blueprint::from_buildings(&world, &five)
            .unwrap()
            .cost(&world),
        20
    );
    // Valeurs du JS (`findNiceIntegerValue(4 * Math.pow(n, 1.1))`).
    for (n, cost) in [
        (1, 4),
        (2, 8),
        (3, 13),
        (5, 20),
        (10, 50),
        (37, 200),
        (100, 620),
        (1000, 7000),
    ] {
        assert_eq!(blueprint_cost(n), cost, "{n} bâtiments");
    }
}

#[test]
fn paste_a_rotated_blueprint() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    line(&mut world, &mut history);
    let ids = world.buildings_in_rect(TilePos::new(5, 5), TilePos::new(9, 5), Layer::Regular);
    let mut blueprint = Blueprint::from_buildings(&world, &ids).unwrap();
    // Ancrage au centre moyen : (7, 5), donc des origines de -2 à 2.
    let origins: Vec<i32> = blueprint
        .placements_at(TilePos::new(0, 0))
        .map(|p| p.origin.x)
        .collect();
    assert_eq!(origins, [-2, -1, 0, 1, 2]);

    assert_eq!(
        world.place_blueprint(&blueprint, TilePos::new(20, 20)),
        Err(CommandError::CannotAfford)
    );
    let shape = world.registry.intern(blueprint_shape());
    world.hub.add_stored(shape, 30);

    blueprint.rotate_cw();
    let tx = world
        .place_blueprint(&blueprint, TilePos::new(20, 20))
        .unwrap();
    assert_eq!(tx.placed.len(), 5);
    assert_eq!(world.hub.stored(shape), 10);
    // Ligne verticale de x = 20, y = 18..22, tournée vers le bas.
    for y in 18..=22 {
        let (_, b) = world.buildings.building_at(TilePos::new(20, y)).unwrap();
        assert_eq!(b.rotation, Rotation::R180);
    }
    // Recoller au même endroit : tout est bloqué par des convoyeurs remplaçables,
    // donc tout se repose ; un bâtiment non remplaçable, lui, bloque.
    world.apply_all([placement(BuildingKind::Trash, 30, 30, Rotation::R0)]);
    let single =
        world.buildings_in_rect(TilePos::new(30, 30), TilePos::new(30, 30), Layer::Regular);
    let trash = Blueprint::from_buildings(&world, &single).unwrap();
    assert!(!trash.can_place_any(&world, TilePos::new(30, 30)));
    assert!(matches!(
        world.place_blueprint(&trash, TilePos::new(30, 30)),
        Err(CommandError::Blocked { .. })
    ));
}

#[test]
fn merged_steps_undo_as_one_action() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    let empty = layout(&world);
    // Un glisser : chaque tuile est une étape, et la précédente est reposée tournée.
    let mut tx = world.apply_all([placement(BuildingKind::Belt, 5, 5, Rotation::R90)]);
    tx.merge(world.apply_all([
        placement(BuildingKind::Belt, 5, 5, Rotation::R180),
        placement(BuildingKind::Belt, 5, 6, Rotation::R180),
    ]));
    assert_eq!((tx.placed.len(), tx.removed.len()), (2, 0));
    history.record(tx);
    history.undo(&mut world);
    assert_eq!(layout(&world), empty);
}

#[test]
fn blueprint_shape_matches_its_key() {
    assert_eq!(blueprint_shape().short_key(), BLUEPRINT_SHAPE);
}

#[test]
fn undo_goes_back_past_a_restored_building() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    let empty = layout(&world);
    line(&mut world, &mut history);
    let built = layout(&world);
    let ids = world.buildings_in_rect(TilePos::new(5, 5), TilePos::new(9, 5), Layer::Regular);
    let tx = world.remove_all(&ids);
    history.record(tx);
    // Les convoyeurs reposés par la première annulation ont un nouvel identifiant :
    // la seconde doit quand même les retirer.
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), built);
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), empty);
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), built);
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), empty);
}

#[test]
fn undoing_a_deletion_restores_belt_curves() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    world.apply_all([
        placement(BuildingKind::Belt, 5, 5, Rotation::R90),
        placement(BuildingKind::Belt, 6, 5, Rotation::R180),
    ]);
    // Reposer le premier convoyeur fait du second un virage.
    world.apply_all([placement(BuildingKind::Belt, 5, 5, Rotation::R90)]);
    let before = layout(&world);
    let ids: Vec<_> = [5, 6]
        .map(|x| world.buildings.at(TilePos::new(x, 5)).unwrap())
        .to_vec();
    let tx = world.remove_all(&ids);
    history.record(tx);
    history.undo(&mut world);
    assert_eq!(layout(&world), before);
}

fn configure(x: i32, y: i32, layer: Layer, config: Option<Item>) -> SimCommand {
    SimCommand::Configure {
        tile: TilePos::new(x, y),
        layer,
        config,
    }
}

#[test]
fn settings_are_undone_and_redone() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    history.record(world.apply_all([placement(BuildingKind::Lever, 5, 5, Rotation::R0)]));
    let off = layout(&world);
    let on = [configure(5, 5, Layer::Regular, Some(Item::Bool(true)))];
    history.record(world.apply_all(on));
    let lit = layout(&world);
    assert_ne!(lit, off);
    // Régler sur la même valeur n'est pas une action.
    assert!(world.apply_all(on).is_empty());
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), off);
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), lit);
}

#[test]
fn amended_steps_belong_to_the_last_action() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    let empty = layout(&world);
    let place = placement(BuildingKind::ConstantSignal, 5, 5, Rotation::R0);
    history.record(world.apply_all([place]));
    let red = Some(Item::Color(Color::Red));
    history.amend(world.apply_all([configure(5, 5, Layer::Wires, red)]));
    let built = layout(&world);
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), empty);
    // Rétablir rend aussi la valeur choisie après la pose.
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), built);
    assert!(history.undo(&mut world));

    // Pose abandonnée : il ne reste rien à annuler.
    history.record(world.apply_all([place]));
    history.amend(world.apply_all([SimCommand::Remove {
        tile: TilePos::new(5, 5),
        layer: Layer::Wires,
    }]));
    assert!(!history.can_undo());
}

/// Une longue suite d'actions au hasard se remonte puis se redescend état par état.
#[test]
fn random_actions_undo_and_redo_exactly() {
    for seed in 0..20 {
        let mut rng = Alea::new(&format!("undo|{seed}"));
        let mut roll = |n: i32| rng.next_int_range(0.0, f64::from(n)) as i32;
        let mut world = SimWorld::new_game(1);
        let mut history = History::default();
        let mut states = vec![layout(&world)];
        while states.len() < 150 {
            let mut tx = Transaction::default();
            for _ in 0..=roll(4) {
                let (x, y) = (5 + roll(6), 5 + roll(6));
                let tile = TilePos::new(x, y);
                let rotation =
                    [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270][roll(4) as usize];
                let layer = [Layer::Regular, Layer::Wires][roll(2) as usize];
                let command = match roll(9) {
                    0..=2 => {
                        let mut p = Placement::new(BuildingKind::Belt, tile, rotation);
                        // Une fois sur deux sans orientation automatique (Ctrl).
                        if roll(2) == 0 {
                            (p.rotation, p.rotation_variant) =
                                world.buildings.optimal_belt(tile, rotation);
                        }
                        SimCommand::Place(p)
                    }
                    3 => placement(BuildingKind::Wire, x, y, Rotation::R0),
                    4 => placement(BuildingKind::Cutter, x, y, rotation),
                    5 => placement(BuildingKind::Lever, x, y, rotation),
                    6 => configure(
                        x,
                        y,
                        layer,
                        [None, Some(Item::Bool(true))][roll(2) as usize],
                    ),
                    7 => SimCommand::Remove { tile, layer },
                    _ => {
                        let to = TilePos::new(x + roll(4), y + roll(4));
                        let ids = world.buildings_in_rect(tile, to, layer);
                        tx.merge(world.remove_all(&ids));
                        continue;
                    }
                };
                tx.merge(world.apply_all([command]));
            }
            world.advance(3);
            let now = layout(&world);
            if now != states[states.len() - 1] {
                history.record(tx);
                states.push(now);
            }
        }
        for state in states.iter().rev().skip(1) {
            assert!(history.undo(&mut world), "graine {seed}");
            assert_eq!(&layout(&world), state, "graine {seed}");
            world.advance(3);
        }
        assert!(!history.undo(&mut world));
        for state in &states[1..] {
            assert!(history.redo(&mut world), "graine {seed}");
            assert_eq!(&layout(&world), state, "graine {seed}");
            world.advance(3);
        }
        assert!(!history.redo(&mut world));
    }
}

/// Un plan pris sur les deux couches se colle, tourne, se coupe et s'annule d'un bloc.
#[test]
fn a_blueprint_spans_both_layers() {
    let mut world = SimWorld::new_game(1);
    let mut history = History::default();
    // Une ligne de convoyeurs sous des câbles en angle, reliés à un levier.
    line(&mut world, &mut history);
    world.apply_all([
        placement(BuildingKind::Wire, 6, 5, Rotation::R0),
        placement(BuildingKind::Wire, 7, 5, Rotation::R0),
        placement(BuildingKind::Wire, 7, 6, Rotation::R0),
        placement(BuildingKind::Lever, 7, 7, Rotation::R0),
    ]);
    let before = layout(&world);
    let (a, b) = (TilePos::new(5, 5), TilePos::new(9, 7));
    let mut ids = world.buildings_in_rect(a, b, Layer::Regular);
    assert_eq!(ids.len(), 6);
    let regular = Blueprint::from_buildings(&world, &ids).unwrap();
    assert!(!regular.has_layer(Layer::Wires));
    ids.extend(world.buildings_in_rect(a, b, Layer::Wires));
    let mut blueprint = Blueprint::from_buildings(&world, &ids).unwrap();
    assert!(blueprint.has_layer(Layer::Regular) && blueprint.has_layer(Layer::Wires));
    // Chaque bâtiment compte dans le coût, câbles compris.
    assert_eq!(blueprint.cost(&world), blueprint_cost(9));

    let shape = world.registry.intern(blueprint_shape());
    world.hub.add_stored(shape, 1000);
    for turn in 0..4 {
        let tile = TilePos::new(30 + 20 * turn, 30);
        let tx = world.place_blueprint(&blueprint, tile).unwrap();
        assert_eq!(tx.placed.len(), 9);
        // La copie a la forme du plan : l'orientation automatique n'y change rien.
        for p in blueprint.placements_at(tile) {
            let (_, copy) = world
                .buildings
                .building_at_layer(p.origin, p.kind.layer())
                .unwrap();
            assert_eq!(
                (copy.kind, copy.rotation_variant),
                (p.kind, p.rotation_variant),
                "tour {turn}"
            );
            // Un câble droit est le même à un demi-tour près.
            let straight_wire =
                p.kind == BuildingKind::Wire && p.rotation_variant == wire_type::FORWARD;
            assert!(
                copy.rotation == p.rotation
                    || (straight_wire && copy.rotation == p.rotation.then(Rotation::R180)),
                "tour {turn} : {copy:?}"
            );
        }
        history.record(tx);
        assert!(history.undo(&mut world));
        assert_eq!(layout(&world), before);
        blueprint.rotate_cw();
    }

    let tx = world.remove_all(&ids);
    assert_eq!(tx.removed.len(), 9);
    history.record(tx);
    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), before);
}

/// En mode créatif, coller ne demande aucune forme de plan.
#[test]
fn creative_blueprints_are_free() {
    let mut world = SimWorld::with_options(GameOptions::creative(0));
    let belt = Placement::new(BuildingKind::Belt, TilePos::new(20, 20), Rotation::R0);
    let id = world.apply(SimCommand::Place(belt)).unwrap().unwrap();
    let blueprint = Blueprint::from_buildings(&world, &[id]).unwrap();
    assert_eq!(blueprint.cost(&world), 0);
    world
        .place_blueprint(&blueprint, TilePos::new(25, 20))
        .expect("collage gratuit");
}

/// Vider ou remplir un stockage s'annule, sans toucher au stockage lui-même.
#[test]
fn undo_restores_the_content_of_a_storage() {
    let mut world = SimWorld::with_options(GameOptions::creative(0));
    let mut history = History::default();
    history.record(world.apply_all([placement(BuildingKind::Storage, 5, 5, Rotation::R0)]));
    // La seconde tuile du stockage : l'action se retrouve par la tuile d'origine.
    let tile = TilePos::new(6, 6);
    let red = Some(Item::Color(Color::Red));
    let count = |world: &SimWorld| {
        let id = world.buildings.at(tile).expect("stockage toujours posé");
        world.factory.storage(id).expect("stockage").count
    };
    history.record(world.apply_all([SimCommand::FillStorage { tile, item: red }]));
    let full = count(&world);
    assert!(full > 0);
    // Déjà plein : rien à annuler de plus.
    history.record(world.apply_all([SimCommand::FillStorage { tile, item: None }]));
    history.record(world.apply_all([SimCommand::ClearStorage { tile }]));
    assert_eq!(count(&world), 0);

    assert!(history.undo(&mut world));
    assert_eq!(count(&world), full);
    assert!(history.redo(&mut world));
    assert_eq!(count(&world), 0);
    assert!(history.undo(&mut world));
    assert!(history.undo(&mut world));
    assert_eq!(count(&world), 0);
    assert!(history.undo(&mut world));
    assert!(
        world.buildings.at(tile).is_none(),
        "la pose vient en dernier"
    );
}

/// Le niveau et les paliers choisis à la main s'annulent, toutes les familles d'un coup.
#[test]
fn undo_restores_the_level_and_the_tiers() {
    let mut world = SimWorld::with_options(GameOptions::creative(0));
    let mut history = History::default();
    let tiers = |world: &SimWorld| UpgradeKind::ALL.map(|kind| world.hub.upgrade_level(kind));
    let set_all = |level| UpgradeKind::ALL.map(|kind| SimCommand::SetUpgradeLevel { kind, level });

    history.record(world.apply_all([SimCommand::SetLevel(7)]));
    history.record(world.apply_all(set_all(3)));
    // Sans effet : ces actions n'entrent pas dans l'historique.
    history.record(world.apply_all([SimCommand::SetLevel(7)]));
    history.record(world.apply_all(set_all(3)));

    assert!(history.undo(&mut world));
    assert_eq!((world.hub.level, tiers(&world)), (7, [0; 4]));
    assert!(history.undo(&mut world));
    assert_eq!(world.hub.level, 1);
    assert!(!history.undo(&mut world));
    assert!(history.redo(&mut world));
    assert!(history.redo(&mut world));
    assert_eq!((world.hub.level, tiers(&world)), (7, [3; 4]));
}

/// Tuiles reliées par les convoyeurs et câbles d'une zone, reflétées en x autour de
/// `axis` si besoin.
fn links(world: &SimWorld, min_x: i32, max_x: i32, axis: Option<i32>) -> Vec<String> {
    use shapez_core::Direction;
    let x = |x: i32| axis.map_or(x, |a| 2 * a - x);
    let dir = |d: Direction| match d {
        Direction::Left | Direction::Right if axis.is_some() => d.inverted(),
        _ => d,
    };
    let mut out: Vec<String> = world
        .buildings
        .iter()
        .filter(|(_, b)| (min_x..=max_x).contains(&b.origin.x))
        .flat_map(|(_, b)| {
            let slots = b.world_slots();
            let ins = slots.acceptors.into_iter().map(|s| (s.pos, s.from, "in"));
            let outs = slots.ejectors.into_iter().map(|s| (s.pos, s.to, "out"));
            ins.chain(outs)
                .map(|(p, d, way)| format!("{:?} {way} {} {} {:?}", b.kind, x(p.x), p.y, dir(d)))
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort();
    out
}

#[test]
fn mirrored_blueprints_stay_connected_once_placed() {
    let mut world = SimWorld::new_game_with(GameOptions::creative(1));
    // Une ligne qui monte, tourne à droite, passe un répartiteur compact et un peintre,
    // et un angle de câbles.
    let place = |kind, variant, x, y, rot| {
        SimCommand::Place(Placement::new(kind, TilePos::new(x, y), rot).with_variant(variant))
    };
    use BuildingKind::{Balancer, Belt, Painter, Wire};
    world.apply_all([
        place(Belt, Variant::Default, 20, 22, Rotation::R0),
        place(Belt, Variant::Default, 20, 21, Rotation::R0),
        place(Belt, Variant::Default, 20, 20, Rotation::R90),
        place(Balancer, Variant::Splitter, 21, 20, Rotation::R90),
        place(Belt, Variant::Default, 21, 21, Rotation::R180),
        place(Painter, Variant::Default, 22, 20, Rotation::R0),
        place(Belt, Variant::Default, 24, 20, Rotation::R90),
        place(Wire, Variant::Default, 20, 20, Rotation::R0),
        place(Wire, Variant::Default, 21, 20, Rotation::R0),
        place(Wire, Variant::Default, 20, 21, Rotation::R0),
    ]);
    let ids: Vec<_> = world
        .buildings
        .iter()
        .filter(|(_, b)| b.kind.is_removable())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids.len(), 10);
    let original = Blueprint::from_buildings(&world, &ids).unwrap();
    let anchor = world.buildings.get(ids[0]).unwrap().origin
        - original
            .placements_at(TilePos::new(0, 0))
            .next()
            .unwrap()
            .origin;

    let mut blueprint = original.clone();
    blueprint.mirror_horizontal();
    assert_eq!(blueprint.mirror_mismatches(), 0);
    // L'aperçu est déjà celui du plan posé : la pose ne réoriente rien.
    let target = TilePos::new(60, anchor.y);
    let expected: Vec<_> = blueprint.placements_at(target).collect();
    let tx = world.place_blueprint(&blueprint, target).unwrap();
    assert_eq!(tx.placed.len(), 10);
    // Un câble droit est le même après un demi-tour.
    let shape = |b: &Building| {
        let straight_wire = b.kind == Wire && b.rotation_variant == wire_type::FORWARD;
        let turns = b.rotation.quarter_turns() % if straight_wire { 2 } else { 4 };
        (b.origin, b.variant, turns, b.rotation_variant)
    };
    for (placement, (_, building)) in expected.iter().zip(&tx.placed) {
        assert_eq!(
            shape(building),
            shape(&placement.building()),
            "{building:?}"
        );
    }
    // Chaque entrée et chaque sortie est au reflet de sa place d'origine.
    let shift = target.x - anchor.x;
    assert_eq!(
        links(&world, 50, 70, None),
        links(&world, 10, 30, Some(anchor.x))
            .iter()
            .map(|link| {
                let mut words: Vec<String> = link.split(' ').map(str::to_owned).collect();
                words[2] = (words[2].parse::<i32>().unwrap() + shift).to_string();
                words.join(" ")
            })
            .collect::<Vec<_>>()
    );
}

#[test]
fn mirroring_twice_gives_the_blueprint_back() {
    let mut world = SimWorld::new_game_with(GameOptions::creative(1));
    // Tous les bâtiments et leurs variantes, tournés de façons différentes.
    let mut commands = Vec::new();
    for kind in BuildingKind::ALL.into_iter().filter(|k| k.is_removable()) {
        for &variant in kind.variants() {
            let n = commands.len();
            let origin = TilePos::new(20 + 6 * (n % 8) as i32, 20 + 6 * (n / 8) as i32);
            commands.push(SimCommand::Place(
                Placement::new(kind, origin, Rotation::ALL[n % 4]).with_variant(variant),
            ));
        }
    }
    let count = commands.len();
    let tx = world.apply_all(commands);
    let ids: Vec<_> = tx.placed.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), count);
    let original = Blueprint::from_buildings(&world, &ids).unwrap();

    let mut blueprint = original.clone();
    blueprint.mirror_horizontal();
    assert_ne!(blueprint, original);
    assert!(blueprint.mirror_mismatches() > 0);
    blueprint.mirror_horizontal();
    assert_eq!(blueprint, original);
    assert_eq!(blueprint.mirror_mismatches(), 0);
    blueprint.mirror_vertical();
    blueprint.mirror_vertical();
    assert_eq!(blueprint, original);
    // Un miroir dans chaque sens équivaut à un demi-tour.
    blueprint.mirror_horizontal();
    blueprint.mirror_vertical();
    let mut turned = original;
    turned.rotate_cw();
    turned.rotate_cw();
    assert_eq!(blueprint, turned);
}

/// Inverser une partie d'un réseau échange les couleurs, recalcule les formes des câbles
/// voisins et s'annule d'un coup.
#[test]
fn inverting_wires_swaps_colors_and_can_be_undone() {
    let mut world = SimWorld::with_options(GameOptions::creative(0));
    let mut history = History::default();
    let wire = |x, y, variant| {
        let tile = TilePos::new(x, y);
        SimCommand::Place(
            Placement::new(BuildingKind::Wire, tile, Rotation::R0).with_variant(variant),
        )
    };
    // Une ligne de la première couleur, et un câble de la seconde au-dessus du milieu.
    world.apply_all([
        wire(5, 5, Variant::Default),
        wire(6, 5, Variant::Default),
        wire(7, 5, Variant::Default),
        wire(6, 4, Variant::Second),
        placement(BuildingKind::Belt, 6, 5, Rotation::R0),
    ]);
    let before = layout(&world);
    let at = |world: &SimWorld, x, y| {
        let found = world
            .buildings
            .building_at_layer(TilePos::new(x, y), Layer::Wires);
        let (id, wire) = found.expect("câble");
        (id, wire.variant, wire.rotation_variant)
    };
    let belt = world.buildings.at(TilePos::new(6, 5)).unwrap();
    let ids = [at(&world, 5, 5).0, at(&world, 6, 5).0, belt];

    let tx = world.invert_wires(&ids);
    assert_eq!(tx.placed.len(), 2, "le convoyeur n'est pas touché");
    history.record(tx);
    let after = layout(&world);
    assert_eq!(at(&world, 5, 5).1, Variant::Second);
    // Le câble du milieu quitte celui de droite pour celui du dessus.
    let (_, variant, shape) = at(&world, 6, 5);
    assert_eq!((variant, shape), (Variant::Second, wire_type::TURN));
    assert_eq!(at(&world, 7, 5).1, Variant::Default);
    assert_eq!(world.buildings.at(TilePos::new(6, 5)), Some(belt));

    assert!(history.undo(&mut world));
    assert_eq!(layout(&world), before);
    assert!(history.redo(&mut world));
    assert_eq!(layout(&world), after);
}
