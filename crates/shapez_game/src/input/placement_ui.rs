//! Placement des bâtiments : sélection, fantôme, rotation (R, flèches), variantes (T),
//! bâtiment suivant (Tab), pipette (Q), pose au clic, glisser de convoyeurs et de
//! câbles, planificateur de convoyeurs (Maj), suppression (X ou clic droit) sur la
//! couche affichée, copie de la valeur d'un câble (Z).
//! Port simplifié de `hud/parts/building_placer.js`, `building_placer_logic.js`,
//! `base_toolbar.js` (`cycleBuildings`) et `wires_overlay.js` (`copyWireValue`).
//!
//! Réglages appliqués : `alwaysMultiplace`, `rotationByBuilding`,
//! `clearCursorOnDeleteWhilePlacing`, `enableTunnelSmartplace` (port de
//! `systems/underground_belt.js`, absent de `shapez_sim`), `pickMinerOnPatch` et
//! `autoTunnels` (voir [`crate::input::auto_tunnels`]).

use std::collections::HashMap;

use bevy::{clipboard::Clipboard, prelude::*};
use shapez_core::{Direction, Rotation, TilePos};
use shapez_sim::{
    SimWorld,
    building::{
        Building, BuildingKind, Layer, Variant, belt_variant, tunnel_range, tunnel_variant,
    },
    placement::{Buildings, Placement, SimCommand},
    unlocks::{available_variants, is_unlocked},
    wires::{WireState, signal_code},
};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::hud_scale::HudScale,
    hud::shop::OpenPanel,
    hud::tutorial::{CurrentStep, PANEL_WIDTH},
    hud::wires_ui::{ActiveLayer, WiresUiSet},
    i18n::t,
    input::auto_tunnels::{self, Step},
    input::camera::{
        CameraSet, CameraView, MainCamera, RightDrag, TILE_SIZE, Zoom, tile_to_world, world_to_tile,
    },
    input::editing_ui::{EditingSet, Editor},
    input::keybindings::{self, Action, just_pressed, tk_with},
    input::player_input::PlayerInput,
    persistence::settings::Settings,
    render::buildings_view::{blueprint_sprite_path, blueprint_sprite_paths, building_sprite},
    render::placement_preview::SLOT_ARROW_IMAGES,
    sim::Sim,
    theme::ThemedText,
    ui_kit::game_input_allowed,
};

/// Barre de la couche normale (`HUDBuildingsToolbar`), dans l'ordre du JS.
pub const REGULAR_TOOLBAR: [BuildingKind; 16] = {
    use BuildingKind as K;
    [
        K::Belt,
        K::Balancer,
        K::UndergroundBelt,
        K::Miner,
        K::Cutter,
        K::Rotater,
        K::Stacker,
        K::Mixer,
        K::Painter,
        K::Trash,
        K::Storage,
        K::Reader,
        K::Lever,
        K::Filter,
        K::Display,
        K::ItemProducer,
    ]
};

/// Barre de la couche wires (`HUDWiresToolbar`).
pub const WIRES_TOOLBAR: [BuildingKind; 14] = {
    use BuildingKind as K;
    [
        K::Wire,
        K::WireTunnel,
        K::ConstantSignal,
        K::LogicGate,
        K::VirtualProcessor,
        K::Analyzer,
        K::Comparator,
        K::Transistor,
        K::Storage,
        K::Reader,
        K::Lever,
        K::Filter,
        K::Display,
        K::ItemProducer,
    ]
};

/// Barre d'outils de la couche.
pub fn toolbar(layer: Layer) -> &'static [BuildingKind] {
    match layer {
        Layer::Regular => &REGULAR_TOOLBAR,
        Layer::Wires => &WIRES_TOOLBAR,
    }
}

/// Rangée principale de la barre (`primaryBuildings`), seule parcourue par
/// `cycleBuildings` ; la rangée secondaire commence au stockage.
pub fn primary_toolbar(layer: Layer) -> &'static [BuildingKind] {
    match layer {
        Layer::Regular => &REGULAR_TOOLBAR[..10],
        Layer::Wires => &WIRES_TOOLBAR[..8],
    }
}

/// Libellé de la touche d'un bâtiment, s'il est sur la barre de sa couche.
pub fn toolbar_key(kind: BuildingKind) -> Option<String> {
    toolbar(kind.layer())
        .contains(&kind)
        .then(|| keybindings::label(Action::Building(kind)))
}

/// Systèmes de pose, après les interactions de la couche wires.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlacementSet;

/// État du placement en cours.
#[derive(Resource, Debug, Default, Clone)]
pub struct PlacementState {
    /// Bâtiment sélectionné, `None` = mode navigation.
    pub selected: Option<BuildingKind>,
    /// Variante demandée pour le bâtiment en main ; celle qui sera posée est donnée par
    /// [`PlacementState::current_variant`].
    variant: Variant,
    /// Dernière variante choisie pour chaque bâtiment (`preferredVariants`).
    preferred_variants: HashMap<BuildingKind, Variant>,
    pub rotation: Rotation,
    /// Tuile sous le curseur.
    pub cursor_tile: Option<TilePos>,
    /// Position du curseur dans le monde : le fantôme la suit sans se caler sur la
    /// grille.
    pub cursor_world: Option<Vec2>,
    /// Dernière tuile posée pendant un glisser.
    drag_last: Option<TilePos>,
    /// Le curseur survole la barre des bâtiments : la carte ignore les clics.
    pub over_ui: bool,
    /// Rotation partagée (`currentBaseRotationGeneral`).
    general_rotation: Rotation,
    /// Rotation retenue pour chaque bâtiment (`preferredBaseRotations`), avec le
    /// réglage `rotationByBuilding`.
    preferred_rotations: HashMap<BuildingKind, Rotation>,
    /// Bâtiment à qui appartient `rotation` en ce moment.
    rotation_owner: Option<BuildingKind>,
    /// Bâtiments posés à la main depuis la dernière lecture (`entityManuallyPlaced`) :
    /// le dialogue des émetteurs constants les vide à chaque image.
    pub manually_placed: Vec<Building>,
    /// Place du dernier bâtiment choisi dans la barre de chaque couche
    /// (`lastSelectedIndex`), point de départ de `cycleBuildings`.
    last_toolbar_index: [usize; 2],
    /// Côté du coude du planificateur : 0 = vertical d'abord, 1 = horizontal d'abord
    /// (`currentDirectionLockSide`).
    lock_side: u8,
    /// Le côté sera choisi au premier mouvement (`currentDirectionLockSideIndeterminate`).
    lock_side_open: bool,
    /// Glisser interrompu (planificateur relâché, dialogue ouvert, émetteur posé) :
    /// plus rien n'est posé avant le prochain clic (`abortDragging`).
    drag_aborted: bool,
}

/// Indice d'une couche dans les tableaux par couche.
const fn layer_index(layer: Layer) -> usize {
    match layer {
        Layer::Regular => 0,
        Layer::Wires => 1,
    }
}

/// Rotation d'un pas (`Math.round(degrees(delta.angle()) / 90) * 90`) ; un pas nul
/// donne 90°, comme `Vector.angle` du JS sur (0, 0).
fn rotation_of_step(dx: i32, dy: i32) -> Rotation {
    match (dx.signum(), dy.signum()) {
        (0, -1) => Rotation::R0,
        (0, 1) => Rotation::R180,
        (-1, 0) => Rotation::R270,
        _ => Rotation::R90,
    }
}

/// Coude du planificateur entre le début du tracé et la tuile du curseur
/// (`currentDirectionLockCorner`), en choisissant le côté au premier mouvement.
fn lock_corner(start: TilePos, mouse: TilePos, side: &mut u8, open: &mut bool) -> TilePos {
    let (dx, dy) = ((start.x - mouse.x).abs(), (start.y - mouse.y).abs());
    if dx == 0 && dy == 0 {
        // Revenu au départ : on choisira de nouveau.
        *open = true;
    } else if *open {
        *open = false;
        *side = u8::from(dx > dy);
    }
    if *side == 0 {
        TilePos::new(start.x, mouse.y)
    } else {
        TilePos::new(mouse.x, start.y)
    }
}

/// Tuiles et rotations du tracé du planificateur (`computeDirectionLockPath`) : du
/// départ au coude, puis du coude à l'arrivée. Avec `placeInverse`, départ et arrivée
/// sont échangés, mais le coude reste celui calculé depuis le départ.
fn lock_path(start: TilePos, end: TilePos, corner: TilePos) -> Vec<(TilePos, Rotation)> {
    let mut out = Vec::new();
    let (cx, cy) = (corner.x - start.x, corner.y - start.y);
    let mut rotation = rotation_of_step(cx, cy);
    let mut pos = start;
    for _ in 0..cx.abs() + cy.abs() {
        out.push((pos, rotation));
        pos = TilePos::new(pos.x + cx.signum(), pos.y + cy.signum());
    }
    let (ex, ey) = (end.x - corner.x, end.y - corner.y);
    let length = ex.abs() + ey.abs();
    if length > 0 {
        rotation = rotation_of_step(ex, ey);
        for _ in 0..=length {
            out.push((pos, rotation));
            pos = TilePos::new(pos.x + ex.signum(), pos.y + ey.signum());
        }
    } else {
        out.push((pos, rotation));
    }
    out
}

