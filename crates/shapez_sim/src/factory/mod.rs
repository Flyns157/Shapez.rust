//! Logistique et traitement des items : chemins de convoyeurs, éjecteurs, extracteurs,
//! tunnels, stockages, processeurs, filtres et hub (port des systèmes `belt`,
//! `itemEjector`, `miner`, `undergroundBelt`, `storage`, `itemProcessor`, `filter` et
//! `beltReader` du JS).
//!
//! Chaque type de composant vit dans sa propre table compacte indexée par
//! [`BuildingId`] (plan, §3.3, et `table`). Les systèmes tournent dans l'ordre du `GameSystemManager` du JS :
//! convoyeurs → tunnels → extracteurs → stockages → processeurs → filtres → éjecteurs.
//! Les lecteurs de convoyeur publient leurs valeurs après la couche wires
//! ([`Factory::update_readers`]).
//!
//! Les convoyeurs et tunnels, les extracteurs et les processeurs ont chacun leur
//! sous-module ; ce fichier garde les autres composants, le cycle de vie des bâtiments,
//! l'ordre des systèmes et la lecture pour le rendu.

mod belts;
mod miners;
mod processors;
mod table;

use std::collections::VecDeque;

use shapez_core::{Direction, Item, ShapeRegistry, TilePos};
use slotmap::{SecondaryMap, SlotMap};

use crate::{
    belt_path::{BeltPath, BeltPathId},
    building::{Building, BuildingKind, SlotFilter, Variant, tunnel_variant},
    hub_goals::HubGoals,
    map::Map,
    placement::{BuildingId, Buildings, SimEvent},
    units::{SECOND, TICK, TILE, Upgrades},
    wires::Wiring,
};

use self::{
    belts::belt_accepting, belts::push_path_items, miners::ChainCache, processors::processor_for,
    table::BuildingTable,
};
pub use self::{miners::Miner, processors::Processor};

/// `MAX_QUEUED_CHARGES`.
const MAX_QUEUED_CHARGES: usize = 2;
/// `chainBufferSize` des extracteurs chaînables.
const CHAIN_BUFFER_SIZE: usize = 6;
/// `StorageComponent.maximumStorage`.
pub const STORAGE_CAPACITY: u32 = 5000;
/// `MAX_ITEMS_IN_QUEUE` du filtre.
const FILTER_QUEUE: usize = 2;
/// `readerAnalyzeIntervalSeconds`.
const READER_WINDOW: u64 = 10 * SECOND;
/// Durée sur laquelle [`Utilization`] mesure l'activité d'une machine.
pub const UTILIZATION_WINDOW: u64 = 2 * SECOND;

/// Utilisation d'une machine : part du temps passé à travailler (une charge en cours
/// de traitement, une extraction en cours) sur les [`UTILIZATION_WINDOW`] dernières
/// unités de temps. Une machine qui attend ses entrées, ou dont la sortie est
/// bloquée, ne travaille pas. Absent du jeu d'origine (repris d'un mod), sans effet
/// sur la simulation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Utilization {
    busy: u64,
    elapsed: u64,
    percent: u8,
}

impl Utilization {
    /// Note un tick, dont `busy` unités de temps de travail (au plus [`TICK`]).
    pub(crate) fn record(&mut self, busy: u64) {
        self.busy += busy.min(TICK);
        self.elapsed += TICK;
        if self.elapsed >= UTILIZATION_WINDOW {
            self.percent = ((self.busy * 100 + self.elapsed / 2) / self.elapsed).min(100) as u8;
            self.busy = 0;
            self.elapsed = 0;
        }
    }

    /// Pourcentage mesuré sur la dernière fenêtre complète, de 0 à 100.
    pub fn percent(&self) -> u8 {
        self.percent
    }
}

/// Où un slot d'éjection livre ses items (cache recalculé quand le voisinage change).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum EjectTarget {
    #[default]
    None,
    Belt(BuildingId),
    Slot {
        building: BuildingId,
        slot: u8,
        filter: SlotFilter,
    },
}

/// Slot d'éjection en coordonnées monde (`ItemEjectorSlot`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EjectSlot {
    pub pos: TilePos,
    pub to: Direction,
    pub item: Option<Item>,
    /// Progression de 0 à [`TILE`] (1.0 dans le JS).
    pub progress: u32,
    pub target: EjectTarget,
    /// Dernier item éjecté par ce slot (`lastItem`), pour l'infobulle de forme. Comme
    /// dans le JS, il n'est pas sauvegardé et ne joue aucun rôle dans la simulation.
    #[serde(skip)]
    pub last_item: Option<Item>,
}

