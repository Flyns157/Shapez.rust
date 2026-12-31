//! Aide des touches en haut à gauche (`hud/parts/keybinding_overlay.js`,
//! `keybindings_overlay.scss`).
//!
//! Ajout du portage : garder Ctrl, Maj ou Alt enfoncée remplace cette aide par les
//! raccourcis composés avec cette touche ([`chords`]), parmi ceux qui marchent à cet
//! instant. Avec deux touches, seuls restent les raccourcis qui utilisent les deux.

use bevy::prelude::*;
use shapez_sim::{
    building::BuildingKind,
    unlocks::{available_variants, blueprints_unlocked, wires_unlocked},
};

use crate::{
    AppState,
    hud::click_through::ClickThrough,
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::hud_ui::HUD_TEXT,
    i18n::t,
    input::camera::Zoom,
    input::editing_ui::Editor,
    input::keybindings::{self, Action, base_label, key_label},
    input::placement_ui::{PlacementState, has_direction_lock, stays_in_placement_mode},
    persistence::settings::Settings,
    sim::Sim,
    state::MenuOverlay,
    theme::ThemeId,
    ui_kit::{Modal, game_input_allowed},
};

#[derive(Debug, Default)]
pub struct KeyHintsPlugin;

impl Plugin for KeyHintsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_key_hints)
            .add_systems(
                Update,
                (update_key_hints, update_hint_looks, mouse_icon_fallback)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// `$accentColorDark`, le texte des touches.
const KEY_TEXT: Color = Color::srgb(0.49, 0.502, 0.541);
/// Fond d'une touche maintenue, dans l'aide de ses raccourcis.
const HELD_KEY_BG: Color = Color::srgb(0.72, 0.87, 1.0);

/// Durée d'appui, en secondes, avant de montrer les raccourcis de la touche maintenue :
/// un Ctrl+C tapé vite ne fait pas clignoter l'aide.
const HOLD_DELAY: f32 = 0.25;

/// Moment où une ligne de l'aide s'affiche (`condition` du JS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    /// Rien n'est sélectionné, pas de bâtiment en main.
    Idle,
    /// Un bâtiment est en main.
    Placing,
    /// Un bâtiment est en main et peut tourner, hors planificateur.
    Rotating,
    /// Le planificateur de convoyeurs est actif.
    Planner,
    /// Le bâtiment en main a le planificateur, pas encore actif.
    PlannerAvailable,
    /// Le bâtiment en main est reposé après la pose, sauf avec la touche.
    PlaceMultiple,
    /// Vue d'ensemble de la carte.
    Overview,
    /// Rien en main ni sélectionné, hors vue d'ensemble.
    IdleNotOverview,
    /// Hors vue d'ensemble, sans plan à poser.
    NotOverview,
    /// Des bâtiments sont sélectionnés sur la carte.
    Selection,
    /// Des câbles sont sélectionnés, en mode créatif.
    CreativeWireSelection,
    /// Un plan a été copié et aucun n'est en cours de pose.
    LastBlueprint,
    /// Des bâtiments sont sélectionnés ou un plan est en main, avec la collection de plans.
    SavableBlueprint,
    /// La couche des fils est débloquée.
    Wires,
    /// Aucun bâtiment n'est sélectionné : l'aide de la sélection est déjà longue.
    NoSelection,
    /// Toujours.
    Always,

    // Raccourcis composés ([`chords`]).
    /// Une zone ou une ligne peut être sélectionnée : rien en main.
    CanSelect,
    /// Idem, avec une sélection à compléter.
    CanExtendSelection,
    /// Idem, avec la couche des fils débloquée.
    CanSelectAllLayers,
    /// Une sélection peut devenir un plan.
    CanCopy,
    CanUndo,
    CanRedo,
    /// Hors vue d'ensemble, où la barre d'outils est cachée.
    Toolbar,
    /// Le bâtiment en main a le planificateur, actif ou non.
    HasPlanner,
    /// Le bâtiment en main serait reposé après la pose.
    LeavesHand,
    /// Le bâtiment en main a plusieurs variantes.
    Variants,
    /// Un plan est en main, en mode créatif.
    CreativeBlueprint,
    /// Le bâtiment en main s'oriente seul à la pose.
    AutoOriented,
    /// Un convoyeur est en main.
    Belt,
    /// La touche montre les formes sorties du bâtiment survolé.
    ShapeTooltip,
}