/// Bâtiments qui ont le planificateur (`getHasDirectionLockAvailable`) et s'orientent
/// seuls pendant un glisser (`getRotateAutomaticallyWhilePlacing`).
pub(crate) fn has_direction_lock(kind: BuildingKind) -> bool {
    matches!(kind, BuildingKind::Belt | BuildingKind::Wire)
}

/// Bâtiment suivant de la rangée principale (`cycleBuildings`) : ni celui en main, ni
/// un bâtiment verrouillé ; `None` s'il n'y en a pas.
fn next_in_toolbar(
    primary: &[BuildingKind],
    last_index: usize,
    backwards: bool,
    selected: Option<BuildingKind>,
    unlocked: impl Fn(BuildingKind) -> bool,
) -> Option<(usize, BuildingKind)> {
    // `safeModulo` : `last_index` peut venir de la rangée secondaire, au-delà de la
    // rangée principale.
    let len = primary.len() as i64;
    let step = if backwards { -1 } else { 1 };
    let mut index = last_index as i64;
    for _ in 0..=len {
        index = (index + step).rem_euclid(len);
        let kind = primary[index as usize];
        if Some(kind) != selected && unlocked(kind) {
            return Some((index as usize, kind));
        }
    }
    None
}

impl PlacementState {
    /// Change le bâtiment en main. Avec `rotationByBuilding`, la rotation du bâtiment
    /// quitté est retenue et celle du nouveau reprise (ou la rotation générale s'il
    /// n'en a pas) ; sinon tous les bâtiments partagent la même. La variante est la
    /// dernière choisie pour ce bâtiment.
    pub fn select(&mut self, kind: Option<BuildingKind>, by_building: bool) {
        self.selected = kind;
        self.variant = kind
            .and_then(|k| self.preferred_variants.get(&k).copied())
            .unwrap_or_default();
        self.sync_rotation(by_building);
    }

    /// Variante posée pour un bâtiment en main : celle demandée si elle est débloquée,
    /// sinon la première proposée.
    pub(crate) fn current_variant(&self, kind: BuildingKind, sim: &SimWorld) -> Variant {
        let variants = available_variants(kind, sim);
        if variants.contains(&self.variant) {
            self.variant
        } else {
            variants[0]
        }
    }

    /// Choisit une variante du bâtiment en main et la retient pour la prochaine fois
    /// (`setVariant`).
    pub(crate) fn choose_variant(&mut self, variant: Variant) {
        if let Some(kind) = self.selected {
            self.variant = variant;
            self.preferred_variants.insert(kind, variant);
        }
    }

    /// Passe à la variante suivante, ou précédente (`cycleVariants`).
    fn cycle_variant(&mut self, backwards: bool, sim: &SimWorld) {
        let Some(kind) = self.selected else {
            return;
        };
        let variants = available_variants(kind, sim);
        let current = self.current_variant(kind, sim);
        let index = variants.iter().position(|&v| v == current).unwrap_or(0);
        let step = if backwards { variants.len() - 1 } else { 1 };
        self.choose_variant(variants[(index + step) % variants.len()]);
    }

    /// Range la rotation courante chez son propriétaire et prend celle du bâtiment en
    /// main ; utile aussi quand un autre module a vidé `selected` directement.
    fn sync_rotation(&mut self, by_building: bool) {
        if !by_building {
            self.rotation_owner = None;
            self.general_rotation = self.rotation;
            return;
        }
        if self.rotation_owner == self.selected {
            return;
        }
        match self.rotation_owner {
            Some(owner) => {
                self.preferred_rotations.insert(owner, self.rotation);
            }
            None => self.general_rotation = self.rotation,
        }
        self.rotation = self
            .selected
            .and_then(|k| self.preferred_rotations.get(&k).copied())
            .unwrap_or(self.general_rotation);
        self.rotation_owner = self.selected;
    }

    /// Retient la place du bâtiment en main dans chaque barre qui l'a
    /// (`onSelectedPlacementBuildingChanged`).
    fn remember_toolbar_index(&mut self) {
        let Some(kind) = self.selected else {
            return;
        };
        for layer in [Layer::Regular, Layer::Wires] {
            if let Some(i) = toolbar(layer).iter().position(|&k| k == kind) {
                self.last_toolbar_index[layer_index(layer)] = i;
            }
        }
    }

    /// Le planificateur est-il actif (`isDirectionLockActive`) ?
    pub(crate) fn direction_lock_active(&self, keys: &ButtonInput<KeyCode>) -> bool {
        self.selected.is_some_and(has_direction_lock)
            && keybindings::pressed(keys, Action::LockBeltDirection)
    }

    pub(crate) fn placement_at(&self, sim: &Sim, tile: TilePos) -> Option<Placement> {
        let kind = self.selected?;
        let variant = self.current_variant(kind, sim);
        let mut p = Placement::new(kind, tile, self.rotation).with_variant(variant);
        match kind {
            BuildingKind::Belt => {
                (p.rotation, p.rotation_variant) = sim.buildings.optimal_belt(tile, self.rotation);
            }
            BuildingKind::UndergroundBelt => {
                (p.rotation, p.rotation_variant) =
                    sim.buildings.optimal_tunnel(tile, self.rotation, variant);
            }
            BuildingKind::Wire => {
                (p.rotation, p.rotation_variant) = sim.buildings.optimal_wire(tile, variant);
            }
            _ => {}
        }
        Some(p)
    }

    /// Tuile du tunnel auquel celui en main se relierait s'il était posé en `tile`
    /// (`connectedEntities` de `computeOptimalDirectionAndRotationVariantAtTile`).
    pub(crate) fn tunnel_link_at(&self, sim: &Sim, tile: TilePos) -> Option<TilePos> {
        let kind = self
            .selected
            .filter(|&k| k == BuildingKind::UndergroundBelt)?;
        let variant = self.current_variant(kind, sim);
        sim.buildings.tunnel_link(tile, self.rotation, variant).2
    }
}

/// Bâtiments qui restent en main après la pose (`getStayInPlacementMode`).
pub(crate) fn stays_in_placement_mode(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Belt | BuildingKind::UndergroundBelt | BuildingKind::Wire
    )
}

/// Le bâtiment reste-t-il en main après une pose réussie ? Oui pour les convoyeurs,
/// tunnels et câbles, avec Maj (`placeMultiple`) ou avec le réglage
/// `alwaysMultiplace`.
fn keep_after_place(kind: BuildingKind, shift: bool, always_multiplace: bool) -> bool {
    stays_in_placement_mode(kind) || shift || always_multiplace
}

/// Convoyeurs devenus inutiles entre un tunnel de sortie et son entrée
/// (`UndergroundBeltSystem.onEntityManuallyPlaced`) : on cherche l'entrée de même
/// niveau et de même sens la plus éloignée, puis, si toutes les tuiles entre les deux
/// sont des convoyeurs droits dans ce sens, on les retire.
fn smartplace_removals(buildings: &Buildings, receiver: &Building) -> Vec<TilePos> {
    if receiver.kind != BuildingKind::UndergroundBelt
        || receiver.rotation_variant != tunnel_variant::RECEIVER
    {
        return Vec::new();
    }
    let back = Direction::Bottom.rotated(receiver.rotation);
    let tier2 = receiver.variant == Variant::Tier2;
    let mut pos = receiver.origin;
    let mut entrance = None;
    for i in 0..tunnel_range(receiver.variant) {
        pos = pos.step(back);
        if let Some((_, other)) = buildings.building_at(pos)
            && other.kind == BuildingKind::UndergroundBelt
            && (other.variant == Variant::Tier2) == tier2
            && other.rotation_variant == tunnel_variant::SENDER
            && other.rotation == receiver.rotation
        {
            entrance = Some(i);
        }
    }
    let Some(distance) = entrance else {
        return Vec::new();
    };
    let mut tiles = Vec::new();
    let mut pos = receiver.origin;
    for _ in 0..distance {
        pos = pos.step(back);
        match buildings.building_at(pos) {
            Some((_, b))
                if b.kind == BuildingKind::Belt
                    && b.rotation_variant == belt_variant::STRAIGHT
                    && b.rotation == receiver.rotation =>
            {
                tiles.push(pos);
            }
            _ => return Vec::new(),
        }
    }
    tiles
}

