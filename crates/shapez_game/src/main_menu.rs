//! Menu principal (`states/main_menu.js`, `css/states/main_menu.scss`) : logo, panneau
//! blanc avec CONTINUER / IMPORTER / NOUVELLE PARTIE / MODS, liste des sauvegardes
//! (renommer, exporter, supprimer, reprendre), icônes langue / paramètres / quitter et
//! lien vers l'historique.
//!
//! Écarts assumés avec l'original :
//! - le fond est uni (`#bbc2cf`, comme le CSS sous la vidéo) avec la vignette forte de
//!   l'original ; l'usine floutée animée n'est pas reprise ;
//! - pas de liens sociaux ni de bannières (shapez 2, puzzlez, DLC), ni de logo tobspr ;
//! - IMPORTER n'ouvre pas de sélecteur de fichiers : le dialogue indique le dossier des
//!   sauvegardes où copier un fichier `.shapezsave` ;
//! - exporter copie la sauvegarde dans le dossier Téléchargements ;
//! - le nom d'une sauvegarde est son nom de fichier : renommer renomme le fichier ;
//! - la galerie des formes du portage a un lien en bas à gauche, à côté de l'historique.

use std::path::PathBuf;

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    input_focus::{FocusCause, InputFocus, tab_navigation::TabIndex},
    picking::hover::Hovered,
    prelude::*,
    render::render_resource::TextureFormat,
    text::{EditableText, EditableTextFilter, TextCursorStyle, TextEdit},
    ui_widgets::{Activate, ActivateOnPress, Button, TextInput},
};
use shapez_save::{
    decode,
    storage::{EXTENSION, SaveDir, SaveEntry},
};

use crate::{
    AppState,
    hud_scale::ScaledNode,
    i18n::{LANGUAGES, current_language, language_by_id, t, tf},
    saves::Saves,
    settings::{LaunchLanguage, Settings},
    sim::NextGame,
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, HoverFade, Palette, colors, font,
        styled_button, text,
    },
};

/// Fond du menu (`#state_MainMenuState { background: #bbc2cf }`).
const MENU_BG: Color = Color::srgb_u8(0xbb, 0xc2, 0xcf);
/// Fond du thème sombre (`rgba($darkModeGameBackground, 0.5)` sur le fond sombre).
const MENU_BG_DARK: Color = Color::srgb_u8(0x45, 0x48, 0x52);
/// `$darkModeControlsBackground` = `darken($darkModeGameBackground, 5)`.
const DARK_CONTROLS: Color = Color::srgb_u8(0x47, 0x4b, 0x57);
/// Carte de sauvegarde sombre : `darken($darkModeControlsBackground, 5)`.
const DARK_CARD: Color = Color::srgb_u8(0x3c, 0x3f, 0x4a);
/// Bouton « reprendre » (`#44484a`).
const RESUME_BG: Color = Color::srgb_u8(0x44, 0x48, 0x4a);
/// Rangée des gros boutons : `rgba(0, 20, 40, 0.05)`.
const BUTTONS_BG: Color = Color::srgba(0.0, 20.0 / 255.0, 40.0 / 255.0, 0.05);
/// Bouton « reprendre » sombre : `lighten($darkModeControlsBackground, 10)`.
const RESUME_BG_DARK: Color = Color::srgb_u8(0x5e, 0x63, 0x73);
/// Fond du drapeau de langue (`#222428`).
const FLAG_BG: Color = Color::srgb_u8(0x22, 0x24, 0x28);

/// Logo du portage, embarqué (`branding/logo.png`, hors du dossier des assets).
const LOGO_PNG: &[u8] = include_bytes!("../../../branding/logo.png");

/// Défilement de la liste des sauvegardes, par cran de molette.
const LINE_PIXELS: f32 = 24.0;

/// Longueur maximale d'un nom (regex `^[a-zA-Z0-9_\- ]{1,20}$` du JS).
const MAX_NAME_LEN: usize = 20;

#[derive(Debug, Default)]
pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuState>()
            .add_systems(Startup, (load_logo, load_name_fonts))
            .add_systems(OnEnter(AppState::MainMenu), (reset_menu_state, spawn_menu))
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    refresh_saves,
                    scroll_saves,
                    invert_dark_icons,
                    refresh_flag,
                    focus_on_open,
                )
                    .run_if(in_state(AppState::MainMenu)),
            );
    }
}

/// État du menu : liste à reconstruire.
#[derive(Resource, Debug, Default)]
struct MenuState {
    dirty: bool,
}

#[derive(Resource, Debug)]
struct MenuLogo(Handle<Image>);

fn load_logo(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = Image::from_buffer(
        LOGO_PNG,
        bevy::image::ImageType::Extension("png"),
        default(),
        true,
        default(),
        default(),
    )
    .unwrap_or_default();
    commands.insert_resource(MenuLogo(images.add(image)));
}

