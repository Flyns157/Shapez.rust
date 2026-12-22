//! Convoyeurs et tunnels : chemins (`BeltSystem`), avance des items, tunnels
//! (`UndergroundBeltSystem`) et positions des items à l'écran.

use shapez_core::{Direction, TilePos};

use crate::{
    belt_path::{Acceptor, BeltEntry, BeltPath, BeltPathId, PathTarget},
    building::{Building, BuildingKind, belt_variant},
    placement::{BuildingId, Buildings},
    units::{CURVED_BELT_LENGTH, TILE},
};

use super::{Factory, ItemKey, TickContext, VisibleItem, filter_accepts};

pub(super) fn belt_length(b: &Building) -> u32 {
    if b.rotation_variant == belt_variant::STRAIGHT {
        TILE
    } else {
        CURVED_BELT_LENGTH
    }
}

/// Direction de sortie d'un convoyeur, en coordonnées monde.
pub(super) fn belt_output(b: &Building) -> Direction {
    let local = match b.rotation_variant {
        belt_variant::LEFT => Direction::Left,
        belt_variant::RIGHT => Direction::Right,
        _ => Direction::Top,
    };
    b.local_direction_to_world(local)
}

/// Côté par lequel un convoyeur accepte les items… vu de l'extérieur : un item
/// poussé dans cette direction entre dans le convoyeur.
pub(super) fn belt_accepting(b: &Building) -> Direction {
    b.local_direction_to_world(Direction::Top)
}

/// Items d'un chemin avec leur position (`computePositionFromProgress`), en un seul
/// parcours : les items sont rangés du début vers la fin, le convoyeur courant ne fait
/// qu'avancer. Avec `rect`, seuls les items dont le convoyeur y est posé sont gardés.
pub(super) fn push_path_items(
    id: BeltPathId,
    path: &BeltPath,
    buildings: &Buildings,
    rect: Option<(TilePos, TilePos)>,
    out: &mut Vec<VisibleItem>,
) {
    let belts = path.belts();
    let mut index = 0;
    let mut start = 0;
    for ((progress, item), ordinal) in path.items_with_progress().zip(path.item_ordinals()) {
        // Premier convoyeur dont la fin atteint `progress`, ou le dernier.
        while index + 1 < belts.len() && start + belts[index].length < progress {
            start += belts[index].length;
            index += 1;
        }
        let Some(b) = buildings.get(belts[index].id) else {
            continue;
        };
        if let Some((min, max)) = rect
            && !((min.x..=max.x).contains(&b.origin.x) && (min.y..=max.y).contains(&b.origin.y))
        {
            continue;
        }
        let (x, y) = position_on_belt(b, progress - start.min(progress));
        out.push(VisibleItem {
            x,
            y,
            item,
            key: ItemKey::Belt(id, ordinal),
        });
    }
}

/// Position d'un item à `offset` unités du début du convoyeur `b`
/// (`transformBeltToLocalSpace`).
#[expect(
    clippy::float_arithmetic,
    reason = "positions d'affichage des items, jamais relues par la simulation"
)]
pub(super) fn position_on_belt(b: &Building, offset: u32) -> (f32, f32) {
    let local = (offset as f32 / TILE as f32).min(1.0);
    let curve = CURVED_BELT_LENGTH as f32 / TILE as f32;
    let (lx, ly) = match b.rotation_variant {
        belt_variant::RIGHT => {
            let a = local / curve * std::f32::consts::FRAC_PI_2;
            (0.5 - 0.5 * a.cos(), 0.5 - 0.5 * a.sin())
        }
        belt_variant::LEFT => {
            let a = local / curve * std::f32::consts::FRAC_PI_2;
            (-0.5 + 0.5 * a.cos(), 0.5 - 0.5 * a.sin())
        }
        _ => (0.0, 0.5 - local),
    };
    let (rx, ry) = rotate(lx, ly, b.rotation);
    (b.origin.x as f32 + 0.5 + rx, b.origin.y as f32 + 0.5 + ry)
}

#[expect(
    clippy::float_arithmetic,
    reason = "positions d'affichage des items, jamais relues par la simulation"
)]
fn rotate(x: f32, y: f32, r: shapez_core::Rotation) -> (f32, f32) {
    match r {
        shapez_core::Rotation::R0 => (x, y),
        shapez_core::Rotation::R90 => (-y, x),
        shapez_core::Rotation::R180 => (-x, -y),
        shapez_core::Rotation::R270 => (y, -x),
    }
}

impl Factory {
    pub(super) fn path_changed(&mut self, p: BeltPathId, buildings: &Buildings) {
        let target = self.compute_path_target(p, buildings);
        self.paths[p].on_path_changed(target);
    }

