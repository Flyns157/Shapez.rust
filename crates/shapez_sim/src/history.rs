//! Retour en arrière du mode créatif, jusqu'à [`MAX_REWIND`] ticks.
//!
//! Copier le monde pendant la partie l'arrêterait le temps de la copie. À la place, un
//! second monde, le témoin, suit la partie avec quelques ticks de retard : il refait les
//! mêmes actions du joueur aux mêmes ticks, notées dans un journal. La simulation étant
//! déterministe, il passe exactement par les mêmes états. Le monde n'est donc copié qu'une
//! fois, au départ. Revenir au tick `t` revient à copier le témoin et à rejouer ce qui le
//! sépare de `t`.

use std::collections::VecDeque;

use crate::{Action, SimWorld};

/// Nombre de ticks que l'on peut remonter, au plus et par défaut
/// ([`TickHistory::set_limit`]).
pub const MAX_REWIND: u64 = 60;

/// Derniers instants de la partie.
#[derive(Debug, Clone)]
pub struct TickHistory {
    /// Le témoin : la partie au tick le plus ancien où l'on peut revenir, avant les actions
    /// de ce tick. Sans formes connues ni cache de carte, qu'il emprunte au présent.
    witness: Option<Box<SimWorld>>,
    /// Actions que le témoin n'a pas encore refaites, avec le tick où elles ont eu lieu.
    actions: VecDeque<(u64, Action)>,
    /// Tick le plus avancé atteint : la limite se compte depuis lui, et
    /// pas depuis le tick où l'on est déjà revenu.
    head: u64,
    /// Nombre de ticks que l'on peut remonter, de 1 à [`MAX_REWIND`].
    limit: u64,
}

impl Default for TickHistory {
    fn default() -> Self {
        Self {
            witness: None,
            actions: VecDeque::new(),
            head: 0,
            limit: MAX_REWIND,
        }
    }
}

impl TickHistory {
    /// Oublie tout, sauf la limite, et cesse de suivre `world`.
    pub fn stop(&mut self, world: &mut SimWorld) {
        world.set_journaling(false);
        self.forget();
    }

    /// Vrai si l'on suit une partie.
    pub fn is_active(&self) -> bool {
        self.witness.is_some()
    }

    fn forget(&mut self) {
        self.witness = None;
        self.actions.clear();
        self.head = 0;
    }

    /// Règle le nombre de ticks que l'on peut remonter, ramené entre 1 et [`MAX_REWIND`].
    /// L'augmenter ne rend pas les ticks déjà oubliés.
    pub fn set_limit(&mut self, limit: u64) {
        self.limit = limit.clamp(1, MAX_REWIND);
    }

    /// Fait avancer le monde de `n` ticks en gardant de quoi revenir en arrière.
    pub fn advance(&mut self, world: &mut SimWorld, n: u32) {
        for _ in 0..n {
            if self.witness.is_none() || !world.is_journaling() {
                // Seule copie de la partie. Un monde sans journal n'est pas celui que l'on
                // suivait.
                self.forget();
                world.set_journaling(true);
                self.witness = Some(Box::new(world.keyframe()));
            }
            self.collect(world);
            world.tick();
            self.head = self.head.max(world.tick_count());
            self.follow(world);
        }
    }

    /// Range les actions faites depuis le dernier tick.
    fn collect(&mut self, world: &mut SimWorld) {
        let tick = world.tick_count();
        self.actions.extend(
            world
                .take_actions()
                .into_iter()
                .map(|action| (tick, action)),
        );
    }

    /// Amène le témoin au tick le plus ancien où l'on peut encore revenir.
    fn follow(&mut self, world: &mut SimWorld) {
        let oldest = self.head.saturating_sub(self.limit).min(world.tick_count());
        let Some(witness) = &mut self.witness else {
            return;
        };
        if witness.tick_count() >= oldest {
            return;
        }
        witness.swap_shared(world);
        while witness.tick_count() < oldest {
            while let Some((_, action)) = self
                .actions
                .pop_front_if(|(tick, _)| *tick <= witness.tick_count())
            {
                witness.replay(&action);
            }
            witness.tick();
            // Personne ne regarde le témoin.
            witness.drain_events();
        }
        witness.swap_shared(world);
    }

    /// Nombre de ticks que l'on peut remonter depuis l'état actuel de `world`.
    pub fn available(&self, world: &SimWorld) -> u64 {
        let Some(witness) = self.witness.as_ref().filter(|_| world.is_journaling()) else {
            return 0;
        };
        let oldest = witness
            .tick_count()
            .max(self.head.saturating_sub(self.limit));
        world.tick_count().saturating_sub(oldest)
    }