#[derive(Component, Debug, Clone)]
enum MenuButton {
    Continue(String),
    NewGame,
    Import,
    Mods,
    Language,
    Settings,
    Quit,
    Changelog,
    Gallery,
    Resume(String),
    Rename(String),
    Export(String),
    Delete(String),
    /// « OK » du dialogue de renommage.
    ConfirmRename {
        old: String,
        dialog: Entity,
        input: Entity,
    },
    /// Une langue du dialogue de langue.
    PickLanguage {
        id: &'static str,
        dialog: Entity,
    },
    /// « Supprimer » du dialogue de confirmation.
    ConfirmDelete {
        name: String,
        dialog: Entity,
    },
}

/// Conteneur du panneau : reconstruit quand la liste change.
#[derive(Component, Debug)]
struct MainPanel;

/// Liste défilante des sauvegardes.
#[derive(Component, Debug)]
struct SaveList;

/// Drapeau de la langue choisie.
#[derive(Component, Debug)]
struct LanguageFlag;

/// Icône sombre à inverser dans le thème sombre (`@include DarkThemeInvert`).
#[derive(Component, Debug)]
struct DarkInvert;

fn reset_menu_state(mut state: ResMut<MenuState>) {
    *state = MenuState { dirty: true };
}

fn is_dark(settings: &Settings) -> bool {
    settings.theme == ThemeId::Dark
}

/// Langue affichée par le drapeau : celle des paramètres, sinon celle détectée.
fn shown_language(settings: &Settings) -> &'static str {
    settings
        .language
        .as_deref()
        .and_then(language_by_id)
        .or_else(current_language)
        .unwrap_or(LANGUAGES[0])
        .id
}

fn flag_path(id: &str) -> String {
    format!("ui/languages/{id}.png")
}

/// Bouton rond blanc du coin supérieur droit (`.settingsButton`, `.exitAppButton`).
fn round_button(action: MenuButton, icon: Handle<Image>, icon_size: f32) -> impl Bundle {
    (
        action,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 0.85,
            hover: 1.0,
        },
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(35.0);
            n.height = s.px(35.0);
            n.border_radius = BorderRadius::all(s.px(17.5));
        }),
        BackgroundColor(Color::WHITE),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.1), px(0), px(2), px(0), px(3)),
        children![(
            ImageNode::new(icon),
            Pickable::IGNORE,
            Node::default(),
            ScaledNode::new(move |n, s| {
                n.width = s.px(35.0 * icon_size);
                n.height = s.px(35.0 * icon_size);
            }),
        )],
    )
}

/// Lien texte du pied de page (`.footerGrow > a`).
fn footer_link(action: MenuButton, label: String, dark: bool) -> impl Bundle {
    let color = if dark { Color::WHITE } else { Color::BLACK };
    (
        action,
        Button,
        ActivateOnPress,
        Hovered::default(),
        Node::default(),
        ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(2.0))),
        children![text(label, font::SMALL * 1.2, color.with_alpha(0.6))],
    )
}

fn spawn_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    settings: Res<Settings>,
    logo: Option<Res<MenuLogo>>,
) {
    let dark = is_dark(&settings);
    let missing = crate::missing_assets();
    let root = commands
        .spawn((
            DespawnOnExit(AppState::MainMenu),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(if dark { MENU_BG_DARK } else { MENU_BG }),
        ))
        .id();

    // Vignette (`&::after` : `vignette-strong.lossless.png`, `center center / cover`) :
    // rognée plutôt que dessinée à ses proportions au milieu d'un écran plus large.
    commands.spawn((
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            overflow: Overflow::clip(),
            ..default()
        },
        ChildOf(root),
        children![(
            ImageNode::new(assets.load("ui/vignette-strong.png"))
                .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            crate::vignette::CoverImage(crate::vignette::STRONG_ASPECT),
        )],
    ));

    // En haut à droite : langue, paramètres, quitter.
    let top = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.top = s.px(25.0);
                n.right = s.px(25.0);
                n.column_gap = s.px(9.0);
            }),
            ZIndex(20),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        MenuButton::Language,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 0.8,
            hover: 1.0,
        },
        Node::default(),
        ScaledNode::new(|n, s| {
            n.width = s.px(35.0);
            n.height = s.px(35.0);
            n.border_radius = BorderRadius::all(s.px(17.5));
        }),
        BackgroundColor(FLAG_BG),
        children![(
            LanguageFlag,
            ImageNode::new(assets.load(flag_path(shown_language(&settings)))),
            Pickable::IGNORE,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            ScaledNode::new(|n, s| n.border_radius = BorderRadius::all(s.px(17.5))),
        )],
        ChildOf(top),
    ));
    commands.spawn((
        round_button(
            MenuButton::Settings,
            assets.load("ui/icons/main_menu_settings.png"),
            0.7,
        ),
        ChildOf(top),
    ));
    // Le navigateur n'a pas de fenêtre à fermer.
    if !cfg!(target_arch = "wasm32") {
        commands.spawn((
            round_button(
                MenuButton::Quit,
                assets.load("ui/icons/main_menu_exit.png"),
                0.56,
            ),
            ChildOf(top),
        ));
    }

    // Logo (`grid-template-rows: 95px 1fr 100px`).
    let logo_row = commands
        .spawn((
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.height = s.px(95.0);
                n.column_gap = s.px(8.0);
                n.padding = UiRect::top(s.px(10.0));
            }),
            ZIndex(20),
            ChildOf(root),
        ))
        .id();
    if let Some(logo) = logo {
        commands.spawn((
            ImageNode::new(logo.0.clone()),
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(56.0);
                n.height = s.px(56.0);
            }),
            ChildOf(logo_row),
        ));
    }
    commands.spawn((
        text("shapez-rs", 46.0, Color::WHITE),
        TextShadow {
            offset: Vec2::new(0.0, 2.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.25),
        },
        ChildOf(logo_row),
    ));

    // Panneau central.
    let middle = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(10.0)),
            ZIndex(10),
            ChildOf(root),
        ))
        .id();
    if !missing.is_empty() {
        commands.spawn((
            text(
                tf("port.assets.missing", &[("list", &missing.join(", "))]),
                font::PLAIN,
                colors::RED,
            ),
            ChildOf(middle),
        ));
    }
    commands.spawn((MainPanel, Node::default(), ChildOf(middle)));

    // Pied de page : historique et galerie des formes.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.left = s.px(20.0);
            n.bottom = s.px(15.0);
            n.column_gap = s.px(15.0);
        }),
        ZIndex(20),
        ChildOf(root),
        children![
            footer_link(MenuButton::Changelog, t("mainMenu.changelog"), dark),
            footer_link(MenuButton::Gallery, t("port.menu.shapes"), dark),
        ],
    ));
}

