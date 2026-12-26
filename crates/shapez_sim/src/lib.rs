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
pub mod editing;
pub mod factory;
pub mod freeplay;
pub mod hub_goals;
pub mod map;
pub mod marks;
pub mod placement;
pub mod stress;
pub mod units;
pub mod unlocks;
pub mod upgrades;
pub mod wires;

use building::{Building, BuildingKind, Layer};
use factory::{Factory, TickContext};
use hub_goals::HubGoals;
use placement::{BuildingId, Buildings, CommandError, Placement, SimCommand, SimEvent};
use shapez_core::{Item, Rotation, ShapeRegistry, TilePos};
use units::TICK;

/// Fréquence fixe de la simulation.
pub const TICKS_PER_SECOND: u32 = 60;

/// État complet de la simulation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SimWorld {
    tick: u64,
    /// Date de jeu (`root.time.now()`), en unités de [`units::SECOND`].
    time: u64,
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
}

impl Default for SimWorld {
    fn default() -> Self {
        Self::new(0)
    }
}

impl SimWorld {
    /// Nouveau monde ; la graine est un entier comme `map.seed` dans le JS.
    pub fn new(seed: u32) -> Self {
        let mut registry = ShapeRegistry::new();
        let hub = HubGoals::new(seed, &mut registry);
        Self {
            tick: 0,
            time: 0,
            map: map::Map::new(seed),
            buildings: Buildings::default(),
            factory: Factory::default(),
            registry,
            hub,
            marks: marks::Marks::default(),
            wiring: wires::Wiring::default(),
            events: Vec::new(),
        }
    }

    /// Nouvelle partie : le hub 4×4 est posé en (-2, -2) comme dans `core.js`.
    pub fn new_game(seed: u32) -> Self {
        let mut world = Self::new(seed);
        let hub = Placement::new(BuildingKind::Hub, TilePos::new(-2, -2), Rotation::R0);
        world
            .apply(SimCommand::Place(hub))
            .expect("la carte est vide");
        world
    }

    /// Applique une commande du joueur. Toute mutation du monde passe par ici.
    pub fn apply(&mut self, command: SimCommand) -> Result<Option<BuildingId>, CommandError> {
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
        for &id in ids {
            self.factory.clear_items(id);
        }
    }

    /// Dépose un item au début du chemin du convoyeur posé sur `tile`.
    pub fn inject_item(&mut self, tile: TilePos, item: shapez_core::Item) -> bool {
        match self.buildings.at(tile) {
            Some(id) => self.factory.inject(id, item, &self.hub.upgrades()),
            None => false,
        }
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
    fn advances_by_whole_ticks() {
        let mut world = SimWorld::new(0);
        world.advance(TICKS_PER_SECOND);
        assert_eq!(world.tick_count(), 60);
    }
}