/// Bâtiments de la couche normale que la pipette et la suppression atteignent depuis la
/// couche wires, avec le réglage `wiresLayerPickAndDelete` : les mêmes que dans le mod
/// d'origine, qui laisse le stockage de côté.
pub(crate) fn is_reachable_from_wires(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Reader
            | BuildingKind::Lever
            | BuildingKind::Filter
            | BuildingKind::Display
            | BuildingKind::ItemProducer
    )
}

/// Bâtiment visé sur cette tuile par la pipette et la suppression : celui de la couche
/// active, sinon, avec `through_wires`, celui de la couche normale qu'on peut atteindre
/// depuis la couche wires.
fn building_under_cursor(
    buildings: &Buildings,
    tile: TilePos,
    layer: Layer,
    through_wires: bool,
) -> Option<&Building> {
    let on_layer = buildings.building_at_layer(tile, layer).map(|(_, b)| b);
    on_layer.or_else(|| {
        (through_wires && layer == Layer::Wires)
            .then(|| buildings.building_at(tile))
            .flatten()
            .map(|(_, b)| b)
            .filter(|b| is_reachable_from_wires(b.kind))
    })
}

/// Suppressions d'une image du geste, de la dernière tuile traitée (`last`) à celle du
/// curseur. La tuile déjà traitée ne traverse plus la couche wires : sinon, garder la
/// touche enfoncée sur un câble supprimerait aussi le bâtiment qui est dessous.
fn swept_removals(
    buildings: &Buildings,
    last: Option<TilePos>,
    tile: TilePos,
    layer: Layer,
    through_wires: bool,
) -> Vec<SimCommand> {
    tile_line(last.unwrap_or(tile), tile)
        .into_iter()
        .filter_map(|t| {
            let through = through_wires && last != Some(t);
            let building = building_under_cursor(buildings, t, layer, through)?;
            Some(SimCommand::Remove {
                tile: t,
                layer: building.kind.layer(),
            })
        })
        .collect()
}

/// Bâtiment pris par la pipette sur une case sans bâtiment : l'extracteur s'il y a une
/// ressource dessous (`pickMinerOnPatch`, couche normale seulement).
fn pipette_on_empty_tile(
    pick_miner_on_patch: bool,
    layer: Layer,
    has_resource: bool,
    miner_unlocked: bool,
) -> Option<BuildingKind> {
    (pick_miner_on_patch && layer == Layer::Regular && has_resource && miner_unlocked)
        .then_some(BuildingKind::Miner)
}

#[derive(Component, Debug)]
struct Ghost;

/// Images du fantôme et de ses flèches, gardées en mémoire dès le démarrage, comme dans
/// le jeu d'origine. Sans cela, Bevy libère celle que le fantôme quitte (un convoyeur
/// qui tourne d'une case à l'autre) et la recharge à la suivante : le fantôme
/// disparaîtrait le temps du chargement.
#[derive(Resource, Debug)]
struct GhostImages {
    _kept: Vec<Handle<Image>>,
}

fn load_ghost_images(mut commands: Commands, assets: Res<AssetServer>) {
    let arrows = SLOT_ARROW_IMAGES.map(String::from);
    let kept = blueprint_sprite_paths()
        .into_iter()
        .chain(arrows)
        .map(|path| assets.load(path))
        .collect();
    commands.insert_resource(GhostImages { _kept: kept });
}

/// Profondeur du fantôme de placement, au-dessus des bâtiments et de la couche wires.
pub const GHOST_Z: f32 = 50.0;

#[derive(Component, Debug)]
struct ToolbarText;

#[derive(Debug, Default)]
pub struct PlacementUiPlugin;

impl Plugin for PlacementUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlacementState>()
            .init_resource::<LockAssets>()
            .add_systems(Startup, load_ghost_images)
            .add_systems(OnEnter(AppState::InGame), spawn_toolbar)
            .add_systems(
                OnExit(AppState::InGame),
                |mut state: ResMut<PlacementState>| {
                    *state = PlacementState::default();
                },
            )
            .add_systems(
                Update,
                (
                    track_cursor,
                    selection_keys,
                    copy_wire_value,
                    place_and_remove,
                    update_ghost,
                    draw_direction_lock,
                    update_toolbar,
                )
                    .chain()
                    .in_set(PlacementSet)
                    .after(CameraSet)
                    .after(EditingSet)
                    .after(WiresUiSet)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                abort_drag
                    .after(PlacementSet)
                    .run_if(in_state(AppState::InGame).and_then(not(game_input_allowed))),
            );
    }
}

/// Un dialogue ou un menu met fin au glisser en cours. [`PlacementSet`] ne tourne pas
/// pendant ce temps : sans cela, le clic qui ferme le dialogue, encore maintenu,
/// reprendrait le tracé depuis la dernière tuile posée.
fn abort_drag(mut state: ResMut<PlacementState>) {
    state.drag_last = None;
    state.drag_aborted = true;
}

fn track_cursor(
    mut state: ResMut<PlacementState>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    zoom: Res<Zoom>,
) {
    let view = CameraView::new(&window, &camera, *zoom);
    state.cursor_world = window.cursor_position().map(|c| view.screen_to_world(c));
    state.cursor_tile = state.cursor_world.map(|w| {
        let t = world_to_tile(w).floor();
        TilePos::new(t.x as i32, t.y as i32)
    });
}

