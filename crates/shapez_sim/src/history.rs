//! Retour en arrière du mode créatif, jusqu'à [`MAX_REWIND`] ticks.
//!
//! Copier le monde pendant la partie l'arrêterait le temps de la copie. À la place, un
//! second monde, le témoin, suit la partie avec quelques ticks de retard : il refait les
//! mêmes actions du joueur aux mêmes ticks, notées dans un journal. La simulation étant
//! déterministe, il passe exactement par les mêmes états. Le monde n'est donc copié qu'une
//! fois, au départ. Revenir au tick `t` revient à copier le témoin et à rejouer ce qui le
//! sépare de `t`.
//!
//! Le témoin travaille sur son propre fil : pour le jeu, un tick suivi coûte autant qu'un
//! tick ordinaire. Il ne reçoit que des messages, voir `history/follower.rs`.

mod follower;

use follower::{Follower, Link, Progress, Stopped};

use crate::{Action, SimWorld};

/// Nombre de ticks que l'on peut remonter, au plus et par défaut
/// ([`TickHistory::set_limit`]).
pub const MAX_REWIND: u64 = 60;

/// Où en est le suivi de la partie.
#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    Following(Link),
    /// Le témoin s'est arrêté sur une erreur. La partie continue sans retour en arrière,
    /// jusqu'au prochain [`TickHistory::stop`].
    Failed,
}

/// Derniers instants de la partie.
#[derive(Debug)]
pub struct TickHistory {
    state: State,
    /// Tick le plus avancé atteint : la limite se compte depuis lui, et
    /// pas depuis le tick où l'on est déjà revenu.
    head: u64,
    /// Tick le plus ancien où l'on peut revenir, que le témoin a atteint ou va atteindre.
    origin: u64,
    /// Nombre de formes déjà connues du témoin.
    known_shapes: usize,
    /// Nombre de ticks que l'on peut remonter, de 1 à [`MAX_REWIND`].
    limit: u64,
    /// Donne un fil au témoin.
    threaded: bool,
}

impl Default for TickHistory {
    fn default() -> Self {
        Self {
            state: State::Idle,
            head: 0,
            origin: 0,
            known_shapes: 0,
            limit: MAX_REWIND,
            threaded: true,
        }
    }
}

impl TickHistory {
    /// Historique dont le témoin reste sur le fil de l'appelant, comme dans la version web.
    pub fn single_threaded() -> Self {
        Self {
            threaded: false,
            ..Self::default()
        }
    }

    /// Oublie tout, sauf la limite, et cesse de suivre `world`.
    pub fn stop(&mut self, world: &mut SimWorld) {
        world.set_journaling(false);
        self.state = State::Idle;
    }