#[derive(Debug, Clone, Copy)]
enum KeyPart {
    LeftMouse,
    RightMouse,
    /// Touche réglable ; pour un raccourci d'édition, sa lettre seule.
    Key(Action),
    /// Touche fixe, au nom traduit (Ctrl des raccourcis d'édition).
    Named(KeyCode),
    Fixed(&'static str),
    /// `+` entre deux touches.
    Plus,
    /// Trait penché entre la souris et le clavier.
    Divider,
}

/// Touche à garder enfoncée d'un raccourci composé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// Touche réglable.
    Key(Action),
    /// Ctrl (ou Cmd) des raccourcis d'édition, fixe.
    Ctrl,
    /// Maj de Ctrl+Maj+Z, fixe.
    Shift,
}

impl Held {
    fn key(self) -> KeyCode {
        match self {
            Self::Key(action) => keybindings::key(action),
            Self::Ctrl => KeyCode::ControlLeft,
            Self::Shift => KeyCode::ShiftLeft,
        }
    }
}

/// Raccourci composé : touches à garder enfoncées, puis le reste (vide si les garder
/// suffit).
struct Chord {
    /// Clé de traduction complète.
    label: &'static str,
    held: Vec<Held>,
    then: Vec<KeyPart>,
    when: When,
}

/// Raccourcis composés, dans l'ordre d'affichage. Tout raccourci qui lit une touche
/// maintenue doit y figurer.
fn chords() -> Vec<Chord> {
    use Held as H;
    use KeyPart as K;
    let start = H::Key(Action::MassSelectStart);
    let add = H::Key(Action::MassSelectSelectMultiple);
    let line = H::Key(Action::MassSelectLine);
    let inverse = H::Key(Action::RotateInverseModifier);
    let planner = H::Key(Action::LockBeltDirection);
    let click = || vec![K::LeftMouse];
    let key = |action| vec![K::Key(action)];
    let chord = |label, held: &[Held], then, when| Chord {
        label,
        held: held.to_vec(),
        then,
        when,
    };
    vec![
        // Pose.
        chord(
            "ingame.keybindingsOverlay.lockBeltDirection",
            &[planner],
            click(),
            When::HasPlanner,
        ),
        chord(
            "ingame.keybindingsOverlay.plannerSwitchSide",
            &[planner],
            key(Action::SwitchDirectionLockSide),
            When::HasPlanner,
        ),
        chord(
            "port.hud.chords.plannerReversed",
            &[planner, H::Key(Action::PlaceInverse)],
            click(),
            When::HasPlanner,
        ),
        chord(
            "ingame.keybindingsOverlay.placeMultiple",
            &[H::Key(Action::PlaceMultiple)],
            click(),
            When::LeavesHand,
        ),
        chord(
            "ingame.keybindingsOverlay.disableAutoOrientation",
            &[H::Key(Action::PlacementDisableAutoOrientation)],
            click(),
            When::AutoOriented,
        ),
        chord(
            "keybindings.mappings.placeInverse",
            &[H::Key(Action::PlaceInverse)],
            click(),
            When::Belt,
        ),
        chord(
            "port.hud.chords.rotateCounterClockwise",
            &[inverse],
            key(Action::RotateWhilePlacing),
            When::Rotating,
        ),
        chord(
            "port.hud.chords.previousVariant",
            &[inverse],
            key(Action::CycleBuildingVariants),
            When::Variants,
        ),
        chord(
            "port.hud.chords.mirrorVertical",
            &[inverse],
            key(Action::CycleBuildingVariants),
            When::CreativeBlueprint,
        ),
        // Sélection.
        chord(
            "ingame.keybindingsOverlay.selectBuildings",
            &[start],
            click(),
            When::CanSelect,
        ),
        chord(
            "port.hud.chords.extendSelection",
            &[start, add],
            click(),
            When::CanExtendSelection,
        ),
        chord(
            "port.hud.chords.selectAllLayers",
            &[start, H::Key(Action::MassSelectAllLayers)],
            click(),
            When::CanSelectAllLayers,
        ),
        chord(
            "port.hud.chords.selectLine",
            &[line],
            click(),
            When::CanSelect,
        ),
        chord(
            "port.hud.chords.extendSelectionLine",
            &[line, add],
            click(),
            When::CanExtendSelection,
        ),
        // Édition.
        chord(
            "ingame.keybindingsOverlay.copySelection",
            &[H::Ctrl],
            key(Action::MassSelectCopy),
            When::CanCopy,
        ),
        chord(
            "ingame.keybindingsOverlay.cutSelection",
            &[H::Ctrl],
            key(Action::MassSelectCut),
            When::CanCopy,
        ),
        chord(
            "ingame.keybindingsOverlay.pasteLastBlueprint",
            &[H::Ctrl],
            key(Action::PasteLastBlueprint),
            When::LastBlueprint,
        ),
        chord(
            "port.keybindings.mappings.undo",
            &[H::Ctrl],
            key(Action::Undo),
            When::CanUndo,
        ),
        chord(
            "port.keybindings.mappings.redo",
            &[H::Ctrl],
            key(Action::Redo),
            When::CanRedo,
        ),
        chord(
            "port.keybindings.mappings.redo",
            &[H::Ctrl, H::Shift],
            key(Action::Undo),
            When::CanRedo,
        ),
        // Carte et barre d'outils.
        chord(
            "keybindings.mappings.mapMoveFaster",
            &[H::Key(Action::MapMoveFaster)],
            MOVE_KEYS.to_vec(),
            When::Always,
        ),
        chord(
            "port.hud.chords.previousBuilding",
            &[inverse],
            key(Action::CycleBuildings),
            When::Toolbar,
        ),
        chord(
            "keybindings.mappings.showShapeTooltip",
            &[H::Key(Action::ShowShapeTooltip)],
            Vec::new(),
            When::ShapeTooltip,
        ),
    ]
}

