//! Étapes du tutoriel et leurs conditions (`tutorialsByLevel` de
//! `interactive_tutorial.js`), sans rien d'affiché.

use shapez_core::{Item, Rotation, ShapeDef, TilePos};
use shapez_sim::{
    SimWorld,
    belt_path::PathTarget,
    building::{Building, BuildingKind, Variant},
    factory::EjectTarget,
    map::{CHUNK_SIZE, MapResource},
    placement::BuildingId,
};

/// Étape affichée par le panneau ; elle dépend du niveau et de ce qui est déjà posé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TutorialStep {
    /// 1.1 : poser un extracteur.
    Extractor,
    /// 1.2 : le relier au hub.
    Conveyor,
    /// 1.3 : agrandir jusqu'à la fin du niveau.
    Expand,
    /// 2.1 : poser un découpeur.
    PlaceCutter,
    /// 2.2 : poser une poubelle.
    PlaceTrash,
    /// 2.3 : ajouter des découpeurs jusqu'à la fin du niveau.
    MoreCutters,
    /// 3.1 : extraire des carrés.
    Rectangles,
    /// 21.1 : poser un peintre quadruple.
    PlaceQuadPainter,
    /// 21.2 : passer sur la couche des câbles.
    SwitchToWires,
    /// 21.3 : poser un levier.
    PlaceButton,
    /// 21.4 : enclencher les leviers.
    PressButton,
}

impl TutorialStep {
    /// Identifiant du JS : clé de traduction et nom de l'animation.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Extractor => "1_1_extractor",
            Self::Conveyor => "1_2_conveyor",
            Self::Expand => "1_3_expand",
            Self::PlaceCutter => "2_1_place_cutter",
            Self::PlaceTrash => "2_2_place_trash",
            Self::MoreCutters => "2_3_more_cutters",
            Self::Rectangles => "3_1_rectangles",
            Self::PlaceQuadPainter => "21_1_place_quad_painter",
            Self::SwitchToWires => "21_2_switch_to_wires",
            Self::PlaceButton => "21_3_place_button",
            Self::PressButton => "21_4_press_button",
        }
    }

    /// Bâtiment à prendre dans la barre, mis en évidence tant qu'il n'est pas en main
    /// (`html[data-tutorial-step=…]` de `buildings_toolbar.scss`).
    pub const fn highlighted_building(self) -> Option<BuildingKind> {
        match self {
            Self::Extractor => Some(BuildingKind::Miner),
            Self::Conveyor => Some(BuildingKind::Belt),
            Self::PlaceCutter => Some(BuildingKind::Cutter),
            Self::PlaceTrash => Some(BuildingKind::Trash),
            _ => None,
        }
    }
}

/// Livraisons et extracteurs sur des carrés à partir desquels l'étape 3.1 est finie.
const RECTANGLES_DELIVERED: u64 = 10;
const RECTANGLE_MINERS: usize = 4;
/// Câbles à partir desquels l'étape 21.2 est finie.
const WIRES: usize = 5;

/// Étape en cours, `None` si le niveau n'en a pas ou si elles sont toutes finies.
pub fn current_step(world: &mut SimWorld) -> Option<TutorialStep> {
    use TutorialStep as S;
    let has = |kind, variant| {
        let mut buildings = world.buildings.iter();
        buildings.any(|(_, b)| b.kind == kind && b.variant == variant)
    };
    match world.hub.level {
        1 => Some(if miners(world).next().is_none() {
            S::Extractor
        } else if !miner_feeds_hub(world) {
            S::Conveyor
        } else {
            S::Expand
        }),
        2 => Some(if !has(BuildingKind::Cutter, Variant::Default) {
            S::PlaceCutter
        } else if !has(BuildingKind::Trash, Variant::Default) {
            S::PlaceTrash
        } else {
            S::MoreCutters
        }),
        3 => (world.hub.goal_delivered() < RECTANGLES_DELIVERED
            || rectangle_miners(world) < RECTANGLE_MINERS)
            .then_some(S::Rectangles),
        21 => {
            if !has(BuildingKind::Painter, Variant::Quad) {
                return Some(S::PlaceQuadPainter);
            }
            let of_kind = |kind| {
                let buildings = world.buildings.iter().map(|(_, b)| b);
                buildings.filter(move |b| b.kind == kind)
            };
            if of_kind(BuildingKind::Wire).take(WIRES).count() < WIRES {
                Some(S::SwitchToWires)
            } else if of_kind(BuildingKind::Lever).next().is_none() {
                Some(S::PlaceButton)
            } else {
                of_kind(BuildingKind::Lever)
                    .any(|b| b.config != Some(Item::Bool(true)))
                    .then_some(S::PressButton)
            }
        }
        _ => None,
    }
}