/// « il y a 3 heures » (`formatSecondsToTimeAgo` de `core/utils.js`).
fn time_ago(seconds: u64) -> String {
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    let (one, many, x) = if seconds < 60 {
        ("oneSecondAgo", "xSecondsAgo", seconds)
    } else if minutes < 60 {
        ("oneMinuteAgo", "xMinutesAgo", minutes)
    } else if hours < 24 {
        ("oneHourAgo", "xHoursAgo", hours)
    } else {
        ("oneDayAgo", "xDaysAgo", days)
    };
    if x == 1 {
        t(&format!("global.time.{one}"))
    } else {
        tf(&format!("global.time.{many}"), &[("x", &x.to_string())])
    }
}

fn now_seconds() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Couleurs du panneau selon le thème.
struct PanelColors {
    panel: Color,
    resume: Color,
    card: Color,
    text: Color,
}

fn panel_colors(dark: bool) -> PanelColors {
    if dark {
        PanelColors {
            panel: DARK_CONTROLS,
            resume: RESUME_BG_DARK,
            card: DARK_CARD,
            text: Color::WHITE,
        }
    } else {
        PanelColors {
            panel: Color::srgba(1.0, 1.0, 1.0, 0.9),
            resume: RESUME_BG,
            card: Color::srgb_u8(0xee, 0xee, 0xee),
            text: Color::srgb_u8(0x33, 0x33, 0x33),
        }
    }
}

/// Petite icône d'une carte (crayon, télécharger, poubelle) à 40 % d'opacité.
fn card_icon(
    action: MenuButton,
    image: Handle<Image>,
    size: f32,
    margin_left: f32,
    node: Node,
) -> impl Bundle {
    (
        action,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 0.4,
            hover: 0.55,
        },
        DarkInvert,
        ImageNode::new(image),
        node,
        ScaledNode::new(move |n, s| {
            n.width = s.px(size);
            n.height = s.px(size);
            n.margin = UiRect::left(s.px(margin_left));
        }),
    )
}

fn refresh_saves(
    mut commands: Commands,
    mut state: ResMut<MenuState>,
    saves: Res<Saves>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    panel: Single<Entity, With<MainPanel>>,
) {
    if !state.dirty {
        return;
    }
    state.dirty = false;
    let dark = is_dark(&settings);
    let colors = panel_colors(dark);
    let entries = saves.0.as_ref().map(SaveDir::list).unwrap_or_default();
    let latest = entries.iter().find(|e| e.meta.is_ok()).cloned();
    let now = now_seconds();

    commands.entity(*panel).despawn_children();
    let container = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::clip(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(290.0);
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
            }),
            BackgroundColor(colors.panel),
            BoxShadow::new(
                Color::srgba(0.0, 0.0, 0.0, 0.2),
                px(0),
                px(9),
                px(0),
                px(15),
            ),
            ChildOf(*panel),
        ))
        .id();

    // Gros bouton vert et colonne de boutons.
    let buttons = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::auto()],
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(10.0));
                n.column_gap = s.px(10.0);
            }),
            BackgroundColor(BUTTONS_BG),
            ChildOf(container),
        ))
        .id();
    let (big_action, big_label) = match &latest {
        Some(latest) => (
            MenuButton::Continue(latest.name.clone()),
            t("mainMenu.continue"),
        ),
        None => (MenuButton::NewGame, t("mainMenu.play")),
    };
    commands
        .spawn((
            big_action,
            styled_button(ButtonStyle::Green, big_label, font::HEADING),
            ChildOf(buttons),
        ))
        .insert(ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(10.0), s.px(15.0));
            n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
        }));
    let outer = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(5.0)),
            ChildOf(buttons),
        ))
        .id();
    let mut side: Vec<(MenuButton, String, ButtonStyle)> = Vec::new();
    if !cfg!(target_arch = "wasm32") {
        side.push((
            MenuButton::Import,
            t("mainMenu.importSavegame"),
            ButtonStyle::Blue,
        ));
    }
    if latest.is_some() {
        side.push((
            MenuButton::NewGame,
            t("mainMenu.newGame"),
            ButtonStyle::Blue,
        ));
    }
    side.push((MenuButton::Mods, t("mods.title"), ButtonStyle::Mods));
    for (action, label, style) in side {
        commands
            .spawn((
                action,
                styled_button(style, label, font::BUTTON),
                ChildOf(outer),
            ))
            .insert(ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(6.0), s.px(3.0));
                n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
            }));
    }

    // Sauvegardes (`.savegamesMount`).
    let mount = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(10.0));
                n.min_height = s.px(150.0);
            }),
            ChildOf(container),
        ))
        .id();
    if entries.is_empty() {
        commands.spawn((
            Node {
                flex_grow: 1.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.padding = UiRect::axes(s.px(20.0), s.px(0.0))),
            children![(
                text(
                    t("mainMenu.noActiveSavegames"),
                    font::PLAIN,
                    colors.text.with_alpha(0.5),
                ),
                TextLayout::justify(Justify::Center),
            )],
            ChildOf(mount),
        ));
        return;
    }
    let list = commands
        .spawn((
            SaveList,
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            ScaledNode::new(|n, s| {
                n.max_height = s.px(150.0);
                n.row_gap = s.px(5.0);
                n.padding = UiRect::right(s.px(5.0));
            }),
            ChildOf(mount),
        ))
        .id();
    for entry in &entries {
        spawn_card(&mut commands, &assets, &colors, entry, now, list);
    }
}

