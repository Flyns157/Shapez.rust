//! Édition groupée : transactions annulables, sélection de masse et plans
//! (port de `blueprint.js` et de la logique de `hud/parts/mass_selector.js`).
//!
//! Le jeu d'origine n'a pas d'annulation ; ici chaque action du joueur produit une
//! [`Transaction`] (bâtiments posés, retirés et modifiés) que l'[`History`] sait inverser.

use std::sync::LazyLock;

use shapez_core::{Rotation, ShapeDef, TilePos};

use crate::{
    SimWorld,
    building::{Building, BuildingKind, Layer, MirrorFit, Variant, dimensions, mirrored},
    factory::Storage,
    placement::{BuildingId, CommandError, Placement, SimCommand, SimEvent},
    upgrades::{UpgradeKind, find_nice_integer_value},
};

/// Forme qui paie les plans (`getBlueprintShapeKey`).
pub const BLUEPRINT_SHAPE: &str = "CbCbCbRb:CwCwCwCw";

/// [`BLUEPRINT_SHAPE`] lue une seule fois.
pub fn blueprint_shape() -> ShapeDef {
    static SHAPE: LazyLock<ShapeDef> = LazyLock::new(|| ShapeDef::from_const_key(BLUEPRINT_SHAPE));
    *SHAPE
}

/// Effet net d'une action sur les bâtiments et, en mode créatif, sur le contenu des
/// stockages, le niveau et les améliorations.
///
/// Les identifiants ne servent qu'à réunir les étapes d'une même action : un bâtiment
/// reposé par une annulation en reçoit un nouveau. [`SimWorld::revert`] retrouve donc
/// les bâtiments par leur place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transaction {
    /// Bâtiments posés.
    pub placed: Vec<(BuildingId, Building)>,
    /// Bâtiments retirés, dans leur état d'avant l'action.
    pub removed: Vec<(BuildingId, Building)>,
    /// Bâtiments restés en place mais réglés ou réorientés, dans leur état d'avant
    /// l'action.
    pub changed: Vec<(BuildingId, Building)>,
    /// Stockages remplis ou vidés à la main, par tuile d'origine, avec leur contenu
    /// d'avant l'action.
    pub storages: Vec<(TilePos, Storage)>,
    /// Niveau d'avant l'action, si elle l'a changé.
    pub level: Option<u32>,
    /// Paliers d'avant l'action des familles qu'elle a changées.
    pub upgrades: Vec<(UpgradeKind, usize)>,
}

/// Position d'un bâtiment dans une liste ; les derniers ajoutés d'abord, ce sont eux
/// que touchent les étapes suivantes.
fn position(list: &[(BuildingId, Building)], id: BuildingId) -> Option<usize> {
    list.iter().rposition(|(i, _)| *i == id)
}

impl Transaction {
    pub fn is_empty(&self) -> bool {
        self.upgrades.is_empty() && self.is_only_upgrades()
    }

    /// L'action ne touche à rien d'autre que les améliorations.
    pub fn is_only_upgrades(&self) -> bool {
        self.placed.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && self.storages.is_empty()
            && self.level.is_none()
    }

    fn on_placed(&mut self, id: BuildingId, building: Building) {
        self.placed.push((id, building));
    }

    /// `previous` : état avant cette étape, oublié si une étape précédente avait déjà
    /// changé ou posé le bâtiment.
    fn on_changed(&mut self, id: BuildingId, previous: Building) {
        if position(&self.placed, id).is_none() && position(&self.changed, id).is_none() {
            self.changed.push((id, previous));
        }
    }

    fn on_removed(&mut self, id: BuildingId, building: Building) {
        // Posé puis retiré dans la même action : il n'a jamais existé.
        if let Some(i) = position(&self.placed, id) {
            self.placed.remove(i);
            return;
        }
        // Le retrait d'un voisin a pu le réorienter juste avant : c'est l'état d'avant
        // l'action qu'il faudra rendre.
        let before = position(&self.changed, id).map(|i| self.changed.remove(i).1);
        self.removed.push((id, before.unwrap_or(building)));
    }

