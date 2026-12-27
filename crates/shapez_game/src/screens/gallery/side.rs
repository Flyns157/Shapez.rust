//! Panneau de droite du visualiseur : le guide des codes courts (`.infoBox` de
//! l'original) et les formes découvertes dans toutes les parties.
//!
//! Les formes découvertes peuvent être des milliers. Elles sont donc masquées par défaut,
//! lues en tâche de fond à l'ouverture de leur onglet, puis montrées par pages de
//! [`PAGE_SIZE`] : seules les images de la page affichée existent.

use std::sync::{Arc, Mutex};

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    tasks::IoTaskPool,
    ui_widgets::{ActivateOnPress, Button, ScrollArea},
};
use shapez_core::{Color as ShapeColor, ShapeDef, SubShape};
use shapez_save::{
    discovered::{Discoveries, discover_all},
    storage::SaveDir,
};

use super::{ViewerButton, code, shape_theme};
use crate::{
    hud::hud_scale::ScaledNode,
    i18n::{t, tf},
    persistence::settings::Settings,
    render::shape_textures::shape_image,
    ui_kit::{self, ButtonStyle, HoverFade, Palette, RADIUS, font, styled_button},
};

/// Formes découvertes par page.
pub const PAGE_SIZE: usize = 60;
/// Côté des images de la grille, en pixels.
const THUMBNAIL_SIZE: u32 = 128;

/// Exemples de l'original : code et clé de leur description.
const EXAMPLES: [(&str, &str); 5] = [
    ("CwCwCwCw", "whiteCircle"),
    ("----RuRu", "halfRectangle"),
    ("CgScScCg", "circlesAndStars"),
    ("RpRpRpRp:CwCwCwCw", "layering"),
    ("RuCw--Cw:----Ru--", "logo"),
];

/// Onglets du panneau.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Guide,
    Discovered,
}

/// Lecture des sauvegardes.
#[derive(Debug, Default)]
enum Loading {
    /// Pas encore demandée.
    #[default]
    Idle,
    Running(Arc<Mutex<Option<Discoveries>>>),
    Done(Discoveries),
}

/// État du panneau, reconstruit à chaque changement.
#[derive(Resource, Debug, Default)]
pub struct Side {
    tab: Tab,
    /// Page affichée des formes découvertes, à partir de 0.
    pub page: usize,
    loading: Loading,
}

impl Side {
    /// Ouvre un onglet. Le premier passage aux formes découvertes lance la lecture de
    /// toutes les sauvegardes de `dir`.
    pub fn open(&mut self, tab: Tab, dir: Option<&SaveDir>) {
        self.tab = tab;
        if tab == Tab::Guide || !matches!(self.loading, Loading::Idle) {
            return;
        }
        let Some(dir) = dir.cloned() else {
            self.loading = Loading::Done(Discoveries::default());
            return;
        };
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        IoTaskPool::get()
            .spawn(async move {
                let found = discover_all(&dir);
                if let Ok(mut out) = out.lock() {
                    *out = Some(found);
                }
            })
            .detach();
        self.loading = Loading::Running(slot);
    }
}

/// Relève les formes découvertes une fois les sauvegardes lues.
pub fn receive(mut side: ResMut<Side>) {
    let Loading::Running(slot) = &side.loading else {
        return;
    };
    let found = slot.lock().ok().and_then(|mut slot| slot.take());
    if let Some(found) = found {
        side.loading = Loading::Done(found);
    }
}

/// Contenu du panneau, sous l'en-tête de l'écran.
#[derive(Component, Debug)]
pub struct SidePanel;

pub fn spawn_panel(parent: &mut ChildSpawnerCommands, palette: &Palette) {
    parent.spawn((
        SidePanel,
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            min_height: px(0),
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::all(s.px(10.0));
            n.row_gap = s.px(8.0);
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(palette.panel_bg),
    ));
}

/// Reconstruit le panneau quand l'onglet, la page ou la lecture change.
pub fn refresh(
    side: Res<Side>,
    settings: Res<Settings>,
    panel: Single<(Entity, Ref<SidePanel>)>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let (entity, panel) = panel.into_inner();
    if !side.is_changed() && !panel.is_added() {
        return;
    }
    let palette = ui_kit::palette(settings.theme);
    commands
        .entity(entity)
        .despawn_children()
        .with_children(|panel| {
            spawn_tabs(panel, side.tab, palette);
            match (side.tab, &side.loading) {
                (Tab::Guide, _) => spawn_guide(panel, palette),
                (Tab::Discovered, Loading::Done(found)) => {
                    let thumbnail = |def: &ShapeDef| {
                        images.add(shape_image(
                            def,
                            THUMBNAIL_SIZE,
                            shape_theme(settings.theme),
                        ))
                    };
                    spawn_discovered(panel, palette, found, side.page, thumbnail);
                }
                (Tab::Discovered, _) => {
                    panel.spawn(ui_kit::text(
                        t("port.viewer.discovered.loading"),
                        font::PLAIN,
                        palette.text,
                    ));
                }
            }
        });
}