/// `ItemEjectorComponent`.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(from = "EjectorData")]
pub struct Ejector {
    pub slots: Vec<EjectSlot>,
    /// Nombre de slots occupés, pour savoir sans les lire s'il y a quelque chose à faire.
    #[serde(skip)]
    occupied: usize,
}

/// Forme sauvegardée de [`Ejector`].
#[derive(serde::Deserialize)]
struct EjectorData {
    slots: Vec<EjectSlot>,
}

impl From<EjectorData> for Ejector {
    fn from(EjectorData { slots }: EjectorData) -> Self {
        Self {
            occupied: slots.iter().filter(|slot| slot.item.is_some()).count(),
            slots,
        }
    }
}

impl Ejector {
    fn is_empty(&self) -> bool {
        self.occupied == 0
    }

    fn is_full(&self) -> bool {
        self.occupied == self.slots.len()
    }

    /// Vide tous les slots, sans oublier leur cible.
    fn clear(&mut self) {
        self.occupied = 0;
        for slot in &mut self.slots {
            slot.item = None;
            slot.last_item = None;
            slot.progress = 0;
        }
    }

    fn can_eject(&self, slot: usize) -> bool {
        self.slots[slot].item.is_none()
    }

    fn first_free_slot(&self) -> Option<usize> {
        if self.is_full() {
            return None;
        }
        (0..self.slots.len()).find(|&i| self.can_eject(i))
    }

    fn try_eject(&mut self, slot: usize, item: Item) -> bool {
        if !self.can_eject(slot) {
            return false;
        }
        self.occupied += 1;
        self.slots[slot].item = Some(item);
        self.slots[slot].last_item = Some(item);
        self.slots[slot].progress = 0;
        true
    }
}

/// `UndergroundBeltComponent`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tunnel {
    sender: bool,
    tier2: bool,
    /// `(item, date d'arrivée)` côté récepteur, `(item, 0)` côté émetteur.
    pending: VecDeque<(Item, u64)>,
    /// `None` = à recalculer ; `Some(None)` = pas de récepteur.
    link: Option<Option<(BuildingId, u32)>>,
}

impl Tunnel {
    fn try_accept_external(&mut self, item: Item) -> bool {
        if !self.sender || !self.pending.is_empty() {
            return false;
        }
        self.pending.push_back((item, 0));
        true
    }

    fn try_accept_tunneled(&mut self, item: Item, distance: u32, arrival: u64) -> bool {
        if self.sender {
            return false;
        }
        // `pending.length >= (2 + distance) / itemSpacing`
        if self.pending.len() as u64 * 63 >= (2 + u64::from(distance)) * 100 {
            return false;
        }
        self.pending.push_back((item, arrival));
        true
    }
}

/// `StorageComponent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Storage {
    pub item: Option<Item>,
    pub count: u32,
}

impl Storage {
    pub fn is_full(&self) -> bool {
        self.count >= STORAGE_CAPACITY
    }

    /// `canAcceptItem` : un seul type d'item à la fois (les booléens sont refusés une
    /// fois le stockage entamé).
    fn can_accept(&self, item: Item) -> bool {
        if self.is_full() {
            return false;
        }
        match self.item {
            None => true,
            _ if self.count == 0 => true,
            Some(Item::Bool(_)) => false,
            Some(stored) => stored == item,
        }
    }
}

/// Stockage et ses dernières valeurs envoyées à la couche wires. Sauvegardé comme un
/// simple [`Storage`].
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
struct StorageState {
    storage: Storage,
    /// Item et « plein » déjà écrits sur les pins ; `None` avant la première écriture,
    /// y compris après un chargement.
    #[serde(skip)]
    sent: Option<(Option<Item>, bool)>,
}

/// Item en transit dans un filtre (`progress` de 0 à [`TILE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Pending {
    item: Item,
    progress: u32,
}

/// `FilterComponent` : items qui passent (slot 0, en haut) ou sont rejetés (slot 1,
/// à droite).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Filter {
    lists: [Vec<Pending>; 2],
}

/// `BeltReaderComponent`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reader {
    pub last_item: Option<Item>,
    /// Dates de passage des items des dix dernières secondes.
    times: VecDeque<u64>,
}

impl Reader {
    /// Débit en items par seconde (`lastThroughput`, pour l'affichage).
    #[expect(
        clippy::float_arithmetic,
        reason = "débit affiché seulement, jamais relu par la simulation"
    )]
    pub fn throughput(&self) -> f32 {
        if self.times.len() < 2 {
            return 0.0;
        }
        let span = self.times.back().unwrap() - self.times.front().unwrap();
        let average = span as f32 / (self.times.len() - 1) as f32 / SECOND as f32;
        (1.0 / average).min(2.0 * 23.9)
    }
}

/// `ItemProducerComponent`, sans état. Les accolades comptent : une structure unité se
/// sauvegarderait en `null`, que la table relirait comme une place vide.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Producer {}

