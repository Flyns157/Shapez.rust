//! Interface en partie du jeu d'origine : aide des touches en haut à gauche
//! (`hud/parts/keybinding_overlay.js`, `keybindings_overlay.scss`) et boutons du menu
//! en haut à droite (`hud/parts/game_menu.js`, `game_menu.scss`).

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_sim::{unlocks::wires_unlocked, upgrades::UpgradeKind};

use crate::{
    AppState,
    hud::blueprint_library::LibraryIcon,
    hud::click_through::ClickThrough,
    hud::creative::speed_text,
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::notifications::notification_bg,
    hud::shop::OpenPanel,
    i18n::{t, tf},
    input::camera::Zoom,
    input::editing_ui::Editor,
    input::keybindings::{Action, base_label},
    input::placement_ui::{PlacementState, has_direction_lock, stays_in_placement_mode},
    persistence::saves::{SaveQueue, Saves, save_in_background},
    persistence::settings::Settings,
    sim::{CurrentSave, GameSpeed, Sim},
    state::MenuOverlay,
    theme::ThemeId,
    ui_kit::{RADIUS, font},
};

#[derive(Debug, Default)]
pub struct HudUiPlugin;

impl Plugin for HudUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(AppState::InGame),
            (spawn_key_hints, spawn_game_menu),
        )
        .add_observer(on_menu_button)
        .add_systems(
            Update,
            (
                update_key_hints,
                mouse_icon_fallback,
                update_game_menu,
                update_menu_visibility,
                update_upgrade_badge,
                update_speed_badge,
            )
                .run_if(in_state(AppState::InGame)),
        );
    }
}

/// `#333438`, le texte du HUD en thème clair.
pub const HUD_TEXT: Color = Color::srgb(0.2, 0.204, 0.22);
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

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum MenuButton {
    Blueprints,
    Shop,
    Statistics,
    Save,
    Settings,
}

impl MenuButton {
    const ALL: [Self; 5] = [
        Self::Blueprints,
        Self::Shop,
        Self::Statistics,
        Self::Save,
        Self::Settings,
    ];

    fn icon(
        self,
        active: bool,
        assets: &AssetServer,
        library: Option<&LibraryIcon>,
    ) -> Handle<Image> {
        assets.load(match self {
            Self::Blueprints => return library.map(|icon| icon.0.clone()).unwrap_or_default(),
            Self::Shop if active => "ui/icons/shop_active.png",
            Self::Shop => "ui/icons/shop.png",
            Self::Statistics => "ui/icons/statistics.png",
            Self::Save => "ui/icons/save.png",
            Self::Settings => "ui/icons/settings_menu_settings.png",
        })
    }
}