fn spawn_tabs(panel: &mut ChildSpawnerCommands, active: Tab, palette: &Palette) {
    panel
        .spawn((
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(5.0)),
        ))
        .with_children(|tabs| {
            for (tab, key) in [
                (Tab::Guide, "port.viewer.guide.tab"),
                (Tab::Discovered, "port.viewer.discovered.tab"),
            ] {
                tabs.spawn((
                    ViewerButton::Tab(tab),
                    ui_kit::side_tab(t(key), tab == active, palette),
                ));
            }
        });
}

/// Zone défilante avec sa barre, qui remplit le reste du panneau.
fn spawn_scroll_area(
    panel: &mut ChildSpawnerCommands,
    palette: &Palette,
    content: impl FnOnce(&mut ChildSpawnerCommands),
) {
    panel
        .spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        })
        .with_children(|area| {
            let list = area
                .spawn((
                    ScrollArea,
                    ScrollPosition::default(),
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.row_gap = s.px(6.0);
                        n.padding = UiRect::right(s.px(10.0));
                    }),
                ))
                .with_children(content)
                .id();
            area.spawn(ui_kit::list_scrollbar(list, palette));
        });
}

// ---------------------------------------------------------------------------
// Guide

fn spawn_guide(panel: &mut ChildSpawnerCommands, palette: &Palette) {
    spawn_scroll_area(panel, palette, |list| {
        for key in ["about", "quadrants", "layers"] {
            list.spawn(ui_kit::code_text(
                t(&format!("port.viewer.guide.{key}")),
                font::PLAIN,
                palette.text,
            ));
        }
        list.spawn((
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(20.0)),
        ))
        .with_children(|columns| {
            spawn_code_column(columns, palette, "port.viewer.guide.shapeCodes", |rows| {
                for sub in [
                    SubShape::Circle,
                    SubShape::Rect,
                    SubShape::Windmill,
                    SubShape::Star,
                ] {
                    spawn_code_row(
                        rows,
                        palette,
                        sub.shortcode(),
                        None,
                        code::sub_shape_name(sub),
                    );
                }
            });
            spawn_code_column(columns, palette, "port.viewer.guide.colorCodes", |rows| {
                for color in ShapeColor::ALL {
                    let [r, g, b] = color.rgb();
                    spawn_code_row(
                        rows,
                        palette,
                        color.shortcode(),
                        Some(Color::srgb_u8(r, g, b)),
                        t(&format!("ingame.colors.{}", color.js_name())),
                    );
                }
            });
        });
        list.spawn(ui_kit::text(
            ui_kit::upper(t("port.viewer.guide.examples")),
            font::TEXT,
            palette.heading,
        ));
        for (key, name) in EXAMPLES {
            let label = t(&format!("port.viewer.examples.{name}"));
            let button = (
                ViewerButton::View(ShapeDef::from_const_key(key)),
                styled_button(ButtonStyle::Blue, t("port.viewer.view"), font::SMALL),
            );
            spawn_example(list, palette, key, label, button);
        }
        spawn_example(
            list,
            palette,
            "",
            t("port.viewer.examples.random"),
            (
                ViewerButton::Random,
                styled_button(ButtonStyle::Blue, t("port.viewer.randomize"), font::SMALL),
            ),
        );
    });
}

fn spawn_code_column(
    columns: &mut ChildSpawnerCommands,
    palette: &Palette,
    title: &str,
    rows: impl FnOnce(&mut ChildSpawnerCommands),
) {
    columns
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: px(0),
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(2.0)),
        ))
        .with_children(|column| {
            column.spawn(ui_kit::text(
                ui_kit::upper(t(title)),
                font::TEXT,
                palette.heading,
            ));
            rows(column);
        });
}

/// « `r` ● Rouge » : la lettre, la pastille d'une couleur, puis le nom.
fn spawn_code_row(
    rows: &mut ChildSpawnerCommands,
    palette: &Palette,
    letter: char,
    dot: Option<Color>,
    name: String,
) {
    rows.spawn((
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| n.column_gap = s.px(6.0)),
    ))
    .with_children(|row| {
        row.spawn((
            Node {
                justify_content: JustifyContent::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(18.0);
                n.border_radius = BorderRadius::all(s.px(2.0));
            }),
            BackgroundColor(palette.row_bg),
            children![ui_kit::text(letter, font::PLAIN, palette.heading)],
        ));
        if let Some(color) = dot {
            row.spawn((
                Node {
                    border: UiRect::all(px(1)),
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(10.0);
                    n.height = s.px(10.0);
                    n.border_radius = BorderRadius::all(s.px(5.0));
                }),
                BackgroundColor(color),
                BorderColor::all(Color::srgb_u8(0x33, 0x35, 0x38)),
            ));
        }
        row.spawn(ui_kit::text(name, font::PLAIN, palette.text));
    });
}