fn spawn_card(
    commands: &mut Commands,
    assets: &AssetServer,
    colors: &PanelColors,
    entry: &SaveEntry,
    now: u64,
    list: Entity,
) {
    let card = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: vec![
                    GridTrack::flex(1.0),
                    GridTrack::flex(1.0),
                    GridTrack::auto(),
                    GridTrack::auto(),
                ],
                grid_template_rows: vec![GridTrack::auto(), GridTrack::auto()],
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(5.0));
                n.column_gap = s.px(4.0);
                n.row_gap = s.px(1.0);
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
            }),
            BackgroundColor(colors.card),
            ChildOf(list),
        ))
        .id();
    let dim = colors.text.with_alpha(0.5);
    // Nom et crayon.
    commands.spawn((
        Node {
            grid_column: GridPlacement::start_span(1, 2),
            grid_row: GridPlacement::start(1),
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(card),
        children![
            (
                text(entry.name.clone(), font::PLAIN, colors.text),
                TextLayout::no_wrap(),
            ),
            card_icon(
                MenuButton::Rename(entry.name.clone()),
                assets.load("ui/icons/edit_key.png"),
                10.0,
                4.0,
                Node::default(),
            ),
        ],
    ));
    let (level, ago) = match &entry.meta {
        Ok(meta) => (
            tf("mainMenu.savegameLevel", &[("x", &meta.level.to_string())]),
            time_ago(now.saturating_sub(meta.saved_at)),
        ),
        Err(_) => (
            t("mainMenu.savegameLevelUnknown"),
            tf("port.menu.unreadable", &[("name", &entry.name)]),
        ),
    };
    commands.spawn((
        text(level, font::SMALL, dim),
        Node {
            grid_column: GridPlacement::start(1),
            grid_row: GridPlacement::start(2),
            ..default()
        },
        ChildOf(card),
    ));
    commands.spawn((
        text(ago, font::SMALL, dim),
        TextLayout::no_wrap(),
        Node {
            grid_column: GridPlacement::start(2),
            grid_row: GridPlacement::start(2),
            ..default()
        },
        ChildOf(card),
    ));
    if !cfg!(target_arch = "wasm32") {
        commands.spawn((
            card_icon(
                MenuButton::Export(entry.name.clone()),
                assets.load("ui/icons/download.png"),
                15.0,
                0.0,
                Node {
                    grid_column: GridPlacement::start(3),
                    grid_row: GridPlacement::start(1),
                    align_self: AlignSelf::Start,
                    ..default()
                },
            ),
            ChildOf(card),
        ));
    }
    commands.spawn((
        card_icon(
            MenuButton::Delete(entry.name.clone()),
            assets.load("ui/icons/delete.png"),
            15.0,
            0.0,
            Node {
                grid_column: GridPlacement::start(3),
                grid_row: GridPlacement::start(2),
                align_self: AlignSelf::End,
                ..default()
            },
        ),
        ChildOf(card),
    ));
    let readable = entry.meta.is_ok();
    let resume = commands
        .spawn((
            Node {
                grid_column: GridPlacement::start(4),
                grid_row: GridPlacement::start_span(1, 2),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(32.0);
                n.margin = UiRect::left(s.px(4.0));
                n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
            }),
            BackgroundColor(if readable {
                colors.resume
            } else {
                colors::DISABLED
            }),
            children![(
                ImageNode::new(assets.load("ui/icons/play.png")),
                Pickable::IGNORE,
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(13.0);
                    n.height = s.px(13.0);
                }),
            )],
            ChildOf(card),
        ))
        .id();
    if readable {
        commands.entity(resume).insert((
            MenuButton::Resume(entry.name.clone()),
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade::default(),
        ));
    }
}

