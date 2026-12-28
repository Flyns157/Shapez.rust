//! Simulation du jeu, indépendante de Bevy.
//!
//! Le monde avance par ticks fixes ([`TICKS_PER_SECOND`] par seconde) et la logique
//! travaille en entiers, pour rester déterministe (plan, §5.1 et §5.2).
//!
//! Les exceptions viennent du JS, qu'il faut reproduire à l'identique : génération de
//! carte et formes du mode libre (`Alea`, en f64), paliers d'amélioration et coût des
//! plans (`findNiceValue`). Elles ne dépendent que de la graine et d'entiers, et leur
//! résultat est aussitôt arrondi en entier. S'y ajoutent des valeurs d'affichage (débit
//! des lecteurs, position des items) que la simulation ne relit jamais.
//!
//! `clippy::float_arithmetic` est donc actif dans tout le crate : chaque fonction qui
//! calcule en flottant porte un `#[expect(..., reason = "...")]` qui dit pourquoi, et
//! tout nouveau calcul en flottant est signalé par Clippy.

#![warn(clippy::float_arithmetic)]

pub mod analytics;
pub mod belt_path;
pub mod building;
pub mod discovered;
pub mod editing;
pub mod factory;
pub mod freeplay;
pub mod history;
pub mod hub_goals;
pub mod lines;
pub mod map;
pub mod marks;
pub mod mode;
pub mod placement;
pub mod stress;
pub mod units;
pub mod unlocks;
pub mod upgrades;
pub mod wires;

use building::{Building, BuildingKind, Layer};
use factory::{Factory, STORAGE_CAPACITY, Storage, TickContext};
use hub_goals::HubGoals;
use mode::{GameMode, GameOptions};
use placement::{BuildingId, Buildings, CommandError, Placement, SimCommand, SimEvent};
use shapez_core::{Item, Rotation, ShapeRegistry, TilePos};
use units::TICK;

/// Fréquence fixe de la simulation.
pub const TICKS_PER_SECOND: u32 = 60;

/// Mutation du monde autre qu'un tick, telle que le journal la garde pour la rejouer.
#[derive(Debug, Clone)]
pub(crate) enum Action {
    Command(SimCommand),
    RestoreState(BuildingId, Building),
    ReplaceStorage(TilePos, Storage),
    ClearItems(Vec<BuildingId>),
    InjectItem(TilePos, Item),
}

/// État complet de la simulation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SimWorld {
    tick: u64,
    /// Date de jeu (`root.time.now()`), en unités de [`units::SECOND`].
    time: u64,
    /// Mode de jeu, fixé à la création de la partie.
    #[serde(default)]
    mode: GameMode,
    /// Carte (ressources générées depuis la graine).
    pub map: map::Map,
    /// Bâtiments posés et grille d'occupation.
    pub buildings: Buildings,
    /// Convoyeurs, éjecteurs, processeurs… et leurs items.
    pub factory: Factory,
    /// Toutes les formes rencontrées, internées.
    pub registry: ShapeRegistry,
    /// Progression (niveau, formes livrées, améliorations, statistiques).
    pub hub: HubGoals,
    /// Repères et formes épinglées (absents des sauvegardes au format 1 sans marques).
    #[serde(default)]
    pub marks: marks::Marks,
    /// Couche wires : valeurs des pins et réseaux.
    #[serde(default)]
    pub wiring: wires::Wiring,
    #[serde(skip)]
    events: Vec<SimEvent>,
    /// Actions du joueur à rejouer pour revenir en arrière ; `None` si [`history`] ne les
    /// demande pas.
    #[serde(skip)]
    journal: Option<Vec<Action>>,
}

impl Default for SimWorld {
    fn default() -> Self {
        Self::new(0)
    }
}

impl SimWorld {
    /// Nouveau monde de survie ; la graine est un entier comme `map.seed` dans le JS.
    pub fn new(seed: u32) -> Self {
        Self::with_options(GameOptions::new(seed))
    }

