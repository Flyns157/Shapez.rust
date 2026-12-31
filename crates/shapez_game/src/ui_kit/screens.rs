//! Écrans plein écran : fond, en-tête « ← TITRE », panneau, onglets latéraux et lignes
//! de réglage.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button, ControlOrientation, Scrollbar, ScrollbarThumb},
};

use crate::hud::hud_scale::ScaledNode;

use super::{HoverFade, Palette, RADIUS, colors, font, text, upper};

/// Fond plein d'un écran (options, contrôles, à propos…). `z` : au-dessus du HUD
/// quand l'écran s'ouvre par-dessus la partie.
pub fn screen_root(palette: &Palette) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::new(s.px(15.0), s.px(15.0), s.px(10.0), s.px(15.0));
            n.row_gap = s.px(10.0);
        }),
        BackgroundColor(palette.page_bg),
        GlobalZIndex(500),
    )
}

/// Bouton « ← » des en-têtes d'écran (`.backButton`). Le marqueur de l'appelant
/// porte l'action.
pub fn back_button() -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 1.0,
            hover: 0.7,
        },
        BackArrow,
        Node::default(),
        ScaledNode::new(|n, s| {
            n.width = s.px(16.0);
            n.height = s.px(16.0);
            n.margin = UiRect::right(s.px(10.0));
        }),
    )
}

#[derive(Component, Debug)]
#[component(on_add = back_arrow_on_add)]
struct BackArrow;

fn back_arrow_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let image = world
        .resource::<AssetServer>()
        .load("ui/icons/state_back_button.png");
    world
        .commands()
        .entity(ctx.entity)
        .insert((ImageNode::new(image), super::OledLighten));
}

/// Titre d'écran en capitales (« OPTIONS », « CONTRÔLES »), à côté du [`back_button`].
pub fn screen_title(title: impl AsRef<str>, palette: &Palette) -> impl Bundle {
    text(upper(title), font::SUPER_HEADING, palette.heading)
}

/// Rangée d'en-tête : y placer `back_button`, `screen_title` et, à droite, des
/// boutons (« OUVRIR LE DOSSIER DES MODS »).
pub fn screen_header() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| n.min_height = s.px(30.0)),
    )
}

/// Côté gauche ou droit d'un en-tête : les deux côtés se partagent la largeur à parts
/// égales, ce qui centre ce qui est posé entre eux.
pub fn header_side(justify_content: JustifyContent) -> Node {
    Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        align_items: AlignItems::Center,
        justify_content,
        ..default()
    }
}

/// Grand panneau arrondi qui occupe le reste de l'écran.
pub fn screen_panel(palette: &Palette) -> impl Bundle {
    (
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::all(s.px(5.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(palette.panel_bg),
        Outline::new(px(1), px(0), palette.outline),
    )
}

/// Onglet de la barre latérale des options (`.category`) ; `active` en bleu.
pub fn side_tab(label: impl AsRef<str>, active: bool, palette: &Palette) -> impl Bundle {
    let (bg, fg) = if active {
        (colors::BLUE, Color::WHITE)
    } else {
        (palette.row_bg, palette.text)
    };
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(5.0), s.px(2.5));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(bg),
        children![text(upper(label), font::TEXT * 0.85, fg)],
    )
}

/// Ligne de réglage (`.setting`) : titre en capitales, description en dessous, contrôle
/// à droite. Renvoie la ligne ; le contrôle s'ajoute dans l'entité [`SettingControl`]
/// enfant.
pub fn spawn_setting_row(
    parent: &mut ChildSpawnerCommands,
    palette: &Palette,
    title: impl AsRef<str>,
    description: impl Into<String>,
) -> Entity {
    let mut control = Entity::PLACEHOLDER;
    let row = parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(5.0), s.px(5.0));
                n.row_gap = s.px(3.0);
                n.border_radius = BorderRadius::all(s.px(3.0));
            }),
            BackgroundColor(palette.row_bg),
        ))
        .with_children(|row| {
            row.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|top| {
                top.spawn(text(upper(title), font::HEADING * 0.75, palette.heading));
                control = top
                    .spawn((
                        SettingControl,
                        Node {
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        ScaledNode::new(|n, s| n.column_gap = s.px(3.0)),
                    ))
                    .id();
            });
            row.spawn(text(description, font::SMALL, palette.text_dim));
        })
        .id();
    let _ = row;
    control
}

/// Emplacement du contrôle d'une ligne de réglage.
#[derive(Component, Debug)]
pub struct SettingControl;

/// Bouton blanc d'une liste de choix (`.value.enum`) : valeur courante et chevron.
pub fn enum_button(value: impl Into<String>, palette: &Palette) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.min_width = s.px(100.0);
            n.padding = UiRect::axes(s.px(6.0), s.px(2.5));
            n.column_gap = s.px(5.0);
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(palette.panel_bg),
        children![
            (
                text(value, font::PLAIN, palette.text),
                Node {
                    flex_grow: 1.0,
                    justify_content: JustifyContent::Center,
                    ..default()
                }
            ),
            (
                EnumChevron,
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(7.0);
                    n.height = s.px(7.0);
                })
            ),
        ],
    )
}

#[derive(Component, Debug)]
#[component(on_add = enum_chevron_on_add)]
struct EnumChevron;

fn enum_chevron_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let image = world
        .resource::<AssetServer>()
        .load("ui/icons/enum_selector.png");
    world
        .commands()
        .entity(ctx.entity)
        .insert((ImageNode::new(image), super::OledLighten));
}

/// Barre de défilement fine à droite de la liste `target` (celle du navigateur dans
/// l'original), à placer à côté d'elle dans le même parent.
pub fn list_scrollbar(target: Entity, palette: &Palette) -> impl Bundle {
    (
        Scrollbar {
            target,
            orientation: ControlOrientation::Vertical,
            min_thumb_length: 20.0,
        },
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            top: px(0),
            bottom: px(0),
            ..default()
        },
        ScaledNode::new(|n, s| n.width = s.px(4.0)),
        BackgroundColor(palette.row_bg),
        children![(
            ScrollbarThumb {
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
            BackgroundColor(palette.toggle_off),
        )],
    )
}