    /// `computeAcceptingEntityAndSlot`.
    pub(super) fn compute_path_target(&self, p: BeltPathId, buildings: &Buildings) -> PathTarget {
        let last = self.paths[p].belts().last().expect("chemin non vide").id;
        let Some(b) = buildings.get(last) else {
            return PathTarget::None;
        };
        let dir = belt_output(b);
        let tile = b.origin.step(dir);
        let Some((tid, target)) = buildings.building_at(tile) else {
            return PathTarget::None;
        };
        if target.kind == BuildingKind::Belt {
            return if belt_accepting(target) == dir {
                PathTarget::Belt(tid)
            } else {
                PathTarget::None
            };
        }
        let Some((slot, acc)) = target
            .world_slots()
            .acceptors
            .into_iter()
            .enumerate()
            .find(|(_, a)| a.pos == tile && a.from == dir.inverted())
        else {
            return PathTarget::None;
        };
        if !self.receivers.accepts_items(tid) {
            return PathTarget::None;
        }
        PathTarget::Slot {
            building: tid,
            slot: slot as u8,
            filter: acc.filter,
        }
    }

    /// `findSupplyingEntity` : convoyeur derrière qui pointe vers celui-ci.
    pub(super) fn find_supplying(&self, b: &Building, buildings: &Buildings) -> Option<BuildingId> {
        let supply_dir = b.local_direction_to_world(Direction::Bottom);
        let (sid, s) = buildings.building_at(b.origin.step(supply_dir))?;
        (s.kind == BuildingKind::Belt
            && self.belt_path.contains_key(sid)
            && belt_output(s) == supply_dir.inverted())
        .then_some(sid)
    }

    /// `findFollowUpEntity` : convoyeur devant qui accepte depuis celui-ci.
    pub(super) fn find_follow_up(&self, b: &Building, buildings: &Buildings) -> Option<BuildingId> {
        let dir = belt_output(b);
        let (fid, f) = buildings.building_at(b.origin.step(dir))?;
        (f.kind == BuildingKind::Belt
            && self.belt_path.contains_key(fid)
            && belt_accepting(f) == dir)
            .then_some(fid)
    }

    /// `addEntityToPaths`.
    pub(super) fn add_belt_to_paths(&mut self, id: BuildingId, buildings: &Buildings) {
        let b = *buildings.get(id).expect("convoyeur posé");
        let entry = BeltEntry {
            id,
            length: belt_length(&b),
        };
        let from = self.find_supplying(&b, buildings);
        let to = self.find_follow_up(&b, buildings);
        match (from, to) {
            (Some(from), to) => {
                let fp = self.belt_path[from];
                self.paths[fp].extend_on_end(entry);
                self.belt_path.insert(id, fp);
                self.path_changed(fp, buildings);
                if let Some(to) = to {
                    let tp = self.belt_path[to];
                    if tp != fp {
                        let other = self.paths.remove(tp).expect("chemin suivant");
                        self.remove_from_order(tp);
                        for belt in other.belts() {
                            self.belt_path.insert(belt.id, fp);
                        }
                        self.paths[fp].extend_by_path(other);
                        self.path_changed(fp, buildings);
                    }
                }
            }
            (None, Some(to)) => {
                let tp = self.belt_path[to];
                self.paths[tp].extend_on_beginning(entry);
                self.belt_path.insert(id, tp);
                self.path_changed(tp, buildings);
            }
            (None, None) => {
                let p = self.paths.insert(BeltPath::new(vec![entry]));
                self.path_order.push(p);
                self.belt_path.insert(id, p);
                self.path_changed(p, buildings);
            }
        }
    }

    /// `fastArrayDeleteValue(beltPaths, path)`.
    pub(super) fn remove_from_order(&mut self, p: BeltPathId) {
        if let Some(i) = self.path_order.iter().position(|&x| x == p) {
            self.path_order.swap_remove(i);
        }
    }

    /// `deleteEntityFromPath`.
    pub(super) fn delete_belt_from_path(&mut self, id: BuildingId, buildings: &Buildings) {
        let Some(p) = self.belt_path.remove(id) else {
            return;
        };
        let path = &mut self.paths[p];
        if path.belts().len() == 1 {
            self.paths.remove(p);
            self.remove_from_order(p);
            return;
        }
        if path.is_start(id) {
            path.delete_on_start();
            self.path_changed(p, buildings);
        } else if path.is_end(id) {
            path.delete_on_end();
            self.path_changed(p, buildings);
        } else {
            let index = path
                .belts()
                .iter()
                .position(|b| b.id == id)
                .expect("convoyeur du chemin");
            let second = path.split_at(index);
            let belts: Vec<_> = second.belts().iter().map(|b| b.id).collect();
            let np = self.paths.insert(second);
            self.path_order.push(np);
            for belt in belts {
                self.belt_path.insert(belt, np);
            }
            self.path_changed(p, buildings);
            self.path_changed(np, buildings);
        }
    }

