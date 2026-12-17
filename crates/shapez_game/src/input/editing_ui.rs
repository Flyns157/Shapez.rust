//! Édition de masse : annuler et rétablir (Ctrl+Z, Ctrl+Y ou Ctrl+Maj+Z), sélection au
//! Ctrl+glisser (Maj pour ajouter), suppression (Suppr ou X), vidage des items (B),
//! copier (Ctrl+C), couper (Ctrl+X), coller (Ctrl+V) avec rotation (R) ; port simplifié
//! de `hud/parts/mass_selector.js` et `hud/parts/blueprint_placer.js`.
//!
//! Les touches sont celles par défaut de [`crate::input::keybindings`], réassignables ; les
//! raccourcis à lettre suivent la touche logique tant qu'ils ne sont pas réassignés :
//! Ctrl+Z annule aussi sur un clavier AZERTY.

use bevy::prelude::*;
use shapez_core::TilePos;
use shapez_sim::{
    editing::{BLUEPRINT_SHAPE, Blueprint, History, Transaction, blueprints_unlocked},
    placement::{BuildingId, CommandError},
};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::shop::OpenPanel,
    i18n::{t, tf},
    input::camera::{CameraSet, TILE_SIZE, tile_to_world},
    input::keybindings::Action,
    input::placement_ui::PlacementState,
    input::player_input::PlayerInput,
    render::buildings_view::building_sprite,
    sim::Sim,
};

/// Durée d'affichage d'un message de l'éditeur, en secondes.
const MESSAGE_SECONDS: f32 = 4.0;
const SELECTION_Z: f32 = 20.0;

/// État de l'édition de masse.
#[derive(Resource, Debug, Default)]
pub struct Editor {
    pub history: History,
    /// Action en cours (glisser de convoyeurs, suppression maintenue), enregistrée
    /// d'un bloc quand les boutons sont relâchés.
    pub pending: Transaction,
    pub selection: Vec<BuildingId>,
    /// Plan en cours de pose.
    pub blueprint: Option<Blueprint>,
    /// Dernier plan copié, pour Ctrl+V.
    last_blueprint: Option<Blueprint>,
    /// Coin de départ du rectangle de sélection.
    select_start: Option<TilePos>,
    pub message: Option<(String, Timer)>,
    /// Un clic a servi à l'édition : le placement l'ignore jusqu'au relâchement.
    pub swallow: bool,
    /// Incrémenté à chaque changement de sélection ou de plan (rendu).
    version: u64,
}

impl Editor {
    /// Une sélection ou un plan est actif : clics et Échap lui reviennent.
    pub fn is_busy(&self) -> bool {
        !self.selection.is_empty() || self.blueprint.is_some() || self.select_start.is_some()
    }

    /// Un plan a déjà été copié : Ctrl+V peut le recoller.
    pub fn has_last_blueprint(&self) -> bool {
        self.last_blueprint.is_some()
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.message = Some((
            text.into(),
            Timer::from_seconds(MESSAGE_SECONDS, TimerMode::Once),
        ));
    }

    fn flush(&mut self) {
        let tx = std::mem::take(&mut self.pending);
        self.history.record(tx);
    }

    fn touch(&mut self) {
        self.version += 1;
    }
}

/// Systèmes d'édition ; le placement de bâtiments passe après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditingSet;

#[derive(Component, Debug)]
struct SelectionMarker;

#[derive(Component, Debug)]
struct BlueprintGhost;

#[derive(Debug, Default)]
pub struct EditingUiPlugin;

