//! Construction de l'écran : fond, vignette, badges et boutons des coins, logo, panneau
//! central et pied de page.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{t, tf},
    persistence::settings::Settings,
    theme::ThemeId,
    ui_kit::{HoverFade, colors, font, text},
};

use super::{
    FLAG_BG, LanguageFlag, MainPanel, MenuButton, MenuLogo,
    background::{BackgroundVideo, BrowserBlend},
    flag_path, menu_bg, shown_language, social,
};

/// Bouton rond blanc du coin supérieur droit (`.settingsButton`, `.exitAppButton`).
pub(super) fn round_button(action: MenuButton, icon: Handle<Image>, icon_size: f32) -> impl Bundle {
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
pub(super) fn footer_link(action: MenuButton, label: String, dark: bool) -> impl Bundle {
    // `opacity: 0.6` en clair : mélangée en linéaire, elle paraîtrait plus pâle.
    let color = if dark {
        Color::WHITE.with_alpha(0.6)
    } else {
        Color::BLACK.with_alpha(0.86)
    };
    (
        action,
        Button,
        ActivateOnPress,
        Hovered::default(),
        Node::default(),
        ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(2.0))),
        children![text(label, font::SMALL, color)],
    )
}

pub(super) fn spawn_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    settings: Res<Settings>,
    logo: Option<Res<MenuLogo>>,
    mut video: BackgroundVideo,
) {
    let dark = settings.theme.is_dark();
    let background = menu_bg(settings.theme);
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
            BackgroundColor(background),
        ))
        .id();
    // En OLED, ni vidéo ni vignette : le fond reste éteint.
    if settings.theme != ThemeId::Oled {
        video.spawn(&mut commands, root, background);
        spawn_vignette(&mut commands, &assets, background, root);
    }
    social::spawn_corner(&mut commands, &assets, dark, root);
    spawn_corner_buttons(&mut commands, &assets, &settings, root);
    spawn_logo(&mut commands, logo.as_deref(), root);
    spawn_center(&mut commands, root);
    spawn_footer(&mut commands, &assets, dark, root);
}

/// Vignette forte, rognée à la taille de l'écran.
fn spawn_vignette(commands: &mut Commands, assets: &AssetServer, background: Color, root: Entity) {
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
            BrowserBlend(background),
            ImageNode::new(assets.load("ui/vignette-strong.png"))
                .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            crate::render::vignette::CoverImage(crate::render::vignette::STRONG_ASPECT),
        )],
    ));
}

/// Boutons ronds du coin supérieur droit : langue, paramètres, quitter.
fn spawn_corner_buttons(
    commands: &mut Commands,
    assets: &AssetServer,
    settings: &Settings,
    root: Entity,
) {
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
            ImageNode::new(assets.load(flag_path(shown_language(settings)))),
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
}

/// Taille du logo, en pixels CSS : celui de l'original fait 180 / 3 de haut.
const LOGO_SIZE: Vec2 = Vec2::new(2134.0 / 6.0, 360.0 / 6.0);

/// Place des badges et des boutons des coins, que le logo n'empiète pas.
const CORNER_WIDTH: f32 = 160.0;

/// Logo et nom du jeu, en haut au centre.
fn spawn_logo(commands: &mut Commands, logo: Option<&MenuLogo>, root: Entity) {
    let Some(logo) = logo else {
        return;
    };
    // `grid-template-rows: 95px 1fr 100px`, et `left: -8px`.
    commands.spawn((
        Pickable::IGNORE,
        Node {
            width: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.height = s.px(95.0);
            n.padding = UiRect::horizontal(s.px(CORNER_WIDTH));
            n.left = s.px(-8.0);
        }),
        ZIndex(20),
        ChildOf(root),
        children![(
            ImageNode::new(logo.0.clone()),
            Pickable::IGNORE,
            Node {
                // Plus long que « shapez » : rétréci si la fenêtre est étroite.
                max_width: percent(100),
                aspect_ratio: Some(LOGO_SIZE.x / LOGO_SIZE.y),
                ..default()
            },
            ScaledNode::new(|n, s| n.width = s.px(LOGO_SIZE.x)),
        )],
    ));
}

/// Panneau central, rempli par [`refresh_saves`](super::save_list::refresh_saves), et
/// l'avertissement des assets manquants.
fn spawn_center(commands: &mut Commands, root: Entity) {
    let missing = crate::missing_assets();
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
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(10.0);
                // Rangée du pied de page (100px) et `margin-top` de `.mainWrapper`.
                n.margin.top = s.px(15.0);
                n.margin.bottom = s.px(100.0);
            }),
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
}

/// Pied de page : badges (fenêtre étroite), historique et galerie à gauche, mention non officielle à droite.
fn spawn_footer(commands: &mut Commands, assets: &AssetServer, dark: bool, root: Entity) {
    let left = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.left = s.px(20.0);
                n.bottom = s.px(15.0);
                n.column_gap = s.px(30.0);
            }),
            ZIndex(20),
            ChildOf(root),
        ))
        .id();
    social::spawn_footer(commands, assets, left);
    // Historique et galerie des formes.
    commands.spawn((
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| n.column_gap = s.px(15.0)),
        ChildOf(left),
        children![
            footer_link(MenuButton::Changelog, t("mainMenu.changelog"), dark),
            footer_link(MenuButton::Gallery, t("port.menu.shapes"), dark),
        ],
    ));

    // En bas à droite : mention discrète que le jeu n'est pas officiel.
    let notice = if dark { Color::WHITE } else { Color::BLACK };
    commands.spawn((
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.right = s.px(20.0);
            n.bottom = s.px(17.0);
        }),
        ZIndex(20),
        ChildOf(root),
        children![text(
            t("port.mainMenu.unofficial"),
            font::SMALL,
            notice.with_alpha(0.35),
        )],
    ));
}