    /// Comme pour les bâtiments, seul compte le contenu d'avant la première étape.
    fn on_storage_set(&mut self, tile: TilePos, previous: Storage) {
        if self.storages.iter().all(|(t, _)| *t != tile) {
            self.storages.push((tile, previous));
        }
    }

    fn on_upgrade_set(&mut self, kind: UpgradeKind, previous: usize) {
        if self.upgrades.iter().all(|(k, _)| *k != kind) {
            self.upgrades.push((kind, previous));
        }
    }

    /// Ajoute une transaction appliquée juste après (une action en plusieurs étapes,
    /// comme un glisser de convoyeurs, s'annule d'un coup).
    pub fn merge(&mut self, next: Transaction) {
        for (id, building) in next.removed {
            self.on_removed(id, building);
        }
        for (id, previous) in next.changed {
            self.on_changed(id, previous);
        }
        for (id, building) in next.placed {
            self.on_placed(id, building);
        }
        for (tile, previous) in next.storages {
            self.on_storage_set(tile, previous);
        }
        self.level = self.level.or(next.level);
        for (kind, previous) in next.upgrades {
            self.on_upgrade_set(kind, previous);
        }
    }
}

impl SimWorld {
    /// Applique des commandes, en ignorant celles qui échouent, et renvoie leur effet net.
    /// Un achat d'amélioration n'en fait pas partie : il ne s'annule pas.
    pub fn apply_all(&mut self, commands: impl IntoIterator<Item = SimCommand>) -> Transaction {
        let start = self.events.len();
        for command in commands {
            let _ = self.apply(command);
        }
        self.transaction_since(start)
    }

    /// Effet net des événements produits depuis l'indice `start`.
    fn transaction_since(&self, start: usize) -> Transaction {
        let mut tx = Transaction::default();
        for event in &self.events[start..] {
            match *event {
                SimEvent::BuildingPlaced { id, building } => tx.on_placed(id, building),
                SimEvent::BuildingChanged { id, previous, .. } => tx.on_changed(id, previous),
                SimEvent::BuildingRemoved { id, building } => tx.on_removed(id, building),
                SimEvent::StorageSet { tile, previous } => tx.on_storage_set(tile, previous),
                SimEvent::LevelSet { previous } => {
                    tx.level.get_or_insert(previous);
                }
                SimEvent::UpgradeSet { kind, previous } => tx.on_upgrade_set(kind, previous),
                SimEvent::LevelCompleted(_) | SimEvent::UpgradePurchased { .. } => {}
            }
        }
        // État final des bâtiments posés, après orientation automatique.
        for (id, building) in &mut tx.placed {
            if let Some(current) = self.buildings.get(*id) {
                *building = *current;
            }
        }
        // Un voisin réorienté puis revenu à son état de départ n'a pas changé.
        tx.changed
            .retain(|(id, before)| self.buildings.get(*id) != Some(before));
        // De même pour un stockage déjà plein, un niveau ou un palier à sa limite.
        tx.storages.retain(|(tile, before)| {
            self.storage_at(*tile)
                .is_ok_and(|(_, storage)| storage != *before)
        });
        tx.level = tx.level.filter(|&before| before != self.hub.level);
        tx.upgrades
            .retain(|&(kind, before)| self.hub.upgrade_level(kind) != before);
        tx
    }

    /// Bâtiment qui occupe la place de `building`, avec le même type et la même
    /// variante, quel que soit son identifiant.
    fn find_same(&self, building: &Building) -> Option<BuildingId> {
        self.buildings
            .building_at_layer(building.origin, building.kind.layer())
            .filter(|(_, b)| {
                (b.origin, b.kind, b.variant) == (building.origin, building.kind, building.variant)
            })
            .map(|(id, _)| id)
    }

