//! Placement des bâtiments : sélection, fantôme, rotation (R), variantes (T), pipette
//! (Q), pose au clic, glisser de convoyeurs et de câbles, suppression (X ou clic
//! droit) sur la couche affichée.
//! Port simplifié de `hud/parts/building_placer.js` et `building_placer_logic.js`.
//!
//! Réglages appliqués : `alwaysMultiplace`, `rotationByBuilding`,
//! `clearCursorOnDeleteWhilePlacing`, `enableTunnelSmartplace` (port de
//! `systems/underground_belt.js`, absent de `shapez_sim`) et `pickMinerOnPatch`.

use std::collections::HashMap;

use bevy::prelude::*;
use shapez_core::{Direction, Rotation, TilePos};
use shapez_sim::{
    building::{
        Building, BuildingKind, Layer, Variant, belt_variant, tunnel_range, tunnel_variant,
    },
    placement::{Buildings, Placement, SimCommand},
    unlocks::{available_variants, is_unlocked},
};

use crate::{
    AppState,
    buildings_view::building_sprite,
    camera::{CameraSet, MainCamera, RightDrag, Zoom, world_to_tile},
    editing_ui::{EditingSet, Editor},
    i18n::{building_name, t},
    keybindings::{self, Action, just_pressed, tk_with},
    settings::Settings,
    shop::OpenPanel,
    sim::Sim,
    theme::ThemedText,
    wires_ui::{ActiveLayer, WiresUiSet},
};

/// Barre de la couche normale (`HUDBuildingsToolbar`), dans l'ordre du JS.
pub const REGULAR_TOOLBAR: [BuildingKind; 15] = {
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
    ]
};

/// Barre de la couche wires (`HUDWiresToolbar`).
pub const WIRES_TOOLBAR: [BuildingKind; 13] = {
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
    ]
};

/// Barre d'outils de la couche.
pub fn toolbar(layer: Layer) -> &'static [BuildingKind] {
    match layer {
        Layer::Regular => &REGULAR_TOOLBAR,
        Layer::Wires => &WIRES_TOOLBAR,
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
    pub variant_index: usize,
    pub rotation: Rotation,
    /// Tuile sous le curseur.
    pub cursor_tile: Option<TilePos>,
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
}

/// Variante sélectionnée parmi celles déverrouillées.
fn current_variant(kind: BuildingKind, index: usize, sim: &Sim) -> Variant {
    let variants = available_variants(kind, &sim.hub);
    variants[index % variants.len()]
}