/// Vrai si un raccourci tenu par `held` utilise toutes les touches maintenues.
fn uses_all(held: &[Held], pressed: &[KeyCode]) -> bool {
    pressed
        .iter()
        .all(|&key| held.iter().any(|h| h.key() == key))
}

/// Touches des raccourcis `rows` (ceux qui marchent à cet instant) que le joueur
/// maintient. Vide si aucun raccourci ne les utilise toutes : l'aide habituelle reste.
fn held_keys<'a>(
    rows: impl Iterator<Item = &'a [Held]> + Clone,
    input: &ButtonInput<KeyCode>,
) -> Vec<KeyCode> {
    let mut pressed: Vec<KeyCode> = Vec::new();
    for held in rows.clone().flatten() {
        let key = held.key();
        if !pressed.contains(&key) && keybindings::key_pressed(input, key) {
            pressed.push(key);
        }
    }
    if !rows.clone().any(|held| uses_all(held, &pressed)) {
        pressed.clear();
    }
    pressed
}

/// Touches de déplacement de la carte.
const MOVE_KEYS: [KeyPart; 4] = [
    KeyPart::Key(Action::MapMoveUp),
    KeyPart::Key(Action::MapMoveLeft),
    KeyPart::Key(Action::MapMoveDown),
    KeyPart::Key(Action::MapMoveRight),
];

/// Lignes du portage, absentes de l'aide de l'original.
const INVERT_WIRES: &str = "invertWires";
const SAVE_BLUEPRINT: &str = "saveBlueprint";
const MORE_SHORTCUTS: &str = "moreShortcuts";
const PORT_HINTS: [&str; 3] = [INVERT_WIRES, SAVE_BLUEPRINT, MORE_SHORTCUTS];

/// Clé de traduction d'une ligne de l'aide.
fn hint_key(id: &str) -> String {
    if PORT_HINTS.contains(&id) {
        format!("port.hud.{id}")
    } else {
        format!("ingame.keybindingsOverlay.{id}")
    }
}