fn selection_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut sim: ResMut<Sim>,
    layer: Res<ActiveLayer>,
    settings: Res<Settings>,
    zoom: Res<Zoom>,
    mut state: ResMut<PlacementState>,
) {
    let by_building = settings.rotation_by_building;
    state.sync_rotation(by_building);
    state.remember_toolbar_index();
    let inverse = keybindings::pressed(&keys, Action::RotateInverseModifier);
    for &kind in toolbar(layer.0) {
        if just_pressed(&keys, Action::Building(kind)) && is_unlocked(kind, &sim) {
            // Retaper la même touche désélectionne, comme dans le JS.
            if state.selected == Some(kind) {
                state.select(None, by_building);
            } else {
                state.select(Some(kind), by_building);
            }
        }
    }
    // `cycleBuildings` : bâtiment suivant de la rangée principale, à l'envers avec
    // Maj ; la barre est cachée en vue d'ensemble.
    if just_pressed(&keys, Action::CycleBuildings) && !zoom.is_overview() {
        let last = state.last_toolbar_index[layer_index(layer.0)];
        if let Some((index, kind)) = next_in_toolbar(
            primary_toolbar(layer.0),
            last,
            inverse,
            state.selected,
            |k| is_unlocked(k, &sim),
        ) {
            state.select(Some(kind), by_building);
            state.last_toolbar_index[layer_index(layer.0)] = index;
        }
    }
    if just_pressed(&keys, Action::RotateWhilePlacing) && state.selected.is_some() {
        state.rotation = if inverse {
            state.rotation.rotate_ccw()
        } else {
            state.rotation.rotate_cw()
        };
    }
    // `trySetRotate` : les flèches orientent directement le bâtiment en main.
    if state.selected.is_some() {
        for (action, rotation) in [
            (Action::RotateToUp, Rotation::R0),
            (Action::RotateToDown, Rotation::R180),
            (Action::RotateToRight, Rotation::R90),
            (Action::RotateToLeft, Rotation::R270),
        ] {
            if just_pressed(&keys, action) {
                state.rotation = rotation;
            }
        }
    }
    if just_pressed(&keys, Action::CycleBuildingVariants) {
        state.cycle_variant(inverse, &sim);
    }
    if just_pressed(&keys, Action::SwitchDirectionLockSide) {
        state.lock_side = 1 - state.lock_side;
    }
    // Pipette : reprend le bâtiment sous le curseur.
    if just_pressed(&keys, Action::Pipette) {
        let picked = state
            .cursor_tile
            .and_then(|t| {
                let through = settings.wires_layer_pick_and_delete;
                building_under_cursor(&sim.buildings, t, layer.0, through)
            })
            .copied()
            .filter(|b| b.kind.is_rotatable() && is_unlocked(b.kind, &sim));
        let on_empty = state
            .cursor_tile
            .filter(|&t| sim.buildings.at_layer(t, layer.0).is_none());
        match picked {
            Some(b) => {
                state.select(Some(b.kind), by_building);
                state.variant = b.variant;
                state.rotation = b.rotation;
            }
            None => {
                let miner = on_empty.and_then(|tile| {
                    let has_resource =
                        settings.pick_miner_on_patch && sim.map.resource_at(tile).is_some();
                    pipette_on_empty_tile(
                        settings.pick_miner_on_patch,
                        layer.0,
                        has_resource,
                        is_unlocked(BuildingKind::Miner, &sim),
                    )
                });
                // L'extracteur chaînable est la seule variante une fois débloqué.
                state.select(miner, by_building);
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        state.select(None, by_building);
    }
    state.remember_toolbar_index();
}

/// `copyWireValue` : copie dans le presse-papiers la valeur du câble ou de l'émetteur
/// constant sous le curseur, sur la couche wires.
fn copy_wire_value(
    input: PlayerInput,
    layer: Res<ActiveLayer>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    clipboard: Option<ResMut<Clipboard>>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    // Ctrl+Z annule : la même lettre ne copie pas en même temps.
    if layer.0 != Layer::Wires
        || input.shortcut_modifier()
        || !input.just_pressed(Action::CopyWireValue)
    {
        return;
    }
    let Some((id, building)) = state
        .cursor_tile
        .and_then(|t| sim.buildings.building_at_layer(t, Layer::Wires))
    else {
        return;
    };
    let value = match building.kind {
        BuildingKind::Wire => match sim.wiring.wire_state(id) {
            WireState::Value(value) => value,
            _ => None,
        },
        BuildingKind::ConstantSignal => building.config,
        _ => None,
    };
    let text = value.map_or_else(String::new, |v| signal_code(v, &sim.registry));
    if let Some(mut clipboard) = clipboard
        && let Err(error) = clipboard.set_text(text)
    {
        warn!("presse-papiers indisponible : {error:?}");
    }
    sfx.write(PlaySfx(if value.is_some() {
        Sfx::Copy
    } else {
        Sfx::UiError
    }));
}

/// Tuiles de `from` à `to` incluses, par l'algorithme de Bresenham (comme le
/// glisser du JS).
fn tile_line(from: TilePos, to: TilePos) -> Vec<TilePos> {
    let (mut x, mut y) = (from.x, from.y);
    let (dx, dy) = ((to.x - x).abs(), (to.y - y).abs());
    let (sx, sy) = ((to.x - x).signum(), (to.y - y).signum());
    let mut err = dx - dy;
    let mut out = vec![TilePos::new(x, y)];
    while (x, y) != (to.x, to.y) {
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            y += sy;
        }
        out.push(TilePos::new(x, y));
    }
    out
}

/// Applique une commande ; elle rejoint l'action en cours, annulable d'un bloc.
/// Renvoie le dernier bâtiment posé.
fn apply_command(sim: &mut Sim, editor: &mut Editor, command: SimCommand) -> Option<Building> {
    let tx = sim.apply_all([command]);
    let placed = tx.placed.last().map(|(_, b)| *b);
    editor.pending.merge(tx);
    placed
}

/// Touches modificatrices lues à la pose (`placementModifiers`).
#[derive(Debug, Clone, Copy, Default)]
struct Modifiers {
    /// `placeMultiple`.
    multiple: bool,
    /// `placementDisableAutoOrientation`.
    no_auto_orientation: bool,
    /// `placeInverse`.
    inverse: bool,
}

/// Pose voulue par le joueur : retourne le tunnel en main pour la sortie
/// (`getFlipOrientationAfterPlacement`, sauf avec `placementDisableAutoOrientation`),
/// retire les convoyeurs devenus inutiles sous un tunnel (`enableTunnelSmartplace`) et
/// repose le bâtiment en main s'il ne doit pas y rester.
fn place_building(
    sim: &mut Sim,
    editor: &mut Editor,
    state: &mut PlacementState,
    settings: &Settings,
    modifiers: Modifiers,
    p: Placement,
) {
    let Some(building) = apply_command(sim, editor, SimCommand::Place(p)) else {
        return;
    };
    state.manually_placed.push(building);
    // L'émetteur ouvre son dialogue : un seul par clic, sinon un glisser rapide en
    // laisserait sans valeur.
    if building.kind == BuildingKind::ConstantSignal {
        state.drag_aborted = true;
    }
    if building.kind == BuildingKind::UndergroundBelt && !modifiers.no_auto_orientation {
        state.rotation = state.rotation.then(Rotation::R180);
    }
    if settings.enable_tunnel_smartplace {
        for tile in smartplace_removals(&sim.buildings, &building) {
            apply_command(
                sim,
                editor,
                SimCommand::Remove {
                    tile,
                    layer: Layer::Regular,
                },
            );
        }
    }
    if !keep_after_place(
        building.kind,
        modifiers.multiple,
        settings.always_multiplace,
    ) {
        state.select(None, settings.rotation_by_building);
    }
}

fn place_and_remove(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    layer: Res<ActiveLayer>,
    settings: Res<Settings>,
    mut editor: ResMut<Editor>,
    mut sim: ResMut<Sim>,
    mut state: ResMut<PlacementState>,
    mut right: ResMut<RightDrag>,
    zoom: Res<Zoom>,
) {
    // Vue d'ensemble : ni pose ni suppression, et rien en main (`BuildingPlacerLogic`) ;
    // le clic droit y crée une balise.
    if zoom.is_overview() {
        if state.selected.is_some() {
            state.select(None, settings.rotation_by_building);
        }
        state.drag_last = None;
        *right = RightDrag::Idle;
        return;
    }
    // Relâcher le planificateur interrompt le glisser (`checkForDirectionLockSwitch`).
    let held = |b: MouseButton| input.mouse.pressed(b) || input.mouse.just_pressed(b);
    if keybindings::just_released(&input.keys, Action::LockBeltDirection) {
        state.drag_last = None;
        state.drag_aborted = held(MouseButton::Left);
    }
    // Les clics vont au panneau ouvert ou à l'édition de masse, pas à la carte. Avec un
    // bâtiment en main, Ctrl ne sélectionne pas : il désactive l'orientation
    // automatique (le placement passe avant la sélection dans le JS).
    let selecting = input.pressed(Action::MassSelectStart) && state.selected.is_none();
    if panel.is_open() || editor.is_busy() || editor.swallow || selecting || state.over_ui {
        state.drag_last = None;
        if !input.mouse.pressed(MouseButton::Right) {
            *right = RightDrag::Released;
        }
        return;
    }
    let modifiers = Modifiers {
        multiple: input.pressed(Action::PlaceMultiple),
        no_auto_orientation: input.pressed(Action::PlacementDisableAutoOrientation),
        inverse: input.pressed(Action::PlaceInverse),
    };
    let Some(tile) = state.cursor_tile else {
        return;
    };

    // `just_pressed` compte aussi (voir `held`) : un clic très bref peut commencer et
    // finir dans la même image, auquel cas `pressed` est déjà faux.
    if input.mouse.just_pressed(MouseButton::Right) {
        let through = settings.wires_layer_pick_and_delete;
        let on_building = building_under_cursor(&sim.buildings, tile, layer.0, through).is_some();
        *right = if state.selected.is_some() {
            if settings.clear_cursor_on_delete_while_placing || !on_building {
                // Avec un bâtiment en main, le clic droit le repose
                // (`clearCursorOnDeleteWhilePlacing`, vrai par défaut) ; sans ce
                // réglage, il supprime, et ne repose le bâtiment que sur une case
                // vide.
                state.select(None, settings.rotation_by_building);
                RightDrag::Idle
            } else {
                RightDrag::Delete
            }
        } else if on_building {
            RightDrag::Delete
        } else {
            RightDrag::Pan
        };
        state.drag_last = None;
    } else if !held(MouseButton::Right) {
        *right = RightDrag::Released;
    }
    // Ctrl+X coupe la sélection : X ne supprime pas en même temps.
    let delete_key = input.pressed(Action::DestroyUnderCursor) && !input.shortcut_modifier();
    let deleting = *right == RightDrag::Delete || delete_key;
    if held(MouseButton::Right) || delete_key {
        if deleting {
            // Tout ce que le curseur a survolé depuis l'image précédente, même vite.
            let removals = swept_removals(
                &sim.buildings,
                state.drag_last,
                tile,
                layer.0,
                settings.wires_layer_pick_and_delete,
            );
            for command in removals {
                apply_command(&mut sim, &mut editor, command);
            }
            state.drag_last = Some(tile);
        } else {
            state.drag_last = None;
        }
        return;
    }
    if input.mouse.just_pressed(MouseButton::Left) {
        state.drag_aborted = false;
    }
    if state.direction_lock_active(&input.keys) {
        direction_lock(
            &mut sim,
            &mut editor,
            &mut state,
            &settings,
            &input,
            modifiers,
            tile,
        );
        return;
    }
    if !held(MouseButton::Left) {
        state.drag_last = None;
        state.drag_aborted = false;
        return;
    }
    if state.selected.is_none() || state.drag_aborted {
        return;
    }
    let Some(last) = state
        .drag_last
        .filter(|_| !input.mouse.just_pressed(MouseButton::Left))
    else {
        if let Some(p) = state.placement_at(&sim, tile) {
            place_building(&mut sim, &mut editor, &mut state, &settings, modifiers, p);
        }
        state.drag_last = Some(tile);
        return;
    };
    if last == tile {
        return;
    }

    // Glisser : on avance tuile par tuile (X puis Y) et chaque convoyeur pointe vers
    // le suivant, comme le tracé de convoyeurs du JS ; vers le précédent avec
    // `placeInverse`, et sans orientation avec `placementDisableAutoOrientation`.
    let auto_orient =
        state.selected.is_some_and(has_direction_lock) && !modifiers.no_auto_orientation;
    let is_belt = state.selected == Some(BuildingKind::Belt);
    let mut current = last;
    while current != tile {
        let dir = if current.x != tile.x {
            if tile.x > current.x {
                Direction::Right
            } else {
                Direction::Left
            }
        } else if tile.y > current.y {
            Direction::Bottom
        } else {
            Direction::Top
        };
        if auto_orient {
            state.rotation = if modifiers.inverse {
                dir.inverted().to_rotation()
            } else {
                dir.to_rotation()
            };
        }
        if auto_orient && is_belt {
            // Réoriente la tuile précédente vers la nouvelle.
            if sim
                .buildings
                .building_at(current)
                .is_some_and(|(_, b)| b.kind == BuildingKind::Belt)
                && let Some(p) = state.placement_at(&sim, current)
            {
                apply_command(&mut sim, &mut editor, SimCommand::Place(p));
            }
        }
        current = current.step(dir);
        if let Some(p) = state.placement_at(&sim, current) {
            place_building(&mut sim, &mut editor, &mut state, &settings, modifiers, p);
        }
        if state.selected.is_none() || state.drag_aborted {
            break;
        }
    }
    state.drag_last = Some(tile);
}

/// Planificateur de convoyeurs (`lockBeltDirection`) : le clic retient le départ,
/// rien n'est posé pendant le glisser, et le relâcher pose tout le tracé en L
/// (`executeDirectionLockedPlacement`).
fn direction_lock(
    sim: &mut Sim,
    editor: &mut Editor,
    state: &mut PlacementState,
    settings: &Settings,
    input: &PlayerInput,
    modifiers: Modifiers,
    tile: TilePos,
) {
    if input.mouse.just_pressed(MouseButton::Left) {
        state.drag_last = Some(tile);
    }
    let Some(start) = state.drag_last else {
        return;
    };
    let (mut side, mut open) = (state.lock_side, state.lock_side_open);
    let corner = lock_corner(start, tile, &mut side, &mut open);
    (state.lock_side, state.lock_side_open) = (side, open);
    if input.mouse.pressed(MouseButton::Left) {
        return;
    }
    // Relâché (ou jamais tenu : le départ vient d'un glisser normal).
    state.drag_last = None;
    if !input.mouse.just_released(MouseButton::Left) {
        return;
    }
    let (from, to) = if modifiers.inverse {
        (tile, start)
    } else {
        (start, tile)
    };
    let path = lock_path(from, to, corner);
    let steps = auto_tunnel_plan(state, sim, settings, &path);
    for (i, &(t, rotation)) in path.iter().enumerate() {
        let step = steps.as_ref().map_or(Step::Belt, |s| s[i]);
        if let Some(p) = step.tunnel(t, rotation) {
            if let Some(building) = apply_command(sim, editor, SimCommand::Place(p)) {
                state.manually_placed.push(building);
            }
            continue;
        }
        if step == Step::Under {
            continue;
        }
        state.rotation = rotation;
        if let Some(p) = state.placement_at(sim, t) {
            place_building(sim, editor, state, settings, modifiers, p);
        }
        if state.selected.is_none() {
            break;
        }
    }
}

/// Couleurs du planificateur (`THEME.map.directionLock`, identiques dans les deux
/// thèmes et sur les deux couches) : pastilles et flèches pleines, tracé à 20 %.
const LOCK_OK: Color = Color::srgb(74.0 / 255.0, 237.0 / 255.0, 134.0 / 255.0);
const LOCK_ERROR: Color = Color::srgb(1.0, 137.0 / 255.0, 137.0 / 255.0);
const LOCK_BAND_ALPHA: f32 = 0.2;
/// Épaisseur du tracé (`lineWidth = 10`), en unités monde.
const LOCK_BAND_WIDTH: f32 = 10.0;
/// Au-dessus du fantôme, comme le JS qui dessine l'aperçu à sa place.
const LOCK_Z: f32 = GHOST_Z + 1.0;

/// Maillages et matériaux de l'aperçu du planificateur, créés une fois.
#[derive(Resource)]
struct LockAssets {
    circle: Handle<Mesh>,
    arrow: Handle<Mesh>,
    quad: Handle<Mesh>,
    /// `[ok, erreur]`.
    fill: [Handle<ColorMaterial>; 2],
    band: [Handle<ColorMaterial>; 2],
}

impl FromWorld for LockAssets {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let circle = meshes.add(Circle::new(1.0));
        // `makeLockIndicatorSprite` : triangle de 48 px (marge 5, hauteur 24) réduit à
        // 12 unités, soit 9,5 × 6, plus la moitié de son contour de 2 px (0,25 unité).
        let arrow = meshes.add(Triangle2d::new(
            Vec2::new(0.0, 3.5),
            Vec2::new(-5.0, -3.25),
            Vec2::new(5.0, -3.25),
        ));
        let quad = meshes.add(Rectangle::new(1.0, 1.0));
        let mut materials = world.resource_mut::<Assets<ColorMaterial>>();
        let fill = [LOCK_OK, LOCK_ERROR].map(|c| materials.add(c));
        let band = [LOCK_OK, LOCK_ERROR].map(|c| materials.add(c.with_alpha(LOCK_BAND_ALPHA)));
        Self {
            circle,
            arrow,
            quad,
            fill,
            band,
        }
    }
}