    /// Nouveau monde, sans hub.
    pub fn with_options(options: GameOptions) -> Self {
        let mut registry = ShapeRegistry::new();
        let hub = HubGoals::new(options.seed, &mut registry);
        Self {
            tick: 0,
            time: 0,
            mode: options.mode,
            map: map::Map::with_resources(options.seed, options.resources),
            buildings: Buildings::default(),
            factory: Factory::default(),
            registry,
            hub,
            marks: marks::Marks::default(),
            wiring: wires::Wiring::default(),
            events: Vec::new(),
            journal: None,
        }
    }

    /// Nouvelle partie de survie.
    pub fn new_game(seed: u32) -> Self {
        Self::new_game_with(GameOptions::new(seed))
    }

    /// Nouvelle partie : le hub 4×4 est posé en (-2, -2) comme dans `core.js`.
    pub fn new_game_with(options: GameOptions) -> Self {
        let mut world = Self::with_options(options);
        let hub = Placement::new(BuildingKind::Hub, TilePos::new(-2, -2), Rotation::R0);
        world
            .apply(SimCommand::Place(hub))
            .expect("la carte est vide");
        world
    }

    /// Mode de jeu de la partie.
    pub fn mode(&self) -> GameMode {
        self.mode
    }

    /// Change le mode d'une partie (import d'une sauvegarde, tests).
    pub fn set_mode(&mut self, mode: GameMode) {
        self.mode = mode;
    }

    /// Applique une commande du joueur. Toute mutation du monde passe par ici.
    pub fn apply(&mut self, command: SimCommand) -> Result<Option<BuildingId>, CommandError> {
        if command.is_creative_only() && !self.mode.is_creative() {
            return Err(CommandError::CreativeOnly);
        }
        self.journaled(
            || Action::Command(command),
            |world| world.run_command(command),
        )
    }

    /// Exécute `run` après avoir noté `action` dans le journal. Les mutations que `run`
    /// déclenche à son tour n'y vont pas : rejouer `action` les refera.
    fn journaled<T>(
        &mut self,
        action: impl FnOnce() -> Action,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let mut journal = self.journal.take();
        if let Some(journal) = &mut journal {
            journal.push(action());
        }
        let result = run(self);
        self.journal = journal;
        result
    }

    /// Refait une action du journal. Elle a la même issue que la première fois, puisque le
    /// monde est dans le même état.
    pub(crate) fn replay(&mut self, action: &Action) {
        match action {
            Action::Command(command) => {
                let _ = self.apply(*command);
            }
            Action::RestoreState(id, state) => self.restore_state(*id, state),
            Action::ReplaceStorage(tile, storage) => {
                let _ = self.replace_storage(*tile, *storage);
            }
            Action::ClearItems(ids) => self.clear_items(ids),
            Action::InjectItem(tile, item) => {
                self.inject_item(*tile, *item);
            }
        }
    }

    /// Commence (ou arrête) à noter les actions du joueur.
    pub(crate) fn set_journaling(&mut self, on: bool) {
        self.journal = on.then(Vec::new);
    }

    pub(crate) fn is_journaling(&self) -> bool {
        self.journal.is_some()
    }