/// Lignes de l'aide, dans l'ordre de `keybinding_overlay.js`.
fn bindings() -> Vec<(&'static str, Vec<KeyPart>, When)> {
    use KeyPart as K;
    let wasd = MOVE_KEYS;
    let mut move_mouse = vec![K::LeftMouse, K::Divider];
    move_mouse.extend(wasd);
    vec![
        ("moveMap", move_mouse, When::Idle),
        ("moveMap", wasd.to_vec(), When::Placing),
        ("createMarker", vec![K::RightMouse], When::Overview),
        ("stopPlacement", vec![K::RightMouse], When::Placing),
        ("delete", vec![K::RightMouse], When::IdleNotOverview),
        ("pipette", vec![K::Key(Action::Pipette)], When::NotOverview),
        (
            "selectBuildings",
            vec![K::Key(Action::MassSelectStart), K::Plus, K::LeftMouse],
            When::Idle,
        ),
        ("placeBuilding", vec![K::LeftMouse], When::Placing),
        (
            "rotateBuilding",
            vec![K::Key(Action::RotateWhilePlacing)],
            When::Rotating,
        ),
        (
            "plannerSwitchSide",
            vec![K::Key(Action::SwitchDirectionLockSide)],
            When::Planner,
        ),
        (
            "pasteLastBlueprint",
            vec![
                K::Named(KeyCode::ControlLeft),
                K::Plus,
                K::Key(Action::PasteLastBlueprint),
            ],
            When::LastBlueprint,
        ),
        (
            "lockBeltDirection",
            vec![K::Key(Action::LockBeltDirection)],
            When::PlannerAvailable,
        ),
        (
            "delete",
            vec![K::Key(Action::ConfirmMassDelete)],
            When::Selection,
        ),
        ("clearSelection", vec![K::Fixed("ESC")], When::Selection),
        (
            "cutSelection",
            vec![
                K::Named(KeyCode::ControlLeft),
                K::Plus,
                K::Key(Action::MassSelectCut),
            ],
            When::Selection,
        ),
        (
            "copySelection",
            vec![
                K::Named(KeyCode::ControlLeft),
                K::Plus,
                K::Key(Action::MassSelectCopy),
            ],
            When::Selection,
        ),
        (
            "clearBelts",
            vec![K::Key(Action::MassSelectClear)],
            When::Selection,
        ),
        (
            INVERT_WIRES,
            vec![K::Key(Action::MassSelectInvertWires)],
            When::CreativeWireSelection,
        ),
        (
            SAVE_BLUEPRINT,
            vec![K::Key(Action::MenuOpenBlueprints)],
            When::SavableBlueprint,
        ),
        (
            "switchLayers",
            vec![K::Key(Action::SwitchLayers)],
            When::Wires,
        ),
        (
            "placeMultiple",
            vec![K::Key(Action::PlaceMultiple)],
            When::PlaceMultiple,
        ),
        (
            MORE_SHORTCUTS,
            vec![
                K::Named(KeyCode::ShiftLeft),
                K::Named(KeyCode::ControlLeft),
                K::Named(KeyCode::AltLeft),
            ],
            When::NoSelection,
        ),
    ]
}

/// Ligne de l'aide ; `held` est vide pour l'aide habituelle.
#[derive(Component, Debug)]
struct HintRow {
    when: When,
    held: Vec<Held>,
}

/// Touche à garder enfoncée, colorée quand elle l'est.
#[derive(Component, Debug)]
struct HeldKey(Held);

/// Texte de cette touche, relu à chaque image comme [`KeyText`].
#[derive(Component, Debug)]
struct HeldKeyText(Held);

/// Texte d'une touche réglable, relu à chaque image (agencement appris en jeu).
#[derive(Component, Debug)]
struct KeyText(Action);

#[derive(Component, Debug)]
struct HintLabel;

/// Icône de souris ; remplacée par « LMB » / « RMB » (`getStringForKeyCode`) si l'image
/// manque, par exemple quand `cargo xtask import-assets` n'a pas été relancé.
#[derive(Component, Debug)]
struct MouseIcon {
    left: bool,
}

fn key_box() -> impl Bundle {
    (
        ScaledNode::new(|n, s| {
            n.min_width = s.px(12.0);
            n.height = s.px(12.0);
            n.padding = UiRect::new(s.px(3.0), s.px(3.0), s.px(1.5), s.px(2.0));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::WHITE),
    )
}

fn key_text(text: String) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            weight: FontWeight::BOLD,
            ..default()
        },
        ScaledFont(9.0),
        TextColor(KEY_TEXT),
        TextLayout::no_wrap(),
    )
}

fn plus() -> impl Bundle {
    (
        HintLabel,
        Text::new("+"),
        TextFont::default(),
        ScaledFont(10.0),
        TextColor(HUD_TEXT),
    )
}