    /// Ramène le monde `ticks` ticks en arrière, ou aussi loin que possible ; renvoie le
    /// nombre de ticks remontés. Le monde signale les bâtiments qui ont changé, comme
    /// pendant le jeu.
    pub fn rewind(&mut self, world: &mut SimWorld, ticks: u64) -> u64 {
        let ticks = ticks.min(self.available(world));
        let Some(witness) = self.witness.as_ref().filter(|_| ticks > 0) else {
            return 0;
        };
        let mut past = SimWorld::clone(witness);
        let target = world.tick_count() - ticks;
        // Les actions faites après `target` n'ont plus eu lieu.
        world.take_actions();
        while self
            .actions
            .pop_back_if(|(tick, _)| *tick > target)
            .is_some()
        {}

        past.swap_shared(world);
        let mut actions = self.actions.iter().peekable();
        loop {
            while let Some((_, action)) = actions.next_if(|(tick, _)| *tick <= past.tick_count()) {
                past.replay(action);
            }
            if past.tick_count() >= target {
                break;
            }
            past.tick();
        }
        past.swap_shared(world);
        world.return_to(past);
        ticks
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::{Color, Item, Rotation, TilePos};

    use super::*;
    use crate::{
        building::{BuildingKind, Layer},
        editing::History,
        mode::GameOptions,
        placement::{Placement, SimCommand, SimEvent},
        upgrades::UpgradeKind,
    };

    /// Extracteurs sur le gisement de cercles du départ, reliés au hub.
    fn factory() -> SimWorld {
        let mut world = SimWorld::new_game_with(GameOptions::creative(1));
        for y in 5..9 {
            for x in -10..-6 {
                let _ = world.apply(place(BuildingKind::Miner, x, y, Rotation::R90));
            }
        }
        for x in -6..-2 {
            let _ = world.apply(place(BuildingKind::Belt, x, 6, Rotation::R90));
        }
        world
    }

    fn place(kind: BuildingKind, x: i32, y: i32, rotation: Rotation) -> SimCommand {
        SimCommand::Place(Placement::new(kind, TilePos::new(x, y), rotation))
    }

    fn state(world: &SimWorld) -> String {
        serde_json::to_string(world).expect("monde sérialisable")
    }

    #[test]
    fn rewinding_gives_back_every_past_state() {
        let mut world = factory();
        let mut history = TickHistory::default();
        history.advance(&mut world, 500);
        let mut states = Vec::new();
        for i in 0..100 {
            // Des actions en route, dont certaines pendant la même image clé.
            if i % 13 == 0 {
                world
                    .apply(place(BuildingKind::Belt, i, 40, Rotation::R0))
                    .unwrap();
            }
            states.push(state(&world));
            history.advance(&mut world, 1);
        }
        assert_eq!(history.available(&world), MAX_REWIND);
        for back in 1..=60 {
            assert_eq!(history.rewind(&mut world, 1), 1);
            assert_eq!(state(&world), states[100 - back], "{back} ticks en arrière");
        }
        assert_eq!(history.rewind(&mut world, 1), 0, "limite atteinte");

        // Rejouer redonne la même partie, sauf les actions, qui n'ont pas eu lieu.
        let mut replay = world.clone();
        history.advance(&mut world, 5);
        replay.advance(5);
        assert_eq!(state(&world), state(&replay));
        assert_eq!(history.available(&world), 5);
        assert_eq!(history.rewind(&mut world, 99), 5);
    }

    #[test]
    fn rewinding_reports_the_buildings_that_changed() {
        let mut world = factory();
        let mut history = TickHistory::default();
        history.advance(&mut world, 10);
        let trash = TilePos::new(-6, 6);
        world
            .apply(SimCommand::Remove {
                tile: trash,
                layer: Layer::Regular,
            })
            .unwrap();
        world
            .apply(place(BuildingKind::Trash, 20, 20, Rotation::R0))
            .unwrap();
        history.advance(&mut world, 10);
        world.drain_events().for_each(drop);

        assert_eq!(history.rewind(&mut world, 15), 15);
        assert!(world.buildings.at(trash).is_some());
        assert!(world.buildings.at(TilePos::new(20, 20)).is_none());
        let events: Vec<_> = world.drain_events().collect();
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(events.iter().any(|e| matches!(
            e,
            SimEvent::BuildingRemoved { building, .. } if building.kind == BuildingKind::Trash
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            SimEvent::BuildingPlaced { building, .. } if building.origin == trash
        )));
    }

    /// Une limite plus basse arrête le retour plus tôt, et rapproche le témoin.
    #[test]
    fn the_limit_bounds_the_rewind() {
        for limit in [1, 7, 30, 59] {
            let mut world = factory();
            let mut history = TickHistory::default();
            history.set_limit(limit);
            let mut states = Vec::new();
            for i in 0..100 {
                world
                    .apply(place(BuildingKind::Belt, i, 40, Rotation::R0))
                    .unwrap();
                states.push(state(&world));
                history.advance(&mut world, 1);
            }
            assert_eq!(history.actions.len() as u64, limit);
            assert_eq!(history.available(&world), limit);
            assert_eq!(history.rewind(&mut world, 60), limit);
            assert_eq!(state(&world), states[100 - limit as usize]);
            assert_eq!(history.rewind(&mut world, 1), 0);
        }
    }

    #[test]
    fn the_limit_can_change_during_the_game() {
        let mut world = factory();
        let mut history = TickHistory::default();
        history.advance(&mut world, 100);
        history.set_limit(10);
        assert_eq!(history.available(&world), 10);
        // Tant que la partie n'a pas repris, le témoin n'a pas bougé.
        history.advance(&mut world, 1);
        history.set_limit(1000);
        assert_eq!(
            history.available(&world),
            10,
            "les ticks oubliés le restent"
        );
        history.advance(&mut world, 5);
        assert_eq!(history.available(&world), 15);
        history.set_limit(0);
        assert_eq!(history.available(&world), 1);
        // Baisser la limite après être revenu loin ne fait pas dépasser le présent.
        history.set_limit(1000);
        assert_eq!(history.rewind(&mut world, 99), 15);
        history.set_limit(1);
        history.advance(&mut world, 1);
        assert_eq!(history.available(&world), 0);
        history.stop(&mut world);
        history.advance(&mut world, 5);
        assert_eq!(history.available(&world), 1, "la limite reste");
    }

    /// Chaque sorte d'action est rejouée à l'identique : le témoin passe par tous les états
    /// de la partie, même quand des formes ont été découvertes entre-temps.
    #[test]
    fn every_kind_of_action_is_replayed() {
        let mut world = factory();
        let mut history = TickHistory::default();
        let mut undo = History::default();
        let storage = TilePos::new(30, 30);
        let mut states = Vec::new();
        for i in 0..150_i32 {
            match i % 15 {
                0 => {
                    // Une forme que seule l'interface connaît décale les numéros suivants.
                    let key = ["CrCrCrCr", "SgSgSgSg", "WbWbWbWb", "RyRyRyRy"];
                    let shape = key[(i / 15) as usize % key.len()].parse().unwrap();
                    let _ = world.registry.intern(shape);
                }
                1 => undo.record(world.apply_all([place(
                    BuildingKind::Storage,
                    30,
                    30,
                    Rotation::R0,
                )])),
                2 => undo.record(world.apply_all([SimCommand::FillStorage {
                    tile: storage,
                    item: Some(Item::Color(Color::Red)),
                }])),
                3 => {
                    undo.undo(&mut world);
                }
                4 => {
                    undo.redo(&mut world);
                }
                5 => undo.record(world.apply_all([SimCommand::ClearStorage { tile: storage }])),
                6 => {
                    let level = i as u32 / 15 + 2;
                    undo.record(world.apply_all([SimCommand::SetLevel(level)]));
                }
                7 => undo.record(world.apply_all([SimCommand::SetUpgradeLevel {
                    kind: UpgradeKind::Belt,
                    level: i as usize % 4,
                }])),
                8 => {
                    let ids: Vec<_> = world.buildings.iter().map(|(id, _)| id).collect();
                    world.clear_items(&ids);
                }
                9 => {
                    world.inject_item(TilePos::new(-6, 6), Item::Color(Color::Blue));
                }
                // Un convoyeur en travers réoriente ses voisins, puis tout revient.
                10 => {
                    undo.record(world.apply_all([place(BuildingKind::Belt, -5, 7, Rotation::R0)]))
                }
                11 => {
                    undo.undo(&mut world);
                }
                12 => {
                    let ids: Vec<_> = world.buildings.at(storage).into_iter().collect();
                    undo.record(world.remove_all(&ids));
                }
                _ => {}
            }
            states.push(state_without_shapes(&world));
            history.advance(&mut world, 1);
        }
        for back in 1..=60 {
            assert_eq!(history.rewind(&mut world, 1), 1);
            assert_eq!(
                state_without_shapes(&world),
                states[150 - back],
                "{back} ticks en arrière"
            );
        }
    }

    /// État du monde, sans la liste des formes, qui ne fait que grandir.
    fn state_without_shapes(world: &SimWorld) -> String {
        let mut value = serde_json::to_value(world).expect("monde sérialisable");
        value.as_object_mut().unwrap().remove("registry");
        value.to_string()
    }

    #[test]
    fn a_new_history_cannot_rewind() {
        let mut world = factory();
        world.advance(100);
        let mut history = TickHistory::default();
        assert_eq!(history.rewind(&mut world, 10), 0);
        history.advance(&mut world, 3);
        assert_eq!(history.available(&world), 3);
        history.stop(&mut world);
        assert_eq!(history.available(&world), 0);
    }

    /// Les marques posées et les formes découvertes depuis ne sont pas perdues.
    #[test]
    fn rewinding_keeps_known_shapes() {
        let mut world = factory();
        let mut history = TickHistory::default();
        history.advance(&mut world, 10);
        let shape = world.registry.intern("SgSgSgSg".parse().unwrap());
        assert_eq!(history.rewind(&mut world, 10), 10);
        assert_eq!(world.registry.get(shape).short_key(), "SgSgSgSg");
    }
}
