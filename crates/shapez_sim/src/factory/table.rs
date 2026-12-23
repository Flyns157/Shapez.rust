//! Table compacte des composants d'un type de bâtiment.
//!
//! Une `SecondaryMap` réserve une case par bâtiment de l'usine : avec neuf convoyeurs pour
//! une machine, chaque tick relirait surtout des cases vides. Ici les valeurs se suivent en
//! mémoire et un index à part donne leur place.

use slotmap::{Key, SecondaryMap};

use crate::placement::BuildingId;

/// Case de l'index sans valeur.
const EMPTY: u32 = u32::MAX;

/// Valeurs indexées par [`BuildingId`], parcourues dans l'ordre des slots de l'arène une
/// fois la table triée ([`Self::sort`]).
///
/// Poser ou retirer un bâtiment coûte O(1) mais peut déranger l'ordre : le tri se fait une
/// seule fois avant le tick suivant, même après un plan de milliers de bâtiments.
#[derive(Debug, Clone)]
pub(super) struct BuildingTable<V> {
    entries: Vec<(BuildingId, V)>,
    /// Place dans `entries` de chaque slot de l'arène, ou [`EMPTY`].
    places: Vec<u32>,
    sorted: bool,
}

/// Slot de l'arène d'un bâtiment (les 32 bits de poids faible de `KeyData::as_ffi`).
fn slot(id: BuildingId) -> usize {
    (id.data().as_ffi() & u64::from(u32::MAX)) as usize
}

impl<V> Default for BuildingTable<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            places: Vec::new(),
            sorted: true,
        }
    }
}

impl<V> BuildingTable<V> {
    fn place(&self, id: BuildingId) -> Option<usize> {
        let place = *self.places.get(slot(id))? as usize;
        // La version de l'identifiant doit correspondre aussi (`EMPTY` est hors limites).
        (self.entries.get(place)?.0 == id).then_some(place)
    }

    pub(super) fn get(&self, id: BuildingId) -> Option<&V> {
        self.place(id).map(|place| &self.entries[place].1)
    }

    pub(super) fn get_mut(&mut self, id: BuildingId) -> Option<&mut V> {
        self.place(id).map(|place| &mut self.entries[place].1)
    }

    pub(super) fn contains_key(&self, id: BuildingId) -> bool {
        self.place(id).is_some()
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Bâtiment à la place `place`, pour parcourir la table en la modifiant.
    pub(super) fn key_at(&self, place: usize) -> BuildingId {
        self.entries[place].0
    }

    /// Bâtiment et valeur à la place `place`.
    pub(super) fn at_mut(&mut self, place: usize) -> (BuildingId, &mut V) {
        let (id, value) = &mut self.entries[place];
        (*id, value)
    }

    pub(super) fn insert(&mut self, id: BuildingId, value: V) {
        let slot_index = slot(id);
        if self.places.len() <= slot_index {
            self.places.resize(slot_index + 1, EMPTY);
        }
        // Le slot a pu servir à un bâtiment précédent.
        if let Some(entry) = self.entries.get_mut(self.places[slot_index] as usize) {
            *entry = (id, value);
            return;
        }
        self.sorted &= self
            .entries
            .last()
            .is_none_or(|&(last, _)| slot(last) < slot_index);
        self.places[slot_index] = self.entries.len() as u32;
        self.entries.push((id, value));
    }

    pub(super) fn remove(&mut self, id: BuildingId) -> Option<V> {
        let place = self.place(id)?;
        self.places[slot(id)] = EMPTY;
        let (_, value) = self.entries.swap_remove(place);
        if let Some(&(moved, _)) = self.entries.get(place) {
            self.places[slot(moved)] = place as u32;
            self.sorted = false;
        }
        Some(value)
    }

    /// Remet les valeurs dans l'ordre des slots de l'arène ; sans effet si rien n'a changé.
    pub(super) fn sort(&mut self) {
        if self.sorted {
            return;
        }
        // Tri stable : rapide sur des données presque triées, le cas courant ici.
        self.entries.sort_by_key(|&(id, _)| slot(id));
        for (place, &(id, _)) in self.entries.iter().enumerate() {
            self.places[slot(id)] = place as u32;
        }
        self.sorted = true;
    }

    /// Valeurs dans l'ordre de la table, qui peut attendre un tri ([`Self::sort`]).
    pub(super) fn iter(&self) -> impl Iterator<Item = (BuildingId, &V)> {
        self.entries.iter().map(|(id, value)| (*id, value))
    }

    /// Valeurs dans l'ordre des slots de l'arène : la table doit être triée, car l'ordre
    /// des bâtiments compte pendant un tick.
    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = (BuildingId, &mut V)> {
        debug_assert!(self.sorted, "table non triée");
        self.entries.iter_mut().map(|(id, value)| (*id, value))
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = BuildingId> + '_ {
        self.entries.iter().map(|&(id, _)| id)
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, value)| value)
    }
}