/// Élément de l'aperçu du planificateur, réutilisé d'une image à l'autre.
#[derive(Component, Debug)]
struct LockPart;

/// Rectangles du tracé en L (centre, taille), en coordonnées Bevy : un trait plein de
/// 10 unités du centre du départ à celui de l'arrivée, à bouts droits et à angle vif
/// (`lineCap` / `lineJoin` par défaut du canvas). Le premier segment couvre le carré
/// de l'angle, le second part après lui, pour ne pas doubler l'opacité au coude.
fn lock_band(start: Vec2, corner: Vec2, end: Vec2) -> Vec<(Vec2, Vec2)> {
    let half = LOCK_BAND_WIDTH / 2.0;
    let rect = |a: Vec2, b: Vec2| {
        let min = a.min(b) - Vec2::splat(half);
        let max = a.max(b) + Vec2::splat(half);
        // Les bouts sont droits : pas de débord dans le sens du trait.
        let along = (b - a).abs();
        let (min, max) = if along.x > along.y {
            (
                Vec2::new(a.x.min(b.x), min.y),
                Vec2::new(a.x.max(b.x), max.y),
            )
        } else {
            (
                Vec2::new(min.x, a.y.min(b.y)),
                Vec2::new(max.x, a.y.max(b.y)),
            )
        };
        ((min + max) / 2.0, max - min)
    };
    let mut out = Vec::new();
    let turns = corner != start && corner != end;
    if corner != start {
        let past = if turns {
            corner + (corner - start).normalize() * half
        } else {
            corner
        };
        out.push(rect(start, past));
    }
    if end != corner {
        let from = if turns {
            corner + (end - corner).normalize() * half
        } else {
            corner
        };
        out.push(rect(from, end));
    }
    out
}

/// Plan des tunnels automatiques d'un tracé du planificateur (réglage `autoTunnels`) :
/// `None` sans le réglage, pour un autre bâtiment que le convoyeur ou tant que les
/// tunnels sont verrouillés.
fn auto_tunnel_plan(
    state: &PlacementState,
    sim: &Sim,
    settings: &Settings,
    path: &[(TilePos, Rotation)],
) -> Option<Vec<Step>> {
    let tunnel = BuildingKind::UndergroundBelt;
    (settings.auto_tunnels
        && state.selected == Some(BuildingKind::Belt)
        && is_unlocked(tunnel, sim))
    .then(|| auto_tunnels::plan(&sim.buildings, path, &available_variants(tunnel, sim)))
}