    /// Défait une transaction : retire ce qu'elle a posé (s'il est toujours là),
    /// repose ce qu'elle a retiré (si la place est libre), puis rend leur orientation et
    /// leur réglage aux bâtiments touchés, leur contenu aux stockages, et rétablit niveau
    /// et paliers. Renvoie la transaction inverse.
    pub fn revert(&mut self, tx: &Transaction) -> Transaction {
        let start = self.events.len();
        for (_, building) in &tx.placed {
            if self.find_same(building).is_some() {
                let _ = self.apply(SimCommand::Remove {
                    tile: building.origin,
                    layer: building.kind.layer(),
                });
            }
        }
        for (_, building) in &tx.removed {
            let _ = self.apply(SimCommand::Place(Placement::of_building(building)));
        }
        // Chaque pose ou retrait a réorienté ses voisins : ceux que l'action n'avait pas
        // changés reprennent leur état, puis les autres celui d'avant l'action.
        for (id, previous) in self.transaction_since(start).changed {
            self.restore_state(id, &previous);
        }
        for (_, building) in tx.removed.iter().chain(&tx.changed) {
            if let Some(id) = self.find_same(building) {
                self.restore_state(id, building);
            }
        }
        for &(tile, storage) in &tx.storages {
            // Le stockage a pu être supprimé depuis.
            let _ = self.replace_storage(tile, storage);
        }
        if let Some(level) = tx.level {
            let _ = self.apply(SimCommand::SetLevel(level));
        }
        for &(kind, level) in &tx.upgrades {
            let _ = self.apply(SimCommand::SetUpgradeLevel { kind, level });
        }
        self.transaction_since(start)
    }

    /// Bâtiments supprimables d'une couche touchant le rectangle `a`–`b` (bornes
    /// incluses).
    pub fn buildings_in_rect(&self, a: TilePos, b: TilePos, layer: Layer) -> Vec<BuildingId> {
        let (min, max) = (
            TilePos::new(a.x.min(b.x), a.y.min(b.y)),
            TilePos::new(a.x.max(b.x), a.y.max(b.y)),
        );
        self.buildings
            .iter()
            .filter(|(_, building)| building.kind.is_removable() && building.kind.layer() == layer)
            .filter(|(_, building)| {
                let (lo, (w, h)) = building.bounds();
                lo.x <= max.x && lo.x + w > min.x && lo.y <= max.y && lo.y + h > min.y
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// Supprime une sélection (suppression de masse, ou fin d'un « couper »).
    pub fn remove_all(&mut self, ids: &[BuildingId]) -> Transaction {
        let commands: Vec<SimCommand> = ids
            .iter()
            .filter_map(|&id| self.buildings.get(id))
            .map(|b| SimCommand::Remove {
                tile: b.origin,
                layer: b.kind.layer(),
            })
            .collect();
        self.apply_all(commands)
    }

    /// Passe chaque câble de `ids` à l'autre couleur ; les autres bâtiments sont ignorés.
    /// Un câble change de couleur en étant reposé, comme quand le joueur repasse dessus :
    /// il reçoit un nouvel identifiant et les formes voisines sont recalculées.
    pub fn invert_wires(&mut self, ids: &[BuildingId]) -> Transaction {
        let commands: Vec<SimCommand> = ids
            .iter()
            .filter_map(|&id| self.buildings.get(id))
            .filter(|b| b.kind == BuildingKind::Wire)
            .map(|b| {
                let variant = match b.variant {
                    Variant::Second => Variant::Default,
                    _ => Variant::Second,
                };
                SimCommand::Place(Placement::of_building(b).with_variant(variant))
            })
            .collect();
        self.apply_all(commands)
    }

    /// Pose un plan avec son point d'ancrage en `tile`, en payant son coût en formes
    /// de plan (`tryPlace` puis `takeShapeByKey`). Les bâtiments bloqués sont sautés.
    pub fn place_blueprint(
        &mut self,
        blueprint: &Blueprint,
        tile: TilePos,
    ) -> Result<Transaction, CommandError> {
        if !blueprint.can_afford(self) {
            return Err(CommandError::CannotAfford);
        }
        let placements: Vec<Placement> = blueprint
            .placements_at(tile)
            .filter(|p| self.buildings.can_place(p).is_ok())
            .collect();
        if placements.is_empty() {
            return Err(CommandError::Blocked { tile });
        }
        let cost = blueprint.cost(self);
        let tx = self.apply_all(placements.into_iter().map(SimCommand::Place));
        let paid = self.hub.take_by_key(BLUEPRINT_SHAPE, cost, &self.registry);
        debug_assert!(paid, "coût vérifié avant la pose");
        Ok(tx)
    }
}

/// Copie de bâtiments, relative à un point d'ancrage (`Blueprint`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blueprint {
    entries: Vec<Placement>,
    /// Le plan est le reflet de l'original (un nombre impair de miroirs).
    mirrored: bool,
}

impl Blueprint {
    /// `Blueprint.fromUids` : plan des bâtiments `ids` du monde.
    pub fn from_buildings(world: &SimWorld, ids: &[BuildingId]) -> Option<Self> {
        Self::from_placements(
            ids.iter()
                .filter_map(|&id| world.buildings.get(id))
                .map(Placement::of_building)
                .collect(),
        )
    }

    /// Plan de ces bâtiments, `None` s'il n'y en a aucun. L'ancrage est leur centre moyen,
    /// arrondi comme dans le JS (`average - 0.5`, puis `floor`).
    pub fn from_placements(mut entries: Vec<Placement>) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }
        let n = entries.len() as i64;
        // Somme des doubles des centres, pour rester en entiers.
        let (mut sx, mut sy) = (0i64, 0i64);
        for p in &entries {
            let (lo, (w, h)) = p.building().bounds();
            sx += 2 * i64::from(lo.x) + i64::from(w);
            sy += 2 * i64::from(lo.y) + i64::from(h);
        }
        // floor(s / 2n - 1/2) = floor((s - n) / 2n)
        let anchor = TilePos::new(
            (sx - n).div_euclid(2 * n) as i32,
            (sy - n).div_euclid(2 * n) as i32,
        );
        for p in &mut entries {
            p.origin = TilePos::new(p.origin.x - anchor.x, p.origin.y - anchor.y);
        }
        Some(Self {
            entries,
            mirrored: false,
        })
    }

