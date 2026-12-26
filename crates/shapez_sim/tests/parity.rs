//! Les raccourcis de calcul de la simulation ne changent rien : deux mondes identiques,
//! l'un normal et l'autre qui refait chaque tick en entier
//! ([`SimWorld::disable_shortcuts`]), restent identiques sous une suite pseudo-aléatoire
//! d'actions du joueur. Tous les bâtiments des deux couches y passent, ainsi que les
//! suppressions, les réglages, les améliorations, le vidage et le rechargement.
//!
//! Toute optimisation de la simulation qui garde un état d'un tick à l'autre doit être
//! désactivée par `disable_shortcuts`, pour être couverte ici.

mod common;

use common::Lcg;
use shapez_core::{Color, Item, ShapeDef, TilePos};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Layer},
    mode::GameOptions,
    placement::{BuildingId, Placement, SimCommand},
    upgrades::UpgradeKind,
};

const GAMES: u64 = 32;
const STEPS: u32 = 200;
/// Côté de la zone de jeu : petite, pour que les bâtiments se touchent.
const SIDE: u32 = 12;

/// Formes en circulation, dont une à trous et une à deux couches.
const ITEM_SHAPES: [&str; 4] = ["CuCuCuCu", "CuRuSuWu", "Cu------", "Rb--Rb--:CuCuCuCu"];

/// De quoi acheter les premiers paliers de chaque amélioration.
const UPGRADE_SHAPES: [&str; 7] = [
    "CuCuCuCu",
    "--CuCu--",
    "RuRuRuRu",
    "CwCwCwCw:WbWbWbWb",
    "ScScScSc",
    "Cu------",
    "CpCpCpCp",
];

/// Ce que pose une partie sur deux : des câbles serrés, pour que des signaux différents
/// se rencontrent (conflits) et que les portes changent souvent d'entrées.
const WIRE_KINDS: [BuildingKind; 8] = [
    BuildingKind::Wire,
    BuildingKind::Wire,
    BuildingKind::ConstantSignal,
    BuildingKind::Lever,
    BuildingKind::LogicGate,
    BuildingKind::Transistor,
    BuildingKind::Comparator,
    BuildingKind::VirtualProcessor,
];

/// Une action, appliquée aux deux mondes à l'identique.
#[derive(Debug, Clone, Copy)]
enum Action {
    Command(SimCommand),
    Clear(BuildingId),
}

struct Game {
    rng: Lcg,
    corner: TilePos,
    shapes: Vec<Item>,
    /// Partie de câbles ([`WIRE_KINDS`]).
    wires: bool,
}

impl Game {
    fn tile(&mut self) -> TilePos {
        TilePos::new(
            self.corner.x + self.rng.below(SIDE) as i32,
            self.corner.y + self.rng.below(SIDE) as i32,
        )
    }

    fn bool(&mut self) -> Item {
        Item::Bool(self.rng.below(2) == 1)
    }

    fn item(&mut self) -> Item {
        match self.rng.below(10) {
            0..=5 => self.rng.pick(&self.shapes),
            6..=8 => Item::Color(self.rng.pick(&[Color::Red, Color::Green, Color::Blue])),
            _ => self.bool(),
        }
    }

    fn placement(&mut self, world: &SimWorld) -> Placement {
        let kind = match self.rng.below(2) {
            0 if self.wires => self.rng.pick(&WIRE_KINDS),
            0 => BuildingKind::Belt,
            _ => self.rng.pick(&BuildingKind::ALL),
        };
        let tile = self.tile();
        let rotation = self.rng.rotation();
        let mut p =
            Placement::new(kind, tile, rotation).with_variant(self.rng.pick(kind.variants()));
        match kind {
            BuildingKind::Belt => {
                (p.rotation, p.rotation_variant) = world.buildings.optimal_belt(tile, rotation);
            }
            BuildingKind::Wire => {
                (p.rotation, p.rotation_variant) = world.buildings.optimal_wire(tile, p.variant);
            }
            BuildingKind::UndergroundBelt => p.rotation_variant = self.rng.below(2) as u8,
            BuildingKind::ConstantSignal => p.config = Some(self.item()),
            BuildingKind::Lever => p.config = Some(self.bool()),
            _ => {}
        }
        p
    }

