//! Extracteurs (`MinerSystem`) : extraction, éjection et chaînage des extracteurs.

use std::collections::VecDeque;

use shapez_core::Item;
use slotmap::SecondaryMap;

use crate::{
    map::{Map, MapResource},
    placement::{BuildingId, Buildings},
    units::TICK,
};

use super::{CHAIN_BUFFER_SIZE, Factory, TickContext, Utilization};

/// Cache `cachedChainedMiner` : `Unknown` correspond au `null` du JS, `None` à `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum ChainCache {
    Unknown,
    None,
    Some(BuildingId),
}

/// `MinerComponent`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Miner {
    pub(super) chainable: bool,
    pub(super) last_mining_time: u64,
    pub(super) chain_buffer: VecDeque<Item>,
    pub(super) mined: Option<Item>,
    pub(super) chain: ChainCache,
    /// Mesure d'affichage, non sauvegardée : elle repart de zéro au chargement.
    #[serde(skip)]
    pub(super) utilization: Utilization,
}

impl Factory {
    pub(super) fn update_miners(&mut self, ctx: &mut TickContext<'_>) {
        let reset = std::mem::take(&mut self.miners_dirty);
        let duration = ctx.upgrades.miner_duration();
        for place in 0..self.miners.len() {
            let id = self.miners.key_at(place);
            if reset {
                self.miners[id].chain = ChainCache::Unknown;
            }
            // Extraction en cours tant que sa durée n'est pas écoulée ; le temps passé
            // au-delà, sortie bloquée (ou ressource absente), est perdu.
            let since = ctx.now.saturating_sub(self.miners[id].last_mining_time);
            let miner = &mut self.miners[id];
            miner
                .utilization
                .record(TICK.saturating_sub(since.saturating_sub(duration)));
            if self.miners[id].mined.is_none() {
                let Some(origin) = ctx.buildings.get(id).map(|b| b.origin) else {
                    continue;
                };
                let Some(resource) = ctx.map.resource_at(origin) else {
                    continue;
                };
                self.miners[id].mined = Some(match resource {
                    MapResource::Shape(def) => Item::Shape(ctx.registry.intern(def)),
                    MapResource::Color(c) => Item::Color(c),
                });
            }
            if let Some(&item) = self.miners[id].chain_buffer.front()
                && self.try_miner_eject(id, item, ctx)
            {
                self.miners[id].chain_buffer.pop_front();
                continue;
            }
            let since = ctx.now - self.miners[id].last_mining_time;
            if since > duration {
                let buffer = (since - duration).min(TICK);
                let item = self.miners[id].mined.expect("ressource connue");
                if self.try_miner_eject(id, item, ctx) {
                    // Signal `itemProduced`.
                    if let Item::Shape(shape) = item {
                        ctx.hub.analytics.on_produced(shape);
                    }
                    self.miners[id].last_mining_time = ctx.now - buffer;
                }
            }
        }
    }

    /// `tryPerformMinerEject`, y compris sa lecture du cache *avant* recalcul.
    pub(super) fn try_miner_eject(
        &mut self,
        id: BuildingId,
        item: Item,
        ctx: &mut TickContext<'_>,
    ) -> bool {
        if self.miners[id].chainable {
            let target = self.miners[id].chain;
            if target == ChainCache::Unknown {
                self.miners[id].chain = self.find_chained_miner(id, ctx.buildings, ctx.map);
            }
            if let ChainCache::Some(t) = target {
                return match self.miners.get_mut(t) {
                    Some(m) if m.chain_buffer.len() <= CHAIN_BUFFER_SIZE => {
                        m.chain_buffer.push_back(item);
                        true
                    }
                    _ => false,
                };
            }
        }
        self.ejectors
            .get_mut(id)
            .is_some_and(|e| e.try_eject(0, item))
    }

