//! Édition de masse : annuler et rétablir (Ctrl+Z, Ctrl+Y ou Ctrl+Maj+Z), sélection au
//! Ctrl+glisser (Maj pour ajouter, Alt pour prendre les deux couches), sélection d'un
//! convoyeur ou d'un câble entier à Alt+clic (Maj pour ajouter), suppression (Suppr ou X),
//! vidage des items (B), inversion de la couleur des câbles en mode créatif (N), copier
//! (Ctrl+C), couper (Ctrl+X), coller (Ctrl+V) avec rotation (R) et, en créatif, miroir
//! (T, Maj+T, comme le mod « Reflection ») ; port simplifié
//! de `hud/parts/mass_selector.js` et `hud/parts/blueprint_placer.js`.
//!
//! Au-delà de [`MASS_WARNING_THRESHOLD`] bâtiments, couper et supprimer demandent
//! confirmation (`confirmDelete` et `confirmCut`), sauf si le réglage
//! `disableCutDeleteWarnings` est actif.
//!
//! Les touches sont celles par défaut de [`crate::input::keybindings`], réassignables ; les
//! raccourcis à lettre suivent la touche logique tant qu'ils ne sont pas réassignés :
//! Ctrl+Z annule aussi sur un clavier AZERTY.

use std::collections::HashSet;

use bevy::{prelude::*, ui_widgets::Activate};
use shapez_core::TilePos;
use shapez_sim::{
    building::{BuildingKind, Layer},
    editing::{BLUEPRINT_SHAPE, Blueprint, History, Transaction},
    placement::{BuildingId, CommandError},
    unlocks::blueprints_unlocked,
};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::shop::OpenPanel,
    hud::wires_ui::ActiveLayer,
    i18n::{t, tf},
    input::camera::{CameraSet, TILE_SIZE, tile_to_world},
    input::keybindings::Action,
    input::placement_ui::PlacementState,
    input::player_input::PlayerInput,
    persistence::settings::Settings,
    render::buildings_view::building_sprite,
    screens::pause_menu::format_big_number_full,
    sim::Sim,
    state::MenuOverlay,
    ui_kit::{
        ButtonStyle, DialogSpec, InGameDialog, Modal, UiPalette, game_input_allowed,
        spawn_confirm_dialog,
    },
};

