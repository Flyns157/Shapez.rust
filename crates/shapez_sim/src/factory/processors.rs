//! Processeurs (`ItemProcessorSystem`) : charges en attente, traitement et sorties.

use std::collections::VecDeque;

use shapez_core::{Item, ShapeRegistry};
use slotmap::SlotMap;

use crate::{
    belt_path::{BeltPath, BeltPathId},
    building::{Building, BuildingKind, Variant},
    placement::{BuildingId, SimEvent},
    units::{ProcessorKind, TICK},
    wires::{Wiring, is_truthy},
};

use super::{Factory, MAX_QUEUED_CHARGES, TickContext, Utilization};

/// Item produit par une charge, avec sa contrainte de sortie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct OutItem {
    pub(super) item: Item,
    pub(super) required_slot: Option<usize>,
    pub(super) preferred_slot: Option<usize>,
}

impl OutItem {
    pub(super) fn any(item: Item) -> Self {
        Self {
            item,
            required_slot: None,
            preferred_slot: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Charge {
    pub(super) items: Vec<OutItem>,
    pub(super) remaining: i64,
}

/// Charges d'un processeur (`ongoingCharges`) : la première est en cours, l'autre attend.
///
/// Le temps restant de la première est tenu à part, pour que le décompte de chaque tick ne
/// relise pas la file. La forme sauvegardée reste la liste des charges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Charges {
    queue: VecDeque<Charge>,
    /// Temps restant de la charge en cours, qui vaut 0 dans la file ; 0 s'il n'y en a pas.
    remaining: i64,
}

impl Charges {
    pub(super) fn len(&self) -> usize {
        self.queue.len()
    }

    fn push(&mut self, charge: Charge) {
        self.queue.push_back(charge);
        if self.queue.len() == 1 {
            self.start_first();
        }
    }

    /// Retire la charge en cours et passe à la suivante.
    fn pop(&mut self) -> Option<Charge> {
        let done = self.queue.pop_front();
        self.start_first();
        done
    }

    /// La première charge de la file devient la charge en cours.
    fn start_first(&mut self) {
        self.remaining = self
            .queue
            .front_mut()
            .map_or(0, |charge| std::mem::take(&mut charge.remaining));
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Nombre d'items en cours de traitement.
    pub(super) fn item_count(&self) -> usize {
        self.queue.iter().map(|charge| charge.items.len()).sum()
    }
}

impl serde::Serialize for Charges {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut queue = self.queue.clone();
        if let Some(current) = queue.front_mut() {
            current.remaining = self.remaining;
        }
        queue.serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Charges {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut charges = Self {
            queue: VecDeque::deserialize(deserializer)?,
            remaining: 0,
        };
        charges.start_first();
        Ok(charges)
    }
}

/// `ItemProcessorComponent`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Processor {
    pub kind: ProcessorKind,
    pub(super) inputs_per_charge: usize,
    /// Entrées par slot (ou dans l'ordre d'arrivée pour le hub et la poubelle).
    pub(super) inputs: Vec<Option<Item>>,
    pub(super) input_count: usize,
    pub(super) charges: Charges,
    pub(super) bonus_time: i64,
    pub(super) queued: Vec<OutItem>,
    pub(super) next_output_slot: usize,
    /// Chemins endormis devant une entrée pleine, à réveiller quand elle se libère. Comme
    /// le sommeil des chemins, ce n'est pas sauvegardé : au chargement, tous sont éveillés.
    #[serde(skip)]
    waiting_paths: Vec<BeltPathId>,
    /// Mesure d'affichage, non sauvegardée : elle repart de zéro au chargement.
    #[serde(skip)]
    pub(super) utilization: Utilization,
}

impl Processor {
    pub(super) fn new(kind: ProcessorKind, inputs_per_charge: usize, slots: usize) -> Self {
        Self {
            kind,
            inputs_per_charge,
            inputs: vec![None; slots],
            input_count: 0,
            charges: Charges::default(),
            bonus_time: 0,
            queued: Vec::new(),
            next_output_slot: 0,
            waiting_paths: Vec::new(),
            utilization: Utilization::default(),
        }
    }

    pub(super) fn takes_everything(&self) -> bool {
        matches!(self.kind, ProcessorKind::Hub | ProcessorKind::Trash)
    }

    /// `checkRequirements` : le peintre quadruple n'accepte une couleur que si le pin
    /// de ce quart reçoit un signal vrai.
    pub(super) fn check_requirements(&self, id: BuildingId, slot: usize, wiring: &Wiring) -> bool {
        self.kind != ProcessorKind::PainterQuad
            || slot == 0
            || is_truthy(wiring.input_value(id, slot - 1))
    }

    /// Seule la libération d'une entrée peut faire accepter un item refusé. Faux pour le
    /// peintre quadruple, qui refuse aussi les couleurs dont le signal est éteint.
    pub(super) fn refuses_until_inputs_clear(&self) -> bool {
        self.kind != ProcessorKind::PainterQuad
    }

    /// Endort `path` devant cette machine : voir [`Self::wake_waiting_paths`].
    pub(super) fn add_waiting_path(&mut self, path: BeltPathId) {
        if !self.waiting_paths.contains(&path) {
            self.waiting_paths.push(path);
        }
    }

    /// Les entrées viennent d'être vidées : réveille les chemins qui attendaient. Un chemin
    /// modifié ou supprimé entre-temps est réveillé pour rien, ou ignoré.
    pub(super) fn wake_waiting_paths(&mut self, paths: &mut SlotMap<BeltPathId, BeltPath>) {
        for id in self.waiting_paths.drain(..) {
            if let Some(path) = paths.get_mut(id) {
                path.wake();
            }
        }
    }

    /// `tryTakeItem`.
    pub(super) fn try_take(&mut self, item: Item, slot: usize) -> bool {
        if self.takes_everything() {
            if self.input_count < self.inputs.len() {
                self.inputs[self.input_count] = Some(item);
            } else {
                self.inputs.push(Some(item));
            }
            self.input_count += 1;
            return true;
        }
        if self.inputs[slot].is_some() {
            return false;
        }
        self.inputs[slot] = Some(item);
        self.input_count += 1;
        true
    }

    /// `canProcess`.
    pub(super) fn can_process(
        &self,
        id: BuildingId,
        wiring: &Wiring,
        registry: &ShapeRegistry,
    ) -> bool {
        if self.kind != ProcessorKind::PainterQuad {
            return self.input_count >= self.inputs_per_charge;
        }
        // Peintre quadruple : il faut la forme, au moins un quart activé, et la couleur
        // de chaque quart activé dont la forme a quelque chose.
        let Some(Item::Shape(shape)) = self.inputs[0] else {
            return false;
        };
        let enabled: [bool; 4] = std::array::from_fn(|i| is_truthy(wiring.input_value(id, i)));
        if !enabled.contains(&true) {
            return false;
        }
        let def = registry.get(shape);
        (0..4).all(|i| {
            !enabled[i]
                || self.inputs[1 + i].is_some()
                || def.layers().iter().all(|layer| layer[i].is_none())
        })
    }

    /// Nombre d'items en attente d'entrée (pour l'affichage et les tests).
    pub fn input_count(&self) -> usize {
        self.input_count
    }
}

pub(super) fn processor_for(b: &Building) -> Option<Processor> {
    use ProcessorKind as P;
    let slots = b.world_slots().acceptors.len();
    let (kind, per_charge) = match (b.kind, b.variant) {
        (BuildingKind::Balancer, _) => (P::Balancer, 1),
        (BuildingKind::Cutter, Variant::Quad) => (P::CutterQuad, 1),
        (BuildingKind::Cutter, _) => (P::Cutter, 1),
        (BuildingKind::Rotater, Variant::Ccw) => (P::RotaterCcw, 1),
        (BuildingKind::Rotater, Variant::Rotate180) => (P::Rotater180, 1),
        (BuildingKind::Rotater, _) => (P::Rotater, 1),
        (BuildingKind::Stacker, _) => (P::Stacker, 2),
        (BuildingKind::Mixer, _) => (P::Mixer, 2),
        (BuildingKind::Painter, Variant::Double) => (P::PainterDouble, 3),
        (BuildingKind::Painter, Variant::Quad) => (P::PainterQuad, 5),
        (BuildingKind::Painter, _) => (P::Painter, 2),
        (BuildingKind::Trash, _) => (P::Trash, 1),
        (BuildingKind::Hub, _) => (P::Hub, 1),
        (BuildingKind::Reader, _) => (P::Reader, 1),
        _ => return None,
    };
    Some(Processor::new(kind, per_charge, slots))
}

/// `startNewCharge` et les `process_*` du JS.
pub(super) fn start_new_charge(p: &mut Processor, ejector_slots: usize, ctx: &mut TickContext<'_>) {
    use ProcessorKind as P;
    let shape = |i: usize, p: &Processor| match p.inputs.get(i).copied().flatten() {
        Some(Item::Shape(id)) => Some(id),
        _ => None,
    };
    let color = |i: usize, p: &Processor| match p.inputs.get(i).copied().flatten() {
        Some(Item::Color(c)) => Some(c),
        _ => None,
    };
    let mut out = Vec::new();
    match p.kind {
        P::Balancer => {
            for i in 0..2 {
                if let Some(item) = p.inputs.get(i).copied().flatten() {
                    let preferred = p.next_output_slot % ejector_slots.max(1);
                    p.next_output_slot += 1;
                    out.push(OutItem {
                        item,
                        required_slot: None,
                        preferred_slot: Some(preferred),
                    });
                }
            }
        }
        P::Cutter | P::CutterQuad => {
            if let Some(id) = shape(0, p) {
                let def = *ctx.registry.get(id);
                let parts: Vec<_> = if p.kind == P::Cutter {
                    def.cut_half().to_vec()
                } else {
                    def.cut_quad().to_vec()
                };
                for (i, part) in parts.into_iter().enumerate() {
                    if part.is_empty() {
                        continue;
                    }
                    out.push(OutItem {
                        item: Item::Shape(ctx.registry.intern(part)),
                        required_slot: Some(i),
                        preferred_slot: None,
                    });
                }
            }
        }
        P::Rotater | P::RotaterCcw | P::Rotater180 => {
            if let Some(id) = shape(0, p) {
                let def = ctx.registry.get(id);
                let rotated = match p.kind {
                    P::Rotater => def.rotate_cw(),
                    P::RotaterCcw => def.rotate_ccw(),
                    _ => def.rotate_180(),
                };
                out.push(OutItem::any(Item::Shape(ctx.registry.intern(rotated))));
            }
        }
        P::Stacker => {
            if let (Some(lower), Some(upper)) = (shape(0, p), shape(1, p)) {
                let stacked = ctx.registry.get(lower).stack(ctx.registry.get(upper));
                out.push(OutItem::any(Item::Shape(ctx.registry.intern(stacked))));
            }
        }
        P::Mixer => {
            if let (Some(a), Some(b)) = (color(0, p), color(1, p)) {
                out.push(OutItem::any(Item::Color(a.mix(b))));
            }
        }
        P::Painter => {
            if let (Some(s), Some(c)) = (shape(0, p), color(1, p)) {
                let painted = ctx.registry.get(s).paint(c);
                out.push(OutItem::any(Item::Shape(ctx.registry.intern(painted))));
            }
        }
        P::PainterDouble => {
            if let (Some(s1), Some(s2), Some(c)) = (shape(0, p), shape(1, p), color(2, p)) {
                for s in [s1, s2] {
                    let painted = ctx.registry.get(s).paint(c);
                    out.push(OutItem::any(Item::Shape(ctx.registry.intern(painted))));
                }
            }
        }
        P::PainterQuad => {
            if let Some(s) = shape(0, p) {
                let colors = [1, 2, 3, 4].map(|i| color(i, p));
                let painted = ctx.registry.get(s).paint_quadrants(colors);
                out.push(OutItem::any(Item::Shape(ctx.registry.intern(painted))));
            }
        }
        P::Reader => {
            if let Some(item) = p.inputs[0] {
                out.push(OutItem::any(item));
            }
        }
        P::Trash => {}
        P::Hub => {
            for i in 0..p.input_count {
                if let Some(id) = shape(i, p)
                    && let Some(done) = ctx.hub.deliver(id, ctx.registry)
                {
                    ctx.events.push(SimEvent::LevelCompleted(done));
                }
            }
        }
    }

    // Signal `itemProduced` ; l'équilibreur et le lecteur passent `doNotTrack`.
    if !matches!(p.kind, P::Balancer | P::Reader) {
        for o in &out {
            if let Item::Shape(shape) = o.item {
                ctx.hub.analytics.on_produced(shape);
            }
        }
    }

    let original = ctx.upgrades.processor_duration(p.kind) as i64;
    let bonus = original.min(p.bonus_time);
    p.bonus_time -= bonus;
    p.charges.push(Charge {
        items: out,
        remaining: original - bonus,
    });
    p.inputs.iter_mut().for_each(|i| *i = None);
    p.input_count = 0;
}

impl Factory {
    pub(super) fn update_processors(&mut self, ctx: &mut TickContext<'_>) {
        // Champs distincts de `self` : pas besoin de copier les identifiants (une
        // allocation par tick, vue au profilage).
        for (id, p) in self.receivers.processors.iter_mut() {
            // Une charge en cours de traitement : la machine travaille.
            p.utilization.record(p.charges.remaining.max(0) as u64);
            if p.charges.remaining > 0 {
                p.charges.remaining -= TICK as i64;
                if p.charges.remaining < 0 {
                    p.bonus_time += -p.charges.remaining;
                }
            }
            if p.charges.remaining <= 0
                && p.queued.is_empty()
                && let Some(charge) = p.charges.pop()
            {
                p.queued.extend(charge.items);
            }
            if p.charges.len() < MAX_QUEUED_CHARGES && p.can_process(id, ctx.wiring, ctx.registry) {
                // `process_READER` : l'item passe et le lecteur note son passage.
                if p.kind == ProcessorKind::Reader
                    && let Some(reader) = self.readers.get_mut(id)
                {
                    reader.times.push_back(ctx.now);
                    reader.last_item = p.inputs[0];
                }
                let slots = self.ejectors.get(id).map_or(0, |e| e.slots.len());
                start_new_charge(p, slots, ctx);
                p.wake_waiting_paths(&mut self.paths);
            }
            if p.queued.is_empty() {
                continue;
            }
            let Some(ejector) = self.ejectors.get_mut(id) else {
                p.queued.clear();
                continue;
            };
            if ejector.is_full() {
                continue;
            }
            p.queued.retain(|out| {
                let slot = if let Some(required) = out.required_slot {
                    ejector.can_eject(required).then_some(required)
                } else if let Some(preferred) = out.preferred_slot
                    && ejector.can_eject(preferred)
                {
                    Some(preferred)
                } else {
                    ejector.first_free_slot()
                };
                match slot {
                    Some(slot) => !ejector.try_eject(slot, out.item),
                    None => true,
                }
            });
        }
    }
}
