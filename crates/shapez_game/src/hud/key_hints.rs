//! Aide des touches en haut à gauche (`hud/parts/keybinding_overlay.js`,
//! `keybindings_overlay.scss`).

use bevy::prelude::*;
use shapez_sim::unlocks::wires_unlocked;

use crate::{
    AppState,
    hud::click_through::ClickThrough,
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::hud_ui::HUD_TEXT,
    i18n::t,
    input::camera::Zoom,
    input::editing_ui::Editor,
    input::keybindings::{Action, base_label},
    input::placement_ui::{PlacementState, has_direction_lock, stays_in_placement_mode},
    persistence::settings::Settings,
    sim::Sim,
    theme::ThemeId,
};

#[derive(Debug, Default)]
pub struct KeyHintsPlugin;

impl Plugin for KeyHintsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_key_hints)
            .add_systems(
                Update,
                (update_key_hints, mouse_icon_fallback).run_if(in_state(AppState::InGame)),
            );
    }
}

/// `$accentColorDark`, le texte des touches.
const KEY_TEXT: Color = Color::srgb(0.49, 0.502, 0.541);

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
}

#[derive(Debug, Clone, Copy)]
enum KeyPart {
    LeftMouse,
    RightMouse,
    /// Touche réglable ; pour un raccourci d'édition, sa lettre seule.
    Key(Action),
    /// Ctrl des raccourcis d'édition (fixe).
    Ctrl,
    Fixed(&'static str),
    /// `+` entre deux touches.
    Plus,
    /// Trait penché entre la souris et le clavier.
    Divider,
}

/// Lignes du portage, absentes de l'aide de l'original.
const INVERT_WIRES: &str = "invertWires";
const SAVE_BLUEPRINT: &str = "saveBlueprint";
const PORT_HINTS: [&str; 2] = [INVERT_WIRES, SAVE_BLUEPRINT];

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
    let wasd = [
        K::Key(Action::MapMoveUp),
        K::Key(Action::MapMoveLeft),
        K::Key(Action::MapMoveDown),
        K::Key(Action::MapMoveRight),
    ];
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
            vec![K::Ctrl, K::Plus, K::Key(Action::PasteLastBlueprint)],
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
            vec![K::Ctrl, K::Plus, K::Key(Action::MassSelectCut)],
            When::Selection,
        ),
        (
            "copySelection",
            vec![K::Ctrl, K::Plus, K::Key(Action::MassSelectCopy)],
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
    ]
}

#[derive(Component, Debug)]
struct HintRow(When);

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
            for (text, keys, when) in bindings() {
                root.spawn((
                    HintRow(when),
                    Node {
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.column_gap = s.px(2.0);
                        n.margin = UiRect::bottom(s.px(3.0));
                    }),
                ))
                .with_children(|row| {
                    for key in keys {
                        match key {
                            KeyPart::LeftMouse | KeyPart::RightMouse => {
                                let left = matches!(key, KeyPart::LeftMouse);
                                let image = if left {
                                    mouse_left.clone()
                                } else {
                                    mouse_right.clone()
                                };
                                row.spawn(key_box()).with_child((
                                    MouseIcon { left },
                                    ImageNode::new(image),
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
                            KeyPart::Ctrl => {
                                row.spawn(key_box())
                                    .with_child(key_text(t("global.keys.control")));
                            }
                            KeyPart::Fixed(name) => {
                                row.spawn(key_box()).with_child(key_text(name.to_owned()));
                            }
                            KeyPart::Plus => {
                                row.spawn((
                                    HintLabel,
                                    Text::new("+"),
                                    TextFont::default(),
                                    ScaledFont(10.0),
                                    TextColor(HUD_TEXT),
                                ));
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
                        Text::new(t(&hint_key(text)).to_uppercase()),
                        TextFont::default(),
                        ScaledFont(10.0),
                        TextColor(HUD_TEXT),
                        TextLayout::no_wrap(),
                        ScaledNode::new(|n, s| n.margin = UiRect::left(s.px(5.0))),
                    ));
                });
            }
        });
}

fn update_key_hints(
    state: Res<PlacementState>,
    editor: Res<Editor>,
    zoom: Res<Zoom>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    input: Res<ButtonInput<KeyCode>>,
    mut rows: Query<(&HintRow, &mut Node)>,
    mut keys: Query<(&KeyText, &mut Text)>,
    mut labels: Query<&mut TextColor, With<HintLabel>>,
) {
    let placing = state.selected.is_some() || editor.blueprint.is_some();
    let selection = !editor.selection.is_empty();
    let overview = zoom.is_overview();
    let planner = state.direction_lock_active(&input);
    for (row, mut node) in &mut rows {
        let shown = match row.0 {
            When::Idle => !placing && !selection,
            When::Placing => placing,
            When::Rotating => {
                editor.blueprint.is_some()
                    || (!planner && state.selected.is_some_and(|k| k.is_rotatable()))
            }
            When::Planner => planner,
            When::PlannerAvailable => !planner && state.selected.is_some_and(has_direction_lock),
            When::PlaceMultiple => {
                placing
                    && !settings.always_multiplace
                    && !state.selected.is_some_and(stays_in_placement_mode)
            }
            When::Overview => overview && editor.blueprint.is_none(),
            When::IdleNotOverview => !placing && !selection && !overview,
            When::NotOverview => !overview && editor.blueprint.is_none(),
            When::Selection => selection,
            When::CreativeWireSelection => {
                sim.mode().is_creative() && editor.has_selected_wires(&sim)
            }
            When::SavableBlueprint => {
                settings.blueprint_library && (selection || editor.blueprint.is_some())
            }
            When::LastBlueprint => editor.blueprint.is_none() && editor.has_last_blueprint(),
            When::Wires => wires_unlocked(&sim),
        };
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    for (key, mut text) in &mut keys {
        let wanted = base_label(key.0);
        if text.0 != wanted {
            text.0 = wanted;
        }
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
    use super::*;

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
}