fn spawn_key_hints(mut commands: Commands, assets: Res<AssetServer>) {
    let mouse_left: Handle<Image> = assets.load("ui/icons/mouse_left.png");
    let mouse_right: Handle<Image> = assets.load("ui/icons/mouse_right.png");
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Start,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.top = s.px(10.0);
                n.left = s.px(10.0);
                n.padding = UiRect::all(s.px(3.0));
            }),
        ))
        .with_children(|root| {
            for (id, keys, when) in bindings() {
                let row = HintRow {
                    when,
                    held: Vec::new(),
                };
                spawn_row(root, row, &keys, &hint_key(id), &mouse_left, &mouse_right);
            }
            for chord in chords() {
                let row = HintRow {
                    when: chord.when,
                    held: chord.held,
                };
                spawn_row(
                    root,
                    row,
                    &chord.then,
                    chord.label,
                    &mouse_left,
                    &mouse_right,
                );
            }
        });
}

/// Une ligne : les touches à maintenir jointes par des `+`, les autres, puis le texte.
fn spawn_row(
    root: &mut ChildSpawnerCommands,
    hint: HintRow,
    keys: &[KeyPart],
    label: &str,
    mouse_left: &Handle<Image>,
    mouse_right: &Handle<Image>,
) {
    let held = hint.held.clone();
    root.spawn((
        hint,
        Node {
            align_items: AlignItems::Center,
            // `update_key_hints` montre la ligne quand elle s'applique.
            display: Display::None,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.column_gap = s.px(2.0);
            n.margin = UiRect::bottom(s.px(3.0));
        }),
    ))
    .with_children(|row| {
        for (i, &key) in held.iter().enumerate() {
            if i > 0 {
                row.spawn(plus());
            }
            row.spawn((HeldKey(key), key_box()))
                .with_child((HeldKeyText(key), key_text(key_label(key.key()))));
        }
        if !held.is_empty() && !keys.is_empty() {
            row.spawn(plus());
        }
        for &key in keys {
            match key {
                KeyPart::LeftMouse | KeyPart::RightMouse => {
                    let left = matches!(key, KeyPart::LeftMouse);
                    let image = if left { mouse_left } else { mouse_right };
                    row.spawn(key_box()).with_child((
                        MouseIcon { left },
                        ImageNode::new(image.clone()),
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.width = s.px(10.2);
                            n.height = s.px(10.2);
                        }),
                    ));
                }
                KeyPart::Key(action) => {
                    row.spawn(key_box())
                        .with_child((KeyText(action), key_text(base_label(action))));
                }
                KeyPart::Named(key) => {
                    row.spawn(key_box()).with_child(key_text(key_label(key)));
                }
                KeyPart::Fixed(name) => {
                    row.spawn(key_box()).with_child(key_text(name.to_owned()));
                }
                KeyPart::Plus => {
                    row.spawn(plus());
                }
                KeyPart::Divider => {
                    row.spawn((
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.width = px(1);
                            n.height = s.px(10.0);
                            n.margin = UiRect::horizontal(s.px(3.0));
                        }),
                        UiTransform::from_rotation(Rot2::degrees(10.0)),
                        BackgroundColor(Color::WHITE),
                    ));
                }
            }
        }
        row.spawn((
            HintLabel,
            Text::new(t(label).to_uppercase()),
            TextFont::default(),
            ScaledFont(10.0),
            TextColor(HUD_TEXT),
            TextLayout::no_wrap(),
            ScaledNode::new(|n, s| n.margin = UiRect::left(s.px(5.0))),
        ));
    });
}

/// Ce qui décide des lignes affichées.
struct Context<'a> {
    state: &'a PlacementState,
    editor: &'a Editor,
    overview: bool,
    sim: &'a Sim,
    settings: &'a Settings,
    /// Le planificateur est actif.
    planner: bool,
}

