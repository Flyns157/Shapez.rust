//! Retour en arrière du mode créatif, jusqu'à [`MAX_REWIND`] ticks.
//!
//! Garder le monde entier à chaque tick coûterait cher. On n'en garde que quelques
//! copies, les images clés : une tous les [`KEYFRAME_INTERVAL`] ticks, plus une après
//! chaque action du joueur. La simulation est déterministe : revenir au tick `t`
//! revient à repartir de la dernière image clé avant `t` et à rejouer les ticks qui
//! manquent.

use std::collections::VecDeque;

use crate::SimWorld;

/// Nombre de ticks que l'on peut remonter.
pub const MAX_REWIND: u64 = 60;
/// Écart maximal entre deux images clés, donc nombre maximal de ticks à rejouer.
const KEYFRAME_INTERVAL: u64 = 30;

/// Derniers instants de la partie.
#[derive(Debug, Clone, Default)]
pub struct TickHistory {
    /// Images clés, de la plus ancienne à la plus récente.
    keyframes: VecDeque<SimWorld>,
    /// Tick le plus avancé atteint : la limite de [`MAX_REWIND`] se compte depuis lui, et
    /// pas depuis le tick où l'on est déjà revenu.
    head: u64,
}

impl TickHistory {
    /// Oublie tout (nouvelle partie, historique désactivé).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Fait avancer le monde de `n` ticks en gardant de quoi revenir en arrière.
    pub fn advance(&mut self, world: &mut SimWorld, n: u32) {
        for _ in 0..n {
            self.record(world);
            world.tick();
        }
        self.head = self.head.max(world.tick_count());
    }

    /// Prend une image clé avant un tick, s'il le faut.
    fn record(&mut self, world: &mut SimWorld) {
        let tick = world.tick_count();
        let needed = self.keyframes.back().is_none_or(|last| {
            last.revision() != world.revision() || tick >= last.tick_count() + KEYFRAME_INTERVAL
        });
        if !needed {
            return;
        }
        // Une action faite sur place remplace l'image clé du même tick.
        while self
            .keyframes
            .back()
            .is_some_and(|k| k.tick_count() >= tick)
        {
            self.keyframes.pop_back();
        }
        self.keyframes.push_back(world.keyframe());
        // La plus ancienne image utile est la dernière qui précède la limite.
        let limit = self.head.max(tick).saturating_sub(MAX_REWIND);
        while self
            .keyframes
            .get(1)
            .is_some_and(|k| k.tick_count() <= limit)
        {
            self.keyframes.pop_front();
        }
    }

    /// Nombre de ticks que l'on peut remonter depuis l'état actuel de `world`.
    pub fn available(&self, world: &SimWorld) -> u64 {
        let Some(first) = self.keyframes.front() else {
            return 0;
        };
        let oldest = first.tick_count().max(self.head.saturating_sub(MAX_REWIND));
        world.tick_count().saturating_sub(oldest)
    }

    /// Ramène le monde `ticks` ticks en arrière, ou aussi loin que possible ; renvoie le
    /// nombre de ticks remontés. Le monde signale les bâtiments qui ont changé, comme
    /// pendant le jeu.
    pub fn rewind(&mut self, world: &mut SimWorld, ticks: u64) -> u64 {
        let ticks = ticks.min(self.available(world));
        if ticks == 0 {
            return 0;
        }
        let target = world.tick_count() - ticks;
        while self
            .keyframes
            .back()
            .is_some_and(|k| k.tick_count() > target)
        {
            self.keyframes.pop_back();
        }
        let Some(keyframe) = self.keyframes.back() else {
            return 0;
        };
        world.return_to(keyframe, target);
        ticks
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::{Rotation, TilePos};

    use super::*;
    use crate::{
        building::{BuildingKind, Layer},
        mode::GameOptions,
        placement::{Placement, SimCommand, SimEvent},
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

    #[test]
    fn a_new_history_cannot_rewind() {
        let mut world = factory();
        world.advance(100);
        let mut history = TickHistory::default();
        assert_eq!(history.rewind(&mut world, 10), 0);
        history.advance(&mut world, 3);
        assert_eq!(history.available(&world), 3);
        history.clear();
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