/// Bâtiments qui reçoivent des items depuis un convoyeur ou un éjecteur.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Receivers {
    processors: BuildingTable<Processor>,
    tunnels: BuildingTable<Tunnel>,
    #[serde(default)]
    storages: BuildingTable<StorageState>,
    #[serde(default)]
    filters: BuildingTable<Filter>,
}

impl Receivers {
    fn sort(&mut self) {
        self.processors.sort();
        self.tunnels.sort();
        self.storages.sort();
        self.filters.sort();
    }

    fn accepts_items(&self, id: BuildingId) -> bool {
        self.processors.contains_key(id)
            || self.tunnels.contains_key(id)
            || self.storages.contains_key(id)
            || self.filters.contains_key(id)
    }

    /// `tryPassOverItem` / `computePassOverFunctionWithoutBelts`.
    fn try_take(&mut self, id: BuildingId, slot: usize, item: Item, wiring: &Wiring) -> bool {
        if let Some(p) = self.processors.get_mut(id) {
            return p.check_requirements(id, slot, wiring) && p.try_take(item, slot);
        }
        if let Some(t) = self.tunnels.get_mut(id) {
            return t.try_accept_external(item);
        }
        if let Some(StorageState { storage: s, .. }) = self.storages.get_mut(id) {
            if !s.can_accept(item) {
                return false;
            }
            s.item = Some(item);
            s.count += 1;
            return true;
        }
        if let Some(f) = self.filters.get_mut(id) {
            // `FilterSystem.tryAcceptItem` : sans signal, le filtre refuse tout.
            let Some(value) = wiring.input_value(id, 0) else {
                return false;
            };
            let list = if value == Item::Bool(true) || value == item {
                &mut f.lists[0]
            } else {
                &mut f.lists[1]
            };
            if list.len() >= FILTER_QUEUE {
                return false;
            }
            list.push(Pending { item, progress: 0 });
            return true;
        }
        false
    }
}

fn filter_accepts(filter: SlotFilter, item: Item) -> bool {
    match filter {
        SlotFilter::Any => true,
        SlotFilter::Shape => matches!(item, Item::Shape(_)),
        SlotFilter::Color => matches!(item, Item::Color(_)),
    }
}

/// Ressources partagées par les systèmes pendant un tick.
#[derive(Debug)]
pub struct TickContext<'a> {
    pub buildings: &'a Buildings,
    pub map: &'a mut Map,
    pub registry: &'a mut ShapeRegistry,
    pub hub: &'a mut HubGoals,
    /// Couche wires : signaux lus par les filtres et le peintre quadruple, pins écrits
    /// par les stockages.
    pub wiring: &'a mut Wiring,
    pub upgrades: Upgrades,
    /// Date du tick (`root.time.now()`), en unités de [`crate::units::SECOND`].
    pub now: u64,
    pub events: &'a mut Vec<SimEvent>,
}

/// Item affiché à l'écran : centre en coordonnées tuiles (flottantes, rendu seulement).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisibleItem {
    pub x: f32,
    pub y: f32,
    pub item: Item,
    /// Identité de l'item d'un tick à l'autre, pour interpoler son affichage.
    pub key: ItemKey,
}

/// Identité d'un item affiché : la même clé à deux ticks voisins désigne le même item
/// tant qu'il reste au même endroit logique (même chemin, même slot d'éjection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemKey {
    /// Item d'un chemin de convoyeurs, avec son rang ([`BeltPath::item_ordinals`]).
    Belt(BeltPathId, u64),
    /// Item en sortie du slot `slot` d'un bâtiment, poussé vers `to`. Un slot reprend
    /// un nouvel item quand le précédent part : l'item d'un slot n'avance que vers `to`.
    Ejector {
        building: BuildingId,
        slot: u8,
        to: Direction,
    },
}

/// Éjecteurs dont la cible est à recalculer, comme le `StaleAreaDetector` du JS.
#[derive(Debug, Clone)]
enum StaleEjectors {
    /// Tous : après un chargement (`recomputeCacheFull`).
    All,
    /// Ceux qui touchent ces rectangles de tuiles (coins compris).
    Areas(Vec<(TilePos, TilePos)>),
}

impl Default for StaleEjectors {
    fn default() -> Self {
        Self::Areas(Vec::new())
    }
}

impl StaleEjectors {
    fn all() -> Self {
        Self::All
    }
}