/// Aperçu du planificateur (`drawDirectionLock`) : une pastille au curseur, puis une
/// grosse pastille au départ, le tracé en L en bande pâle, une pastille à l'arrivée
/// et un triangle plein par tuile qui avance en boucle, le tout en rouge si un
/// bâtiment est en travers.
fn draw_direction_lock(
    mut commands: Commands,
    mut gizmos: Gizmos,
    input: PlayerInput,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    time: Res<Time<Real>>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    assets: Res<LockAssets>,
    mut parts: Query<
        (
            &mut Mesh2d,
            &mut MeshMaterial2d<ColorMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        With<LockPart>,
    >,
) {
    let preview = match (state.cursor_world, state.selected) {
        (Some(mouse), Some(kind))
            if !zoom.is_overview() && state.direction_lock_active(&input.keys) =>
        {
            let context = LockContext {
                input: &input,
                state: &state,
                sim: &sim,
                settings: &settings,
                assets: &assets,
            };
            lock_parts(&context, time.elapsed_secs(), mouse, kind)
        }
        _ => LockPreview::default(),
    };
    // Entrées et sorties des tunnels automatiques (mod, absent du JS) : un carré.
    for &(pos, look) in &preview.tunnel_ends {
        gizmos.rect_2d(
            Isometry2d::from_translation(pos),
            Vec2::splat(TILE_SIZE * 0.7),
            [LOCK_OK, LOCK_ERROR][look],
        );
    }
    let mut wanted = preview.parts.into_iter();
    for (mut mesh, mut material, mut transform, mut visibility) in &mut parts {
        if let Some((m, mat, t)) = wanted.next() {
            mesh.0 = m;
            material.0 = mat;
            *transform = t;
            *visibility = Visibility::Inherited;
        } else {
            *visibility = Visibility::Hidden;
        }
    }
    for (m, mat, t) in wanted {
        commands.spawn((
            LockPart,
            DespawnOnExit(AppState::InGame),
            Mesh2d(m),
            MeshMaterial2d(mat),
            t,
        ));
    }
}

/// Ce que lit l'aperçu du planificateur.
struct LockContext<'a> {
    input: &'a PlayerInput<'a>,
    state: &'a PlacementState,
    sim: &'a Sim,
    settings: &'a Settings,
    assets: &'a LockAssets,
}

/// Ce que montre l'aperçu du planificateur.
#[derive(Default)]
struct LockPreview {
    /// Éléments dessinés, dans l'ordre de dessin du JS.
    parts: Vec<(Handle<Mesh>, Handle<ColorMaterial>, Transform)>,
    /// Centres des entrées et sorties de tunnels automatiques, avec leur couleur
    /// (0 : normal, 1 : erreur).
    tunnel_ends: Vec<(Vec2, usize)>,
}

/// Éléments de l'aperçu du planificateur.
fn lock_parts(cx: &LockContext, seconds: f32, mouse: Vec2, kind: BuildingKind) -> LockPreview {
    let assets = cx.assets;
    let circle = |pos: Vec2, radius: f32, z: f32, look: usize| {
        (
            assets.circle.clone(),
            assets.fill[look].clone(),
            Transform::from_translation(pos.extend(LOCK_Z + z)).with_scale(Vec3::splat(radius)),
        )
    };
    let (Some(start), Some(end)) = (cx.state.drag_last, cx.state.cursor_tile) else {
        return LockPreview {
            parts: vec![circle(mouse, 4.0, 0.0, 0)],
            ..default()
        };
    };
    // Copie : le côté choisi n'est retenu que par `place_and_remove`.
    let (mut lock_side, mut open) = (cx.state.lock_side, cx.state.lock_side_open);
    let corner = lock_corner(start, end, &mut lock_side, &mut open);
    let path = if cx.input.pressed(Action::PlaceInverse) {
        lock_path(end, start, corner)
    } else {
        lock_path(start, end, corner)
    };
    let steps = auto_tunnel_plan(cx.state, cx.sim, cx.settings, &path);
    let step = |i: usize| steps.as_ref().map_or(Step::Belt, |s| s[i]);
    // `checkForObstales` : aucun remplacement, départ et arrivée exceptés ; les tuiles
    // sous un tunnel automatique ne comptent pas.
    let obstacle = path.iter().enumerate().any(|(i, &(t, _))| {
        t != start
            && t != end
            && step(i) != Step::Under
            && cx.sim.buildings.at_layer(t, kind.layer()).is_some()
    });
    let look = usize::from(obstacle);
    let center = |t: TilePos| tile_to_world(t.x as f32 + 0.5, t.y as f32 + 0.5);
    let mut preview = LockPreview {
        parts: vec![
            circle(mouse, 4.0, 0.0, look),
            circle(center(start), 8.0, 0.01, look),
        ],
        ..default()
    };
    for (pos, size) in lock_band(center(start), center(corner), center(end)) {
        preview.parts.push((
            assets.quad.clone(),
            assets.band[look].clone(),
            Transform::from_translation(pos.extend(LOCK_Z + 0.02)).with_scale(size.extend(1.0)),
        ));
    }
    preview.parts.push(circle(center(end), 5.0, 0.03, look));
    // Flèches qui avancent d'une tuile en boucle, comme dans le JS ; pas de flèche
    // sous un tunnel automatique.
    let progress = (seconds * 1.5).fract() * TILE_SIZE;
    for (i, &(t, rotation)) in path.iter().enumerate() {
        if matches!(step(i), Step::Sender(_) | Step::Receiver(_)) {
            preview.tunnel_ends.push((center(t), look));
        }
        if i + 1 == path.len() || matches!(step(i), Step::Under | Step::Sender(_)) {
            continue;
        }
        let forward = Direction::Top.rotated(rotation).offset();
        let forward = Vec2::new(forward.0 as f32, -(forward.1 as f32));
        let pos = center(t) + forward * progress;
        preview.parts.push((
            assets.arrow.clone(),
            assets.fill[look].clone(),
            Transform::from_translation(pos.extend(LOCK_Z + 0.04))
                .with_rotation(Quat::from_rotation_arc_2d(Vec2::Y, forward)),
        ));
    }
    preview
}

/// Fantôme du bâtiment en main (`drawRegularPlacement`) : son sprite de plan
/// (`getBlueprintSprite`) suit le curseur sans se caler sur la grille, la tuile visée
/// étant marquée à part (voir [`crate::render::placement_preview`]). Rien en vue
/// d'ensemble, où l'on ne pose pas.
fn update_ghost(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut ghost: Query<(Entity, &mut Sprite, &mut Transform), With<Ghost>>,
) {
    // Le planificateur remplace le fantôme par son tracé.
    let placement = state
        .cursor_tile
        .filter(|_| !state.direction_lock_active(&keys) && !zoom.is_overview())
        .and_then(|t| state.placement_at(&sim, t));
    let (Some(p), Some(cursor)) = (placement, state.cursor_world) else {
        for (entity, ..) in &ghost {
            commands.entity(entity).despawn();
        }
        return;
    };
    let building = p.building();
    let (mut sprite, mut transform) =
        building_sprite(&building, &assets, GHOST_Z, settings.upright_trash);
    sprite.image = assets.load(blueprint_sprite_path(&building));
    // `origin = worldPos / tileSize - (0.5, 0.5)` : la tuile d'origine est centrée sur
    // le curseur, quelle que soit la rotation.
    let origin_center = tile_to_world(p.origin.x as f32 + 0.5, p.origin.y as f32 + 0.5);
    transform.translation += (cursor - origin_center).extend(0.0);
    match ghost.single_mut() {
        Ok((_, mut s, mut t)) => {
            *s = sprite;
            *t = transform;
        }
        Err(_) => {
            commands.spawn((Ghost, DespawnOnExit(AppState::InGame), sprite, transform));
        }
    }
}

fn spawn_toolbar(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        ToolbarText,
        Pickable::IGNORE,
        ThemedText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: px(12),
            left: px(12),
            ..default()
        },
    ));
}