    fn action(&mut self, world: &SimWorld) -> Option<Action> {
        let command = match self.rng.below(100) {
            0..=69 => SimCommand::Place(self.placement(world)),
            70..=79 => SimCommand::Remove {
                tile: self.tile(),
                layer: self
                    .rng
                    .pick(&[Layer::Regular, Layer::Regular, Layer::Wires]),
            },
            80..=83 => SimCommand::UnlockUpgrade(self.rng.pick(&[
                UpgradeKind::Belt,
                UpgradeKind::Miner,
                UpgradeKind::Processors,
                UpgradeKind::Painting,
            ])),
            84..=91 => SimCommand::Configure {
                tile: self.tile(),
                layer: self.rng.pick(&[Layer::Regular, Layer::Wires]),
                config: Some(self.bool()),
            },
            92..=93 => return world.buildings.at(self.tile()).map(Action::Clear),
            94 => SimCommand::FillStorage {
                tile: self.tile(),
                item: Some(self.item()),
            },
            95 => SimCommand::ClearStorage { tile: self.tile() },
            _ => return None,
        };
        Some(Action::Command(command))
    }
}

fn apply(world: &mut SimWorld, action: Action) -> bool {
    match action {
        Action::Command(command) => world.apply(command).is_ok(),
        Action::Clear(id) => {
            world.clear_items(&[id]);
            true
        }
    }
}

fn snapshot(world: &SimWorld) -> String {
    serde_json::to_string(world).expect("monde sérialisable")
}

fn reload(world: &SimWorld) -> SimWorld {
    serde_json::from_str(&snapshot(world)).expect("monde relisible")
}

#[test]
fn shortcuts_change_nothing() {
    for seed in 0..GAMES {
        let mut fast = SimWorld::new_game_with(GameOptions::creative(seed as u32));
        for key in UPGRADE_SHAPES {
            let shape = fast.registry.intern(ShapeDef::from_short_key(key).unwrap());
            fast.hub.add_stored(shape, 1_000_000);
        }
        let shapes = ITEM_SHAPES
            .map(|key| {
                let def = ShapeDef::from_short_key(key).unwrap();
                Item::Shape(fast.registry.intern(def))
            })
            .to_vec();
        let mut reference = fast.clone();
        reference.disable_shortcuts();

        let mut rng = Lcg(seed);
        // Autour du hub, là où se trouvent les gisements de départ.
        let corner = rng.pick(&[(3, -10), (-13, 3), (3, 3), (-13, -10)]);
        let mut game = Game {
            rng,
            corner: TilePos::new(corner.0, corner.1),
            shapes,
            wires: seed % 2 == 1,
        };
        for step in 0..STEPS {
            if let Some(action) = game.action(&fast) {
                assert_eq!(
                    apply(&mut fast, action),
                    apply(&mut reference, action),
                    "partie {seed}, étape {step} : {action:?}"
                );
            }
            // Sauvegarde et rechargement, parfois avant que le tick ait vu l'action.
            if step % 50 == 49 {
                fast = reload(&fast);
                reference = reload(&reference);
                reference.disable_shortcuts();
            }
            for _ in 0..4 {
                let (tile, item) = (game.tile(), game.item());
                assert_eq!(
                    fast.inject_item(tile, item),
                    reference.inject_item(tile, item)
                );
            }
            let ticks = if step % 10 == 0 {
                200
            } else {
                1 + game.rng.below(20)
            };
            fast.advance(ticks);
            reference.advance(ticks);
            assert_eq!(
                snapshot(&fast),
                snapshot(&reference),
                "partie {seed}, étape {step}"
            );
        }
    }
}