fn scroll_saves(
    mut wheel: MessageReader<MouseWheel>,
    mut list: Query<&mut ScrollPosition, With<SaveList>>,
    modals: Query<(), With<ui_kit::Modal>>,
) {
    let Ok(mut list) = list.single_mut() else {
        wheel.clear();
        return;
    };
    if !modals.is_empty() {
        wheel.clear();
        return;
    }
    for event in wheel.read() {
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * LINE_PIXELS,
            MouseScrollUnit::Pixel => event.y,
        };
        // La mise en page ramène la position dans les bornes de la liste.
        list.y = (list.y - dy).max(0.0);
    }
}

/// Le drapeau suit la langue choisie.
fn refresh_flag(
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut flags: Query<&mut ImageNode, With<LanguageFlag>>,
) {
    if !settings.is_changed() {
        return;
    }
    for mut flag in &mut flags {
        flag.image = assets.load(flag_path(shown_language(&settings)));
    }
}

/// Thème sombre : les icônes sombres des cartes sont inversées
/// (`@include DarkThemeInvert`, `filter: invert(1)`).
fn invert_dark_icons(
    settings: Res<Settings>,
    mut icons: Query<&mut ImageNode, With<DarkInvert>>,
    mut images: ResMut<Assets<Image>>,
    mut inverted: Local<bevy::platform::collections::HashMap<AssetId<Image>, Handle<Image>>>,
) {
    if !is_dark(&settings) {
        return;
    }
    for mut icon in &mut icons {
        let id = icon.image.id();
        if inverted.values().any(|h| h.id() == id) {
            continue;
        }
        let handle = if let Some(handle) = inverted.get(&id) {
            handle.clone()
        } else {
            let Some(source) = images.get(id) else {
                continue;
            };
            let Some(image) = invert_image(source) else {
                continue;
            };
            let handle = images.add(image);
            inverted.insert(id, handle.clone());
            handle
        };
        icon.image = handle;
    }
}

/// Copie de `image` aux couleurs inversées (alpha conservé) ; `None` si le format
/// n'est pas du RGBA 8 bits.
fn invert_image(image: &Image) -> Option<Image> {
    if !matches!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) {
        return None;
    }
    let mut out = image.clone();
    for pixel in out.data.as_mut()?.chunks_exact_mut(4) {
        for c in &mut pixel[..3] {
            *c = 255 - *c;
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Actions

/// Nom de sauvegarde valide (regex `^[a-zA-Z0-9_\- ]{1,20}$` de `requestRenameSavegame`,
/// et non vide une fois les espaces retirés). Il sert aussi de nom de fichier.
fn valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_LEN && !name.trim().is_empty() && name.chars().all(name_char)
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ')
}

#[derive(Debug, PartialEq, Eq)]
enum RenameError {
    Invalid,
    Exists,
    Io(String),
}

/// Renomme la sauvegarde `old` en `new` (le nom est celui du fichier) : copie puis
/// suppression, pour passer aussi par le stockage du navigateur.
fn rename_save(dir: &SaveDir, old: &str, new: &str) -> Result<(), RenameError> {
    let new = new.trim();
    if !valid_name(new) {
        return Err(RenameError::Invalid);
    }
    if new == old {
        return Ok(());
    }
    if dir.list().iter().any(|e| e.name == new) {
        return Err(RenameError::Exists);
    }
    let bytes = dir.read(old).map_err(|e| RenameError::Io(e.to_string()))?;
    dir.write(new, &bytes)
        .map_err(|e| RenameError::Io(e.to_string()))?;
    dir.delete(old).map_err(|e| RenameError::Io(e.to_string()))
}

/// Dossier où exporter : Téléchargements, sinon le dossier personnel.
fn export_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().to_path_buf(), PathBuf::from),
    )
}

