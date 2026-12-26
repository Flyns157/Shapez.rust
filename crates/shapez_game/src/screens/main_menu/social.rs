//! Badges vers le GitHub du portage et les communautés de shapez (`.socialLinks`) : en haut
//! à gauche, ou dans le pied de page quand la fenêtre est étroite.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
    window::PrimaryWindow,
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    ui_kit::{colors, font, text},
};

use super::MenuButton;

/// Un badge : nom affiché au survol, page ouverte, et logo.
#[derive(Debug)]
struct Badge {
    label: &'static str,
    url: &'static str,
    icon: &'static str,
    /// Largeur du logo dans le badge (`background-size`).
    size: f32,
    /// Position du logo (`background-position`), de 0 à 1.
    position: Vec2,
}

/// Dans l'ordre de l'original.
const BADGES: [Badge; 3] = [
    Badge {
        label: "GitHub",
        url: env!("CARGO_PKG_REPOSITORY"),
        icon: "ui/main_menu/github.png",
        size: 0.66,
        position: Vec2::new(0.54, 0.5),
    },
    Badge {
        label: "Discord",
        url: "https://discord.gg/HN7EVzV",
        icon: "ui/main_menu/discord.png",
        size: 0.66,
        position: Vec2::new(0.5, 0.53),
    },
    Badge {
        label: "Reddit",
        url: "https://www.reddit.com/r/shapezio",
        icon: "ui/main_menu/reddit.png",
        size: 0.65,
        position: Vec2::new(0.5, 0.5),
    },
];

/// Diamètre d'un badge, en pixels CSS.
const DIAMETER: f32 = 35.0;
/// En dessous de ces proportions, les badges passent dans le pied de page
/// (`@media (max-aspect-ratio: 1460/1000)`).
const NARROW_ASPECT: f32 = 1.46;

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (place_badges, show_labels).run_if(in_state(AppState::MainMenu)),
    );
}

/// Rangée de badges, affichée seulement si la fenêtre est étroite, ou seulement si elle
/// ne l'est pas.
#[derive(Component, Debug)]
struct BadgeRow {
    narrow: bool,
}

/// Nom sous un badge, visible au survol.
#[derive(Component, Debug)]
struct BadgeLabel;

/// Badges du coin supérieur gauche, avec leur nom au survol.
pub(super) fn spawn_corner(
    commands: &mut Commands,
    assets: &AssetServer,
    dark: bool,
    root: Entity,
) {
    let row = commands
        .spawn((
            BadgeRow { narrow: false },
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.top = s.px(25.0);
                n.left = s.px(25.0);
                n.column_gap = s.px(9.0);
            }),
            ZIndex(20),
            ChildOf(root),
        ))
        .id();
    let color = if dark { Color::WHITE } else { colors::THEME };
    for badge in &BADGES {
        let button = spawn_badge(commands, assets, badge, row);
        commands.spawn((
            BadgeLabel,
            text(badge.label.to_uppercase(), font::SMALL, color),
            TextLayout::no_wrap(),
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(button),
        ));
    }
}

/// Badges du pied de page, sans nom.
pub(super) fn spawn_footer(commands: &mut Commands, assets: &AssetServer, footer: Entity) {
    let row = commands
        .spawn((
            BadgeRow { narrow: true },
            Node::default(),
            ScaledNode::new(|n, s| n.column_gap = s.px(9.0)),
            ChildOf(footer),
        ))
        .id();
    for badge in &BADGES {
        spawn_badge(commands, assets, badge, row);
    }
}

fn spawn_badge(
    commands: &mut Commands,
    assets: &AssetServer,
    badge: &'static Badge,
    row: Entity,
) -> Entity {
    commands
        .spawn((
            MenuButton::Link(badge.url),
            Button,
            ActivateOnPress,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(DIAMETER);
                n.row_gap = s.px(3.0);
            }),
            ChildOf(row),
            children![(
                Pickable::IGNORE,
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(DIAMETER);
                    n.height = s.px(DIAMETER);
                    n.border_radius = BorderRadius::all(s.px(DIAMETER / 2.0));
                }),
                BackgroundColor(Color::WHITE.with_alpha(0.9)),
                BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.1), px(0), px(2), px(0), px(3)),
                children![(
                    ImageNode::new(assets.load(badge.icon)),
                    Pickable::IGNORE,
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        let corner = badge.position * (DIAMETER * (1.0 - badge.size));
                        n.left = s.px(corner.x);
                        n.top = s.px(corner.y);
                        n.width = s.px(DIAMETER * badge.size);
                        n.height = s.px(DIAMETER * badge.size);
                    }),
                )],
            )],
        ))
        .id()
}

fn is_narrow(width: f32, height: f32) -> bool {
    width <= height * NARROW_ASPECT
}

fn place_badges(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut rows: Query<(&BadgeRow, &mut Node)>,
) {
    let Some(window) = window else {
        return;
    };
    let narrow = is_narrow(window.width(), window.height());
    for (row, mut node) in &mut rows {
        let display = if row.narrow == narrow {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn show_labels(
    badges: Query<(&Hovered, &Children), Changed<Hovered>>,
    mut labels: Query<&mut Visibility, With<BadgeLabel>>,
) {
    for (hovered, children) in &badges {
        for &child in children {
            if let Ok(mut visibility) = labels.get_mut(child) {
                *visibility = if hovered.get() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_badge_opens_this_project() {
        assert_eq!(BADGES[0].url, "https://github.com/Flyns157/Shapez.rust");
    }

    #[test]
    fn badges_move_to_the_footer_in_narrow_windows() {
        assert!(!is_narrow(1920.0, 1080.0));
        assert!(is_narrow(1460.0, 1000.0));
        assert!(is_narrow(1000.0, 900.0));
    }
}