/// État logistique de tous les bâtiments.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Factory {
    paths: SlotMap<BeltPathId, BeltPath>,
    /// Ordre de mise à jour des chemins (`BeltSystem.beltPaths`).
    path_order: Vec<BeltPathId>,
    belt_path: SecondaryMap<BuildingId, BeltPathId>,
    ejectors: BuildingTable<Ejector>,
    receivers: Receivers,
    miners: BuildingTable<Miner>,
    #[serde(default)]
    readers: BuildingTable<Reader>,
    /// Producteurs de formes, dans l'ordre de l'arène.
    #[serde(default)]
    producers: BuildingTable<Producer>,
    /// Il y a des cibles à recalculer : lesquelles, voir `stale_ejectors`.
    ejectors_dirty: bool,
    #[serde(skip, default = "StaleEjectors::all")]
    stale_ejectors: StaleEjectors,
    tunnels_dirty: bool,
    miners_dirty: bool,
    /// Désactive les chemins dormants, pour vérifier qu'ils ne changent rien.
    #[serde(skip)]
    no_dormancy: bool,
    /// Recalcule toutes les cibles à chaque tick, pour la même raison.
    #[serde(skip)]
    no_target_cache: bool,
    /// Réécrit les pins des stockages à chaque tick, pour la même raison.
    #[serde(skip)]
    no_pin_cache: bool,
}

impl Factory {
    // ------------------------------------------------------------------
    // Cycle de vie des bâtiments
    // ------------------------------------------------------------------

    /// Un bâtiment vient d'être posé (`entityAdded`).
    pub fn on_added(&mut self, id: BuildingId, buildings: &Buildings) {
        let b = buildings.get(id).copied().expect("bâtiment posé");
        if b.kind == BuildingKind::Belt {
            self.add_belt_to_paths(id, buildings);
        } else {
            let slots = b.world_slots();
            if !slots.ejectors.is_empty() {
                let ejector = Ejector::from(EjectorData {
                    slots: slots
                        .ejectors
                        .iter()
                        .map(|e| EjectSlot {
                            pos: e.pos,
                            to: e.to,
                            item: None,
                            progress: 0,
                            target: EjectTarget::None,
                            last_item: None,
                        })
                        .collect(),
                });
                self.ejectors.insert(id, ejector);
            }
            if let Some(p) = processor_for(&b) {
                self.receivers.processors.insert(id, p);
            }
            match b.kind {
                BuildingKind::Miner => {
                    let chainable = b.variant == Variant::Chainable;
                    self.miners.insert(
                        id,
                        Miner {
                            chainable,
                            last_mining_time: 0,
                            chain_buffer: VecDeque::new(),
                            mined: None,
                            chain: ChainCache::Unknown,
                            utilization: Utilization::default(),
                        },
                    );
                    self.miners_dirty |= chainable;
                }
                BuildingKind::UndergroundBelt => {
                    self.receivers.tunnels.insert(
                        id,
                        Tunnel {
                            sender: b.rotation_variant == tunnel_variant::SENDER,
                            tier2: b.variant == Variant::Tier2,
                            pending: VecDeque::new(),
                            link: None,
                        },
                    );
                    self.tunnels_dirty = true;
                }
                BuildingKind::Storage => {
                    self.receivers.storages.insert(id, StorageState::default());
                }
                BuildingKind::Filter => {
                    self.receivers.filters.insert(id, Filter::default());
                }
                BuildingKind::Reader => {
                    self.readers.insert(id, Reader::default());
                }
                BuildingKind::ItemProducer => {
                    self.producers.insert(id, Producer {});
                }
                _ => {}
            }
        }
        self.mark_ejectors_stale(&b);
    }

    /// Un bâtiment vient d'être retiré de la carte (`entityDestroyed`).
    pub fn on_removed(&mut self, id: BuildingId, building: &Building, buildings: &Buildings) {
        if building.kind == BuildingKind::Belt {
            self.delete_belt_from_path(id, buildings);
        }
        self.ejectors.remove(id);
        self.receivers.processors.remove(id);
        self.receivers.storages.remove(id);
        self.receivers.filters.remove(id);
        self.readers.remove(id);
        self.producers.remove(id);
        if let Some(m) = self.miners.remove(id) {
            self.miners_dirty |= m.chainable;
        }
        if self.receivers.tunnels.remove(id).is_some() {
            self.tunnels_dirty = true;
        }
        self.mark_ejectors_stale(building);
    }