/// Copie la sauvegarde dans `target`, sans écraser un fichier existant
/// (`nom.shapezsave`, puis `nom (2).shapezsave`…).
fn export_save(dir: &SaveDir, name: &str, target: &std::path::Path) -> Result<PathBuf, String> {
    let bytes = dir.read(name).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let path = (1..)
        .map(|n| {
            let file = if n == 1 {
                format!("{name}.{EXTENSION}")
            } else {
                format!("{name} ({n}).{EXTENSION}")
            };
            target.join(file)
        })
        .find(|p| !p.exists())
        .expect("un nom libre finit par exister");
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Dialogue d'information avec un bouton OK (`showInfo`).
fn show_info(commands: &mut Commands, palette: &Palette, title: String, body: String) {
    let parts = ui_kit::spawn_dialog(commands, palette, DialogSpec::new(title).text(body));
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

/// Le champ prend le focus clavier à l'image suivante : le clic qui a ouvert le dialogue
/// retire le focus en remontant jusqu'à la fenêtre.
#[derive(Component, Debug)]
struct FocusOnOpen;

fn focus_on_open(
    mut commands: Commands,
    fields: Query<Entity, With<FocusOnOpen>>,
    mut focus: ResMut<InputFocus>,
) {
    for field in &fields {
        focus.set(field, FocusCause::Auto);
        commands.entity(field).remove::<FocusOnOpen>();
    }
}

/// Dialogue « Renommer la sauvegarde » : champ texte, ANNULER rouge (Échap), OK vert
/// (Entrée).
fn spawn_rename_dialog(commands: &mut Commands, palette: &Palette, name: &str) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.renameSavegame.title")).text(t("dialogs.renameSavegame.desc")),
    );
    let mut editable = EditableText::new(name);
    editable.max_characters = Some(MAX_NAME_LEN);
    editable.queue_edit(TextEdit::SelectAll);
    let input = commands
        .spawn((
            TextInput,
            editable,
            EditableTextFilter::new(name_char),
            TextLayout::no_wrap(),
            TextFont {
                font_size: bevy::text::FontSize::Px(font::TEXT),
                ..default()
            },
            crate::hud_scale::ScaledFont(font::TEXT),
            TextColor(palette.text),
            TextCursorStyle {
                color: palette.text,
                selection_color: colors::GREEN,
                ..default()
            },
            Node {
                width: percent(100),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(10.0), s.px(8.0));
                n.margin = UiRect::vertical(s.px(6.0));
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS * 0.6));
            }),
            BackgroundColor(palette.choice_bg),
            // Un clic dans le champ lui rend le focus ; il le reçoit à l'ouverture.
            TabIndex(0),
            FocusOnOpen,
            ChildOf(parts.content),
        ))
        .id();
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Red,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        MenuButton::ConfirmRename {
            old: name.to_owned(),
            dialog: parts.root,
            input,
        },
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

#[allow(clippy::too_many_arguments)]
fn on_activate(
    activate: On<Activate>,
    buttons: Query<&MenuButton>,
    inputs: Query<&EditableText>,
    saves: Res<Saves>,
    name_fonts: Res<NameFonts>,
    mut settings: ResMut<Settings>,
    launch: Res<LaunchLanguage>,
    mut focus: ResMut<InputFocus>,
    mut state: ResMut<MenuState>,
    mut next_game: ResMut<NextGame>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(activate.event_target()) else {
        return;
    };
    let palette = ui_kit::palette(settings.theme);
    let dir = saves.0.as_ref();
    match action {
        MenuButton::NewGame => {
            *next_game = NextGame::New;
            next.set(AppState::InGame);
        }
        MenuButton::Mods => next.set(AppState::Mods),
        MenuButton::Settings => next.set(AppState::Settings),
        MenuButton::Changelog => next.set(AppState::Changelog),
        MenuButton::Gallery => next.set(AppState::ShapeGallery),
        MenuButton::Quit => {
            exit.write(AppExit::Success);
        }
        MenuButton::Import => {
            let folder = dir.map_or_else(
                || t("port.menu.noSaveFolder"),
                |d| d.root().display().to_string(),
            );
            show_info(
                &mut commands,
                palette,
                t("mainMenu.importSavegame"),
                tf(
                    "port.mainMenu.importText",
                    &[("folder", &folder), ("extension", EXTENSION)],
                ),
            );
            // La liste est relue au retour du dialogue comme à chaque ouverture.
            state.dirty = true;
        }
        MenuButton::Language => {
            spawn_language_dialog(
                &mut commands,
                palette,
                &name_fonts,
                shown_language(&settings),
            );
        }
        MenuButton::PickLanguage { id, dialog } => {
            commands.entity(*dialog).try_despawn();
            let id = Some((*id).to_owned());
            if settings.language == id {
                return;
            }
            settings.language = id;
            // Comme dans les paramètres du portage : prise en compte au prochain
            // lancement (`restartRequired`).
            if settings.language != launch.0 {
                show_info(
                    &mut commands,
                    palette,
                    t("dialogs.restartRequired.title"),
                    t("dialogs.restartRequired.text"),
                );
            }
        }
        MenuButton::Continue(name) | MenuButton::Resume(name) => {
            let loaded = dir
                .ok_or_else(|| t("port.menu.noSaveFolder"))
                .and_then(|d| d.read(name).map_err(|e| e.to_string()))
                .and_then(|bytes| decode(&bytes).map_err(|e| e.to_string()));
            match loaded {
                Ok((_, world)) => {
                    *next_game = NextGame::Load {
                        name: name.clone(),
                        world: Box::new(world),
                    };
                    next.set(AppState::InGame);
                }
                Err(e) => show_info(
                    &mut commands,
                    palette,
                    t("dialogs.gameLoadFailure.title"),
                    format!("{}\n\n{e}", t("dialogs.gameLoadFailure.text")),
                ),
            }
        }
        MenuButton::Rename(name) => {
            spawn_rename_dialog(&mut commands, palette, name);
        }
        MenuButton::ConfirmRename { old, dialog, input } => {
            let Ok(editable) = inputs.get(*input) else {
                return;
            };
            let new = editable.value().to_string();
            let result = dir.map_or_else(
                || Err(RenameError::Io(t("port.menu.noSaveFolder"))),
                |d| rename_save(d, old, &new),
            );
            match result {
                Ok(()) => {
                    commands.entity(*dialog).try_despawn();
                    focus.clear();
                    state.dirty = true;
                }
                // Le JS n'active pas OK tant que le nom est invalide : le dialogue
                // reste ouvert.
                Err(RenameError::Invalid) => {}
                Err(RenameError::Exists) => show_info(
                    &mut commands,
                    palette,
                    t("dialogs.renameSavegame.title"),
                    tf("port.mainMenu.nameTaken", &[("name", new.trim())]),
                ),
                Err(RenameError::Io(e)) => show_info(
                    &mut commands,
                    palette,
                    t("dialogs.renameSavegame.title"),
                    tf("port.mainMenu.renameFailed", &[("error", &e)]),
                ),
            }
        }
        MenuButton::Export(name) => {
            let result = match (dir, export_dir()) {
                (Some(d), Some(target)) => export_save(d, name, &target),
                (None, _) => Err(t("port.menu.noSaveFolder")),
                (_, None) => Err(t("port.mainMenu.noExportFolder")),
            };
            let (title, body) = match result {
                Ok(path) => (
                    t("port.mainMenu.exportedTitle"),
                    tf(
                        "port.mainMenu.exportedText",
                        &[("path", &path.display().to_string())],
                    ),
                ),
                Err(e) => (
                    t("port.mainMenu.exportFailedTitle"),
                    tf("port.mainMenu.exportFailedText", &[("error", &e)]),
                ),
            };
            show_info(&mut commands, palette, title, body);
        }
        MenuButton::Delete(name) => {
            let level = saves_level(dir, name);
            let body = tf(
                "dialogs.confirmSavegameDelete.text",
                &[("savegameName", name), ("savegameLevel", &level)],
            );
            let parts = ui_kit::spawn_dialog(
                &mut commands,
                palette,
                DialogSpec::new(t("dialogs.confirmSavegameDelete.title"))
                    .text(body)
                    .closable(false),
            );
            commands.spawn((
                DialogClose(parts.root),
                ui_kit::dialog_button(ButtonStyle::Green, t("dialogs.buttons.cancel"), None),
                ui_kit::DialogKey(KeyCode::Escape),
                ChildOf(parts.buttons),
            ));
            commands.spawn((
                MenuButton::ConfirmDelete {
                    name: name.clone(),
                    dialog: parts.root,
                },
                ui_kit::dialog_button(ButtonStyle::Red, t("dialogs.buttons.delete"), None),
                ChildOf(parts.buttons),
            ));
        }
        MenuButton::ConfirmDelete { name, dialog } => {
            commands.entity(*dialog).try_despawn();
            if let Some(Err(e)) = dir.map(|d| d.delete(name)) {
                show_info(
                    &mut commands,
                    palette,
                    t("dialogs.savegameDeletionError.title"),
                    format!("{}\n\n{e}", t("dialogs.savegameDeletionError.text")),
                );
            }
            state.dirty = true;
        }
    }
}