    /// `findChainedMiner`.
    pub(super) fn find_chained_miner(
        &self,
        id: BuildingId,
        buildings: &Buildings,
        map: &mut Map,
    ) -> ChainCache {
        let Some(b) = buildings.get(id) else {
            return ChainCache::None;
        };
        if map.resource_at(b.origin).is_none() {
            return ChainCache::None;
        }
        let Some(slot) = self.ejectors.get(id).and_then(|e| e.slots.first()) else {
            return ChainCache::None;
        };
        let tile = slot.pos.step(slot.to);
        if let Some((tid, _)) = buildings.building_at(tile)
            && self.is_chainable_miner(tid)
            && map.resource_at(tile).is_some()
        {
            return ChainCache::Some(tid);
        }
        ChainCache::None
    }

    fn is_chainable_miner(&self, id: BuildingId) -> bool {
        self.miners.get(id).is_some_and(|m| m.chainable)
    }

    /// Groupes d'extracteurs chaînés : chaque extracteur chaînable posé sur une
    /// ressource est relié à celui vers lequel il éjecte (`findChainedMiner`), et un
    /// groupe rassemble tous ceux que ces liens relient. Un extracteur sans lien forme un
    /// groupe à lui seul. Groupes et membres sont rangés dans l'ordre des extracteurs.
    pub fn miner_groups(&self, buildings: &Buildings, map: &mut Map) -> Vec<Vec<BuildingId>> {
        let mut ids: Vec<BuildingId> = self.miners.keys().collect();
        ids.sort_unstable();
        let mut parent: SecondaryMap<BuildingId, BuildingId> =
            ids.iter().map(|&id| (id, id)).collect();
        fn root(parent: &SecondaryMap<BuildingId, BuildingId>, mut id: BuildingId) -> BuildingId {
            while parent[id] != id {
                id = parent[id];
            }
            id
        }
        for &id in &ids {
            if !self.is_chainable_miner(id) {
                continue;
            }
            if let ChainCache::Some(target) = self.find_chained_miner(id, buildings, map) {
                let (a, b) = (root(&parent, id), root(&parent, target));
                if a != b {
                    parent[a] = b;
                }
            }
        }
        let mut groups: Vec<Vec<BuildingId>> = Vec::new();
        let mut index: SecondaryMap<BuildingId, usize> = SecondaryMap::new();
        for &id in &ids {
            let r = root(&parent, id);
            match index.get(r) {
                Some(&k) => groups[k].push(id),
                None => {
                    index.insert(r, groups.len());
                    groups.push(vec![id]);
                }
            }
        }
        groups
    }

    /// Groupe d'extracteurs chaînés de l'extracteur survolé
    /// (`HUDMinerHighlight.findConnectedMiners`). Vide si `id` n'est pas un extracteur
    /// chaînable posé sur une ressource.
    pub fn connected_miners(
        &self,
        id: BuildingId,
        buildings: &Buildings,
        map: &mut Map,
    ) -> Vec<BuildingId> {
        let on_resource = buildings
            .get(id)
            .is_some_and(|b| map.resource_at(b.origin).is_some());
        if !self.is_chainable_miner(id) || !on_resource {
            return Vec::new();
        }
        self.miner_groups(buildings, map)
            .into_iter()
            .find(|group| group.contains(&id))
            .unwrap_or_default()
    }

    /// Utilisation moyenne d'un groupe d'extracteurs, de 0 à 100 : la part de sa capacité
    /// d'extraction totale réellement employée. `None` si aucun n'est un extracteur.
    pub fn miners_utilization(&self, ids: &[BuildingId]) -> Option<u8> {
        let percents: Vec<u32> = ids
            .iter()
            .filter_map(|&id| self.miners.get(id))
            .map(|m| u32::from(m.utilization.percent()))
            .collect();
        let n = percents.len() as u32;
        (n > 0).then(|| ((percents.iter().sum::<u32>() + n / 2) / n) as u8)
    }
}