fn miners(world: &SimWorld) -> impl Iterator<Item = (BuildingId, &Building)> {
    let buildings = world.buildings.iter();
    buildings.filter(|(_, b)| b.kind == BuildingKind::Miner)
}

/// Un extracteur est-il relié au hub par des convoyeurs ?
fn miner_feeds_hub(world: &SimWorld) -> bool {
    miners(world).any(|(id, _)| {
        let slot = world.factory.ejector(id).and_then(|e| e.slots.first());
        let Some(EjectTarget::Belt(belt)) = slot.map(|s| s.target) else {
            return false;
        };
        let target = world.factory.path_of(belt).map(|path| path.target);
        matches!(target, Some(PathTarget::Slot { building, .. })
            if world.buildings.get(building).is_some_and(|b| b.kind == BuildingKind::Hub))
    })
}

/// Extracteurs posés sur des carrés non peints.
fn rectangle_miners(world: &mut SimWorld) -> usize {
    let tiles: Vec<TilePos> = miners(world).map(|(_, b)| b.origin).collect();
    let square = MapResource::Shape(ShapeDef::from_const_key("RuRuRuRu"));
    let on_square = tiles
        .into_iter()
        .filter(|&t| world.map.resource_at(t) == Some(square));
    on_square.count()
}

/// Cercle libre le plus proche du hub, à montrer pendant l'étape 1.1. Comme le JS, on ne
/// cherche que dans le chunk en bas à gauche du hub, où la carte en pose toujours.
pub fn closest_circle(world: &mut SimWorld) -> Option<TilePos> {
    let circle = MapResource::Shape(ShapeDef::from_const_key("CuCuCuCu"));
    let tiles = (0..CHUNK_SIZE).flat_map(|x| (0..CHUNK_SIZE).map(move |y| TilePos::new(-x, y)));
    tiles
        .filter(|&t| world.map.resource_at(t) == Some(circle) && world.buildings.at(t).is_none())
        .min_by_key(|t| t.x * t.x + t.y * t.y)
}

/// Extracteur à relier pendant l'étape 1.2 : le JS garde le dernier de ceux qui sortent
/// vers le haut ou vers la droite, donc vers le hub.
pub fn miner_to_connect(world: &SimWorld) -> Option<Building> {
    miners(world)
        .map(|(_, b)| *b)
        .filter(|b| matches!(b.rotation, Rotation::R0 | Rotation::R90))
        .last()
}

