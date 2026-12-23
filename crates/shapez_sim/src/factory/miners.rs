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
            let (id, miner) = self.miners.at_mut(place);
            if reset {
                miner.chain = ChainCache::Unknown;
            }
            // Extraction en cours tant que sa durée n'est pas écoulée ; le temps passé
            // au-delà, sortie bloquée (ou ressource absente), est perdu.
            let since = ctx.now.saturating_sub(miner.last_mining_time);
            miner
                .utilization
                .record(TICK.saturating_sub(since.saturating_sub(duration)));
            // Le cas courant : rien à éjecter avant la fin de l'extraction.
            if since <= duration && miner.mined.is_some() && miner.chain_buffer.is_empty() {
                continue;
            }
            let target_known = !miner.chainable || miner.chain != ChainCache::Unknown;
            if miner.mined.is_none() {
                let Some(origin) = ctx.buildings.get(id).map(|b| b.origin) else {
                    continue;
                };
                let Some(resource) = ctx.map.resource_at(origin) else {
                    continue;
                };
                miner.mined = Some(match resource {
                    MapResource::Shape(def) => Item::Shape(ctx.registry.intern(def)),
                    MapResource::Color(c) => Item::Color(c),
                });
            }
            let mined = miner.mined;
            if let Some(&item) = miner.chain_buffer.front() {
                if self.try_miner_eject(id, item, ctx) {
                    self.miners[id].chain_buffer.pop_front();
                    continue;
                }
                // Sortie bouchée : l'item extrait serait refusé de la même façon, sauf si
                // cet essai vient de découvrir l'extracteur suivant de la chaîne.
                if target_known {
                    continue;
                }
            }
            if since > duration {
                let buffer = (since - duration).min(TICK);
                let item = mined.expect("ressource connue");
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

#[cfg(test)]
mod tests {
    use shapez_core::{Rotation, TilePos};

    use crate::{
        SimWorld,
        building::{BuildingKind, Variant},
        placement::{BuildingId, Placement, SimCommand},
    };

    /// Colonne de trois tuiles de ressource, dont `tile` est celle du bas.
    fn world_with_column() -> (SimWorld, TilePos) {
        let mut world = SimWorld::new(0);
        let tile = (-100..100)
            .flat_map(|x| (-100..100).map(move |y| TilePos::new(x, y)))
            .find(|t| (0..3).all(|dy| world.map.resource_at(TilePos::new(t.x, t.y - dy)).is_some()))
            .expect("gisement");
        (world, tile)
    }

    /// Extracteur chaînable tourné vers le haut.
    fn chain_miner(world: &mut SimWorld, tile: TilePos) -> BuildingId {
        let placement = Placement::new(BuildingKind::Miner, tile, Rotation::R0)
            .with_variant(Variant::Chainable);
        world
            .apply(SimCommand::Place(placement))
            .expect("place libre")
            .expect("extracteur posé")
    }

    /// Un item reçu d'un autre extracteur repart sans attendre la fin de l'extraction.
    #[test]
    fn chained_item_leaves_during_extraction() {
        let (mut world, tile) = world_with_column();
        let id = chain_miner(&mut world, tile);
        world.tick();
        world.tick();
        world.factory.ejectors[id].clear();
        let now = world.time();
        let miner = &mut world.factory.miners[id];
        let item = miner.mined.expect("ressource connue");
        miner.last_mining_time = now;
        miner.chain_buffer.push_back(item);
        world.tick();
        assert!(world.factory.miners[id].chain_buffer.is_empty());
        assert!(world.factory.ejectors[id].is_full());
    }

    /// Un extracteur bouché qui découvre son voisin lui passe son propre item dans le même
    /// tick : le JS lit son cache avant de le recalculer, puis fait un second essai.
    #[test]
    fn blocked_miner_feeds_a_new_neighbour_at_once() {
        let (mut world, tile) = world_with_column();
        chain_miner(&mut world, tile);
        let second = chain_miner(&mut world, TilePos::new(tile.x, tile.y - 1));
        world.advance(2000);
        // La sortie et la file de l'extracteur du haut sont pleines.
        assert!(world.factory.ejectors[second].is_full());
        assert!(!world.factory.miners[second].chain_buffer.is_empty());
        let before = world.factory.miners[second].last_mining_time;
        chain_miner(&mut world, TilePos::new(tile.x, tile.y - 2));
        world.tick();
        assert!(world.factory.miners[second].last_mining_time > before);
    }
}