impl Plugin for EditingUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Editor>()
            .add_systems(OnExit(AppState::InGame), |mut editor: ResMut<Editor>| {
                *editor = Editor::default();
            })
            .add_systems(
                Update,
                (
                    undo_keys,
                    mass_select,
                    selection_actions,
                    place_blueprint,
                    flush_pending,
                    tick_message,
                )
                    .chain()
                    .in_set(EditingSet)
                    .after(CameraSet)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                // Dans `Update`, pas `PostUpdate` : Bevy y ajoute un `Mesh2d` à chaque `Sprite`
                // apparu, par une commande qui échoue (et plante le jeu) si l'entité a été
                // supprimée entre-temps par un autre système de `PostUpdate`.
                Update,
                (draw_selection, draw_blueprint)
                    .after(crate::input::placement_ui::PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn undo_keys(input: PlayerInput, mut sim: ResMut<Sim>, mut editor: ResMut<Editor>) {
    if !input.shortcut_modifier() {
        return;
    }
    // Ctrl+Maj+annuler rétablit aussi, comme dans la plupart des logiciels.
    let undo_key = input.shortcut_key_just_pressed(Action::Undo);
    let redo = input.shortcut_key_just_pressed(Action::Redo) || (undo_key && input.shift_held());
    let undo = !redo && undo_key;
    if !(undo || redo) {
        return;
    }
    editor.flush();
    editor.selection.clear();
    editor.touch();
    let done = if undo {
        editor.history.undo(&mut sim)
    } else {
        editor.history.redo(&mut sim)
    };
    if !done {
        editor.say(t(if undo {
            "port.editing.nothingToUndo"
        } else {
            "port.editing.nothingToRedo"
        }));
    }
}

fn mass_select(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    placement: Res<PlacementState>,
    sim: Res<Sim>,
    layer: Res<crate::hud::wires_ui::ActiveLayer>,
    mut editor: ResMut<Editor>,
) {
    let Some(tile) = placement.cursor_tile else {
        return;
    };
    // Avec un bâtiment en main, le clic le pose, même avec Ctrl
    // (`placementDisableAutoOrientation`) : le JS donne la main au placement d'abord.
    if input.mouse.just_pressed(MouseButton::Left)
        && input.pressed(Action::MassSelectStart)
        && placement.selected.is_none()
        && editor.blueprint.is_none()
        && !panel.is_open()
    {
        editor.select_start = Some(tile);
        editor.swallow = true;
        editor.touch();
    }
    let Some(start) = editor.select_start else {
        return;
    };
    if input.mouse.pressed(MouseButton::Left) {
        editor.touch();
        return;
    }
    // Relâché : la sélection remplace l'ancienne, ou s'y ajoute avec Maj.
    editor.select_start = None;
    let found = sim.buildings_in_rect(start, tile, layer.0);
    if !input.pressed(Action::MassSelectSelectMultiple) {
        editor.selection.clear();
    }
    for id in found {
        if let Some(i) = editor.selection.iter().position(|&s| s == id) {
            // Maj+clic sur un bâtiment déjà choisi le retire.
            if start == tile {
                editor.selection.remove(i);
            }
        } else {
            editor.selection.push(id);
        }
    }
    editor.touch();
}

fn selection_actions(
    input: PlayerInput,
    mut sim: ResMut<Sim>,
    mut editor: ResMut<Editor>,
    mut placement: ResMut<PlacementState>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    // Les bâtiments supprimés entre-temps sortent de la sélection.
    let before = editor.selection.len();
    editor
        .selection
        .retain(|&id| sim.buildings.get(id).is_some());
    if editor.selection.len() != before {
        editor.touch();
    }

    let ctrl = input.shortcut_modifier();
    if input.shortcut_just_pressed(Action::PasteLastBlueprint) {
        match editor.last_blueprint.clone() {
            Some(bp) => {
                editor.blueprint = Some(bp);
                editor.selection.clear();
                placement.selected = None;
            }
            None => editor.say(t("port.editing.noBlueprint")),
        }
        editor.touch();
        return;
    }
    if editor.selection.is_empty() {
        return;
    }
    if input.keys.just_pressed(KeyCode::Escape) {
        editor.selection.clear();
        editor.touch();
        return;
    }
    // `massSelectClear` : vide les items de la sélection, puis l'abandonne.
    if !ctrl && input.just_pressed(Action::MassSelectClear) {
        let selection = std::mem::take(&mut editor.selection);
        sim.clear_items(&selection);
        editor.say(tf(
            "port.editing.cleared",
            &[("count", &selection.len().to_string())],
        ));
        editor.touch();
        return;
    }
    let delete = !ctrl
        && (input.just_pressed(Action::ConfirmMassDelete)
            || input.just_pressed(Action::DestroyUnderCursor));
    let copy = input.shortcut_just_pressed(Action::MassSelectCopy);
    let cut = input.shortcut_just_pressed(Action::MassSelectCut);
    if (copy || cut) && !blueprints_unlocked(&sim) {
        editor.say(t("port.editing.blueprintsLocked"));
        return;
    }
    if copy || cut {
        sfx.write(PlaySfx(Sfx::Copy));
        let bp = Blueprint::from_buildings(&sim, &editor.selection);
        editor.last_blueprint = bp.clone();
        editor.blueprint = bp;
        placement.selected = None;
    }
    if delete || cut {
        editor.flush();
        let selection = std::mem::take(&mut editor.selection);
        let tx = sim.remove_all(&selection);
        editor.history.record(tx);
    }
    if delete || cut || copy {
        editor.selection.clear();
        editor.touch();
    }
}

fn place_blueprint(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    placement: Res<PlacementState>,
    mut sim: ResMut<Sim>,
    mut editor: ResMut<Editor>,
) {
    if editor.blueprint.is_none() {
        return;
    }
    if input.keys.just_pressed(KeyCode::Escape) || input.mouse.just_pressed(MouseButton::Right) {
        editor.blueprint = None;
        editor.swallow = true;
        editor.touch();
        return;
    }
    if input.just_pressed(Action::RotateWhilePlacing) {
        let ccw = input.pressed(Action::RotateInverseModifier);
        if let Some(bp) = editor.blueprint.as_mut() {
            if ccw {
                bp.rotate_ccw();
            } else {
                bp.rotate_cw();
            }
        }
        editor.touch();
    }
    let Some(tile) = placement.cursor_tile else {
        return;
    };
    if !input.mouse.just_pressed(MouseButton::Left) || panel.is_open() {
        return;
    }
    editor.swallow = true;
    let bp = editor.blueprint.clone().expect("plan actif");
    match sim.place_blueprint(&bp, tile) {
        Ok(tx) => {
            editor.flush();
            editor.history.record(tx);
        }
        Err(CommandError::CannotAfford) => editor.say(tf(
            "port.editing.cannotAfford",
            &[("cost", &bp.cost().to_string()), ("shape", BLUEPRINT_SHAPE)],
        )),
        Err(_) => editor.say(t("port.editing.cannotPlace")),
    }
}

/// Une action à plusieurs étapes s'enregistre quand plus rien n'est maintenu.
fn flush_pending(input: PlayerInput, mut editor: ResMut<Editor>) {
    let held = input
        .mouse
        .any_pressed([MouseButton::Left, MouseButton::Right])
        || input.pressed(Action::DestroyUnderCursor);
    if !held {
        editor.swallow = false;
        if !editor.pending.is_empty() {
            editor.flush();
        }
    }
}

fn tick_message(time: Res<Time>, mut editor: ResMut<Editor>) {
    let done = editor
        .message
        .as_mut()
        .is_some_and(|(_, timer)| timer.tick(time.delta()).just_finished());
    if done {
        editor.message = None;
    }
}

/// Rectangle couvrant les tuiles `min`..=`max`.
fn tile_rect(min: TilePos, max: TilePos, color: Color, z: f32) -> (Sprite, Transform) {
    let w = (max.x - min.x + 1) as f32;
    let h = (max.y - min.y + 1) as f32;
    let center = tile_to_world(min.x as f32 + w / 2.0, min.y as f32 + h / 2.0);
    (
        Sprite::from_color(color, Vec2::new(w, h) * TILE_SIZE),
        Transform::from_translation(center.extend(z)),
    )
}

fn draw_selection(
    mut commands: Commands,
    editor: Res<Editor>,
    sim: Res<Sim>,
    placement: Res<PlacementState>,
    markers: Query<Entity, With<SelectionMarker>>,
    mut drawn: Local<Option<(u64, Option<TilePos>)>>,
) {
    let key = (editor.version, placement.cursor_tile);
    if *drawn == Some(key) {
        return;
    }
    *drawn = Some(key);
    for e in &markers {
        commands.entity(e).despawn();
    }
    let selected = Color::srgba(0.3, 0.6, 1.0, 0.35);
    for &id in &editor.selection {
        if let Some(b) = sim.buildings.get(id) {
            let (lo, (w, h)) = b.bounds();
            let max = TilePos::new(lo.x + w - 1, lo.y + h - 1);
            commands.spawn((
                SelectionMarker,
                DespawnOnExit(AppState::InGame),
                tile_rect(lo, max, selected, SELECTION_Z),
            ));
        }
    }
    if let (Some(start), Some(end)) = (editor.select_start, placement.cursor_tile) {
        let min = TilePos::new(start.x.min(end.x), start.y.min(end.y));
        let max = TilePos::new(start.x.max(end.x), start.y.max(end.y));
        commands.spawn((
            SelectionMarker,
            DespawnOnExit(AppState::InGame),
            tile_rect(min, max, Color::srgba(0.3, 0.6, 1.0, 0.18), SELECTION_Z),
        ));
    }
}

fn draw_blueprint(
    mut commands: Commands,
    editor: Res<Editor>,
    sim: Res<Sim>,
    placement: Res<PlacementState>,
    assets: Res<AssetServer>,
    ghosts: Query<Entity, With<BlueprintGhost>>,
    mut drawn: Local<Option<(u64, Option<TilePos>, u64)>>,
) {
    let key = (editor.version, placement.cursor_tile, sim.tick_count() / 30);
    if *drawn == Some(key) {
        return;
    }
    *drawn = Some(key);
    for e in &ghosts {
        commands.entity(e).despawn();
    }
    let (Some(bp), Some(tile)) = (&editor.blueprint, placement.cursor_tile) else {
        return;
    };
    let affordable = bp.can_afford(&sim);
    for p in bp.placements_at(tile) {
        let building = p.building();
        let (mut sprite, transform) = building_sprite(&building, &assets, SELECTION_Z + 1.0);
        sprite.color = if affordable && sim.buildings.can_place(&p).is_ok() {
            Color::WHITE.with_alpha(0.7)
        } else {
            Color::srgba(1.0, 0.3, 0.3, 0.5)
        };
        commands.spawn((
            BlueprintGhost,
            DespawnOnExit(AppState::InGame),
            sprite,
            transform,
        ));
    }
}