    /// Bâtiments du plan, relatifs à son ancrage.
    pub fn placements(&self) -> &[Placement] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Le plan contient-il un bâtiment de cette couche ?
    pub fn has_layer(&self, layer: Layer) -> bool {
        self.entries.iter().any(|p| p.kind.layer() == layer)
    }

    /// Bâtiments du plan posé avec son ancrage en `tile`.
    pub fn placements_at(&self, tile: TilePos) -> impl Iterator<Item = Placement> + '_ {
        self.entries.iter().map(move |p| Placement {
            origin: TilePos::new(p.origin.x + tile.x, p.origin.y + tile.y),
            ..*p
        })
    }

    /// `rotateCw` : chaque bâtiment tourne, et sa position tourne autour de l'ancrage.
    pub fn rotate_cw(&mut self) {
        for p in &mut self.entries {
            p.rotation = p.rotation.rotate_cw();
            p.original_rotation = p.original_rotation.rotate_cw();
            p.origin = p.origin.rotated(Rotation::R90);
        }
    }

    pub fn rotate_ccw(&mut self) {
        for _ in 0..3 {
            self.rotate_cw();
        }
    }

    /// Miroir gauche-droite par rapport à la tuile d'ancrage (mod « Reflection »). Chaque
    /// bâtiment garde l'emprise de son reflet et prend sa variante miroir s'il en a une.
    pub fn mirror_horizontal(&mut self) {
        for p in &mut self.entries {
            let (w, h) = dimensions(p.kind, p.variant);
            let reflection = mirrored(p.kind, p.variant, p.rotation_variant);
            // Tuile du bâtiment dont le reflet devient l'origine.
            let corner = match reflection.turn {
                Rotation::R180 => TilePos::new(0, h - 1),
                _ => TilePos::new(w - 1, 0),
            };
            let corner = p.building().local_to_world(corner);
            p.origin = TilePos::new(-corner.x, corner.y);
            p.rotation = p.rotation.inverted().then(reflection.turn);
            p.original_rotation = p.original_rotation.inverted().then(reflection.turn);
            p.variant = reflection.variant;
            p.rotation_variant = reflection.rotation_variant;
        }
        self.mirrored = !self.mirrored;
    }

    /// Miroir haut-bas : un miroir gauche-droite suivi d'un demi-tour.
    pub fn mirror_vertical(&mut self) {
        self.mirror_horizontal();
        self.rotate_cw();
        self.rotate_cw();
    }

    /// Nombre de bâtiments que le miroir n'a pas pu refléter fidèlement ; 0 si le plan
    /// est à l'endroit. Les sorties de signal d'un lecteur ou d'un stockage ne comptent
    /// que si le plan a des câbles.
    pub fn mirror_mismatches(&self) -> usize {
        if !self.mirrored {
            return 0;
        }
        let wires = self.has_layer(Layer::Wires);
        self.entries
            .iter()
            .filter(
                |p| match mirrored(p.kind, p.variant, p.rotation_variant).fit {
                    MirrorFit::Exact => false,
                    MirrorFit::SwappedSignals => wires,
                    MirrorFit::Misaligned => true,
                },
            )
            .count()
    }

    /// Coût en formes de plan ; gratuit en mode créatif.
    pub fn cost(&self, world: &SimWorld) -> u64 {
        if world.mode().is_creative() {
            0
        } else {
            blueprint_cost(self.entries.len())
        }
    }

    pub fn can_afford(&self, world: &SimWorld) -> bool {
        world.hub.stored_by_key(BLUEPRINT_SHAPE, &world.registry) >= self.cost(world)
    }

    /// `canPlace` : au moins un bâtiment trouve sa place.
    pub fn can_place_any(&self, world: &SimWorld, tile: TilePos) -> bool {
        self.placements_at(tile)
            .any(|p| world.buildings.can_place(&p).is_ok())
    }
}