impl PlacementState {
    /// Change le bâtiment en main. Avec `rotationByBuilding`, la rotation du bâtiment
    /// quitté est retenue et celle du nouveau reprise (ou la rotation générale s'il
    /// n'en a pas) ; sinon tous les bâtiments partagent la même.
    pub fn select(&mut self, kind: Option<BuildingKind>, by_building: bool) {
        self.selected = kind;
        self.sync_rotation(by_building);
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

    fn placement_at(&self, sim: &Sim, tile: TilePos) -> Option<Placement> {
        let kind = self.selected?;
        let variant = current_variant(kind, self.variant_index, sim);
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
}

/// Bâtiments qui restent en main après la pose (`getStayInPlacementMode`).
fn stays_in_placement_mode(kind: BuildingKind) -> bool {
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

#[derive(Component, Debug)]
struct ToolbarText;

#[derive(Debug, Default)]
pub struct PlacementUiPlugin;

impl Plugin for PlacementUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlacementState>()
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
                    place_and_remove,
                    update_ghost,
                    update_toolbar,
                )
                    .chain()
                    .in_set(PlacementSet)
                    .after(CameraSet)
                    .after(EditingSet)
                    .after(WiresUiSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn track_cursor(
    mut state: ResMut<PlacementState>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
) {
    let (camera, global) = *camera;
    state.cursor_tile = window
        .cursor_position()
        .and_then(|c| camera.viewport_to_world_2d(global, c).ok())
        .map(|w| {
            let t = world_to_tile(w).floor();
            TilePos::new(t.x as i32, t.y as i32)
        });
}

fn selection_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut sim: ResMut<Sim>,
    layer: Res<ActiveLayer>,
    settings: Res<Settings>,
    mut state: ResMut<PlacementState>,
) {
    let by_building = settings.rotation_by_building;
    state.sync_rotation(by_building);
    for &kind in toolbar(layer.0) {
        if just_pressed(&keys, Action::Building(kind)) && is_unlocked(kind, &sim.hub) {
            // Retaper la même touche désélectionne, comme dans le JS.
            if state.selected == Some(kind) {
                state.select(None, by_building);
            } else {
                state.select(Some(kind), by_building);
                state.variant_index = 0;
            }
        }
    }
    if just_pressed(&keys, Action::RotateWhilePlacing) {
        state.rotation = if keybindings::pressed(&keys, Action::RotateInverseModifier) {
            state.rotation.rotate_ccw()
        } else {
            state.rotation.rotate_cw()
        };
    }
    if just_pressed(&keys, Action::CycleBuildingVariants)
        && let Some(kind) = state.selected
    {
        state.variant_index = (state.variant_index + 1) % available_variants(kind, &sim.hub).len();
    }
    // Pipette : reprend le bâtiment sous le curseur.
    if just_pressed(&keys, Action::Pipette) {
        let picked = state
            .cursor_tile
            .and_then(|t| sim.buildings.building_at_layer(t, layer.0))
            .map(|(_, b)| *b)
            .filter(|b| b.kind.is_rotatable() && is_unlocked(b.kind, &sim.hub));
        let on_empty = state
            .cursor_tile
            .filter(|&t| sim.buildings.at_layer(t, layer.0).is_none());
        match picked {
            Some(b) => {
                state.select(Some(b.kind), by_building);
                state.variant_index = available_variants(b.kind, &sim.hub)
                    .iter()
                    .position(|v| *v == b.variant)
                    .unwrap_or(0);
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
                        is_unlocked(BuildingKind::Miner, &sim.hub),
                    )
                });
                // L'extracteur chaînable est la seule variante une fois débloqué.
                state.select(miner, by_building);
                state.variant_index = 0;
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        state.select(None, by_building);
    }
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

/// Pose voulue par le joueur : retire les convoyeurs devenus inutiles sous un tunnel
/// (`enableTunnelSmartplace`) et repose le bâtiment en main s'il ne doit pas y rester.
fn place_building(
    sim: &mut Sim,
    editor: &mut Editor,
    state: &mut PlacementState,
    settings: &Settings,
    shift: bool,
    p: Placement,
) {
    let Some(building) = apply_command(sim, editor, SimCommand::Place(p)) else {
        return;
    };
    state.manually_placed.push(building);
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
    if !keep_after_place(building.kind, shift, settings.always_multiplace) {
        state.select(None, settings.rotation_by_building);
    }
}

#[allow(clippy::too_many_arguments)]
fn place_and_remove(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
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
    // Les clics vont au panneau ouvert ou à l'édition de masse, pas à la carte.
    let selecting = keybindings::pressed(&keys, Action::MassSelectStart);
    if panel.is_open() || editor.is_busy() || editor.swallow || selecting || state.over_ui {
        state.drag_last = None;
        if !mouse.pressed(MouseButton::Right) {
            *right = RightDrag::Released;
        }
        return;
    }
    let shift = keybindings::pressed(&keys, Action::PlaceMultiple);
    let Some(tile) = state.cursor_tile else {
        return;
    };

    // `just_pressed` compte aussi : un clic très bref peut commencer et finir dans la
    // même image, auquel cas `pressed` est déjà faux.
    let held = |b: MouseButton| mouse.pressed(b) || mouse.just_pressed(b);
    if mouse.just_pressed(MouseButton::Right) {
        let on_building = sim.buildings.at_layer(tile, layer.0).is_some();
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
    let delete_key = keybindings::pressed(&keys, Action::DestroyUnderCursor)
        && !keybindings::shortcut_modifier(&keys);
    let deleting = *right == RightDrag::Delete || delete_key;
    if held(MouseButton::Right) || delete_key {
        if deleting {
            // Tout ce que le curseur a survolé depuis l'image précédente, même vite.
            let from = state.drag_last.unwrap_or(tile);
            for t in tile_line(from, tile) {
                if sim.buildings.at_layer(t, layer.0).is_some() {
                    apply_command(
                        &mut sim,
                        &mut editor,
                        SimCommand::Remove {
                            tile: t,
                            layer: layer.0,
                        },
                    );
                }
            }
            state.drag_last = Some(tile);
        } else {
            state.drag_last = None;
        }
        return;
    }
    if !held(MouseButton::Left) {
        state.drag_last = None;
        return;
    }
    if state.selected.is_none() {
        return;
    }
    let Some(last) = state
        .drag_last
        .filter(|_| !mouse.just_pressed(MouseButton::Left))
    else {
        if let Some(p) = state.placement_at(&sim, tile) {
            place_building(&mut sim, &mut editor, &mut state, &settings, shift, p);
        }
        state.drag_last = Some(tile);
        return;
    };
    if last == tile {
        return;
    }

    // Glisser : on avance tuile par tuile (X puis Y) et chaque convoyeur pointe vers
    // le suivant, comme le tracé de convoyeurs du JS.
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
        if is_belt {
            state.rotation = dir.to_rotation();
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
            place_building(&mut sim, &mut editor, &mut state, &settings, shift, p);
        }
        if state.selected.is_none() {
            break;
        }
    }
    state.drag_last = Some(tile);
}

#[allow(clippy::type_complexity)]
fn update_ghost(
    mut commands: Commands,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    assets: Res<AssetServer>,
    mut ghost: Query<(Entity, &mut Sprite, &mut Transform), With<Ghost>>,
) {
    let placement = state.cursor_tile.and_then(|t| state.placement_at(&sim, t));
    let Some(p) = placement else {
        for (entity, ..) in &ghost {
            commands.entity(entity).despawn();
        }
        return;
    };
    let building = p.building();
    let (mut sprite, transform) = building_sprite(&building, &assets, 50.0);
    sprite.color = if sim.buildings.can_place(&p).is_ok() {
        Color::WHITE.with_alpha(0.6)
    } else {
        Color::srgba(1.0, 0.3, 0.3, 0.6)
    };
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
    state: Res<PlacementState>,
    sim: Res<Sim>,
    editor: Res<Editor>,
    layer: Res<ActiveLayer>,
    mut text: Single<&mut Text, With<ToolbarText>>,
) {
    let mut s = String::new();
    if layer.0 == Layer::Wires {
        s.push_str(&t("port.hud.wiresLayer"));
        s.push_str("  ");
    }
    if let Some(bp) = &editor.blueprint {
        let stock = sim
            .hub
            .stored_by_key(shapez_sim::editing::BLUEPRINT_SHAPE, &sim.registry);
        s.push('\n');
        s.push_str(&tk_with(
            "port.hud.blueprint",
            &[
                ("count", &bp.len().to_string()),
                ("cost", &bp.cost().to_string()),
                ("stock", &stock.to_string()),
            ],
        ));
    } else if !editor.selection.is_empty() {
        s.push('\n');
        s.push_str(&tk_with(
            "port.hud.selection",
            &[("count", &editor.selection.len().to_string())],
        ));
    } else if let Some(kind) = state.selected {
        let variant = current_variant(kind, state.variant_index, &sim);
        s.push('\n');
        s.push_str(&tk_with(
            "port.hud.placing",
            &[
                ("variant", &building_name(kind, variant)),
                ("degrees", &state.rotation.degrees().to_string()),
            ],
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

    fn put(b: &mut Buildings, kind: BuildingKind, tile: TilePos, rotation_variant: u8) {
        let mut p = Placement::new(kind, tile, Rotation::R0);
        p.rotation_variant = rotation_variant;
        b.place(p, &mut Vec::new()).unwrap();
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