/// Ligne d'exemple : code, description et bouton à droite.
fn spawn_example(
    list: &mut ChildSpawnerCommands,
    palette: &Palette,
    key: &str,
    label: String,
    button: impl Bundle,
) {
    list.spawn((
        Node {
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(6.0), s.px(3.0));
            n.column_gap = s.px(10.0);
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(palette.row_bg),
    ))
    .with_children(|row| {
        if !key.is_empty() {
            row.spawn(ui_kit::code_text(key, font::PLAIN, palette.heading));
        }
        row.spawn((
            ui_kit::text(label, font::PLAIN, palette.text),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));
        row.spawn(button);
    });
}

// ---------------------------------------------------------------------------
// Formes découvertes

/// Nombre de pages pour `count` formes ; toujours au moins une.
fn page_count(count: usize) -> usize {
    count.div_ceil(PAGE_SIZE).max(1)
}

/// Résumé au-dessus de la grille : nombre de formes et de parties lues.
fn summary(found: &Discoveries) -> String {
    let mut text = if found.shapes.is_empty() {
        t("port.viewer.discovered.none")
    } else {
        tf(
            "port.viewer.discovered.summary",
            &[
                ("shapes", &found.shapes.len().to_string()),
                ("saves", &found.saves.to_string()),
            ],
        )
    };
    if found.unreadable > 0 {
        text.push(' ');
        text.push_str(&tf(
            "port.viewer.discovered.unreadable",
            &[("count", &found.unreadable.to_string())],
        ));
    }
    text
}

fn spawn_discovered(
    panel: &mut ChildSpawnerCommands,
    palette: &Palette,
    found: &Discoveries,
    page: usize,
    mut thumbnail: impl FnMut(&ShapeDef) -> Handle<Image>,
) {
    panel.spawn(ui_kit::text(summary(found), font::PLAIN, palette.text));
    let pages = page_count(found.shapes.len());
    let page = page.min(pages - 1);
    let Some(shapes) = found.shapes.chunks(PAGE_SIZE).nth(page) else {
        return;
    };
    spawn_scroll_area(panel, palette, |list| {
        list.spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(6.0);
                n.row_gap = s.px(6.0);
            }),
        ))
        .with_children(|grid| {
            for def in shapes {
                grid.spawn((
                    ViewerButton::View(*def),
                    Button,
                    ActivateOnPress,
                    Hovered::default(),
                    HoverFade {
                        rest: 1.0,
                        hover: 0.7,
                    },
                    ImageNode::new(thumbnail(def)),
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.width = s.px(48.0);
                        n.height = s.px(48.0);
                    }),
                ));
            }
        });
    });
    if pages > 1 {
        spawn_pager(panel, palette, page, pages);
    }
}

/// « Début », « Précédent », « Page 2 / 70 », « Suivant », « Fin ».
fn spawn_pager(panel: &mut ChildSpawnerCommands, palette: &Palette, page: usize, pages: usize) {
    let button = |key: &str, target: usize| {
        let style = if target == page {
            ButtonStyle::Disabled
        } else {
            ButtonStyle::Blue
        };
        (
            ViewerButton::Page(target),
            styled_button(
                style,
                t(&format!("port.viewer.discovered.{key}")),
                font::SMALL,
            ),
        )
    };
    let last = pages - 1;
    panel.spawn((
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(|n, s| n.column_gap = s.px(6.0)),
        children![
            button("first", 0),
            button("previous", page.saturating_sub(1)),
            ui_kit::text(
                tf(
                    "port.viewer.discovered.page",
                    &[
                        ("page", &(page + 1).to_string()),
                        ("pages", &pages.to_string()),
                    ],
                ),
                font::PLAIN,
                palette.text,
            ),
            button("next", (page + 1).min(last)),
            button("last", last),
        ],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_shapes_are_read_on_demand_only() {
        let mut side = Side::default();
        assert_eq!(side.tab, Tab::Guide);
        assert!(matches!(side.loading, Loading::Idle));
        side.open(Tab::Guide, None);
        assert!(matches!(side.loading, Loading::Idle));
        side.open(Tab::Discovered, None);
        assert!(matches!(side.loading, Loading::Done(_)));
    }

    #[test]
    fn pages_cover_every_shape() {
        assert_eq!(page_count(0), 1);
        assert_eq!(page_count(PAGE_SIZE), 1);
        assert_eq!(page_count(PAGE_SIZE + 1), 2);
    }

    #[test]
    fn example_codes_are_valid() {
        for (key, _) in EXAMPLES {
            assert_eq!(ShapeDef::from_const_key(key).short_key(), key);
        }
    }

    #[test]
    fn summary_mentions_unreadable_saves() {
        crate::i18n::tests::use_test_translations();
        let mut found = Discoveries {
            shapes: vec![ShapeDef::from_const_key("CuCuCuCu")],
            saves: 3,
            unreadable: 0,
        };
        let text = summary(&found);
        assert!(text.contains('1') && text.contains('3'), "{text}");
        found.unreadable = 2;
        assert!(summary(&found).len() > text.len());
    }
}