    /// Actions notées depuis le dernier appel, dans l'ordre.
    pub(crate) fn take_actions(&mut self) -> Vec<Action> {
        self.journal
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Exécute une commande acceptée par [`Self::apply`].
    fn run_command(&mut self, command: SimCommand) -> Result<Option<BuildingId>, CommandError> {
        let start = self.events.len();
        let result = match command {
            SimCommand::Place(p) => self.buildings.place(p, &mut self.events).map(Some),
            SimCommand::Remove { tile, layer } => self
                .buildings
                .remove_at(tile, layer, &mut self.events)
                .map(|_| None),
            SimCommand::Configure {
                tile,
                layer,
                config,
            } => self
                .buildings
                .set_config(tile, layer, config, &mut self.events)
                .map(|_| None),
            SimCommand::UnlockUpgrade(kind) => {
                if self.hub.try_unlock_upgrade(kind, &self.registry) {
                    self.events.push(SimEvent::UpgradePurchased {
                        kind,
                        level: self.hub.upgrade_level(kind),
                    });
                    Ok(None)
                } else {
                    Err(CommandError::CannotAfford)
                }
            }
            SimCommand::SetLevel(level) => {
                let previous = self.hub.level;
                self.hub.restore_level(level, &mut self.registry);
                self.events.push(SimEvent::LevelSet { previous });
                Ok(None)
            }
            SimCommand::SetUpgradeLevel { kind, level } => {
                let previous = self.hub.upgrade_level(kind);
                self.hub.set_upgrade_level(kind, level);
                self.events.push(SimEvent::UpgradeSet { kind, previous });
                Ok(None)
            }
            SimCommand::FillStorage { tile, item } => self.fill_storage(tile, item).map(|()| None),
            SimCommand::ClearStorage { tile } => self
                .replace_storage(tile, Storage::default())
                .map(|()| None),
        };
        // Signaux `entityAdded` / `entityDestroyed`, dans l'ordre.
        let mut i = start;
        while i < self.events.len() {
            match self.events[i] {
                SimEvent::BuildingPlaced { id, building } => {
                    self.factory.on_added(id, &self.buildings);
                    self.wiring.on_added(id, &building);
                    self.update_surrounding_belts(&building);
                    self.update_surrounding_wires(&building);
                }
                SimEvent::BuildingRemoved { id, building } => {
                    self.factory.on_removed(id, &building, &self.buildings);
                    self.wiring.on_removed(id, &building);
                    self.update_surrounding_belts(&building);
                    self.update_surrounding_wires(&building);
                }
                _ => {}
            }
            i += 1;
        }
        result
    }

    /// Stockage posé sur `tile`.
    pub(crate) fn storage_at(&self, tile: TilePos) -> Result<(BuildingId, Storage), CommandError> {
        self.buildings
            .at(tile)
            .and_then(|id| Some((id, *self.factory.storage(id)?)))
            .ok_or(CommandError::NotAStorage)
    }

    /// Remplace le contenu du stockage posé sur `tile` et signale celui d'avant.
    pub(crate) fn replace_storage(
        &mut self,
        tile: TilePos,
        storage: Storage,
    ) -> Result<(), CommandError> {
        let (id, previous) = self.storage_at(tile)?;
        let origin = self.buildings.get(id).map_or(tile, |b| b.origin);
        self.journaled(
            || Action::ReplaceStorage(tile, storage),
            |world| {
                world.factory.set_storage(id, storage);
                world.events.push(SimEvent::StorageSet {
                    tile: origin,
                    previous,
                });
            },
        );
        Ok(())
    }

    /// Remplit un stockage de l'item qu'il contient déjà, sinon de `item`.
    fn fill_storage(&mut self, tile: TilePos, item: Option<Item>) -> Result<(), CommandError> {
        let (_, storage) = self.storage_at(tile)?;
        let item = storage.item.or(item).ok_or(CommandError::NothingToStore)?;
        self.replace_storage(
            tile,
            Storage {
                item: Some(item),
                count: STORAGE_CAPACITY,
            },
        )
    }

    /// `BeltSystem.updateSurroundingBeltPlacement` : réoriente les convoyeurs autour
    /// d'un bâtiment posé ou supprimé, puis prévient leurs chemins.
    fn update_surrounding_belts(&mut self, building: &Building) {
        let (min, (w, h)) = building.bounds();
        let mut touched = Vec::new();
        for x in min.x - 1..=min.x + w {
            for y in min.y - 1..=min.y + h {
                if (min.x..min.x + w).contains(&x) && (min.y..min.y + h).contains(&y) {
                    continue;
                }
                let tile = TilePos::new(x, y);
                let Some((id, belt)) = self.buildings.building_at(tile) else {
                    continue;
                };
                if belt.kind != BuildingKind::Belt {
                    continue;
                }
                let belt = *belt;
                let (rotation, variant) = self.buildings.optimal_belt(tile, belt.original_rotation);
                if rotation != belt.rotation || variant != belt.rotation_variant {
                    self.orient_belt(id, rotation, variant);
                }
                touched.push(id);
            }
        }
        self.factory.notify_paths_of(&touched, &self.buildings);
    }

    /// Réoriente un convoyeur et l'insère dans le chemin qui lui correspond.
    fn orient_belt(&mut self, id: BuildingId, rotation: Rotation, variant: u8) {
        let original = self.factory.detach_belt(id, &self.buildings);
        self.buildings
            .set_orientation(id, rotation, variant, &mut self.events);
        self.factory.reattach_belt(id, original, &self.buildings);
    }

    /// Redonne à un bâtiment en place l'orientation et le réglage de `state`
    /// (annulation) ; seuls les convoyeurs et les câbles changent d'orientation.
    pub(crate) fn restore_state(&mut self, id: BuildingId, state: &Building) {
        let Some(&current) = self.buildings.get(id) else {
            return;
        };
        self.journaled(
            || Action::RestoreState(id, *state),
            |world| world.run_restore(id, &current, state),
        );
    }

    /// Fait le travail de [`Self::restore_state`].
    fn run_restore(&mut self, id: BuildingId, current: &Building, state: &Building) {
        if current.config != state.config {
            let _ = self.apply(SimCommand::Configure {
                tile: current.origin,
                layer: current.kind.layer(),
                config: state.config,
            });
        }
        if (current.rotation, current.rotation_variant) == (state.rotation, state.rotation_variant)
        {
            return;
        }
        match current.kind {
            BuildingKind::Belt => {
                self.orient_belt(id, state.rotation, state.rotation_variant);
                self.factory.notify_paths_of(&[id], &self.buildings);
            }
            BuildingKind::Wire => self.buildings.set_orientation(
                id,
                state.rotation,
                state.rotation_variant,
                &mut self.events,
            ),
            _ => {}
        }
    }

    /// `WireSystem.updateSurroundingWirePlacement` : redonne leur forme aux câbles du
    /// bâtiment posé ou supprimé et de ses voisins.
    fn update_surrounding_wires(&mut self, building: &Building) {
        let relevant = matches!(building.kind, BuildingKind::Wire | BuildingKind::WireTunnel)
            || !building.world_pins().is_empty();
        if !relevant {
            return;
        }
        let (min, (w, h)) = building.bounds();
        for x in min.x - 1..=min.x + w {
            for y in min.y - 1..=min.y + h {
                let tile = TilePos::new(x, y);
                let Some((id, wire)) = self.buildings.building_at_layer(tile, Layer::Wires) else {
                    continue;
                };
                if wire.kind != BuildingKind::Wire {
                    continue;
                }
                let wire = *wire;
                let (rotation, shape) = self.buildings.optimal_wire(tile, wire.variant);
                if rotation != wire.rotation || shape != wire.rotation_variant {
                    self.buildings
                        .set_orientation(id, rotation, shape, &mut self.events);
                }
            }
        }
    }

    /// Vide les items de ces bâtiments (`HUDMassSelector.clearBelts`).
    pub fn clear_items(&mut self, ids: &[BuildingId]) {
        self.journaled(
            || Action::ClearItems(ids.to_vec()),
            |world| {
                for &id in ids {
                    world.factory.clear_items(id);
                }
            },
        );
    }

    /// Dépose un item au début du chemin du convoyeur posé sur `tile`.
    pub fn inject_item(&mut self, tile: TilePos, item: shapez_core::Item) -> bool {
        self.journaled(
            || Action::InjectItem(tile, item),
            |world| match world.buildings.at(tile) {
                Some(id) => world.factory.inject(id, item, &world.hub.upgrades()),
                None => false,
            },
        )
    }

    /// Signale chaque bâtiment existant par un `BuildingPlaced`, pour que les vues
    /// d'un monde chargé se construisent comme pendant le jeu.
    pub fn announce_buildings(&mut self) {
        for (id, building) in self.buildings.iter() {
            self.events.push(SimEvent::BuildingPlaced {
                id,
                building: *building,
            });
        }
    }

    /// Événements produits depuis le dernier appel, dans l'ordre.
    pub fn drain_events(&mut self) -> std::vec::Drain<'_, SimEvent> {
        self.events.drain(..)
    }