impl Context<'_> {
    fn shows(&self, when: When) -> bool {
        let Self {
            state,
            editor,
            overview,
            sim,
            settings,
            planner,
        } = *self;
        let selected = state.selected;
        let blueprint = editor.blueprint.is_some();
        let placing = selected.is_some() || blueprint;
        let selection = !editor.selection.is_empty();
        match when {
            When::Always => true,
            When::NoSelection => !selection,
            When::Idle => !placing && !selection,
            When::Placing => placing,
            When::Rotating => blueprint || (!planner && selected.is_some_and(|k| k.is_rotatable())),
            When::Planner => planner,
            When::PlannerAvailable => !planner && selected.is_some_and(has_direction_lock),
            When::PlaceMultiple => {
                placing
                    && !settings.always_multiplace
                    && !selected.is_some_and(stays_in_placement_mode)
            }
            When::Overview => overview && !blueprint,
            When::IdleNotOverview => !placing && !selection && !overview,
            When::NotOverview => !overview && !blueprint,
            When::Selection => selection,
            When::CreativeWireSelection => {
                sim.mode().is_creative() && editor.has_selected_wires(sim)
            }
            When::SavableBlueprint => settings.blueprint_library && (selection || blueprint),
            When::LastBlueprint => !blueprint && editor.has_last_blueprint(),
            When::Wires => wires_unlocked(sim),
            When::CanSelect => !placing,
            When::CanExtendSelection => !placing && selection,
            When::CanSelectAllLayers => !placing && wires_unlocked(sim),
            When::CanCopy => selection && blueprints_unlocked(sim),
            When::CanUndo => editor.history.next_undo().is_some(),
            When::CanRedo => editor.history.next_redo().is_some(),
            When::Toolbar => !overview,
            When::HasPlanner => selected.is_some_and(has_direction_lock),
            When::LeavesHand => {
                !settings.always_multiplace && selected.is_some_and(|k| !stays_in_placement_mode(k))
            }
            When::Variants => selected.is_some_and(|k| available_variants(k, sim).len() > 1),
            When::CreativeBlueprint => blueprint && sim.mode().is_creative(),
            When::AutoOriented => matches!(
                selected,
                Some(BuildingKind::Belt | BuildingKind::UndergroundBelt)
            ),
            When::Belt => selected == Some(BuildingKind::Belt),
            When::ShapeTooltip => {
                !settings.shape_tooltip_always_on
                    && selected.is_none()
                    && !editor.is_busy()
                    && !overview
            }
        }
    }
}