    /// Avance chaque chemin, dans l'ordre des chemins du JS. Les chemins endormis
    /// (§5.4) sont sautés tant que leur `update` ne pourrait rien changer :
    ///
    /// - vides, ou débouchant sur le vide ou sur eux-mêmes : seul un évènement qui
    ///   modifie le chemin (item reçu, topologie) les réveille, et ces évènements passent
    ///   tous par une méthode de [`BeltPath`] qui le fait ;
    /// - débouchant sur un autre chemin : ils dormaient parce que celui-ci refusait leur
    ///   item de tête ; ils repartent dès qu'il peut l'accepter. Ce chemin n'a qu'une
    ///   seule entrée, eux, donc rien d'autre ne peut changer leur sort ;
    /// - débouchant sur une machine : ils dorment aussi quand elle refuse leur item de tête.
    ///   Elle les réveille en vidant ses entrées (`Processor::wake_waiting_paths`) ;
    /// - débouchant sur un autre bâtiment, ou sur un peintre quadruple : ils ne dorment que
    ///   vides, l'accepteur pouvant se libérer à tout moment.
    pub(super) fn update_belts(&mut self, ctx: &mut TickContext<'_>) {
        let speed = ctx.upgrades.belt_speed_per_tick();
        for i in 0..self.path_order.len() {
            let p = self.path_order[i];
            let path = &self.paths[p];
            let next = match path.target {
                PathTarget::Belt(next) => self.belt_path.get(next).copied(),
                _ => None,
            };
            if path.is_asleep()
                && !self.no_dormancy
                && !next.is_some_and(|np| np != p && self.paths[np].can_accept_item())
            {
                continue;
            }
            match (path.target, next) {
                (PathTarget::Belt(_), Some(np)) if np == p => {
                    let changed = self.paths[p].update(speed, Acceptor::SelfLoop);
                    self.paths[p].sleep_if_idle(changed);
                }
                (PathTarget::Belt(_), Some(np)) => {
                    let [path, next_path] = self
                        .paths
                        .get_disjoint_mut([p, np])
                        .expect("chemins distincts");
                    let mut accept = |item| next_path.try_accept_item(item, speed);
                    let changed = path.update(speed, Acceptor::Other(&mut accept));
                    path.sleep_if_idle(changed);
                }
                (PathTarget::None | PathTarget::Belt(_), _) => {
                    let changed = self.paths[p].update(speed, Acceptor::None);
                    self.paths[p].sleep_if_idle(changed);
                }
                (
                    PathTarget::Slot {
                        building,
                        slot,
                        filter,
                    },
                    _,
                ) => {
                    let receivers = &mut self.receivers;
                    let wiring = &*ctx.wiring;
                    let mut accept = |item| {
                        filter_accepts(filter, item)
                            && receivers.try_take(building, usize::from(slot), item, wiring)
                    };
                    let path = &mut self.paths[p];
                    let changed = path.update(speed, Acceptor::Other(&mut accept));
                    let mut idle = path.len_items() == 0;
                    if !idle
                        && !changed
                        && let Some(machine) = self.receivers.processors.get_mut(building)
                        && machine.refuses_until_inputs_clear()
                    {
                        machine.add_waiting_path(p);
                        idle = true;
                    }
                    path.sleep_if_idle(!idle);
                }
            }
        }
    }

    pub(super) fn update_tunnels(&mut self, ctx: &mut TickContext<'_>) {
        let reset = std::mem::take(&mut self.tunnels_dirty);
        if reset {
            for (_, tunnel) in self.receivers.tunnels.iter_mut() {
                tunnel.link = None;
            }
        }
        for place in 0..self.receivers.tunnels.len() {
            let id = self.receivers.tunnels.key_at(place);
            if self.receivers.tunnels[id].sender {
                let link = match self.receivers.tunnels[id].link {
                    Some(link) => link,
                    None => {
                        let link = self.find_receiver(id, ctx.buildings);
                        self.receivers.tunnels[id].link = Some(link);
                        link
                    }
                };
                let Some((receiver, distance)) = link else {
                    continue;
                };
                let Some(&(item, _)) = self.receivers.tunnels[id].pending.front() else {
                    continue;
                };
                let arrival = ctx.now + ctx.upgrades.tunnel_travel_duration(distance);
                if let Some(r) = self.receivers.tunnels.get_mut(receiver)
                    && r.try_accept_tunneled(item, distance, arrival)
                {
                    self.receivers.tunnels[id].pending.pop_front();
                }
            } else {
                let Some(&(item, arrival)) = self.receivers.tunnels[id].pending.front() else {
                    continue;
                };
                if ctx.now <= arrival {
                    continue;
                }
                if let Some(ejector) = self.ejectors.get_mut(id)
                    && let Some(slot) = ejector.first_free_slot()
                    && ejector.try_eject(slot, item)
                {
                    self.receivers.tunnels[id].pending.pop_front();
                }
            }
        }
    }

    /// `findRecieverForSender`.
    pub(super) fn find_receiver(
        &self,
        id: BuildingId,
        buildings: &Buildings,
    ) -> Option<(BuildingId, u32)> {
        let b = buildings.get(id)?;
        let tier2 = self.receivers.tunnels[id].tier2;
        let dir = b.local_direction_to_world(Direction::Top);
        let mut tile = b.origin;
        for offset in 0..crate::building::tunnel_range(b.variant) {
            tile = tile.step(dir);
            let Some((oid, other)) = buildings.building_at(tile) else {
                continue;
            };
            let Some(t) = self.receivers.tunnels.get(oid) else {
                continue;
            };
            if t.tier2 != tier2 || other.rotation != b.rotation {
                continue;
            }
            if t.sender {
                break;
            }
            return Some((oid, offset as u32));
        }
        None
    }
}