    /// Vrai si l'on suit une partie, ou si l'on a dû y renoncer.
    pub fn is_active(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// Règle le nombre de ticks que l'on peut remonter, ramené entre 1 et [`MAX_REWIND`].
    /// L'augmenter ne rend pas les ticks déjà oubliés.
    pub fn set_limit(&mut self, limit: u64) {
        self.limit = limit.clamp(1, MAX_REWIND);
    }

    /// Fait avancer le monde de `n` ticks en gardant de quoi revenir en arrière.
    pub fn advance(&mut self, world: &mut SimWorld, n: u32) {
        if n == 0 {
            return;
        }
        if !matches!(self.state, State::Failed)
            && (matches!(self.state, State::Idle) || !world.is_journaling())
        {
            self.start(world);
        }
        let State::Following(link) = &mut self.state else {
            world.advance(n);
            return;
        };
        let mut actions: Vec<(u64, Action)> = Vec::new();
        for _ in 0..n {
            let tick = world.tick_count();
            actions.extend(world.take_actions().into_iter().map(|a| (tick, a)));
            world.tick();
        }
        self.head = self.head.max(world.tick_count());
        let oldest = self.head.saturating_sub(self.limit).min(world.tick_count());
        self.origin = self.origin.max(oldest);
        let shapes = world.registry.defs_from(self.known_shapes).to_vec();
        self.known_shapes = world.registry.len();
        let progress = Progress {
            actions,
            shapes,
            until: self.origin,
        };
        if let Err(Stopped) = link.follow(progress) {
            self.fail(world);
        }
    }

    /// Commence à suivre `world`, par la seule copie de la partie. Un monde sans journal
    /// n'est pas celui que l'on suivait.
    fn start(&mut self, world: &mut SimWorld) {
        world.set_journaling(true);
        self.head = world.tick_count();
        self.origin = world.tick_count();
        self.known_shapes = world.registry.len();
        let follower = Follower::new(world.keyframe());
        self.state = State::Following(if self.threaded {
            Link::spawn(follower)
        } else {
            Link::inline(follower)
        });
    }

    /// Renonce au retour en arrière sans déranger la partie.
    fn fail(&mut self, world: &mut SimWorld) {
        world.set_journaling(false);
        self.state = State::Failed;
    }

    /// Nombre de ticks que l'on peut remonter depuis l'état actuel de `world`.
    pub fn available(&self, world: &SimWorld) -> u64 {
        if !matches!(self.state, State::Following(_)) || !world.is_journaling() {
            return 0;
        }
        let oldest = self.origin.max(self.head.saturating_sub(self.limit));
        world.tick_count().saturating_sub(oldest)
    }

    /// Ramène le monde `ticks` ticks en arrière, ou aussi loin que possible ; renvoie le
    /// nombre de ticks remontés. Le monde signale les bâtiments qui ont changé, comme
    /// pendant le jeu.
    pub fn rewind(&mut self, world: &mut SimWorld, ticks: u64) -> u64 {
        let ticks = ticks.min(self.available(world));
        let State::Following(link) = &mut self.state else {
            return 0;
        };
        if ticks == 0 {
            return 0;
        }
        let Ok(past) = link.past(world.tick_count() - ticks) else {
            self.fail(world);
            return 0;
        };
        // Pas encore transmises au témoin, ces actions n'ont plus eu lieu.
        world.take_actions();
        link.discard(world.return_to(past));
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

    /// Un historique avec un fil pour le témoin, et un sans.
    fn both_modes() -> [TickHistory; 2] {
        [TickHistory::default(), TickHistory::single_threaded()]
    }

    fn place(kind: BuildingKind, x: i32, y: i32, rotation: Rotation) -> SimCommand {
        SimCommand::Place(Placement::new(kind, TilePos::new(x, y), rotation))
    }

    fn state(world: &SimWorld) -> String {
        serde_json::to_string(world).expect("monde sérialisable")
    }

    #[test]
    fn rewinding_gives_back_every_past_state() {
        for mut history in both_modes() {
            let mut world = factory();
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
    }

    #[test]
    fn rewinding_reports_the_buildings_that_changed() {
        for mut history in both_modes() {
            let mut world = factory();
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
    }

    /// Une limite plus basse arrête le retour plus tôt, et rapproche le témoin.
    #[test]
    fn the_limit_bounds_the_rewind() {
        for limit in [1, 7, 30, 59] {
            let mut world = factory();
            let mut history = TickHistory::single_threaded();
            history.set_limit(limit);
            let mut states = Vec::new();
            for i in 0..100 {
                world
                    .apply(place(BuildingKind::Belt, i, 40, Rotation::R0))
                    .unwrap();
                states.push(state(&world));
                history.advance(&mut world, 1);
            }
            let State::Following(Link::Inline(follower)) = &history.state else {
                panic!("témoin sur ce fil");
            };
            assert_eq!(follower.action_count() as u64, limit);
            assert_eq!(history.available(&world), limit);
            assert_eq!(history.rewind(&mut world, 60), limit);
            assert_eq!(state(&world), states[100 - limit as usize]);
            assert_eq!(history.rewind(&mut world, 1), 0);
        }
    }

    #[test]
    fn the_limit_can_change_during_the_game() {
        for mut history in both_modes() {
            let mut world = factory();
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
    }

    /// Chaque sorte d'action est rejouée à l'identique : le témoin passe par tous les états
    /// de la partie, même quand des formes ont été découvertes entre-temps.
    #[test]
    fn every_kind_of_action_is_replayed() {
        for mut history in both_modes() {
            let mut world = factory();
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
                    10 => undo.record(world.apply_all([place(
                        BuildingKind::Belt,
                        -5,
                        7,
                        Rotation::R0,
                    )])),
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
    }

    /// État du monde, sans la liste des formes, qui ne fait que grandir.
    fn state_without_shapes(world: &SimWorld) -> String {
        let mut value = serde_json::to_value(world).expect("monde sérialisable");
        value.as_object_mut().unwrap().remove("registry");
        value.to_string()
    }

    #[test]
    fn a_new_history_cannot_rewind() {
        for mut history in both_modes() {
            let mut world = factory();
            world.advance(100);
            assert_eq!(history.rewind(&mut world, 10), 0);
            history.advance(&mut world, 3);
            assert_eq!(history.available(&world), 3);
            history.stop(&mut world);
            assert_eq!(history.available(&world), 0);
        }
    }

    /// Les marques posées et les formes découvertes depuis ne sont pas perdues.
    #[test]
    fn rewinding_keeps_known_shapes() {
        for mut history in both_modes() {
            let mut world = factory();
            history.advance(&mut world, 10);
            let shape = world.registry.intern("SgSgSgSg".parse().unwrap());
            assert_eq!(history.rewind(&mut world, 10), 10);
            assert_eq!(world.registry.get(shape).short_key(), "SgSgSgSg");
        }
    }

    /// La plateforme de test a des fils : le témoin doit en avoir un.
    #[test]
    fn the_witness_has_its_own_thread() {
        let mut world = factory();
        let mut history = TickHistory::default();
        history.advance(&mut world, 1);
        assert!(matches!(history.state, State::Following(Link::Thread(_))));
    }

    /// Une erreur du témoin arrête l'historique, pas la partie, qui se suit de nouveau après
    /// un arrêt demandé.
    #[test]
    fn a_dead_witness_does_not_stop_the_game() {
        for rewind in [false, true] {
            let mut world = factory();
            let mut history = TickHistory::default();
            history.advance(&mut world, 20);
            history.state = State::Following(Link::stopped());
            if rewind {
                assert_eq!(history.rewind(&mut world, 5), 0);
            } else {
                history.advance(&mut world, 5);
            }
            let tick = world.tick_count();
            assert_eq!(history.available(&world), 0);
            history.advance(&mut world, 5);
            assert_eq!(world.tick_count(), tick + 5);
            assert_eq!(history.rewind(&mut world, 5), 0);

            history.stop(&mut world);
            history.advance(&mut world, 5);
            assert_eq!(history.rewind(&mut world, 5), 5);
        }
    }

    /// L'historique d'une partie ne sert pas pour une autre.
    #[test]
    fn another_world_starts_over() {
        for mut history in both_modes() {
            history.advance(&mut factory(), 200);
            let mut world = factory();
            assert_eq!(history.available(&world), 0);
            history.advance(&mut world, 3);
            assert_eq!(history.available(&world), 3);
            let start = state(&factory());
            assert_eq!(history.rewind(&mut world, 9), 3);
            assert_eq!(state(&world), start);
        }
    }
}