fn update_key_hints(
    state: Res<PlacementState>,
    editor: Res<Editor>,
    zoom: Res<Zoom>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    input: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    overlay: Option<Res<MenuOverlay>>,
    modals: Query<(), With<Modal>>,
    // Durée d'appui des touches maintenues, en secondes.
    mut hold: Local<f32>,
    mut rows: Query<(&HintRow, &mut Node)>,
) {
    let context = Context {
        state: &state,
        editor: &editor,
        overview: zoom.is_overview(),
        sim: &sim,
        settings: &settings,
        planner: state.direction_lock_active(&input),
    };
    // Un menu ou un dialogue garde le clavier pour lui.
    let mut held = if game_input_allowed(overlay, modals) {
        let active: Vec<&[Held]> = rows
            .iter()
            .filter(|(row, _)| !row.held.is_empty() && context.shows(row.when))
            .map(|(row, _)| row.held.as_slice())
            .collect();
        held_keys(active.iter().copied(), &input)
    } else {
        Vec::new()
    };
    if held.is_empty() {
        *hold = 0.0;
    } else {
        *hold += time.delta_secs();
        if *hold < HOLD_DELAY {
            held.clear();
        }
    }
    for (row, mut node) in &mut rows {
        let in_list = if held.is_empty() {
            row.held.is_empty()
        } else {
            !row.held.is_empty() && uses_all(&row.held, &held)
        };
        let display = if in_list && context.shows(row.when) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Noms des touches, touches maintenues et couleur du texte.
fn update_hint_looks(
    settings: Res<Settings>,
    input: Res<ButtonInput<KeyCode>>,
    mut keys: Query<(&KeyText, &mut Text), Without<HeldKeyText>>,
    mut held_keys: Query<(&HeldKeyText, &mut Text), Without<KeyText>>,
    mut boxes: Query<(&HeldKey, &mut BackgroundColor)>,
    mut labels: Query<&mut TextColor, With<HintLabel>>,
) {
    for (key, mut text) in &mut keys {
        let wanted = base_label(key.0);
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    for (key, mut text) in &mut held_keys {
        let wanted = key_label(key.0.key());
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    for (key, mut background) in &mut boxes {
        background.set_if_neq(BackgroundColor(
            if keybindings::key_pressed(&input, key.0.key()) {
                HELD_KEY_BG
            } else {
                Color::WHITE
            },
        ));
    }
    let color = match settings.theme {
        ThemeId::Dark => Color::WHITE,
        ThemeId::Light => HUD_TEXT,
        ThemeId::Oled => crate::theme::OLED.hud_text,
    };
    for mut text in &mut labels {
        text.set_if_neq(TextColor(color));
    }
}

fn mouse_icon_fallback(
    mut commands: Commands,
    assets: Res<AssetServer>,
    icons: Query<(Entity, &MouseIcon, &ImageNode)>,
) {
    for (entity, icon, image) in &icons {
        if !assets
            .get_load_state(&image.image)
            .is_some_and(|s| s.is_failed())
        {
            continue;
        }
        warn_once!("icônes de souris introuvables : relancer `cargo xtask import-assets`");
        commands
            .entity(entity)
            .remove::<(MouseIcon, ImageNode, ScaledNode)>()
            .insert((
                Node::default(),
                key_text(if icon.left { "LMB" } else { "RMB" }.to_owned()),
            ));
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimePlugin;
    use shapez_core::{Rotation, TilePos};
    use shapez_sim::{
        editing::Blueprint,
        placement::{Placement, SimCommand},
    };

    use super::*;

    const CTRL: KeyCode = KeyCode::ControlLeft;
    const SHIFT: KeyCode = KeyCode::ShiftLeft;
    const ALT: KeyCode = KeyCode::AltLeft;

    /// Partie réduite à l'aide, sans texte ni image.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(TimePlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PlacementState>()
            .init_resource::<Editor>()
            .init_resource::<Zoom>()
            .init_resource::<Settings>()
            .init_resource::<Sim>()
            .init_resource::<MenuOverlay>()
            .add_systems(Update, update_key_hints);
        for (_, _, when) in bindings() {
            let held = Vec::new();
            app.world_mut()
                .spawn((HintRow { when, held }, Node::default()));
        }
        for Chord {
            label, held, when, ..
        } in chords()
        {
            app.world_mut()
                .spawn((Name::new(label), HintRow { when, held }, Node::default()));
        }
        app
    }

    /// Fin de la clé des raccourcis composés affichés, touches `keys` maintenues ;
    /// `None` si c'est l'aide habituelle qui l'est.
    fn shown(app: &mut App, keys: &[KeyCode]) -> Option<Vec<String>> {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        for &key in keys {
            input.press(key);
        }
        app.update();
        std::thread::sleep(std::time::Duration::from_secs_f32(HOLD_DELAY));
        app.update();
        visible(app)
    }

    fn visible(app: &mut App) -> Option<Vec<String>> {
        let mut rows = app.world_mut().query::<(Option<&Name>, &HintRow, &Node)>();
        let rows: Vec<Option<String>> = rows
            .iter(app.world())
            .filter(|(.., node)| node.display == Display::Flex)
            .map(|(name, ..)| Some(name?.rsplit('.').next()?.to_owned()))
            .collect();
        assert!(!rows.is_empty());
        if rows.iter().all(Option::is_none) {
            return None;
        }
        // Jamais les deux aides à la fois.
        Some(
            rows.into_iter()
                .map(|name| name.expect("aide mêlée"))
                .collect(),
        )
    }

    fn hold_building(app: &mut App, kind: BuildingKind) {
        app.world_mut().resource_mut::<PlacementState>().selected = Some(kind);
    }

    fn place_belt(app: &mut App) {
        let belt = Placement::new(BuildingKind::Belt, TilePos::new(9, 9), Rotation::R0);
        let world = app.world_mut();
        let tx = world
            .resource_mut::<Sim>()
            .apply_all([SimCommand::Place(belt)]);
        let id = tx.placed[0].0;
        let mut editor = world.resource_mut::<Editor>();
        editor.record(tx);
        editor.selection.push(id);
    }

    #[test]
    fn holding_a_modifier_shows_its_shortcuts() {
        let mut app = app();
        assert_eq!(shown(&mut app, &[]), None);
        assert_eq!(shown(&mut app, &[CTRL]).unwrap(), ["selectBuildings"]);
        assert_eq!(
            shown(&mut app, &[ALT]).unwrap(),
            ["selectLine", "showShapeTooltip"]
        );
        assert_eq!(
            shown(&mut app, &[SHIFT]).unwrap(),
            ["mapMoveFaster", "previousBuilding"]
        );
        // La touche de droite compte aussi, et une touche simple ne change rien.
        assert!(shown(&mut app, &[KeyCode::ControlRight]).is_some());
        assert_eq!(shown(&mut app, &[KeyCode::KeyW]), None);
        assert_eq!(shown(&mut app, &[]), None);
    }

    #[test]
    fn a_short_press_keeps_the_usual_hints() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(CTRL);
        app.update();
        assert_eq!(visible(&mut app), None);
    }

    #[test]
    fn two_modifiers_keep_the_shortcuts_that_use_both() {
        let mut app = app();
        place_belt(&mut app);
        assert_eq!(
            shown(&mut app, &[CTRL]).unwrap(),
            ["selectBuildings", "extendSelection", "undo"]
        );
        assert_eq!(
            shown(&mut app, &[CTRL, SHIFT]).unwrap(),
            ["extendSelection"]
        );
        assert_eq!(
            shown(&mut app, &[ALT, SHIFT]).unwrap(),
            ["extendSelectionLine"]
        );
        // Aucun raccourci n'utilise les deux (couche des fils verrouillée).
        assert_eq!(shown(&mut app, &[CTRL, ALT]), None);
    }

    #[test]
    fn shortcuts_follow_what_is_in_hand() {
        let mut app = app();
        hold_building(&mut app, BuildingKind::Belt);
        assert_eq!(
            shown(&mut app, &[SHIFT]).unwrap(),
            [
                "lockBeltDirection",
                "plannerSwitchSide",
                "plannerReversed",
                "mapMoveFaster",
                "previousBuilding"
            ]
        );
        assert_eq!(
            shown(&mut app, &[CTRL]).unwrap(),
            ["disableAutoOrientation"]
        );
        hold_building(&mut app, BuildingKind::Miner);
        assert_eq!(
            shown(&mut app, &[SHIFT]).unwrap(),
            [
                "placeMultiple",
                "rotateCounterClockwise",
                "mapMoveFaster",
                "previousBuilding"
            ]
        );
        assert_eq!(shown(&mut app, &[ALT]), None);
    }

    #[test]
    fn a_blueprint_in_hand_can_be_turned_back() {
        let mut app = app();
        place_belt(&mut app);
        let world = app.world_mut();
        let ids = std::mem::take(&mut world.resource_mut::<Editor>().selection);
        let blueprint = Blueprint::from_buildings(world.resource::<Sim>(), &ids);
        world.resource_mut::<Editor>().blueprint = blueprint;
        assert_eq!(
            shown(&mut app, &[SHIFT]).unwrap(),
            [
                "rotateCounterClockwise",
                "mapMoveFaster",
                "previousBuilding"
            ]
        );
    }

    #[test]
    fn a_menu_keeps_the_usual_hints() {
        let mut app = app();
        app.insert_resource(MenuOverlay::Pause);
        assert_eq!(shown(&mut app, &[CTRL]), None);
    }

    #[test]
    fn every_hint_has_a_translation_key_of_the_js() {
        crate::i18n::tests::use_test_translations();
        for (text, keys, _) in bindings() {
            assert!(!keys.is_empty());
            // Lignes du portage : leur traduction est dans `port-*.yaml`.
            if PORT_HINTS.contains(&text) {
                assert_ne!(t(&hint_key(text)), hint_key(text));
                continue;
            }
            assert!(
                [
                    "moveMap",
                    "createMarker",
                    "stopPlacement",
                    "delete",
                    "pipette",
                    "selectBuildings",
                    "placeBuilding",
                    "rotateBuilding",
                    "pasteLastBlueprint",
                    "clearSelection",
                    "cutSelection",
                    "copySelection",
                    "clearBelts",
                    "switchLayers",
                    "plannerSwitchSide",
                    "lockBeltDirection",
                    "placeMultiple",
                ]
                .contains(&text)
            );
        }
    }

    /// Les libellés propres au portage existent (ceux de l'original viennent de ses
    /// traductions, importées).
    #[test]
    fn port_labels_are_translated() {
        crate::i18n::tests::use_test_translations();
        let hints = bindings().into_iter().map(|(id, ..)| hint_key(id));
        let labels = chords().into_iter().map(|c| c.label.to_owned());
        for key in hints.chain(labels).filter(|k| k.starts_with("port.")) {
            assert_ne!(t(&key), key);
        }
    }
}
