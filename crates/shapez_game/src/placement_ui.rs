//! Placement des bâtiments : sélection, fantôme, rotation (R), variantes (T), pipette
//! (Q), pose au clic, glisser de convoyeurs et de câbles, suppression (X ou clic
//! droit) sur la couche affichée.
//! Port simplifié de `hud/parts/building_placer.js` et `building_placer_logic.js`.

use bevy::prelude::*;
use shapez_core::{Direction, Rotation, TilePos};
use shapez_sim::{
    building::{BuildingKind, Layer, Variant},
    placement::{Placement, SimCommand},
    unlocks::{available_variants, is_unlocked},
};

use crate::{
    AppState,
    buildings_view::building_sprite,
    camera::{CameraSet, MainCamera, RightDrag, world_to_tile},
    editing_ui::{EditingSet, Editor},
    i18n::{building_name, t},
    keybindings::{self, Action, just_pressed, tk_with},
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
}

/// Variante sélectionnée parmi celles déverrouillées.
fn current_variant(kind: BuildingKind, index: usize, sim: &Sim) -> Variant {
    let variants = available_variants(kind, &sim.hub);
    variants[index % variants.len()]
}

impl PlacementState {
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
    sim: Res<Sim>,
    layer: Res<ActiveLayer>,
    mut state: ResMut<PlacementState>,
) {
    for &kind in toolbar(layer.0) {
        if just_pressed(&keys, Action::Building(kind)) && is_unlocked(kind, &sim.hub) {
            // Retaper la même touche désélectionne, comme dans le JS.
            if state.selected == Some(kind) {
                state.selected = None;
            } else {
                state.selected = Some(kind);
                state.variant_index = 0;
            }
        }
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if just_pressed(&keys, Action::RotateWhilePlacing) {
        state.rotation = if shift {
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
        match picked {
            Some(b) => {
                state.selected = Some(b.kind);
                state.variant_index = available_variants(b.kind, &sim.hub)
                    .iter()
                    .position(|v| *v == b.variant)
                    .unwrap_or(0);
                state.rotation = b.rotation;
            }
            None => state.selected = None,
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        state.selected = None;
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

#[allow(clippy::too_many_arguments)]
fn place_and_remove(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    panel: Res<OpenPanel>,
    layer: Res<ActiveLayer>,
    mut editor: ResMut<Editor>,
    mut sim: ResMut<Sim>,
    mut state: ResMut<PlacementState>,
    mut right: ResMut<RightDrag>,
) {
    // Les clics vont au panneau ouvert ou à l'édition de masse, pas à la carte.
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if panel.is_open() || editor.is_busy() || editor.swallow || ctrl || state.over_ui {
        state.drag_last = None;
        if !mouse.pressed(MouseButton::Right) {
            *right = RightDrag::Released;
        }
        return;
    }
    // Chaque pose ou suppression rejoint l'action en cours, annulable d'un bloc.
    let mut apply = |sim: &mut Sim, command: SimCommand| {
        let tx = sim.apply_all([command]);
        editor.pending.merge(tx);
    };
    let Some(tile) = state.cursor_tile else {
        return;
    };

    // `just_pressed` compte aussi : un clic très bref peut commencer et finir dans la
    // même image, auquel cas `pressed` est déjà faux.
    let held = |b: MouseButton| mouse.pressed(b) || mouse.just_pressed(b);
    if mouse.just_pressed(MouseButton::Right) {
        *right = if state.selected.is_some() {
            // Avec un bâtiment en main, le clic droit le repose seulement
            // (`clearCursorOnDeleteWhilePlacing`, vrai par défaut).
            state.selected = None;
            RightDrag::Idle
        } else if sim.buildings.at_layer(tile, layer.0).is_some() {
            RightDrag::Delete
        } else {
            RightDrag::Pan
        };
        state.drag_last = None;
    } else if !held(MouseButton::Right) {
        *right = RightDrag::Released;
    }
    let deleting = *right == RightDrag::Delete || keys.pressed(KeyCode::KeyX);
    if held(MouseButton::Right) || keys.pressed(KeyCode::KeyX) {
        if deleting {
            // Tout ce que le curseur a survolé depuis l'image précédente, même vite.
            let from = state.drag_last.unwrap_or(tile);
            for t in tile_line(from, tile) {
                if sim.buildings.at_layer(t, layer.0).is_some() {
                    apply(
                        &mut sim,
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
            apply(&mut sim, SimCommand::Place(p));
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
                apply(&mut sim, SimCommand::Place(p));
            }
        }
        current = current.step(dir);
        if let Some(p) = state.placement_at(&sim, current) {
            apply(&mut sim, SimCommand::Place(p));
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
}
