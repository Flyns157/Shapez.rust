//! Lignes entières : tous les convoyeurs d'un même tracé, ou tous les câbles reliés
//! entre eux, tunnels traversés compris. Propre au portage, pour la sélection.

use std::collections::{HashSet, VecDeque};

use shapez_core::{Direction, TilePos};

use crate::{
    building::{Building, BuildingKind, Layer, Variant, tunnel_range, tunnel_variant},
    placement::{BuildingId, Buildings},
};

impl Buildings {
    /// Ligne qui passe par `tile` sur cette couche, en partant du bâtiment de la tuile ;
    /// vide si ce n'est ni un convoyeur, ni un câble, ni un tunnel.
    ///
    /// Un convoyeur suit le trajet des items dans les deux sens et s'arrête aux machines.
    /// Un câble s'étend à ses voisins de la même couleur et s'arrête aux pins.
    pub fn line_at(&self, tile: TilePos, layer: Layer) -> Vec<BuildingId> {
        let Some((start, building)) = self.building_at_layer(tile, layer) else {
            return Vec::new();
        };
        match building.kind {
            BuildingKind::Belt | BuildingKind::UndergroundBelt => {
                self.collect_line([start], |id, found| {
                    found.extend(self.next_on_belt_line(id));
                    found.extend(self.previous_on_belt_line(id));
                })
            }
            BuildingKind::Wire => self.collect_line([start], |id, found| {
                self.wire_neighbors(id, found);
            }),
            // Un tunnel n'a pas de couleur : ce sont les câbles qu'il relie qui comptent.
            BuildingKind::WireTunnel => {
                let mut starts = VecDeque::from([start]);
                for direction in Direction::ALL {
                    self.follow_wire(tile, direction, None, &mut starts);
                }
                self.collect_line(starts, |id, found| self.wire_neighbors(id, found))
            }
            _ => Vec::new(),
        }
    }

    /// Parcours en largeur depuis `starts` ; `neighbors` ajoute les voisins d'un bâtiment.
    fn collect_line(
        &self,
        starts: impl Into<VecDeque<BuildingId>>,
        neighbors: impl Fn(BuildingId, &mut VecDeque<BuildingId>),
    ) -> Vec<BuildingId> {
        let mut seen = HashSet::new();
        let mut line = Vec::new();
        let mut queue: VecDeque<_> = starts.into();
        while let Some(id) = queue.pop_front() {
            if seen.insert(id) {
                line.push(id);
                neighbors(id, &mut queue);
            }
        }
        line
    }

    /// Convoyeur ou tunnel de la couche normale sur cette tuile.
    fn belt_piece_at(&self, tile: TilePos) -> Option<(BuildingId, &Building)> {
        self.building_at(tile)
            .filter(|(_, b)| matches!(b.kind, BuildingKind::Belt | BuildingKind::UndergroundBelt))
    }

    /// Convoyeur ou tunnel où vont les items qui quittent celui-ci.
    fn next_on_belt_line(&self, id: BuildingId) -> Option<BuildingId> {
        let building = self.get(id)?;
        let slots = building.world_slots();
        let Some(out) = slots.ejectors.first() else {
            // Entrée de tunnel : la suite est sa sortie.
            return self.tunnel_partner(building);
        };
        let (next, other) = self.belt_piece_at(out.pos.step(out.to))?;
        other
            .world_slots()
            .acceptors
            .iter()
            .any(|a| a.from == out.to.inverted())
            .then_some(next)
    }

    /// Convoyeur ou tunnel d'où viennent les items de celui-ci.
    fn previous_on_belt_line(&self, id: BuildingId) -> Option<BuildingId> {
        let building = self.get(id)?;
        let slots = building.world_slots();
        let Some(input) = slots.acceptors.first() else {
            // Sortie de tunnel : ce qui précède est son entrée.
            return self.tunnel_partner(building);
        };
        let (previous, other) = self.belt_piece_at(input.pos.step(input.from))?;
        other
            .world_slots()
            .ejectors
            .iter()
            .any(|e| e.to == input.from.inverted())
            .then_some(previous)
    }

    /// Autre bout d'un tunnel, avec les règles de `findRecieverForSender` : le premier
    /// tunnel de même niveau et de même sens à portée, s'il a l'autre rôle.
    fn tunnel_partner(&self, building: &Building) -> Option<BuildingId> {
        let forward = building.local_direction_to_world(Direction::Top);
        let direction = if building.rotation_variant == tunnel_variant::SENDER {
            forward
        } else {
            forward.inverted()
        };
        let mut tile = building.origin;
        for _ in 0..tunnel_range(building.variant) {
            tile = tile.step(direction);
            if let Some((id, other)) = self.building_at(tile)
                && other.kind == BuildingKind::UndergroundBelt
                && (other.variant == Variant::Tier2) == (building.variant == Variant::Tier2)
                && other.rotation == building.rotation
            {
                return (other.rotation_variant != building.rotation_variant).then_some(id);
            }
        }
        None
    }

    /// Tunnels et câbles reliés à un câble (`findSurroundingWireTargets`, sans les pins).
    /// Rien pour un tunnel : [`Self::follow_wire`] l'a déjà traversé tout droit, et les
    /// câbles qui le croisent dans l'autre sens sont d'une autre ligne.
    fn wire_neighbors(&self, id: BuildingId, found: &mut VecDeque<BuildingId>) {
        if let Some(wire) = self.get(id).filter(|b| b.kind == BuildingKind::Wire) {
            for direction in Direction::ALL {
                self.follow_wire(wire.origin, direction, Some(wire.variant), found);
            }
        }
    }

    /// Suit un câble de cette couleur (`None` : n'importe laquelle) dans une direction, à travers les tunnels.
    fn follow_wire(
        &self,
        from: TilePos,
        direction: Direction,
        color: Option<Variant>,
        found: &mut VecDeque<BuildingId>,
    ) {
        let mut tile = from.step(direction);
        while let Some((id, other)) = self.building_at_layer(tile, Layer::Wires) {
            match other.kind {
                BuildingKind::WireTunnel => found.push_back(id),
                BuildingKind::Wire if color.is_none_or(|c| c == other.variant) => {
                    found.push_back(id);
                    return;
                }
                _ => return,
            }
            tile = tile.step(direction);
        }
    }
}