/// Sorties des découpeurs où poser une poubelle pendant l'étape 2.2.
pub fn cutter_waste_tiles(world: &SimWorld) -> impl Iterator<Item = TilePos> {
    let buildings = world.buildings.iter().map(|(_, b)| b);
    buildings
        .filter(|b| b.kind == BuildingKind::Cutter && b.variant == Variant::Default)
        .map(|b| b.local_to_world(TilePos::new(1, -1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapez_sim::placement::{Placement, SimCommand};

    fn place(world: &mut SimWorld, kind: BuildingKind, x: i32, y: i32, rotation: Rotation) {
        let p = Placement::new(kind, TilePos::new(x, y), rotation);
        world.apply(SimCommand::Place(p)).unwrap();
        world.advance(2);
    }

    fn at_level(level: u32) -> SimWorld {
        let mut world = SimWorld::new_game(1234);
        world.hub.restore_level(level, &mut world.registry);
        world
    }

    #[test]
    fn level_one_goes_from_extractor_to_belt_to_waiting() {
        let mut world = at_level(1);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Extractor));

        place(&mut world, BuildingKind::Miner, -6, 0, Rotation::R90);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Conveyor));

        // Des convoyeurs qui n'atteignent pas encore le hub ne suffisent pas.
        place(&mut world, BuildingKind::Belt, -5, 0, Rotation::R90);
        place(&mut world, BuildingKind::Belt, -4, 0, Rotation::R90);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Conveyor));
        place(&mut world, BuildingKind::Belt, -3, 0, Rotation::R90);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Expand));
    }

    #[test]
    fn a_belt_without_a_miner_does_not_finish_the_belt_step() {
        let mut world = at_level(1);
        place(&mut world, BuildingKind::Belt, -3, 0, Rotation::R90);
        place(&mut world, BuildingKind::Miner, -8, 5, Rotation::R0);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Conveyor));
    }

    #[test]
    fn level_two_asks_for_a_cutter_then_a_trash() {
        let mut world = at_level(2);
        assert_eq!(current_step(&mut world), Some(TutorialStep::PlaceCutter));
        place(&mut world, BuildingKind::Cutter, 5, 5, Rotation::R0);
        assert_eq!(current_step(&mut world), Some(TutorialStep::PlaceTrash));
        // Sortie droite du découpeur, au-dessus de lui.
        let waste: Vec<_> = cutter_waste_tiles(&world).collect();
        assert_eq!(waste, [TilePos::new(6, 4)]);
        place(&mut world, BuildingKind::Trash, 6, 4, Rotation::R0);
        assert_eq!(current_step(&mut world), Some(TutorialStep::MoreCutters));
    }

    #[test]
    fn level_three_ends_with_four_square_miners_and_ten_squares() {
        let mut world = at_level(3);
        let square = MapResource::Shape(ShapeDef::from_const_key("RuRuRuRu"));
        let squares: Vec<TilePos> = (-32..32)
            .flat_map(|x| (-32..32).map(move |y| TilePos::new(x, y)))
            .filter(|&t| world.map.resource_at(t) == Some(square))
            .take(4)
            .collect();
        assert_eq!(squares.len(), 4);
        for t in &squares[..3] {
            place(&mut world, BuildingKind::Miner, t.x, t.y, Rotation::R0);
        }
        let goal = world.hub.goal().shape;
        world.hub.add_stored(goal, 10);
        assert_eq!(current_step(&mut world), Some(TutorialStep::Rectangles));
        let last = squares[3];
        place(
            &mut world,
            BuildingKind::Miner,
            last.x,
            last.y,
            Rotation::R0,
        );
        assert_eq!(current_step(&mut world), None);
    }

    #[test]
    fn level_twenty_one_teaches_wires() {
        let mut world = at_level(21);
        assert_eq!(
            current_step(&mut world),
            Some(TutorialStep::PlaceQuadPainter)
        );
        let painter = Placement::new(BuildingKind::Painter, TilePos::new(5, 5), Rotation::R0)
            .with_variant(Variant::Quad);
        world.apply(SimCommand::Place(painter)).unwrap();
        assert_eq!(current_step(&mut world), Some(TutorialStep::SwitchToWires));
        for x in 0..5 {
            place(&mut world, BuildingKind::Wire, x, 10, Rotation::R0);
        }
        assert_eq!(current_step(&mut world), Some(TutorialStep::PlaceButton));
        place(&mut world, BuildingKind::Lever, 5, 10, Rotation::R0);
        assert_eq!(current_step(&mut world), Some(TutorialStep::PressButton));
        let on = SimCommand::Configure {
            tile: TilePos::new(5, 10),
            layer: BuildingKind::Lever.layer(),
            config: Some(Item::Bool(true)),
        };
        world.apply(on).unwrap();
        assert_eq!(current_step(&mut world), None);
    }

    #[test]
    fn other_levels_have_no_step() {
        for level in [4, 20, 22, 30] {
            assert_eq!(current_step(&mut at_level(level)), None);
        }
    }

    #[test]
    fn the_circle_to_mine_is_the_closest_free_one() {
        let mut world = at_level(1);
        let first = closest_circle(&mut world).unwrap();
        place(
            &mut world,
            BuildingKind::Miner,
            first.x,
            first.y,
            Rotation::R0,
        );
        let second = closest_circle(&mut world).unwrap();
        assert_ne!(first, second);
        let distance = |t: TilePos| t.x * t.x + t.y * t.y;
        assert!(distance(first) <= distance(second));
    }

    #[test]
    fn only_miners_facing_the_hub_are_guided() {
        let mut world = at_level(1);
        place(&mut world, BuildingKind::Miner, -8, 5, Rotation::R180);
        assert_eq!(miner_to_connect(&world), None);
        place(&mut world, BuildingKind::Miner, -8, 7, Rotation::R0);
        let miner = miner_to_connect(&world).unwrap();
        assert_eq!(miner.origin, TilePos::new(-8, 7));
    }
}