/// Au-delà de ce nombre de bâtiments sélectionnés, couper et supprimer demandent
/// confirmation (`selectedUids.size > 100` dans `mass_selector.js`).
pub const MASS_WARNING_THRESHOLD: usize = 100;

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
    /// Plan de la collection d'où vient celui en main, tant qu'aucun autre ne l'a remplacé.
    library_id: Option<u64>,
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

    /// Un rectangle de sélection est en cours de tracé.
    pub fn is_selecting(&self) -> bool {
        self.select_start.is_some()
    }

    /// La sélection ou le plan en main contient des bâtiments de la couche wires.
    pub fn holds_wires(&self, sim: &Sim) -> bool {
        self.blueprint
            .as_ref()
            .is_some_and(|bp| bp.has_layer(Layer::Wires))
            || self
                .selection
                .iter()
                .filter_map(|&id| sim.buildings.get(id))
                .any(|b| b.kind.layer() == Layer::Wires)
    }

    /// La sélection contient au moins un câble.
    pub fn has_selected_wires(&self, sim: &Sim) -> bool {
        self.selection
            .iter()
            .filter_map(|&id| sim.buildings.get(id))
            .any(|b| b.kind == BuildingKind::Wire)
    }

    /// Un plan a déjà été copié : Ctrl+V peut le recoller.
    pub fn has_last_blueprint(&self) -> bool {
        self.last_blueprint.is_some()
    }

    /// Dernier plan copié.
    pub(crate) fn last_blueprint(&self) -> Option<&Blueprint> {
        self.last_blueprint.as_ref()
    }

    /// Prend en main le plan `id` de la collection, comme s'il venait d'être copié. Le clic
    /// en cours ne le pose pas.
    pub(crate) fn hold_blueprint(&mut self, id: u64, blueprint: Blueprint) {
        self.library_id = Some(id);
        self.last_blueprint = Some(blueprint.clone());
        self.blueprint = Some(blueprint);
        self.selection.clear();
        self.swallow = true;
        self.touch();
    }

    /// Repose le plan en main. Le clic en cours n'agit pas sur la carte.
    pub(crate) fn release_blueprint(&mut self) {
        self.blueprint = None;
        self.swallow = true;
        self.touch();
    }

    /// Plan de la collection en main, tourné ou non.
    pub(crate) fn held_library_id(&self) -> Option<u64> {
        self.library_id.filter(|_| self.blueprint.is_some())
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

    /// Enregistre une action complète, après celle qui serait en cours.
    pub(crate) fn record(&mut self, tx: Transaction) {
        self.flush();
        self.history.record(tx);
    }

    /// Rattache une étape à la dernière action : les deux s'annulent ensemble.
    pub(crate) fn amend(&mut self, tx: Transaction) {
        self.flush();
        self.history.amend(tx);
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
            .add_observer(on_mass_confirm)
            .add_systems(OnExit(AppState::InGame), |mut editor: ResMut<Editor>| {
                *editor = Editor::default();
            })
            .add_systems(
                Update,
                (
                    undo_keys,
                    mass_select,
                    select_line,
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
                Update,
                undo_upgrades_in_shop.run_if(in_state(AppState::InGame)),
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

/// Sens d'un raccourci d'annulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryStep {
    Undo,
    Redo,
}

/// Raccourci d'annulation tapé à cette image. Ctrl+Maj+annuler rétablit aussi, comme
/// dans la plupart des logiciels.
fn history_shortcut(input: &PlayerInput) -> Option<HistoryStep> {
    if !input.shortcut_modifier() {
        return None;
    }
    let undo_key = input.shortcut_key_just_pressed(Action::Undo);
    if input.shortcut_key_just_pressed(Action::Redo) || (undo_key && input.shift_held()) {
        Some(HistoryStep::Redo)
    } else {
        undo_key.then_some(HistoryStep::Undo)
    }
}

/// Dans le menu des améliorations du mode créatif, l'annulation porte sur les paliers
/// changés en dernier. Elle s'arrête à la première action sur l'usine, que le menu cache.
fn undo_upgrades_in_shop(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    modals: Query<(), With<Modal>>,
    overlay: Option<Res<MenuOverlay>>,
    mut sim: ResMut<Sim>,
    mut editor: ResMut<Editor>,
) {
    if *panel != OpenPanel::Shop
        || modals.iter().count() != 1
        || overlay.is_some_and(|overlay| overlay.is_open())
    {
        return;
    }
    let Some(step) = history_shortcut(&input) else {
        return;
    };
    let history = &mut editor.history;
    let next = match step {
        HistoryStep::Undo => history.next_undo(),
        HistoryStep::Redo => history.next_redo(),
    };
    if next.is_some_and(Transaction::is_only_upgrades) {
        match step {
            HistoryStep::Undo => history.undo(&mut sim),
            HistoryStep::Redo => history.redo(&mut sim),
        };
    }
}

/// Rien pendant un menu ou un dialogue : Ctrl+Z y corrige le texte tapé, pas l'usine.
fn undo_keys(
    input: PlayerInput,
    modals: Query<(), With<Modal>>,
    overlay: Option<Res<MenuOverlay>>,
    mut sim: ResMut<Sim>,
    mut editor: ResMut<Editor>,
) {
    if !game_input_allowed(overlay, modals) {
        return;
    }
    let Some(step) = history_shortcut(&input) else {
        return;
    };
    editor.flush();
    editor.selection.clear();
    editor.touch();
    let (done, nothing) = match step {
        HistoryStep::Undo => (editor.history.undo(&mut sim), "port.editing.nothingToUndo"),
        HistoryStep::Redo => (editor.history.redo(&mut sim), "port.editing.nothingToRedo"),
    };
    if !done {
        editor.say(t(nothing));
    }
}

fn mass_select(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    placement: Res<PlacementState>,
    sim: Res<Sim>,
    layer: Res<ActiveLayer>,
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
    // Comme Maj, Alt compte au relâchement : les deux couches au lieu de l'affichée.
    let layers: &[Layer] = if input.pressed(Action::MassSelectAllLayers) {
        &[Layer::Regular, Layer::Wires]
    } else {
        &[layer.0]
    };
    let found = layers
        .iter()
        .flat_map(|&layer| sim.buildings_in_rect(start, tile, layer));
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

/// Touche de [`Action::MassSelectLine`] et clic gauche : sélectionne en entier le
/// convoyeur ou le câble visé sur la couche affichée. Avec Maj, la ligne s'ajoute à la
/// sélection, ou en sort si elle y était déjà toute. Ailleurs que sur une ligne, le clic
/// garde son rôle habituel (déplacer la carte, basculer un levier).
fn select_line(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    placement: Res<PlacementState>,
    sim: Res<Sim>,
    layer: Res<ActiveLayer>,
    mut editor: ResMut<Editor>,
) {
    // La sélection au rectangle passe d'abord : Ctrl+Alt+glisser prend les deux couches.
    if !input.mouse.just_pressed(MouseButton::Left)
        || !input.pressed(Action::MassSelectLine)
        || input.pressed(Action::MassSelectStart)
        || placement.selected.is_some()
        || placement.over_ui
        || editor.blueprint.is_some()
        || panel.is_open()
    {
        return;
    }
    let Some(tile) = placement.cursor_tile else {
        return;
    };
    let line = sim.buildings.line_at(tile, layer.0);
    if line.is_empty() {
        return;
    }
    if input.pressed(Action::MassSelectSelectMultiple) {
        let selected: HashSet<BuildingId> = editor.selection.iter().copied().collect();
        if line.iter().all(|id| selected.contains(id)) {
            let line: HashSet<BuildingId> = line.into_iter().collect();
            editor.selection.retain(|id| !line.contains(id));
        } else {
            let added = line.into_iter().filter(|id| !selected.contains(id));
            editor.selection.extend(added);
        }
    } else {
        editor.selection = line;
    }
    editor.swallow = true;
    editor.touch();
}

/// Action de masse en attente de confirmation (bouton OK du dialogue).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum MassConfirm {
    Delete,
    Cut,
}

impl MassConfirm {
    /// Clé du dialogue (`dialogs.massDeleteConfirm`, `dialogs.massCutConfirm`).
    fn dialog_key(self) -> &'static str {
        match self {
            Self::Delete => "dialogs.massDeleteConfirm",
            Self::Cut => "dialogs.massCutConfirm",
        }
    }
}

/// Couper ou supprimer `count` bâtiments demande-t-il confirmation ?
fn needs_confirmation(count: usize, settings: &Settings) -> bool {
    !settings.disable_cut_delete_warnings && count > MASS_WARNING_THRESHOLD
}

/// `showWarning` : ANNULER (vert, Échap) et OK (rouge, Entrée). La sélection reste en
/// place jusqu'au choix.
fn spawn_mass_confirm(commands: &mut Commands, ui: &UiPalette, action: MassConfirm, count: usize) {
    let key = action.dialog_key();
    let parts = spawn_confirm_dialog(
        commands,
        ui.get(),
        DialogSpec::new(t(&format!("{key}.title"))).text(tf(
            &format!("{key}.desc"),
            &[(
                "count",
                &format_big_number_full(count as u64, &t("global.thousandsDivider")),
            )],
        )),
        ((), t("dialogs.buttons.cancel")),
        (action, t("dialogs.buttons.ok"), ButtonStyle::Red),
    );
    commands.entity(parts.root).insert(InGameDialog);
}

fn on_mass_confirm(
    activate: On<Activate>,
    buttons: Query<(&MassConfirm, &ChildOf)>,
    dialogs: Query<&crate::ui_kit::DialogButtons>,
    // L'observateur voit tous les boutons, y compris hors de la partie (menu
    // principal), où `Sim` n'existe pas.
    sim: Option<ResMut<Sim>>,
    mut editor: ResMut<Editor>,
    mut placement: ResMut<PlacementState>,
    mut sfx: MessageWriter<PlaySfx>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: Commands,
) {
    let (Ok((&action, &ChildOf(row))), Some(mut sim)) = (buttons.get(activate.event_target()), sim)
    else {
        return;
    };
    if let Ok(row) = dialogs.get(row) {
        commands.entity(row.dialog).try_despawn();
    }
    // Le clic sur OK ne doit pas poser un bâtiment ou un plan dans la même image.
    mouse.clear_just_pressed(MouseButton::Left);
    match action {
        MassConfirm::Delete => do_delete(&mut sim, &mut editor),
        MassConfirm::Cut => do_cut(&mut sim, &mut editor, &mut placement, &mut sfx),
    }
}

/// `doDelete` : supprime la sélection, en une seule étape d'annulation.
fn do_delete(sim: &mut Sim, editor: &mut Editor) {
    let selection = std::mem::take(&mut editor.selection);
    let tx = sim.remove_all(&selection);
    editor.record(tx);
    editor.touch();
}

/// Inverse la couleur des câbles sélectionnés, en une seule étape d'annulation. La
/// sélection reste en place, avec les nouveaux identifiants des câbles reposés.
fn do_invert_wires(sim: &mut Sim, editor: &mut Editor) {
    let tx = sim.invert_wires(&editor.selection);
    if tx.is_empty() {
        return;
    }
    editor
        .selection
        .retain(|&id| sim.buildings.get(id).is_some());
    editor.selection.extend(tx.placed.iter().map(|&(id, _)| id));
    editor.record(tx);
    editor.touch();
}

/// Copie la sélection dans le presse-papiers et le plan en main.
fn do_copy(
    sim: &Sim,
    editor: &mut Editor,
    placement: &mut PlacementState,
    sfx: &mut MessageWriter<PlaySfx>,
) {
    sfx.write(PlaySfx(Sfx::Copy));
    let bp = Blueprint::from_buildings(sim, &editor.selection);
    editor.last_blueprint = bp.clone();
    editor.blueprint = bp;
    editor.library_id = None;
    placement.selected = None;
}

/// `doCut` : copie, puis supprime.
fn do_cut(
    sim: &mut Sim,
    editor: &mut Editor,
    placement: &mut PlacementState,
    sfx: &mut MessageWriter<PlaySfx>,
) {
    do_copy(sim, editor, placement, sfx);
    do_delete(sim, editor);
}

fn selection_actions(
    input: PlayerInput,
    settings: Res<Settings>,
    ui: UiPalette,
    modals: Query<(), With<Modal>>,
    mut commands: Commands,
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
    // Un dialogue ouvert (confirmation en attente…) garde le clavier pour lui.
    if !modals.is_empty() {
        return;
    }

    let ctrl = input.shortcut_modifier();
    if input.shortcut_just_pressed(Action::PasteLastBlueprint) {
        match editor.last_blueprint.clone() {
            Some(bp) => {
                editor.blueprint = Some(bp);
                editor.library_id = None;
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
    if !ctrl && sim.mode().is_creative() && input.just_pressed(Action::MassSelectInvertWires) {
        do_invert_wires(&mut sim, &mut editor);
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
    let count = editor.selection.len();
    if cut {
        if needs_confirmation(count, &settings) {
            spawn_mass_confirm(&mut commands, &ui, MassConfirm::Cut, count);
        } else {
            do_cut(&mut sim, &mut editor, &mut placement, &mut sfx);
        }
    } else if copy {
        do_copy(&sim, &mut editor, &mut placement, &mut sfx);
        editor.selection.clear();
        editor.touch();
    } else if delete {
        if needs_confirmation(count, &settings) {
            spawn_mass_confirm(&mut commands, &ui, MassConfirm::Delete, count);
        } else {
            do_delete(&mut sim, &mut editor);
        }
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
    // Prendre un bâtiment en main lâche le plan, comme dans le JS
    // (`selectedPlacementBuildingChanged`) : sinon T et R agiraient sur les deux.
    if placement.selected.is_some() {
        editor.blueprint = None;
        editor.touch();
        return;
    }
    if input.keys.just_pressed(KeyCode::Escape) || input.mouse.just_pressed(MouseButton::Right) {
        editor.release_blueprint();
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
    if sim.mode().is_creative() && input.just_pressed(Action::CycleBuildingVariants) {
        let vertical = input.pressed(Action::RotateInverseModifier);
        mirror_blueprint(&mut editor, vertical);
    }
    let Some(tile) = placement.cursor_tile else {
        return;
    };
    if !input.mouse.just_pressed(MouseButton::Left) || placement.over_ui || panel.is_open() {
        return;
    }
    editor.swallow = true;
    let bp = editor.blueprint.clone().expect("plan actif");
    match sim.place_blueprint(&bp, tile) {
        Ok(tx) => editor.record(tx),
        Err(CommandError::CannotAfford) => editor.say(tf(
            "port.editing.cannotAfford",
            &[
                ("cost", &bp.cost(&sim).to_string()),
                ("shape", BLUEPRINT_SHAPE),
            ],
        )),
        Err(_) => editor.say(t("port.editing.cannotPlace")),
    }
}

/// Retourne le plan en main, et prévient si des bâtiments n'ont pas de version miroir.
fn mirror_blueprint(editor: &mut Editor, vertical: bool) {
    let Some(bp) = editor.blueprint.as_mut() else {
        return;
    };
    if vertical {
        bp.mirror_vertical();
    } else {
        bp.mirror_horizontal();
    }
    let mismatches = bp.mirror_mismatches();
    // L'avertissement du miroir précédent ne vaut plus pour le plan remis à l'endroit.
    editor.message = None;
    if mismatches > 0 {
        editor.say(tf(
            "port.editing.mirrorMismatch",
            &[("count", &mismatches.to_string())],
        ));
    }
    editor.touch();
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
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    ghosts: Query<Entity, With<BlueprintGhost>>,
    mut drawn: Local<Option<(u64, Option<TilePos>, u64, bool)>>,
) {
    let key = (
        editor.version,
        placement.cursor_tile,
        sim.tick_count() / 30,
        settings.upright_trash,
    );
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
        // Les câbles passent au-dessus des bâtiments du même plan, comme sur la carte.
        let z = match building.kind.layer() {
            Layer::Regular => SELECTION_Z + 1.0,
            Layer::Wires => SELECTION_Z + 2.0,
        };
        let (mut sprite, transform) =
            building_sprite(&building, &assets, z, settings.upright_trash);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mass_actions_ask_above_one_hundred_buildings() {
        let mut settings = Settings::default();
        assert!(!needs_confirmation(0, &settings));
        assert!(!needs_confirmation(MASS_WARNING_THRESHOLD, &settings));
        assert!(needs_confirmation(MASS_WARNING_THRESHOLD + 1, &settings));
        // `disableCutDeleteWarnings` retire le dialogue.
        settings.disable_cut_delete_warnings = true;
        assert!(!needs_confirmation(5000, &settings));
    }

    /// Partie réduite à l'édition de masse, avec `count` convoyeurs sélectionnés.
    fn app_with_selection(count: i32, warnings_disabled: bool) -> App {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            placement::{Placement, SimCommand},
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_observer(on_mass_confirm)
            .add_message::<PlaySfx>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<PlacementState>()
            .insert_resource(Settings {
                disable_cut_delete_warnings: warnings_disabled,
                ..default()
            })
            .add_systems(Update, selection_actions);
        let mut sim = Sim::default();
        let mut editor = Editor::default();
        for x in 0..count {
            let placement = Placement::new(BuildingKind::Belt, TilePos::new(x, 20), Rotation::R0);
            let id = sim.apply(SimCommand::Place(placement)).unwrap().unwrap();
            editor.selection.push(id);
        }
        app.insert_resource(sim).insert_resource(editor);
        app
    }

    fn press_delete(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(crate::input::keybindings::key(Action::ConfirmMassDelete));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn belts(app: &App) -> usize {
        app.world().resource::<Sim>().buildings.len()
    }

    #[test]
    fn deleting_many_buildings_waits_for_ok() {
        let mut app = app_with_selection(101, false);
        press_delete(&mut app);
        // Dialogue ouvert, rien n'est supprimé et la sélection reste.
        assert_eq!(belts(&app), 101);
        assert_eq!(app.world().resource::<Editor>().selection.len(), 101);
        let ok = app
            .world_mut()
            .query_filtered::<Entity, With<MassConfirm>>()
            .single(app.world())
            .unwrap();
        // Une nouvelle pression pendant le dialogue n'en ouvre pas un second.
        press_delete(&mut app);
        let mut modals = app.world_mut().query_filtered::<(), With<Modal>>();
        assert_eq!(modals.iter(app.world()).count(), 1);

        app.world_mut().trigger(Activate { entity: ok });
        app.update();
        assert_eq!(belts(&app), 0);
        assert!(app.world().resource::<Editor>().selection.is_empty());
        assert_eq!(modals.iter(app.world()).count(), 0);
    }

    #[test]
    fn small_deletions_and_disabled_warnings_skip_the_dialog() {
        for (count, disabled) in [(100, false), (150, true)] {
            let mut app = app_with_selection(count, disabled);
            press_delete(&mut app);
            assert_eq!(belts(&app), 0);
            let mut modals = app.world_mut().query_filtered::<(), With<Modal>>();
            assert_eq!(modals.iter(app.world()).count(), 0);
        }
    }

    /// Tape Ctrl + la touche qui imprime `c`, avec ou sans Maj.
    fn press_ctrl(app: &mut App, c: &str, shift: bool) {
        use bevy::input::keyboard::Key;
        let world = app.world_mut();
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        if shift {
            keys.press(KeyCode::ShiftLeft);
        }
        world
            .resource_mut::<ButtonInput<Key>>()
            .press(Key::Character(c.into()));
        app.update();
        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world.resource_mut::<ButtonInput<Key>>().reset_all();
    }

    #[test]
    fn ctrl_z_and_ctrl_y_walk_the_history() {
        let mut app = app_with_selection(3, false);
        app.add_systems(Update, undo_keys.before(selection_actions));
        press_delete(&mut app);
        assert_eq!(belts(&app), 0);
        press_ctrl(&mut app, "z", false);
        assert_eq!(belts(&app), 3);
        press_ctrl(&mut app, "y", false);
        assert_eq!(belts(&app), 0);
        press_ctrl(&mut app, "z", false);
        press_ctrl(&mut app, "Z", true);
        assert_eq!(belts(&app), 0);
        // Rien à rétablir : un message le dit.
        press_ctrl(&mut app, "y", false);
        assert_eq!(belts(&app), 0);
        assert!(app.world().resource::<Editor>().message.is_some());
    }

    #[test]
    fn ctrl_z_is_left_to_an_open_dialog() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            placement::{Placement, SimCommand},
        };
        let mut app = app_with_selection(101, false);
        app.add_systems(Update, undo_keys.before(selection_actions));
        let belt = Placement::new(BuildingKind::Belt, TilePos::new(0, 30), Rotation::R0);
        let tx = app
            .world_mut()
            .resource_mut::<Sim>()
            .apply_all([SimCommand::Place(belt)]);
        app.world_mut().resource_mut::<Editor>().record(tx);
        // La confirmation de suppression s'ouvre.
        press_delete(&mut app);
        press_ctrl(&mut app, "z", false);
        assert_eq!(belts(&app), 102);
        let dialog = app
            .world_mut()
            .query_filtered::<Entity, With<Modal>>()
            .single(app.world())
            .unwrap();
        app.world_mut().despawn(dialog);
        press_ctrl(&mut app, "z", false);
        assert_eq!(belts(&app), 101);
    }

    /// Trace un rectangle de sélection de `from` à `to`, `keys` maintenues.
    fn drag_select(app: &mut App, keys: &[KeyCode], from: TilePos, to: TilePos) {
        let world = app.world_mut();
        for &key in keys {
            world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        }
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        world.resource_mut::<PlacementState>().cursor_tile = Some(from);
        app.update();
        let world = app.world_mut();
        let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        mouse.release(MouseButton::Left);
        world.resource_mut::<PlacementState>().cursor_tile = Some(to);
        app.update();
        let world = app.world_mut();
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    }

    #[test]
    fn alt_selects_and_deletes_on_both_layers() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            placement::{Placement, SimCommand},
        };
        // Trois convoyeurs, et un câble au-dessus du deuxième.
        let mut app = app_with_selection(3, false);
        app.init_resource::<ActiveLayer>()
            .init_resource::<OpenPanel>()
            .add_systems(Update, mass_select.before(selection_actions));
        let wire = Placement::new(BuildingKind::Wire, TilePos::new(1, 20), Rotation::R0);
        app.world_mut()
            .resource_mut::<Sim>()
            .apply_all([SimCommand::Place(wire)]);
        let (from, to) = (TilePos::new(0, 20), TilePos::new(2, 20));
        let selected = |app: &App| {
            let editor = app.world().resource::<Editor>();
            let wires = editor.holds_wires(app.world().resource::<Sim>());
            (editor.selection.len(), wires)
        };

        // Sans Alt : la couche affichée seulement.
        drag_select(&mut app, &[KeyCode::ControlLeft], from, to);
        assert_eq!(selected(&app), (3, false));
        app.world_mut().resource_mut::<ActiveLayer>().0 = Layer::Wires;
        drag_select(&mut app, &[KeyCode::ControlLeft], from, to);
        assert_eq!(selected(&app), (1, true));
        // Avec Alt : les deux, quelle que soit la couche affichée.
        for layer in [Layer::Wires, Layer::Regular] {
            app.world_mut().resource_mut::<ActiveLayer>().0 = layer;
            drag_select(
                &mut app,
                &[KeyCode::ControlLeft, KeyCode::AltLeft],
                from,
                to,
            );
            assert_eq!(selected(&app), (4, true));
        }
        press_delete(&mut app);
        assert_eq!(belts(&app), 0);
    }

    /// Partie où [`select_line`] tourne après [`mass_select`] : une ligne de cinq
    /// convoyeurs en y = 20, une de deux en y = 22, et trois câbles au-dessus de la
    /// première.
    fn app_with_lines() -> App {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            placement::{Placement, SimCommand},
        };
        let mut app = app_with_selection(0, false);
        app.init_resource::<ActiveLayer>()
            .init_resource::<OpenPanel>()
            .add_systems(
                Update,
                (mass_select, select_line, flush_pending)
                    .chain()
                    .before(selection_actions),
            );
        let row = |kind, n, y| {
            (0..n).map(move |x| {
                SimCommand::Place(Placement::new(kind, TilePos::new(x, y), Rotation::R90))
            })
        };
        app.world_mut().resource_mut::<Sim>().apply_all(
            row(BuildingKind::Belt, 5, 20)
                .chain(row(BuildingKind::Belt, 2, 22))
                .chain(row(BuildingKind::Wire, 3, 20)),
        );
        app
    }

    fn selection(app: &App) -> usize {
        app.world().resource::<Editor>().selection.len()
    }

    #[test]
    fn alt_click_selects_the_whole_line_of_the_shown_layer() {
        const ALT: KeyCode = KeyCode::AltLeft;
        const SHIFT: KeyCode = KeyCode::ShiftLeft;
        let mut app = app_with_lines();
        let (long, short) = (TilePos::new(2, 20), TilePos::new(0, 22));
        // Sans la touche, un clic ne sélectionne rien.
        drag_select(&mut app, &[], long, long);
        assert_eq!(selection(&app), 0);

        drag_select(&mut app, &[ALT], long, long);
        assert_eq!(selection(&app), 5);
        // Un autre clic remplace la sélection ; Maj ajoute la ligne, puis la retire.
        drag_select(&mut app, &[ALT], short, short);
        assert_eq!(selection(&app), 2);
        drag_select(&mut app, &[ALT, SHIFT], long, long);
        assert_eq!(selection(&app), 7);
        drag_select(&mut app, &[ALT, SHIFT], short, short);
        assert_eq!(selection(&app), 5);
        // Dans le vide, la sélection reste.
        let empty = TilePos::new(0, 30);
        drag_select(&mut app, &[ALT], empty, empty);
        assert_eq!(selection(&app), 5);

        app.world_mut().resource_mut::<ActiveLayer>().0 = Layer::Wires;
        drag_select(&mut app, &[ALT], long, long);
        assert_eq!(selection(&app), 3);
        press_delete(&mut app);
        assert_eq!(belts(&app), 7, "seuls les câbles sont supprimés");
    }

    #[test]
    fn line_selection_yields_to_rectangles_and_placement() {
        use shapez_sim::building::BuildingKind;
        let mut app = app_with_lines();
        let tile = TilePos::new(2, 20);
        // Ctrl+Alt : le rectangle d'une tuile, sur les deux couches.
        let both = [KeyCode::ControlLeft, KeyCode::AltLeft];
        drag_select(&mut app, &both, tile, tile);
        assert_eq!(selection(&app), 2);
        // Bâtiment en main : Alt inverse le tracé, il ne sélectionne pas.
        app.world_mut().resource_mut::<Editor>().selection.clear();
        app.world_mut().resource_mut::<PlacementState>().selected = Some(BuildingKind::Belt);
        drag_select(&mut app, &[KeyCode::AltLeft], tile, tile);
        assert_eq!(selection(&app), 0);
    }

    /// N échange les couleurs des câbles choisis, sans toucher aux convoyeurs ni perdre la
    /// sélection ; Ctrl+Z annule tout d'un coup. Sans effet en survie.
    #[test]
    fn n_inverts_the_selected_wires_in_creative_mode() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::Variant,
            mode::GameMode,
            placement::{Placement, SimCommand},
        };
        let mut app = app_with_selection(2, false);
        app.add_systems(Update, undo_keys.before(selection_actions));
        let tiles = [TilePos::new(0, 20), TilePos::new(1, 20)];
        for (tile, variant) in tiles.into_iter().zip([Variant::Default, Variant::Second]) {
            let wire = Placement::new(BuildingKind::Wire, tile, Rotation::R0).with_variant(variant);
            let mut sim = app.world_mut().resource_mut::<Sim>();
            let id = sim.apply(SimCommand::Place(wire)).unwrap().unwrap();
            app.world_mut().resource_mut::<Editor>().selection.push(id);
        }
        let colors = |app: &App| {
            let sim = app.world().resource::<Sim>();
            tiles.map(|tile| {
                let wire = sim.buildings.building_at_layer(tile, Layer::Wires);
                wire.expect("câble toujours posé").1.variant
            })
        };
        let press_invert = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyN);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
        };
        let (before, after) = (
            [Variant::Default, Variant::Second],
            [Variant::Second, Variant::Default],
        );

        press_invert(&mut app);
        assert_eq!(colors(&app), before, "sans effet en survie");

        app.world_mut()
            .resource_mut::<Sim>()
            .set_mode(GameMode::Creative);
        press_invert(&mut app);
        assert_eq!(colors(&app), after);
        assert_eq!(app.world().resource::<Editor>().selection.len(), 4);
        // La sélection suit les câbles reposés : une seconde pression les rend.
        press_invert(&mut app);
        assert_eq!(colors(&app), before);

        press_ctrl(&mut app, "z", false);
        assert_eq!(colors(&app), after);
        press_ctrl(&mut app, "z", false);
        assert_eq!(colors(&app), before);
        assert_eq!(belts(&app), 4);
    }

    /// Le menu des améliorations annule les paliers, mais pas l'usine qu'il cache.
    #[test]
    fn the_shop_undoes_tiers_but_not_buildings() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            mode::GameOptions,
            placement::{Placement, SimCommand},
            upgrades::UpgradeKind,
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Editor>()
            .insert_resource(OpenPanel::Shop)
            .insert_resource(Sim(shapez_sim::SimWorld::new_game_with(
                GameOptions::creative(1),
            )))
            .add_systems(Update, undo_upgrades_in_shop);
        app.world_mut().spawn(Modal::new(true));
        let kind = UpgradeKind::Belt;
        let tile = TilePos::new(10, 10);
        for command in [
            SimCommand::Place(Placement::new(BuildingKind::Belt, tile, Rotation::R0)),
            SimCommand::SetUpgradeLevel { kind, level: 4 },
        ] {
            let tx = app.world_mut().resource_mut::<Sim>().apply_all([command]);
            app.world_mut().resource_mut::<Editor>().record(tx);
        }
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyZ);
        app.world_mut()
            .resource_mut::<ButtonInput<bevy::input::keyboard::Key>>()
            .press(bevy::input::keyboard::Key::Character("z".into()));
        // La touche reste « tout juste enfoncée » : deux annulations de suite.
        app.update();
        app.update();
        let sim = app.world().resource::<Sim>();
        assert_eq!(sim.hub.upgrade_level(kind), 0);
        assert!(sim.buildings.at(tile).is_some(), "le convoyeur reste posé");
    }

    /// T retourne le plan de gauche à droite, Maj+T de haut en bas ; rien en survie.
    #[test]
    fn t_mirrors_the_blueprint_in_creative_only() {
        use shapez_core::Rotation;
        use shapez_sim::{
            SimWorld,
            building::BuildingKind,
            mode::GameOptions,
            placement::{Placement, SimCommand},
        };
        for creative in [true, false] {
            let mut world = if creative {
                SimWorld::new_game_with(GameOptions::creative(1))
            } else {
                SimWorld::new_game(1)
            };
            let origin = TilePos::new(20, 20);
            let cutter = Placement::new(BuildingKind::Cutter, origin, Rotation::R90);
            let id = world.apply(SimCommand::Place(cutter)).unwrap().unwrap();
            let blueprint = Blueprint::from_buildings(&world, &[id]).unwrap();
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .init_resource::<OpenPanel>()
                .init_resource::<PlacementState>()
                .insert_resource(Sim(world))
                .insert_resource(Editor {
                    blueprint: Some(blueprint.clone()),
                    ..default()
                })
                .add_systems(Update, place_blueprint);
            let mut press = |keys: &[KeyCode]| {
                for &key in keys {
                    app.world_mut()
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .press(key);
                }
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .reset_all();
                let editor = app.world().resource::<Editor>();
                (editor.blueprint.clone().unwrap(), editor.message.is_some())
            };

            let mut expected = blueprint.clone();
            if creative {
                expected.mirror_horizontal();
            }
            // Le découpeur n'a pas de version miroir : un message le dit.
            assert_eq!(press(&[KeyCode::KeyT]), (expected, creative));
            assert_eq!(press(&[KeyCode::KeyT]), (blueprint.clone(), false));

            let mut expected = blueprint;
            if creative {
                expected.mirror_vertical();
            }
            let pressed = press(&[KeyCode::ShiftLeft, KeyCode::KeyT]);
            assert_eq!(pressed, (expected, creative));
        }
    }

    #[test]
    fn taking_a_building_drops_the_blueprint() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = app_with_selection(2, true);
        let world = app.world_mut();
        world.init_resource::<OpenPanel>();
        let selection = world.resource::<Editor>().selection.clone();
        let blueprint = Blueprint::from_buildings(world.resource::<Sim>(), &selection);
        world.resource_mut::<Editor>().blueprint = blueprint;
        world.run_system_once(place_blueprint).unwrap();
        assert!(world.resource::<Editor>().blueprint.is_some());

        world
            .resource_mut::<PlacementState>()
            .select(Some(shapez_sim::building::BuildingKind::Cutter), false);
        world.run_system_once(place_blueprint).unwrap();
        assert!(world.resource::<Editor>().blueprint.is_none());
    }

    /// Un clic sur l'interface ne pose pas le plan en main sur la carte, derrière elle.
    #[test]
    fn a_click_on_the_hud_does_not_place_the_blueprint() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = app_with_selection(1, true);
        let world = app.world_mut();
        world.init_resource::<OpenPanel>();
        let selection = world.resource::<Editor>().selection.clone();
        let blueprint = Blueprint::from_buildings(world.resource::<Sim>(), &selection);
        world.resource_mut::<Editor>().blueprint = blueprint;
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        for over_ui in [true, false] {
            let mut placement = world.resource_mut::<PlacementState>();
            placement.cursor_tile = Some(TilePos::new(0, 40));
            placement.over_ui = over_ui;
            world.run_system_once(place_blueprint).unwrap();
            assert_eq!(world.resource::<Editor>().swallow, !over_ui);
        }
    }

    #[test]
    fn menu_buttons_outside_a_game_are_ignored() {
        // Le bouton JOUER du menu principal déclenche aussi `Activate`, sans `Sim`.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_observer(on_mass_confirm)
            .add_message::<PlaySfx>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<PlacementState>()
            .init_resource::<Editor>();
        let button = app.world_mut().spawn_empty().id();
        app.world_mut().trigger(Activate { entity: button });
        app.update();
    }

    #[test]
    fn confirmations_use_the_original_dialogs() {
        assert_eq!(
            MassConfirm::Delete.dialog_key(),
            "dialogs.massDeleteConfirm"
        );
        assert_eq!(MassConfirm::Cut.dialog_key(), "dialogs.massCutConfirm");
    }
}