/// `Blueprint.getCost` : `findNiceIntegerValue(4 × n^1.1)` pour `n` bâtiments.
#[expect(
    clippy::float_arithmetic,
    reason = "le coût des plans suit `4 × n^1.1` du JS, arrondi par `findNiceIntegerValue`"
)]
pub fn blueprint_cost(n: usize) -> u64 {
    find_nice_integer_value(4.0 * (n as f64).powf(1.1)) as u64
}

/// Piles d'annulation et de rétablissement.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
}

impl History {
    /// Nombre d'actions conservées.
    pub const LIMIT: usize = 200;

    /// Enregistre une nouvelle action ; le rétablissement n'a alors plus de sens.
    pub fn record(&mut self, tx: Transaction) {
        if tx.is_empty() {
            return;
        }
        self.redo.clear();
        self.undo.push(tx);
        if self.undo.len() > Self::LIMIT {
            self.undo.remove(0);
        }
    }

    /// Complète la dernière action enregistrée au lieu d'en créer une nouvelle (réglage
    /// d'un émetteur juste après sa pose).
    pub fn amend(&mut self, tx: Transaction) {
        let mut last = self.undo.pop().unwrap_or_default();
        last.merge(tx);
        self.record(last);
    }

    /// Annule la dernière action ; `false` s'il n'y en a pas.
    pub fn undo(&mut self, world: &mut SimWorld) -> bool {
        Self::step(&mut self.undo, &mut self.redo, world)
    }

    /// Rétablit la dernière action annulée ; `false` s'il n'y en a pas.
    pub fn redo(&mut self, world: &mut SimWorld) -> bool {
        Self::step(&mut self.redo, &mut self.undo, world)
    }

    /// Défait la dernière action de `from` et range son inverse dans `to`. Une action
    /// devenue sans effet est sautée : chaque appui change quelque chose.
    fn step(from: &mut Vec<Transaction>, to: &mut Vec<Transaction>, world: &mut SimWorld) -> bool {
        while let Some(tx) = from.pop() {
            let inverse = world.revert(&tx);
            if !inverse.is_empty() {
                to.push(inverse);
                return true;
            }
        }
        false
    }

    /// Prochaine action à annuler.
    pub fn next_undo(&self) -> Option<&Transaction> {
        self.undo.last()
    }

    /// Prochaine action à rétablir.
    pub fn next_redo(&self) -> Option<&Transaction> {
        self.redo.last()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