/// Dialogue de langue (`showOptionChooser`) : grille de deux colonnes, langue courante
/// en bleu, chaque nom dans sa propre écriture. Plus serré que
/// [`ui_kit::spawn_choice_dialog`] pour que les 24 langues tiennent à l'écran.
fn spawn_language_dialog(
    commands: &mut Commands,
    palette: &Palette,
    name_fonts: &NameFonts,
    current: &str,
) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("settings.labels.language.title")),
    );
    let grid = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(4.0);
                n.column_gap = s.px(4.0);
            }),
            ChildOf(parts.content),
        ))
        .id();
    for language in LANGUAGES {
        let active = language.id == current;
        let (bg, fg) = if active {
            (colors::BLUE, Color::WHITE)
        } else {
            (palette.choice_bg, palette.text)
        };
        let label = commands.spawn(text(language.name, font::PLAIN, fg)).id();
        if let Some(handle) = name_fonts.get(language.font) {
            commands.entity(label).insert(TextFont {
                font: bevy::text::FontSource::List(vec![
                    bevy::text::FontSource::default(),
                    bevy::text::FontSource::Handle(handle),
                ]),
                font_size: bevy::text::FontSize::Px(font::PLAIN),
                ..default()
            });
        }
        commands
            .spawn((
                MenuButton::PickLanguage {
                    id: language.id,
                    dialog: parts.root,
                },
                Button,
                ActivateOnPress,
                Hovered::default(),
                HoverFade::default(),
                Node {
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::axes(s.px(8.0), s.px(6.0));
                    n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS * 0.6));
                }),
                BackgroundColor(bg),
                ChildOf(grid),
            ))
            .add_child(label);
    }
}