fn update_toolbar(
    sim: Res<Sim>,
    editor: Res<Editor>,
    layer: Res<ActiveLayer>,
    tutorial: Res<CurrentStep>,
    scale: Res<HudScale>,
    mut text: Single<(&mut Text, &mut Node), With<ToolbarText>>,
) {
    let (text, node) = &mut *text;
    // À droite du panneau du tutoriel, quand il occupe le coin.
    let left = if tutorial.0.is_some() {
        scale.px(PANEL_WIDTH + 20.0)
    } else {
        px(12)
    };
    if node.left != left {
        node.left = left;
    }
    let mut s = String::new();
    if layer.0 == Layer::Wires {
        s.push_str(&t("port.hud.wiresLayer"));
        s.push_str("  ");
    }
    if let Some(bp) = &editor.blueprint {
        let stock = sim
            .hub
            .stored_by_key(shapez_sim::editing::BLUEPRINT_SHAPE, &sim.registry);
        let key = if sim.mode().is_creative() {
            "port.hud.blueprintFree"
        } else {
            "port.hud.blueprint"
        };
        s.push('\n');
        s.push_str(&tk_with(
            key,
            &[
                ("count", &bp.len().to_string()),
                ("cost", &bp.cost(&sim).to_string()),
                ("stock", &stock.to_string()),
            ],
        ));
    } else if !editor.selection.is_empty() {
        s.push('\n');
        s.push_str(&tk_with(
            "port.hud.selection",
            &[("count", &editor.selection.len().to_string())],
        ));
    }
    if let Some((message, _)) = &editor.message {
        s.push_str(&format!("\n{message}"));
    }
    let s = s.trim_start().to_string();
    if text.0 != s {
        text.0 = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::MenuOverlay;

    #[test]
    fn tile_line_visits_every_tile_between_two_points() {
        let line = tile_line(TilePos::new(0, 0), TilePos::new(3, 1));
        assert_eq!(line.first(), Some(&TilePos::new(0, 0)));
        assert_eq!(line.last(), Some(&TilePos::new(3, 1)));
        // Chaque pas avance d'au plus une tuile sur chaque axe.
        for pair in line.windows(2) {
            assert!((pair[1].x - pair[0].x).abs() <= 1 && (pair[1].y - pair[0].y).abs() <= 1);
        }
        assert_eq!(tile_line(TilePos::new(2, 2), TilePos::new(2, 2)).len(), 1);
    }

    #[test]
    fn rotation_is_remembered_per_building_with_the_setting() {
        let mut state = PlacementState::default();
        state.select(Some(BuildingKind::Cutter), true);
        state.rotation = Rotation::R90;
        state.select(Some(BuildingKind::Miner), true);
        // L'extracteur n'a pas de rotation retenue : rotation générale (0°).
        assert_eq!(state.rotation, Rotation::R0);
        state.rotation = Rotation::R180;
        state.select(Some(BuildingKind::Cutter), true);
        assert_eq!(state.rotation, Rotation::R90);
        // Un autre module vide la main : la rotation du découpeur reste la sienne.
        state.selected = None;
        state.sync_rotation(true);
        assert_eq!(state.rotation, Rotation::R0);
        state.select(Some(BuildingKind::Miner), true);
        assert_eq!(state.rotation, Rotation::R180);

        // Sans le réglage : une seule rotation pour tous.
        let mut state = PlacementState::default();
        state.select(Some(BuildingKind::Cutter), false);
        state.rotation = Rotation::R90;
        state.select(Some(BuildingKind::Miner), false);
        assert_eq!(state.rotation, Rotation::R90);
    }

    #[test]
    fn the_last_chosen_variant_is_remembered_per_building() {
        use shapez_sim::hub_goals::Reward;
        let mut sim = SimWorld::new(0);
        sim.hub.grant_reward(Reward::PainterDouble);
        let painter = BuildingKind::Painter;
        let mut state = PlacementState::default();
        state.select(Some(painter), false);
        assert_eq!(state.current_variant(painter, &sim), Variant::Default);
        state.cycle_variant(true, &sim);
        assert_eq!(state.current_variant(painter, &sim), Variant::Double);
        state.cycle_variant(false, &sim);
        assert_eq!(state.current_variant(painter, &sim), Variant::Default);
        state.choose_variant(Variant::Mirrored);

        // Un autre bâtiment garde la sienne ; le peintre retrouve son choix.
        state.select(Some(BuildingKind::Cutter), false);
        assert_eq!(
            state.current_variant(BuildingKind::Cutter, &sim),
            Variant::Default
        );
        state.select(Some(painter), false);
        assert_eq!(state.current_variant(painter, &sim), Variant::Mirrored);

        // Une variante verrouillée laisse la place à la première proposée.
        state.choose_variant(Variant::Quad);
        assert_eq!(state.current_variant(painter, &sim), Variant::Default);
    }

    #[test]
    fn only_belts_tunnels_and_wires_stay_in_hand_by_default() {
        assert!(keep_after_place(BuildingKind::Belt, false, false));
        assert!(keep_after_place(
            BuildingKind::UndergroundBelt,
            false,
            false
        ));
        assert!(keep_after_place(BuildingKind::Wire, false, false));
        assert!(!keep_after_place(BuildingKind::Cutter, false, false));
        assert!(keep_after_place(BuildingKind::Cutter, true, false));
        assert!(keep_after_place(BuildingKind::Cutter, false, true));
    }

    #[test]
    fn pipette_picks_the_miner_on_a_resource() {
        assert_eq!(
            pipette_on_empty_tile(true, Layer::Regular, true, true),
            Some(BuildingKind::Miner)
        );
        assert_eq!(
            pipette_on_empty_tile(false, Layer::Regular, true, true),
            None
        );
        assert_eq!(pipette_on_empty_tile(true, Layer::Wires, true, true), None);
        assert_eq!(
            pipette_on_empty_tile(true, Layer::Regular, false, true),
            None
        );
        assert_eq!(
            pipette_on_empty_tile(true, Layer::Regular, true, false),
            None
        );
    }

    #[test]
    fn cycle_buildings_skips_the_held_and_locked_ones() {
        let primary = primary_toolbar(Layer::Regular);
        assert_eq!(primary.last(), Some(&BuildingKind::Trash));
        assert_eq!(
            primary_toolbar(Layer::Wires).last(),
            Some(&BuildingKind::Transistor)
        );
        let all = |_| true;
        let belt = Some(BuildingKind::Belt);
        assert_eq!(
            next_in_toolbar(primary, 0, false, belt, all),
            Some((1, BuildingKind::Balancer))
        );
        assert_eq!(
            next_in_toolbar(primary, 0, true, belt, all),
            Some((9, BuildingKind::Trash))
        );
        // Après le stockage (rangée secondaire, place 10), on repart du début.
        assert_eq!(
            next_in_toolbar(primary, 10, false, None, all),
            Some((1, BuildingKind::Balancer))
        );
        let only_belt_and_miner = |k| matches!(k, BuildingKind::Belt | BuildingKind::Miner);
        assert_eq!(
            next_in_toolbar(primary, 0, false, belt, only_belt_and_miner),
            Some((3, BuildingKind::Miner))
        );
        assert_eq!(
            next_in_toolbar(primary, 0, false, belt, |k| k == BuildingKind::Belt),
            None
        );
    }

    #[test]
    fn direction_lock_picks_its_side_on_the_first_move() {
        let start = TilePos::new(0, 0);
        let (mut side, mut open) = (0, true);
        // Plus large que haut : horizontal d'abord.
        let corner = lock_corner(start, TilePos::new(3, 1), &mut side, &mut open);
        assert_eq!((corner, side, open), (TilePos::new(3, 0), 1, false));
        // Le côté reste, même si le curseur part en hauteur.
        let corner = lock_corner(start, TilePos::new(1, 5), &mut side, &mut open);
        assert_eq!(corner, TilePos::new(1, 0));
        // Retour au départ : on choisira de nouveau.
        lock_corner(start, start, &mut side, &mut open);
        assert!(open);
        let corner = lock_corner(start, TilePos::new(1, 5), &mut side, &mut open);
        assert_eq!((corner, side), (TilePos::new(0, 5), 0));
    }

    #[test]
    fn direction_lock_band_does_not_overlap_at_the_corner() {
        let (start, corner, end) = (Vec2::ZERO, Vec2::new(64.0, 0.0), Vec2::new(64.0, 96.0));
        let band = lock_band(start, corner, end);
        // Premier segment : du départ jusqu'au bord extérieur du coude, bouts droits.
        assert_eq!(band[0], (Vec2::new(34.5, 0.0), Vec2::new(69.0, 10.0)));
        // Second segment : du bord du coude à l'arrivée, sans recouvrir le premier.
        assert_eq!(band[1], (Vec2::new(64.0, 50.5), Vec2::new(10.0, 91.0)));
        // Tracé droit : un seul segment, pile entre les deux centres.
        assert_eq!(
            lock_band(start, start, corner),
            vec![(Vec2::new(32.0, 0.0), Vec2::new(64.0, 10.0))]
        );
    }

    #[test]
    fn direction_lock_path_turns_once() {
        let path = lock_path(TilePos::new(0, 0), TilePos::new(3, 2), TilePos::new(0, 2));
        assert_eq!(
            path,
            vec![
                (TilePos::new(0, 0), Rotation::R180),
                (TilePos::new(0, 1), Rotation::R180),
                (TilePos::new(0, 2), Rotation::R90),
                (TilePos::new(1, 2), Rotation::R90),
                (TilePos::new(2, 2), Rotation::R90),
                (TilePos::new(3, 2), Rotation::R90),
            ]
        );
        // Ligne droite : la dernière tuile garde le sens du tracé.
        let up = lock_path(TilePos::new(0, 3), TilePos::new(0, 0), TilePos::new(0, 0));
        assert_eq!(up.len(), 4);
        assert!(up.iter().all(|&(_, r)| r == Rotation::R0));
        // Un seul point : 90°, comme `Vector.angle` du JS sur (0, 0).
        let one = TilePos::new(5, 5);
        assert_eq!(lock_path(one, one, one), vec![(one, Rotation::R90)]);
        assert_eq!(rotation_of_step(-2, 0), Rotation::R270);
    }

    fn put(b: &mut Buildings, kind: BuildingKind, tile: TilePos, rotation_variant: u8) {
        let mut p = Placement::new(kind, tile, Rotation::R0);
        p.rotation_variant = rotation_variant;
        b.place(p, &mut Vec::new()).unwrap();
    }

    #[test]
    fn wires_layer_reaches_the_pinned_buildings_with_the_setting() {
        let mut b = Buildings::default();
        let reachable = [
            BuildingKind::Reader,
            BuildingKind::Lever,
            BuildingKind::Filter,
            BuildingKind::Display,
            BuildingKind::ItemProducer,
        ];
        // Une ligne par bâtiment : les filtres font deux tuiles de large.
        for (y, kind) in (0..).zip(reachable) {
            let tile = TilePos::new(0, y);
            put(&mut b, kind, tile, 0);
            let kind_at = |layer, through| {
                building_under_cursor(&b, tile, layer, through).map(|found| found.kind)
            };
            assert_eq!(kind_at(Layer::Wires, true), Some(kind));
            assert_eq!(kind_at(Layer::Wires, false), None);
            assert_eq!(kind_at(Layer::Regular, false), Some(kind));
        }
        for (y, kind) in (10..).step_by(4).zip([
            BuildingKind::Belt,
            BuildingKind::Cutter,
            BuildingKind::Storage,
        ]) {
            let tile = TilePos::new(0, y);
            put(&mut b, kind, tile, 0);
            assert!(building_under_cursor(&b, tile, Layer::Wires, true).is_none());
        }
    }

    /// Partie où tout est débloqué, avec les ressources que lit le placement.
    fn placement_app() -> App {
        let mut sim = Sim::default();
        for def in shapez_sim::hub_goals::LEVELS {
            sim.hub.grant_reward(def.reward);
        }
        let mut app = App::new();
        app.insert_resource(sim)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Zoom>()
            .init_resource::<OpenPanel>()
            .init_resource::<Editor>()
            .init_resource::<RightDrag>();
        app
    }

    /// Partie en couche wires, tout débloqué, un filtre (tourné) sous le curseur.
    fn wires_layer_app(enabled: bool) -> App {
        let tile = TilePos::new(5, 5);
        let mut app = placement_app();
        let mut sim = app.world_mut().resource_mut::<Sim>();
        sim.apply_all([SimCommand::Place(Placement::new(
            BuildingKind::Filter,
            tile,
            Rotation::R90,
        ))]);
        assert!(sim.buildings.building_at(tile).is_some());
        app.insert_resource(ActiveLayer(Layer::Wires))
            .insert_resource(Settings {
                wires_layer_pick_and_delete: enabled,
                ..default()
            })
            .insert_resource(PlacementState {
                cursor_tile: Some(tile),
                ..default()
            })
            .add_systems(Update, (selection_keys, place_and_remove).chain());
        app
    }

    #[test]
    fn pipette_and_deletion_work_from_the_wires_layer_with_the_setting() {
        for enabled in [true, false] {
            // Pipette : le bâtiment et sa rotation.
            let mut app = wires_layer_app(enabled);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyQ);
            app.update();
            let state = app.world().resource::<PlacementState>();
            assert_eq!(state.selected, enabled.then_some(BuildingKind::Filter));
            if enabled {
                assert_eq!(state.rotation, Rotation::R90);
            }

            // Suppression, à la touche puis au clic droit.
            let mut app = wires_layer_app(enabled);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyX);
            app.update();
            assert_eq!(app.world().resource::<Sim>().buildings.is_empty(), enabled);

            let mut app = wires_layer_app(enabled);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Right);
            app.update();
            assert_eq!(app.world().resource::<Sim>().buildings.is_empty(), enabled);
        }
    }

    /// Le bouton de la souris passe à l'image suivante (`mouse_button_input_system`).
    fn next_frame(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.update();
    }

    fn move_cursor(app: &mut App, x: i32, y: i32) {
        app.world_mut().resource_mut::<PlacementState>().cursor_tile = Some(TilePos::new(x, y));
    }

    fn press_left(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
    }

    fn release_left(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
    }

    /// Partie avec `kind` en main, qui y reste après la pose (`alwaysMultiplace`), et
    /// le placement suspendu pendant un dialogue comme dans le jeu.
    fn multiplace_app(kind: BuildingKind) -> App {
        let mut app = placement_app();
        app.insert_resource(ActiveLayer(kind.layer()))
            .insert_resource(Settings {
                always_multiplace: true,
                ..default()
            })
            .insert_resource(PlacementState {
                selected: Some(kind),
                ..default()
            })
            .add_systems(
                Update,
                (
                    place_and_remove.run_if(game_input_allowed),
                    abort_drag.run_if(not(game_input_allowed)),
                )
                    .chain(),
            );
        app
    }

    fn building_count(app: &App) -> usize {
        app.world().resource::<Sim>().buildings.len()
    }

    #[test]
    fn the_click_closing_a_dialog_places_nothing() {
        for kind in [BuildingKind::ConstantSignal, BuildingKind::Wire] {
            let mut app = multiplace_app(kind);
            move_cursor(&mut app, 11, 11);
            press_left(&mut app);
            app.update();
            assert_eq!(building_count(&app), 1, "{kind:?}");

            // Le dialogue s'ouvre ; le bouton est relâché pendant ce temps
            // (le menu suspend le placement par la même condition).
            app.insert_resource(MenuOverlay::Pause);
            next_frame(&mut app);
            release_left(&mut app);
            next_frame(&mut app);

            // Le choix ferme le dialogue dès l'appui, le bouton encore maintenu.
            move_cursor(&mut app, 10, 10);
            press_left(&mut app);
            app.insert_resource(MenuOverlay::None);
            next_frame(&mut app);
            move_cursor(&mut app, 9, 10);
            next_frame(&mut app);
            assert_eq!(building_count(&app), 1, "{kind:?}");

            // Le clic suivant pose de nouveau.
            release_left(&mut app);
            next_frame(&mut app);
            press_left(&mut app);
            app.update();
            assert_eq!(building_count(&app), 2, "{kind:?}");
        }
    }

    #[test]
    fn dragging_places_a_single_constant_signal() {
        let mut app = multiplace_app(BuildingKind::ConstantSignal);
        move_cursor(&mut app, 10, 10);
        press_left(&mut app);
        app.update();
        // Glisser rapide, avant que le dialogue ne soit ouvert.
        move_cursor(&mut app, 14, 10);
        next_frame(&mut app);
        assert_eq!(building_count(&app), 1);
    }

    #[test]
    fn deleting_a_wire_spares_the_building_below_until_the_next_press() {
        let mut b = Buildings::default();
        let (tile, next) = (TilePos::new(0, 0), TilePos::new(1, 0));
        put(&mut b, BuildingKind::Reader, tile, 0);
        put(&mut b, BuildingKind::Wire, tile, 0);
        put(&mut b, BuildingKind::Lever, next, 0);
        let remove = |tile, layer| SimCommand::Remove { tile, layer };

        // Premier appui : le câble, pas le lecteur.
        assert_eq!(
            swept_removals(&b, None, tile, Layer::Wires, true),
            vec![remove(tile, Layer::Wires)]
        );
        b.remove_at(tile, Layer::Wires, &mut Vec::new()).unwrap();
        // Touche toujours enfoncée : le lecteur reste, l'interrupteur voisin part.
        assert!(swept_removals(&b, Some(tile), tile, Layer::Wires, true).is_empty());
        assert_eq!(
            swept_removals(&b, Some(tile), next, Layer::Wires, true),
            vec![remove(next, Layer::Regular)]
        );
        // Nouvel appui : le lecteur part à son tour, avec le réglage seulement.
        assert_eq!(
            swept_removals(&b, None, tile, Layer::Wires, true),
            vec![remove(tile, Layer::Regular)]
        );
        assert!(swept_removals(&b, None, tile, Layer::Wires, false).is_empty());
    }

    #[test]
    fn smartplace_removes_straight_belts_between_tunnels() {
        // Entrée en (0, 3), convoyeurs vers le haut en (0, 2) et (0, 1), sortie en (0, 0).
        let mut b = Buildings::default();
        let tunnel = BuildingKind::UndergroundBelt;
        put(&mut b, tunnel, TilePos::new(0, 3), tunnel_variant::SENDER);
        for y in 1..=2 {
            put(
                &mut b,
                BuildingKind::Belt,
                TilePos::new(0, y),
                belt_variant::STRAIGHT,
            );
        }
        put(&mut b, tunnel, TilePos::new(0, 0), tunnel_variant::RECEIVER);
        let receiver = *b.building_at(TilePos::new(0, 0)).unwrap().1;
        assert_eq!(
            smartplace_removals(&b, &receiver),
            vec![TilePos::new(0, 1), TilePos::new(0, 2)]
        );
        // L'entrée n'est pas concernée.
        let sender = *b.building_at(TilePos::new(0, 3)).unwrap().1;
        assert!(smartplace_removals(&b, &sender).is_empty());

        // Un convoyeur tourné entre les deux : on ne touche à rien.
        put(
            &mut b,
            BuildingKind::Belt,
            TilePos::new(0, 2),
            belt_variant::LEFT,
        );
        assert!(smartplace_removals(&b, &receiver).is_empty());
    }
}