impl<V> std::ops::Index<BuildingId> for BuildingTable<V> {
    type Output = V;

    fn index(&self, id: BuildingId) -> &V {
        self.get(id).expect("bâtiment de la table")
    }
}

impl<V> std::ops::IndexMut<BuildingId> for BuildingTable<V> {
    fn index_mut(&mut self, id: BuildingId) -> &mut V {
        self.get_mut(id).expect("bâtiment de la table")
    }
}

/// Même forme sauvegardée qu'une `SecondaryMap`, pour garder le format des sauvegardes.
impl<V: serde::Serialize> serde::Serialize for BuildingTable<V> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.iter()
            .collect::<SecondaryMap<BuildingId, &V>>()
            .serialize(serializer)
    }
}

impl<'de, V: serde::Deserialize<'de>> serde::Deserialize<'de> for BuildingTable<V> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = SecondaryMap::<BuildingId, V>::deserialize(deserializer)?;
        let mut table = Self::default();
        for (id, value) in map {
            table.insert(id, value);
        }
        Ok(table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::SlotMap;

    /// Mêmes opérations sur la table et sur une `SecondaryMap` : même contenu, même ordre
    /// et même forme sauvegardée, y compris quand l'arène réutilise des slots.
    #[test]
    fn behaves_like_a_secondary_map() {
        let mut arena: SlotMap<BuildingId, ()> = SlotMap::with_key();
        let mut table = BuildingTable::default();
        let mut reference = SecondaryMap::new();
        let mut alive: Vec<BuildingId> = Vec::new();
        let mut removed = Vec::new();
        for i in 0..2000_usize {
            // Des vagues : la table grossit, puis se vide presque.
            if alive.len() > 3 && i % 200 > 120 {
                let id = alive.swap_remove(i * 7 % alive.len());
                arena.remove(id);
                assert_eq!(table.remove(id), reference.remove(id));
                removed.push(id);
            } else {
                let id = arena.insert(());
                alive.push(id);
                // Un bâtiment sur trois est d'un autre type.
                if i % 3 != 0 {
                    table.insert(id, i);
                    reference.insert(id, i);
                }
            }
            if i % 17 == 0 {
                table.sort();
                assert!(table.iter().eq(reference.iter()));
                assert!(
                    table
                        .iter_mut()
                        .map(|(id, v)| (id, *v))
                        .eq(reference.iter().map(|(id, v)| (id, *v)))
                );
            }
            for &id in alive.iter().chain(removed.iter().rev().take(20)) {
                assert_eq!(table.get(id), reference.get(id));
            }
        }
        let json = serde_json::to_string(&table).unwrap();
        let read: BuildingTable<usize> = serde_json::from_str(&json).unwrap();
        assert!(read.iter().eq(reference.iter()));
        let old: BuildingTable<usize> =
            serde_json::from_str(&serde_json::to_string(&reference).unwrap()).unwrap();
        assert!(old.iter().eq(reference.iter()), "sauvegarde existante");
    }
}
