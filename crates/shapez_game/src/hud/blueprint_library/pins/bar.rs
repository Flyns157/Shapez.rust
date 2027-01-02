//! Plans épinglés dans la barre des bâtiments : une page qui prend la place des bâtiments, ou
//! une petite grille au-dessus d'une case ajoutée au bout de la barre.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
};
use shapez_save::blueprints::library::MAX_PINS;

use crate::{
    hud::{blueprint_library::LibraryIcon, hud_scale::ScaledNode},
    i18n::t,
    persistence::settings::{BlueprintAccess, Settings},
    ui_kit::{DarkThemeInvert, RADIUS, font, text},
};

use super::{Fill, PinsHolder, PinsToggle, spawn_tile};

/// Côté d'une case de la page, celui des cases de bâtiments.
const PAGE_TILE: f32 = 40.0;
/// Côté d'une case de la grille, et marge autour d'elles.
const GRID_TILE: f32 = 40.0;
const GRID_PADDING: f32 = 4.0;

/// Case ajoutée à la barre, visible avec la page ou la grille.
#[derive(Component, Debug)]
pub(super) struct ToolbarSlot;

/// Page des plans, à placer dans la barre à côté des rangées de bâtiments.
pub fn page() -> impl Bundle {
    (
        PinsHolder(BlueprintAccess::Pages),
        Node {
            display: Display::None,
            align_items: AlignItems::Center,
            ..default()
        },
        // Le fond de la page prend la souris entre les cases.
        Hovered::default(),
        ScaledNode::new(|n, s| {
            n.column_gap = s.px(2.0);
            n.padding = UiRect::all(s.px(2.0));
            n.border_radius = BorderRadius::all(s.px(6.0));
        }),
        BackgroundColor(Color::NONE),
    )
}

/// Case à ajouter au bout de la rangée principale, avec sa grille au-dessus.
pub fn toolbar_slot(icon: Option<&LibraryIcon>) -> impl Bundle {
    (
        ToolbarSlot,
        Node {
            display: Display::None,
            ..default()
        },
        children![
            (
                toggle_button(),
                children![(
                    // Gris, comme les bâtiments à côté.
                    ImageNode::new(icon.map(|icon| icon.0.clone()).unwrap_or_default())
                        .with_color(Color::WHITE.with_alpha(0.6)),
                    DarkThemeInvert,
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.width = s.px(PAGE_TILE * 0.6);
                        n.height = s.px(PAGE_TILE * 0.6);
                    }),
                )],
            ),
            (
                PinsHolder(BlueprintAccess::Menu),
                Hovered::default(),
                Node {
                    display: Display::None,
                    position_type: PositionType::Absolute,
                    flex_wrap: FlexWrap::Wrap,
                    right: px(0),
                    bottom: percent(100),
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(3.0 * GRID_TILE + 2.0 * GRID_PADDING);
                    n.padding = UiRect::all(s.px(GRID_PADDING));
                    n.margin = UiRect::bottom(s.px(6.0));
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                BackgroundColor(Color::NONE),
            ),
        ],
    )
}

/// Bouton de la taille d'une case de bâtiment, qui ouvre ou ferme les plans.
fn toggle_button() -> impl Bundle {
    (
        PinsToggle,
        Button,
        ActivateOnPress,
        Hovered::default(),
        Node {
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.min_width = s.px(PAGE_TILE);
            n.height = s.px(PAGE_TILE);
            n.border_radius = BorderRadius::all(s.px(5.4));
        }),
        BackgroundColor(Color::NONE),
    )
}

/// Les neuf emplacements, puis le bouton qui ramène les bâtiments.
pub(super) fn fill_page(commands: &mut Commands, assets: &AssetServer, fill: Fill) {
    commands
        .entity(fill.holder)
        .insert(BackgroundColor(fill.palette.dialog_bg.with_alpha(0.95)));
    for pin in 0..MAX_PINS {
        spawn_tile(commands, fill, pin, PAGE_TILE);
    }
    commands.spawn((
        Node::default(),
        ScaledNode::new(|n, s| {
            n.width = s.px(1.0);
            n.height = s.px(PAGE_TILE * 0.7);
            n.margin = UiRect::horizontal(s.px(2.0));
        }),
        BackgroundColor(fill.palette.text_dim.with_alpha(0.5)),
        ChildOf(fill.holder),
    ));
    commands.spawn((
        toggle_button(),
        children![
            (
                ImageNode::new(assets.load("ui/building_icons/belt.png")),
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(20.0);
                    n.height = s.px(20.0);
                }),
            ),
            (
                text(
                    t("port.blueprintLibrary.backToBuildings"),
                    font::SMALL * 0.75,
                    fill.palette.text,
                ),
                TextLayout::no_wrap(),
                Node::default(),
                ScaledNode::new(|n, s| n.margin = UiRect::horizontal(s.px(4.0))),
            ),
        ],
        ChildOf(fill.holder),
    ));
}

/// Les neuf emplacements, trois par ligne.
pub(super) fn fill_grid(commands: &mut Commands, fill: Fill) {
    commands
        .entity(fill.holder)
        .insert(BackgroundColor(fill.palette.dialog_bg.with_alpha(0.95)));
    for pin in 0..MAX_PINS {
        spawn_tile(commands, fill, pin, GRID_TILE);
    }
}

/// La case de la barre suit le réglage.
pub(super) fn show_toolbar_slot(
    settings: Res<Settings>,
    mut slots: Query<&mut Node, With<ToolbarSlot>>,
) {
    let access = settings.pins_access();
    let shown = matches!(access, BlueprintAccess::Pages | BlueprintAccess::Menu);
    for mut node in &mut slots {
        super::show(&mut node, shown);
    }
}