    /// Numéro du tick courant (0 au démarrage).
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Date de jeu en unités de [`units::SECOND`].
    pub fn time(&self) -> u64 {
        self.time
    }

    /// Fixe la date de jeu (import d'une sauvegarde) ; le compteur de ticks suit.
    pub fn restore_time(&mut self, time: u64) {
        self.tick = time / TICK;
        self.time = self.tick * TICK;
    }

    /// Copie du monde pour [`history`], sans ce qu'un retour en arrière garde du présent :
    /// cache de la carte, formes connues et marques.
    pub(crate) fn keyframe(&mut self) -> Self {
        let map = self.map.take_cache();
        let registry = std::mem::take(&mut self.registry);
        let marks = std::mem::take(&mut self.marks);
        let events = std::mem::take(&mut self.events);
        let journal = self.journal.take();
        let copy = self.clone();
        self.map.restore_cache(map);
        self.registry = registry;
        self.marks = marks;
        self.events = events;
        self.journal = journal;
        copy
    }

    /// Échange avec `other` la liste des formes connues et le cache de la carte. Un monde du
    /// passé les emprunte au présent pour avancer : les formes y gardent leur numéro.
    pub(crate) fn swap_shared(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.registry, &mut other.registry);
        self.map.swap_cache(&mut other.map);
    }

    /// Remplace le monde par `past`, l'un de ses états passés, et signale les bâtiments qui
    /// diffèrent. Les marques, les formes connues et le cache de la carte sont ceux du
    /// présent, pour que les images déjà dessinées restent valables.
    pub(crate) fn return_to(&mut self, mut past: Self) {
        past.swap_shared(self);
        past.marks = std::mem::take(&mut self.marks);
        past.journal = self.journal.take();
        past.events = std::mem::take(&mut self.events);
        for (id, &building) in self.buildings.iter() {
            match past.buildings.get(id) {
                Some(&old) if old == building => {}
                Some(&old)
                    if (old.kind, old.variant) == (building.kind, building.variant)
                        && old.origin == building.origin =>
                {
                    past.events.push(SimEvent::BuildingChanged {
                        id,
                        building: old,
                        previous: building,
                    });
                }
                _ => past.events.push(SimEvent::BuildingRemoved { id, building }),
            }
        }
        for (id, &building) in past.buildings.iter() {
            let kept = self.buildings.get(id).is_some_and(|b| {
                (b.kind, b.variant, b.origin) == (building.kind, building.variant, building.origin)
            });
            if !kept {
                past.events.push(SimEvent::BuildingPlaced { id, building });
            }
        }
        *self = past;
    }

    /// Désactive tous les raccourcis de calcul (chemins dormants, cibles d'éjection,
    /// portes logiques et pins des stockages en cache) : ce monde refait chaque tick en entier, comme le JS. Sert
    /// de référence aux tests qui vérifient que les raccourcis ne changent rien.
    pub fn disable_shortcuts(&mut self) {
        self.factory.disable_dormancy();
        self.factory.disable_target_cache();
        self.factory.disable_pin_cache();
        self.wiring.disable_gate_cache();
    }

    /// Fait avancer le monde d'un tick.
    pub fn tick(&mut self) {
        let upgrades = self.hub.upgrades();
        let mut ctx = TickContext {
            buildings: &self.buildings,
            map: &mut self.map,
            registry: &mut self.registry,
            hub: &mut self.hub,
            wiring: &mut self.wiring,
            upgrades,
            now: self.time,
            events: &mut self.events,
        };
        self.factory.tick(&mut ctx);
        let hub_goal = Item::Shape(self.hub.goal().shape);
        self.wiring
            .tick(&self.buildings, &mut self.registry, hub_goal);
        self.factory
            .update_readers(&self.buildings, &mut self.wiring, self.time);
        self.time += TICK;
        self.tick += 1;
        self.hub.update_analytics(self.time);
    }

    /// Fait avancer le monde de `n` ticks (vitesse ×N).
    pub fn advance(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_game_places_the_hub_and_reports_it() {
        let mut world = SimWorld::new_game(1);
        assert!(world.buildings.at(TilePos::new(1, 1)).is_some());
        assert!(world.buildings.at(TilePos::new(2, 2)).is_none());
        let events: Vec<_> = world.drain_events().collect();
        assert!(matches!(events[..], [SimEvent::BuildingPlaced { .. }]));
        assert_eq!(world.drain_events().count(), 0);
    }

    #[test]
    fn commands_place_and_remove() {
        let mut world = SimWorld::new(0);
        let p = Placement::new(
            building::BuildingKind::Miner,
            TilePos::new(5, 5),
            Rotation::R90,
        );
        let id = world.apply(SimCommand::Place(p)).unwrap().unwrap();
        assert_eq!(world.buildings.at(TilePos::new(5, 5)), Some(id));
        world
            .apply(SimCommand::Remove {
                tile: TilePos::new(5, 5),
                layer: Layer::Regular,
            })
            .unwrap();
        assert_eq!(world.buildings.len(), 0);
        assert_eq!(world.drain_events().count(), 2);
    }

    #[test]
    fn creative_commands_are_refused_in_survival() {
        let tile = TilePos::new(5, 5);
        let commands = [
            SimCommand::SetLevel(5),
            SimCommand::SetUpgradeLevel {
                kind: upgrades::UpgradeKind::Belt,
                level: 3,
            },
            SimCommand::Place(Placement::new(
                BuildingKind::ItemProducer,
                tile,
                Rotation::R0,
            )),
            SimCommand::FillStorage { tile, item: None },
            SimCommand::ClearStorage { tile },
        ];
        let mut world = SimWorld::new_game(1);
        for command in commands {
            assert_eq!(world.apply(command), Err(CommandError::CreativeOnly));
        }
        assert_eq!(world.hub.level, 1);

        let mut world = SimWorld::new_game_with(GameOptions::creative(1));
        for command in &commands[..3] {
            world.apply(*command).unwrap();
        }
        assert_eq!(world.hub.level, 5);
        assert_eq!(world.hub.upgrade_level(upgrades::UpgradeKind::Belt), 3);
    }

    #[test]
    fn levels_go_up_and_down() {
        use hub_goals::Reward;
        let mut world = SimWorld::new_game_with(GameOptions::creative(1));
        world.apply(SimCommand::SetLevel(3)).unwrap();
        assert!(world.hub.is_reward_unlocked(Reward::CutterAndTrash));
        assert_eq!(
            world.registry.get(world.hub.goal().shape).short_key(),
            "RuRuRuRu"
        );
        world.apply(SimCommand::SetLevel(0)).unwrap();
        assert_eq!(world.hub.level, 1);
        assert!(!world.hub.is_reward_unlocked(Reward::CutterAndTrash));
    }

    #[test]
    fn storages_fill_and_clear() {
        let mut world = SimWorld::new_game_with(GameOptions::creative(1));
        let tile = TilePos::new(6, 6);
        let id = world
            .apply(SimCommand::Place(Placement::new(
                BuildingKind::Storage,
                tile,
                Rotation::R0,
            )))
            .unwrap()
            .unwrap();
        let red = Some(Item::Color(shapez_core::Color::Red));
        let blue = Some(Item::Color(shapez_core::Color::Blue));
        let fill = |item| SimCommand::FillStorage { tile, item };
        assert_eq!(world.apply(fill(None)), Err(CommandError::NothingToStore));
        world.apply(fill(red)).unwrap();
        let full = Storage {
            item: red,
            count: STORAGE_CAPACITY,
        };
        assert_eq!(world.factory.storage(id), Some(&full));
        // Un stockage entamé garde son item.
        world.advance(60);
        world.apply(fill(blue)).unwrap();
        assert_eq!(world.factory.storage(id), Some(&full));
        world.apply(SimCommand::ClearStorage { tile }).unwrap();
        assert_eq!(world.factory.storage(id), Some(&Storage::default()));
        assert_eq!(
            world.apply(SimCommand::ClearStorage {
                tile: TilePos::new(0, 0)
            }),
            Err(CommandError::NotAStorage)
        );
    }

    #[test]
    fn advances_by_whole_ticks() {
        let mut world = SimWorld::new(0);
        world.advance(TICKS_PER_SECOND);
        assert_eq!(world.tick_count(), 60);
    }

    /// Au dernier palier, une usine tourne encore (vitesses bien au-delà d'une tuile par
    /// tick).
    #[test]
    fn factories_run_at_the_highest_upgrades() {
        let mut world = SimWorld::with_options(GameOptions::creative(1));
        stress::add_factory(&mut world, TilePos::new(20, 20), 200);
        for kind in upgrades::UpgradeKind::ALL {
            let level = upgrades::TIER_COUNT;
            world
                .apply(SimCommand::SetUpgradeLevel { kind, level })
                .expect("mode créatif");
        }
        world.advance(600);
        assert_eq!(world.tick_count(), 600);
    }
}