    /// Vide les items d'un bâtiment (`Component.clear` de chaque composant, touche B) :
    /// chemin du convoyeur, slots de sortie, entrées et charges d'un processeur, tampons
    /// d'extracteur, de tunnel, de filtre et de lecteur. Comme dans le JS, le stockage
    /// garde son contenu.
    pub fn clear_items(&mut self, id: BuildingId) {
        if let Some(&p) = self.belt_path.get(id) {
            self.paths[p].clear_items();
        }
        if let Some(ejector) = self.ejectors.get_mut(id) {
            ejector.clear();
        }
        if let Some(p) = self.receivers.processors.get_mut(id) {
            p.inputs.iter_mut().for_each(|i| *i = None);
            p.input_count = 0;
            p.charges.clear();
            p.bonus_time = 0;
            p.queued.clear();
            p.next_output_slot = 0;
            p.wake_waiting_paths(&mut self.paths);
        }
        if let Some(m) = self.miners.get_mut(id) {
            m.chain_buffer.clear();
        }
        if let Some(t) = self.receivers.tunnels.get_mut(id) {
            t.pending.clear();
        }
        if let Some(f) = self.receivers.filters.get_mut(id) {
            f.lists = Default::default();
        }
        if let Some(r) = self.readers.get_mut(id) {
            *r = Reader::default();
        }
    }

    /// Le voisinage de ces convoyeurs a changé (`onSurroundingsChanged`).
    pub fn notify_paths_of(&mut self, belts: &[BuildingId], buildings: &Buildings) {
        let mut seen = Vec::new();
        for &belt in belts {
            if let Some(&p) = self.belt_path.get(belt)
                && !seen.contains(&p)
            {
                seen.push(p);
            }
        }
        for p in seen {
            self.path_changed(p, buildings);
        }
    }

    /// Première moitié d'une réorientation de convoyeur : on le retire de son chemin
    /// (avec son ancienne forme) et on renvoie ce chemin.
    pub fn detach_belt(&mut self, id: BuildingId, buildings: &Buildings) -> Option<BeltPathId> {
        let original = self.belt_path.get(id).copied();
        self.delete_belt_from_path(id, buildings);
        original
    }

    /// Seconde moitié : le convoyeur a sa nouvelle forme, on le remet dans les chemins.
    pub fn reattach_belt(
        &mut self,
        id: BuildingId,
        original: Option<BeltPathId>,
        buildings: &Buildings,
    ) {
        if let Some(p) = original
            && self.paths.contains_key(p)
        {
            self.path_changed(p, buildings);
        }
        self.add_belt_to_paths(id, buildings);
        if let Some(belt) = buildings.get(id) {
            self.mark_ejectors_stale(belt);
        }
    }

    // ------------------------------------------------------------------
    // Caches de voisinage
    // ------------------------------------------------------------------

    /// Ce bâtiment vient de changer : ses éjecteurs et ceux d'à côté sont à recalculer
    /// (`recomputeOnComponentsChanged`, avec une tuile de marge).
    fn mark_ejectors_stale(&mut self, building: &Building) {
        self.ejectors_dirty = true;
        if let StaleEjectors::Areas(areas) = &mut self.stale_ejectors {
            let (min, (w, h)) = building.bounds();
            areas.push((
                TilePos::new(min.x - 1, min.y - 1),
                TilePos::new(min.x + w, min.y + h),
            ));
        }
    }

    /// Recalcule les cibles des éjecteurs signalés par [`Self::mark_ejectors_stale`], ou
    /// de tous après un chargement.
    fn recompute_ejector_targets(&mut self, buildings: &Buildings) {
        let mut ids: Vec<BuildingId> = match std::mem::take(&mut self.stale_ejectors) {
            StaleEjectors::Areas(areas) if !self.no_target_cache => areas
                .into_iter()
                .flat_map(|(min, max)| {
                    (min.x..=max.x)
                        .flat_map(move |x| (min.y..=max.y).map(move |y| TilePos::new(x, y)))
                })
                .filter_map(|tile| buildings.at(tile))
                .collect(),
            _ => self.ejectors.keys().collect(),
        };
        ids.sort_unstable();
        ids.dedup();
        self.recompute_targets_of(&ids, buildings);
    }