/// Polices des noms de langue en écriture non latine : sous-ensembles des polices Noto
/// réduits à ces noms (`fonts/README.md`), embarqués pour qu'ils s'affichent même sans
/// `cargo xtask import-assets --fonts`. Clé : la police complète de [`Language::font`].
///
/// [`Language::font`]: crate::i18n::Language::font
const NAME_FONTS: [(&str, &[u8]); 6] = [
    (
        "NotoSansSC-Regular.otf",
        include_bytes!("../fonts/NotoSansSC-Regular-names.otf"),
    ),
    (
        "NotoSansTC-Regular.otf",
        include_bytes!("../fonts/NotoSansTC-Regular-names.otf"),
    ),
    (
        "NotoSansJP-Regular.otf",
        include_bytes!("../fonts/NotoSansJP-Regular-names.otf"),
    ),
    (
        "NotoSansKR-Regular.otf",
        include_bytes!("../fonts/NotoSansKR-Regular-names.otf"),
    ),
    (
        "NotoSans-Regular.ttf",
        include_bytes!("../fonts/NotoSans-Regular-names.ttf"),
    ),
    (
        "NotoSansHebrew-Regular.ttf",
        include_bytes!("../fonts/NotoSansHebrew-Regular-names.ttf"),
    ),
];

/// Polices de [`NAME_FONTS`] chargées.
#[derive(Resource, Debug, Default)]
struct NameFonts(Vec<(&'static str, Handle<Font>)>);

impl NameFonts {
    fn get(&self, font: Option<&str>) -> Option<Handle<Font>> {
        let font = font?;
        self.0
            .iter()
            .find(|(file, _)| *file == font)
            .map(|(_, handle)| handle.clone())
    }
}

fn load_name_fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let loaded = NAME_FONTS
        .iter()
        .map(|&(file, bytes)| (file, fonts.add(Font::from_bytes(bytes.to_vec()))))
        .collect();
    commands.insert_resource(NameFonts(loaded));
}

/// Niveau d'une sauvegarde pour le dialogue de suppression (« ? » si illisible).
fn saves_level(dir: Option<&SaveDir>, name: &str) -> String {
    dir.into_iter()
        .flat_map(SaveDir::list)
        .find(|e| e.name == name)
        .and_then(|e| e.meta.ok())
        .map_or_else(|| "?".to_owned(), |m| m.level.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use shapez_save::{SaveMeta, encode};
    use shapez_sim::SimWorld;

    use super::*;

    fn temp_dir(tag: &str) -> SaveDir {
        let dir = std::env::temp_dir().join(format!("shapez-menu-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        SaveDir::new(dir)
    }

    fn write_game(dir: &SaveDir, name: &str) {
        let world = SimWorld::new_game(7);
        dir.write(name, &encode(&world, &SaveMeta::of(&world)).unwrap())
            .unwrap();
    }

    #[test]
    fn time_ago_follows_the_js_thresholds() {
        crate::i18n::tests::use_test_translations();
        assert_eq!(time_ago(1), t("global.time.oneSecondAgo"));
        assert_eq!(time_ago(42), tf("global.time.xSecondsAgo", &[("x", "42")]));
        assert_eq!(time_ago(60), t("global.time.oneMinuteAgo"));
        assert_eq!(
            time_ago(3 * 3600 + 59),
            tf("global.time.xHoursAgo", &[("x", "3")])
        );
        assert_eq!(
            time_ago(17 * 86400),
            tf("global.time.xDaysAgo", &[("x", "17")])
        );
    }

    #[test]
    fn names_follow_the_js_rule() {
        assert!(valid_name("claude test"));
        assert!(valid_name("partie-1_b"));
        assert!(!valid_name(""));
        assert!(!valid_name("   "));
        assert!(!valid_name("a/b"));
        assert!(!valid_name("élan"));
        assert!(!valid_name("123456789012345678901"));
    }

    #[test]
    fn rename_moves_the_file_and_keeps_it_readable() {
        let dir = temp_dir("rename");
        write_game(&dir, "partie-1");
        write_game(&dir, "autre");
        assert_eq!(
            rename_save(&dir, "partie-1", "autre"),
            Err(RenameError::Exists)
        );
        assert_eq!(
            rename_save(&dir, "partie-1", "a/b"),
            Err(RenameError::Invalid)
        );
        assert_eq!(rename_save(&dir, "partie-1", " ma base "), Ok(()));
        let names: Vec<_> = dir.list().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"ma base".to_owned()));
        assert!(!names.contains(&"partie-1".to_owned()));
        assert!(decode(&dir.read("ma base").unwrap()).is_ok());
        assert_eq!(rename_save(&dir, "ma base", "ma base"), Ok(()));
        let _ = fs::remove_dir_all(dir.root());
    }

    #[test]
    fn export_never_overwrites() {
        let dir = temp_dir("export-src");
        let target = temp_dir("export-dst");
        write_game(&dir, "base");
        let first = export_save(&dir, "base", target.root()).unwrap();
        let second = export_save(&dir, "base", target.root()).unwrap();
        assert_eq!(first.file_name().unwrap(), "base.shapezsave");
        assert_eq!(second.file_name().unwrap(), "base (2).shapezsave");
        assert_eq!(fs::read(&first).unwrap(), dir.read("base").unwrap());
        let _ = fs::remove_dir_all(dir.root());
        let _ = fs::remove_dir_all(target.root());
    }

    #[test]
    fn inverting_keeps_alpha() {
        let image = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[10, 20, 30, 40],
            TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        let out = invert_image(&image).unwrap();
        assert_eq!(out.data.unwrap(), vec![245, 235, 225, 40]);
    }
}
