//! Extracteurs (`MinerSystem`) : extraction, éjection et chaînage des extracteurs.

use std::collections::VecDeque;

use shapez_core::Item;

use crate::{map::MapResource, placement::BuildingId, units::TICK};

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
        let ids: Vec<BuildingId> = self.miners.keys().collect();
        for id in ids {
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
                self.miners[id].chain = self.find_chained_miner(id, ctx);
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
        ctx: &mut TickContext<'_>,
    ) -> ChainCache {
        let Some(b) = ctx.buildings.get(id) else {
            return ChainCache::None;
        };
        if ctx.map.resource_at(b.origin).is_none() {
            return ChainCache::None;
        }
        let Some(slot) = self.ejectors.get(id).and_then(|e| e.slots.first()) else {
            return ChainCache::None;
        };
        let tile = slot.pos.step(slot.to);
        if let Some((tid, _)) = ctx.buildings.building_at(tile)
            && self.miners.get(tid).is_some_and(|m| m.chainable)
            && ctx.map.resource_at(tile).is_some()
        {
            return ChainCache::Some(tid);
        }
        ChainCache::None
    }
}