    /// `ItemEjectorSystem.recomputeSingleEntityCache` pour ces bâtiments ; ceux qui
    /// n'éjectent rien sont ignorés.
    fn recompute_targets_of(&mut self, ids: &[BuildingId], buildings: &Buildings) {
        for &id in ids {
            let Some(ejector) = self.ejectors.get_mut(id) else {
                continue;
            };
            for slot in &mut ejector.slots {
                slot.target = EjectTarget::None;
                let tile = slot.pos.step(slot.to);
                let Some((tid, target)) = buildings.building_at(tile) else {
                    continue;
                };
                if target.kind == BuildingKind::Belt {
                    if belt_accepting(target) == slot.to {
                        slot.target = EjectTarget::Belt(tid);
                    }
                    continue;
                }
                if let Some((i, acc)) = target
                    .world_slots()
                    .acceptors
                    .into_iter()
                    .enumerate()
                    .find(|(_, a)| a.pos == tile && a.from == slot.to.inverted())
                {
                    slot.target = EjectTarget::Slot {
                        building: tid,
                        slot: i as u8,
                        filter: acc.filter,
                    };
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Tick
    // ------------------------------------------------------------------

    /// Met à jour tous les chemins à chaque tick, comme le JS : sert aux tests qui
    /// vérifient que les chemins dormants donnent exactement le même résultat.
    pub fn disable_dormancy(&mut self) {
        self.no_dormancy = true;
    }

    /// Recalcule toutes les cibles des éjecteurs à chaque tick : même usage que
    /// [`Self::disable_dormancy`].
    pub fn disable_target_cache(&mut self) {
        self.no_target_cache = true;
    }

    /// Réécrit les pins des stockages à chaque tick : même usage que
    /// [`Self::disable_dormancy`].
    pub fn disable_pin_cache(&mut self) {
        self.no_pin_cache = true;
    }

    /// Nombre de chemins endormis.
    pub fn asleep_paths(&self) -> usize {
        self.paths.values().filter(|p| p.is_asleep()).count()
    }

    /// Exécute un tick de logistique, dans l'ordre des systèmes du JS.
    pub fn tick(&mut self, ctx: &mut TickContext<'_>) {
        // L'ordre des bâtiments compte : les tables le retrouvent après une modification.
        self.ejectors.sort();
        self.receivers.sort();
        self.miners.sort();
        self.readers.sort();
        self.producers.sort();
        if std::mem::take(&mut self.ejectors_dirty) || self.no_target_cache {
            self.recompute_ejector_targets(ctx.buildings);
        }
        self.update_belts(ctx);
        self.update_tunnels(ctx);
        self.update_miners(ctx);
        self.update_storages(ctx);
        self.update_processors(ctx);
        self.update_filters(ctx);
        self.update_producers(ctx);
        self.update_ejectors(ctx);
    }

    /// `StorageSystem.update` : un item par tick vers le premier slot libre, puis les
    /// pins (item stocké, plein) s'ils ont changé.
    fn update_storages(&mut self, ctx: &mut TickContext<'_>) {
        for (id, StorageState { storage, sent }) in self.receivers.storages.iter_mut() {
            if let Some(item) = storage.item
                && storage.count > 0
                && let Some(ejector) = self.ejectors.get_mut(id)
                && let Some(slot) = ejector.first_free_slot()
                && ejector.try_eject(slot, item)
            {
                storage.count -= 1;
                if storage.count == 0 {
                    storage.item = None;
                }
            }
            let pins = (storage.item, storage.is_full());
            if (*sent != Some(pins) || self.no_pin_cache)
                && let Some(building) = ctx.buildings.get(id)
            {
                ctx.wiring.set_pin(id, building, 0, pins.0);
                ctx.wiring
                    .set_pin(id, building, 1, Some(Item::Bool(pins.1)));
                *sent = Some(pins);
            }
        }
    }

    /// `FilterSystem.update`, y compris son parcours qui retire toujours le premier
    /// item de la liste et saute le suivant après une éjection.
    fn update_filters(&mut self, ctx: &mut TickContext<'_>) {
        let step = ctx.upgrades.belt_speed_per_tick();
        let required = TILE - step;
        for (id, filter) in self.receivers.filters.iter_mut() {
            let Some(ejector) = self.ejectors.get_mut(id) else {
                continue;
            };
            for (slot, list) in filter.lists.iter_mut().enumerate() {
                let mut j = 0;
                while j < list.len() {
                    let pending = &mut list[j];
                    pending.progress = required.min(pending.progress + step);
                    if pending.progress >= required && ejector.try_eject(slot, pending.item) {
                        list.remove(0);
                    }
                    j += 1;
                }
            }
        }
    }

    /// `ItemProducerSystem.update` : chaque producteur éjecte la valeur de son réseau dès
    /// que sa sortie est libre.
    fn update_producers(&mut self, ctx: &TickContext<'_>) {
        for id in self.producers.keys() {
            if let Some(item) = ctx.wiring.input_value(id, 0)
                && let Some(ejector) = self.ejectors.get_mut(id)
            {
                ejector.try_eject(0, item);
            }
        }
    }

    /// `BeltReaderSystem.update`, après les portes logiques : pin 0 vrai si un item est
    /// passé dans la dernière seconde, pin 1 = dernier item.
    pub fn update_readers(&mut self, buildings: &Buildings, wiring: &mut Wiring, now: u64) {
        for (id, reader) in self.readers.iter_mut() {
            while reader
                .times
                .front()
                .is_some_and(|&t| t + READER_WINDOW < now)
            {
                reader.times.pop_front();
            }
            let Some(building) = buildings.get(id) else {
                continue;
            };
            let last = reader.times.back().copied().unwrap_or(0);
            wiring.set_pin(id, building, 0, Some(Item::Bool(last + SECOND > now)));
            wiring.set_pin(id, building, 1, reader.last_item);
        }
    }

    fn update_ejectors(&mut self, ctx: &mut TickContext<'_>) {
        let growth = ctx.upgrades.ejector_progress_per_tick();
        let speed = ctx.upgrades.belt_speed_per_tick();
        for (_, ejector) in self.ejectors.iter_mut() {
            if ejector.is_empty() {
                continue;
            }
            for slot in &mut ejector.slots {
                let Some(item) = slot.item else {
                    continue;
                };
                slot.progress = (slot.progress + growth).min(TILE);
                if slot.progress < TILE {
                    continue;
                }
                match slot.target {
                    EjectTarget::None => {}
                    EjectTarget::Belt(belt) => {
                        if let Some(&p) = self.belt_path.get(belt)
                            && self.paths[p].try_accept_item(item, speed)
                        {
                            ejector.occupied -= 1;
                            slot.item = None;
                        }
                    }
                    EjectTarget::Slot {
                        building,
                        slot: index,
                        filter,
                    } => {
                        if filter_accepts(filter, item)
                            && self.receivers.try_take(
                                building,
                                usize::from(index),
                                item,
                                ctx.wiring,
                            )
                        {
                            ejector.occupied -= 1;
                            slot.item = None;
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Lecture (rendu, tests)
    // ------------------------------------------------------------------

    /// Dépose un item au début du chemin du convoyeur (outil de test et de bac à sable).
    pub fn inject(&mut self, belt: BuildingId, item: Item, upgrades: &Upgrades) -> bool {
        let Some(&p) = self.belt_path.get(belt) else {
            return false;
        };
        self.paths[p].try_accept_item(item, upgrades.belt_speed_per_tick())
    }

    pub fn paths(&self) -> impl Iterator<Item = (BeltPathId, &BeltPath)> {
        self.path_order.iter().map(|&p| (p, &self.paths[p]))
    }

    pub fn path_of(&self, belt: BuildingId) -> Option<&BeltPath> {
        self.belt_path.get(belt).map(|&p| &self.paths[p])
    }

    pub fn ejector(&self, id: BuildingId) -> Option<&Ejector> {
        self.ejectors.get(id)
    }

    /// Dernier item éjecté par chaque slot de sortie d'un bâtiment qui transforme des
    /// items (`ItemProcessor` et `ItemEjector` dans le JS), dans l'ordre des slots, avec
    /// la tuile du slot ; vide pour les autres bâtiments (`HUDShapeTooltip`).
    pub fn last_ejected_items(&self, id: BuildingId) -> Vec<(TilePos, Item)> {
        if !self.receivers.processors.contains_key(id) {
            return Vec::new();
        }
        self.ejectors.get(id).map_or_else(Vec::new, |e| {
            e.slots
                .iter()
                .filter_map(|s| Some((s.pos, s.last_item?)))
                .collect()
        })
    }

    pub fn processor(&self, id: BuildingId) -> Option<&Processor> {
        self.receivers.processors.get(id)
    }

    /// Utilisation d'une machine (voir [`Utilization`]) : processeurs qui transforment
    /// ou répartissent des items, et extracteurs. `None` pour les autres bâtiments.
    pub fn utilization(&self, id: BuildingId) -> Option<Utilization> {
        if let Some(miner) = self.miners.get(id) {
            return Some(miner.utilization);
        }
        let p = self.receivers.processors.get(id)?;
        let tracked = !matches!(
            p.kind,
            crate::units::ProcessorKind::Hub
                | crate::units::ProcessorKind::Trash
                | crate::units::ProcessorKind::Reader
        );
        tracked.then_some(p.utilization)
    }

    pub fn storage(&self, id: BuildingId) -> Option<&Storage> {
        self.receivers.storages.get(id).map(|s| &s.storage)
    }

    /// Remplace le contenu d'un stockage (import d'une sauvegarde, mode créatif) ; `false` si `id`
    /// n'est pas un stockage.
    pub fn set_storage(&mut self, id: BuildingId, storage: Storage) -> bool {
        match self.receivers.storages.get_mut(id) {
            Some(s) => {
                s.storage = storage;
                true
            }
            None => false,
        }
    }

    pub fn reader(&self, id: BuildingId) -> Option<&Reader> {
        self.readers.get(id)
    }

    /// Nombre total d'items présents dans l'usine (convoyeurs, slots, tampons).
    pub fn item_count(&self) -> usize {
        let belts: usize = self.paths.values().map(BeltPath::len_items).sum();
        let ejectors: usize = self
            .ejectors
            .values()
            .flat_map(|e| &e.slots)
            .filter(|s| s.item.is_some())
            .count();
        let processors: usize = self
            .receivers
            .processors
            .values()
            .map(|p| p.input_count + p.queued.len() + p.charges.item_count())
            .sum();
        let tunnels: usize = self
            .receivers
            .tunnels
            .values()
            .map(|t| t.pending.len())
            .sum();
        let miners: usize = self.miners.values().map(|m| m.chain_buffer.len()).sum();
        let storages: usize = self
            .receivers
            .storages
            .values()
            .map(|s| s.storage.count as usize)
            .sum();
        let filters: usize = self
            .receivers
            .filters
            .values()
            .map(|f| f.lists[0].len() + f.lists[1].len())
            .sum();
        belts + ejectors + processors + tunnels + miners + storages + filters
    }

    /// Extracteurs qui ont déjà extrait, avec leur item (`MinerComponent.cachedMinedItem`).
    pub fn mined_items(&self) -> impl Iterator<Item = (BuildingId, Item)> + '_ {
        self.miners
            .iter()
            .filter_map(|(id, m)| Some((id, m.mined?)))
    }

    /// Items visibles sur les convoyeurs et en sortie de bâtiment, dans toute l'usine
    /// (`BeltPath.draw` et `ItemEjectorSystem.drawChunk`).
    pub fn visible_items(&self, buildings: &Buildings) -> Vec<VisibleItem> {
        let mut out = Vec::new();
        for (id, path) in &self.paths {
            push_path_items(id, path, buildings, None, &mut out);
        }
        for (id, ejector) in self.ejectors.iter() {
            self.push_ejector_items(id, ejector, &mut out);
        }
        out
    }

    /// Items des convoyeurs et bâtiments posés dans le rectangle `min..=max` : le rendu
    /// ne dessine que l'écran, comme le JS qui dessine par chunk visible. Le coût suit
    /// la surface du rectangle et les chemins qui le traversent, pas la taille de l'usine.
    pub fn visible_items_in(
        &self,
        buildings: &Buildings,
        min: TilePos,
        max: TilePos,
    ) -> Vec<VisibleItem> {
        let mut paths = Vec::new();
        let mut ejectors = Vec::new();
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let Some(id) = buildings.at(TilePos::new(x, y)) else {
                    continue;
                };
                if let Some(&p) = self.belt_path.get(id) {
                    paths.push(p);
                } else if self.ejectors.contains_key(id) {
                    ejectors.push(id);
                }
            }
        }
        paths.sort_unstable();
        paths.dedup();
        ejectors.sort_unstable();
        ejectors.dedup();
        let mut out = Vec::new();
        for p in paths {
            push_path_items(p, &self.paths[p], buildings, Some((min, max)), &mut out);
        }
        for id in ejectors {
            self.push_ejector_items(id, &self.ejectors[id], &mut out);
        }
        out
    }

    /// Items, dans le rectangle `min..=max`, du seul chemin de convoyeur qui passe par
    /// `belt` ; aucun si `belt` n'est pas un convoyeur. Sert au réglage « convoyeurs
    /// simplifiés » (`BeltPath.checkIsPotatoMode`), qui ne dessine que le chemin
    /// survolé, et pas les items en sortie de bâtiment.
    pub fn path_items_in(
        &self,
        buildings: &Buildings,
        belt: BuildingId,
        min: TilePos,
        max: TilePos,
    ) -> Vec<VisibleItem> {
        let mut out = Vec::new();
        if let Some(&p) = self.belt_path.get(belt) {
            push_path_items(p, &self.paths[p], buildings, Some((min, max)), &mut out);
        }
        out
    }

    #[expect(
        clippy::float_arithmetic,
        reason = "positions d'affichage des items, jamais relues par la simulation"
    )]
    fn push_ejector_items(&self, id: BuildingId, ejector: &Ejector, out: &mut Vec<VisibleItem>) {
        for (index, slot) in ejector.slots.iter().enumerate() {
            let Some(item) = slot.item else {
                continue;
            };
            let mut progress = slot.progress as f32 / TILE as f32;
            if let EjectTarget::Belt(belt) = slot.target
                && let Some(path) = self.path_of(belt)
            {
                let spacing = path.spacing_to_first() as f32 / TILE as f32;
                let max = (0.5 + spacing - crate::units::ITEM_SPACING as f32 / TILE as f32) * 2.0;
                progress = progress.min(max);
            }
            if progress < 0.05 {
                continue;
            }
            let (dx, dy) = slot.to.offset();
            out.push(VisibleItem {
                x: slot.pos.x as f32 + 0.5 + dx as f32 * 0.5 * progress,
                y: slot.pos.y as f32 + 0.5 + dy as f32 * 0.5 * progress,
                item,
                key: ItemKey::Ejector {
                    building: id,
                    slot: u8::try_from(index).unwrap_or(u8::MAX),
                    to: slot.to,
                },
            });
        }
    }
}