fn spawn_game_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    library: Option<Res<LibraryIcon>>,
) {
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.top = s.px(10.0);
                n.right = s.px(10.0);
                n.column_gap = s.px(6.0);
            }),
        ))
        .with_children(|root| {
            // Vitesse de jeu, à gauche des boutons : absente du JS (pas d'accélération
            // dans le jeu d'origine), masquée à x1.
            root.spawn((
                SpeedBadge,
                Pickable::IGNORE,
                Node {
                    display: Display::None,
                    align_self: AlignSelf::Center,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.height = s.px(20.0);
                    n.padding = UiRect::horizontal(s.px(7.0));
                    n.margin = UiRect::right(s.px(2.0));
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                BackgroundColor(notification_bg(ThemeId::Light)),
            ))
            .with_child((
                Text::default(),
                TextFont {
                    weight: FontWeight::BOLD,
                    ..default()
                },
                ScaledFont(font::SMALL),
                TextColor(Color::WHITE),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
            for button in MenuButton::ALL {
                root.spawn((
                    button,
                    Button,
                    ActivateOnPress,
                    Hovered::default(),
                    Node {
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.width = s.px(30.0);
                        n.height = s.px(30.0);
                    }),
                ))
                .with_children(|button_node| {
                    let mut icon = button_node.spawn((
                        ImageNode::new(button.icon(false, &assets, library.as_deref())),
                        crate::ui_kit::OledLighten,
                        Node {
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        // `background: center / 70%`.
                        ScaledNode::new(|n, s| {
                            n.width = s.px(21.0);
                            n.height = s.px(21.0);
                        }),
                    ));
                    // `.badge` : nombre d'améliorations achetables, centré sur l'étoile
                    // et animé avec elle ; masqué à zéro (`:not(.hasBadge) .badge`).
                    if button == MenuButton::Shop {
                        icon.with_child((
                            UpgradeBadge,
                            Text::default(),
                            ScaledFont(font::PLAIN),
                            TextColor(Color::WHITE),
                            TextLayout::no_wrap(),
                            Node {
                                display: Display::None,
                                ..default()
                            },
                            Pickable::IGNORE,
                        ));
                    }
                });
            }
        });
}

/// Pastille de la vitesse de jeu ou de la pause, masquée à x1.
#[derive(Component, Debug)]
struct SpeedBadge;

/// Texte de la pastille ; `None` à vitesse normale, où rien ne s'affiche.
fn speed_label(speed: GameSpeed) -> Option<String> {
    if speed.paused {
        Some(t("port.hud.paused"))
    } else if speed.tenths == GameSpeed::NORMAL {
        None
    } else {
        let speed = speed_text(speed.tenths);
        Some(tf("port.hud.speed", &[("speed", &speed)]))
    }
}

fn update_speed_badge(
    speed: Res<GameSpeed>,
    settings: Res<Settings>,
    mut badges: Query<(&mut Node, &mut BackgroundColor, &Children), With<SpeedBadge>>,
    mut texts: Query<&mut Text>,
) {
    let label = speed_label(*speed);
    for (mut node, mut background, children) in &mut badges {
        let display = if label.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        background.set_if_neq(BackgroundColor(notification_bg(settings.theme)));
        if let (Some(label), Some(&child)) = (&label, children.first())
            && let Ok(mut text) = texts.get_mut(child)
            && text.0 != *label
        {
            text.0.clone_from(label);
        }
    }
}

/// Nombre affiché sur l'étoile du shop.
#[derive(Component, Debug)]
struct UpgradeBadge;

/// Nombre d'améliorations achetables (`getAvailableUpgradeCount`) ; au-dessus de zéro,
/// l'icône du shop s'anime et affiche ce nombre.
fn available_upgrade_count(sim: &Sim) -> usize {
    UpgradeKind::ALL
        .into_iter()
        .filter(|&kind| sim.hub.can_unlock_upgrade(kind, &sim.registry))
        .count()
}

/// Texte du badge ; `None` à zéro, où le JS le masque.
fn badge_label(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

fn update_upgrade_badge(
    sim: Res<Sim>,
    mut badges: Query<(&mut Text, &mut Node), With<UpgradeBadge>>,
) {
    let label = badge_label(available_upgrade_count(&sim));
    for (mut text, mut node) in &mut badges {
        let display = if label.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(label) = &label
            && text.0 != *label
        {
            text.0.clone_from(label);
        }
    }
}

/// Améliorations et statistiques sont accessibles depuis le menu du coin : avec le
/// réglage `offerHints`, leurs boutons n'apparaissent qu'au niveau 3 (`visible` de
/// `game_menu.js`), sauf en mode créatif. Les touches (F, G) les ouvrent dans tous les cas, comme dans le JS.
pub fn menu_buttons_unlocked(settings: &Settings, sim: &Sim) -> bool {
    !settings.offer_hints || sim.hub.level >= 3 || sim.mode().is_creative()
}

fn update_menu_visibility(
    sim: Res<Sim>,
    settings: Res<Settings>,
    mut buttons: Query<(&MenuButton, &mut Node)>,
) {
    let unlocked = menu_buttons_unlocked(&settings, &sim);
    for (&button, mut node) in &mut buttons {
        let shown = match button {
            MenuButton::Blueprints => settings.blueprint_library,
            MenuButton::Shop | MenuButton::Statistics => unlocked,
            MenuButton::Save | MenuButton::Settings => true,
        };
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

fn update_game_menu(
    sim: Res<Sim>,
    time: Res<Time<Real>>,
    assets: Res<AssetServer>,
    library: Option<Res<LibraryIcon>>,
    buttons: Query<(&MenuButton, &Hovered, &Children)>,
    mut icons: Query<(&mut ImageNode, &mut UiTransform)>,
) {
    let active = available_upgrade_count(&sim) > 0;
    for (&button, hovered, children) in &buttons {
        let Some(&child) = children.first() else {
            continue;
        };
        let Ok((mut image, mut transform)) = icons.get_mut(child) else {
            continue;
        };
        let badge = button == MenuButton::Shop && active;
        let handle = button.icon(badge, &assets, library.as_deref());
        if image.image != handle {
            image.image = handle;
        }
        // `opacity: 0.7`, 0.9 au survol ou avec un badge.
        let alpha = if hovered.get() || badge { 0.9 } else { 0.7 };
        let tint = Color::WHITE.with_alpha(alpha);
        if image.color != tint {
            image.color = tint;
        }
        // Animation `hasBadge` : `scale(1.3) rotate(6deg)` à mi-parcours, sur 0,8 s.
        let wanted = if badge {
            let phase = (time.elapsed_secs() / 0.8).fract();
            let k = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            UiTransform {
                scale: Vec2::splat(1.0 + 0.3 * k),
                rotation: Rot2::degrees(-6.0 * k),
                ..default()
            }
        } else {
            UiTransform::default()
        };
        if *transform != wanted {
            *transform = wanted;
        }
    }
}

fn on_menu_button(
    activate: On<Activate>,
    buttons: Query<&MenuButton>,
    sim: Option<Res<Sim>>,
    saves: Res<Saves>,
    queue: Res<SaveQueue>,
    current: Option<Res<CurrentSave>>,
    mut panel: ResMut<OpenPanel>,
    mut overlay: ResMut<MenuOverlay>,
) {
    let Ok(&button) = buttons.get(activate.event_target()) else {
        return;
    };
    match button {
        MenuButton::Blueprints => *panel = OpenPanel::Blueprints,
        MenuButton::Shop => {
            *panel = if *panel == OpenPanel::Shop {
                OpenPanel::None
            } else {
                OpenPanel::Shop
            };
        }
        MenuButton::Statistics => {
            *panel = if *panel == OpenPanel::Statistics {
                OpenPanel::None
            } else {
                OpenPanel::Statistics
            };
        }
        MenuButton::Save => {
            // La notification part quand le fichier est écrit (`notify_autosave`).
            if let Some(sim) = sim {
                save_in_background(&saves, &queue, &sim, current.as_deref());
            }
        }
        // Menu pause (Continuer, Paramètres, Menu principal), comme Échap.
        MenuButton::Settings => *overlay = MenuOverlay::Pause,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_badge_is_hidden_at_zero() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1).as_deref(), Some("1"));
        assert_eq!(badge_label(3).as_deref(), Some("3"));
    }

    #[test]
    fn hints_hide_shop_and_statistics_before_level_three() {
        let mut sim = Sim::default();
        let mut settings = Settings::default();
        assert!(settings.offer_hints);
        sim.hub.level = 2;
        assert!(!menu_buttons_unlocked(&settings, &sim));
        sim.hub.level = 3;
        assert!(menu_buttons_unlocked(&settings, &sim));
        sim.hub.level = 1;
        settings.offer_hints = false;
        assert!(menu_buttons_unlocked(&settings, &sim));
    }

    #[test]
    fn speed_badge_is_hidden_at_normal_speed() {
        crate::i18n::tests::use_test_translations();
        let label = |tenths, paused| speed_label(GameSpeed { tenths, paused });
        assert_eq!(label(10, false), None);
        assert!(label(10, true).is_some());
        assert!(label(20, false).unwrap().contains("x2"));
        assert!(label(1, false).unwrap().contains('1'));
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
}
