//! Écran de l'historique des versions (port de `states/changelog.js` et
//! `css/states/changelog.scss`), état `AppState::Changelog`, ouvert depuis le menu
//! principal : panneau blanc défilant, une entrée par version avec sa date et ses
//! changements. Ce sont les versions de Shapez.rust (jalons M0 à M10 puis lots de
//! l'interface), pas celles du jeu d'origine : [`CHANGELOG`] donne l'identifiant et la
//! date de chaque version, son titre et ses changements sont traduits
//! (`port.changelog.<id>` dans `i18n/port-*.yaml`).

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{t, t_raw},
    screens::about::{back_on_escape, spawn_rich_text, spawn_screen_root},
    ui_kit::{self, UiPalette, font},
};

/// Défilement d'un cran de molette, en pixels.
const LINE_PIXELS: f32 = 40.0;
/// Couleur des dates (`#aaabaf`).
const DATE_COLOR: Color = Color::srgb_u8(0xaa, 0xab, 0xaf);

#[derive(Debug, Default)]
pub struct ChangelogPlugin;

impl Plugin for ChangelogPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Changelog), spawn_screen)
            .add_systems(
                Update,
                (back_on_escape, scroll).run_if(in_state(AppState::Changelog)),
            );
    }
}

/// Une version de [`CHANGELOG`].
#[derive(Debug, Clone, Copy)]
pub struct Release {
    /// Clé de la version sous `port.changelog`.
    pub id: &'static str,
    pub date: &'static str,
}

impl Release {
    /// Titre traduit (`port.changelog.<id>.title`).
    pub fn title(&self) -> String {
        t(&format!("port.changelog.{}.title", self.id))
    }

    /// Changements traduits, en petit HTML (`<a>`, `<strong>`) :
    /// `port.changelog.<id>.entries.0`, `.1`… jusqu'à la première clé absente.
    pub fn entries(&self) -> Vec<String> {
        (0..)
            .map(|i| format!("port.changelog.{}.entries.{i}", self.id))
            .map_while(|key| Some(t_raw(&key)).filter(|text| *text != key))
            .collect()
    }
}

/// Contenu défilant du panneau.
#[derive(Component, Debug)]
struct List;

fn spawn_screen(mut commands: Commands, ui: UiPalette) {
    let palette = ui.get();
    let root = spawn_screen_root(
        &mut commands,
        palette,
        AppState::Changelog,
        &t("changelog.title"),
    );
    commands.entity(root).with_children(|root| {
        // `.container` : le panneau, centré, 800 px au plus.
        root.spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|container| {
            container
                .spawn((
                    List,
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    ScrollPosition::default(),
                    ScaledNode::new(|n, s| {
                        n.max_width = s.px(800.0);
                        n.padding = UiRect::all(s.px(10.0));
                        n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
                    }),
                    BackgroundColor(palette.panel_bg),
                ))
                .with_children(|list| {
                    for release in CHANGELOG {
                        spawn_release(list, release, palette);
                    }
                });
        });
    });
}

/// `.entry` : « M10 – Performances et distribution | 26.11.2026 », puis la liste à
/// puces.
fn spawn_release(list: &mut ChildSpawnerCommands, release: &Release, palette: &ui_kit::Palette) {
    list.spawn((Node {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        // `padding: 20px` du CSS, réduit en hauteur : sans les marges des `<ul>` du
        // navigateur, l'écart entre deux versions reste proche de la capture.
        padding: UiRect::axes(px(20), px(8)),
        ..default()
    },))
        .with_children(|entry| {
            entry
                .spawn(Node {
                    align_items: AlignItems::Baseline,
                    ..default()
                })
                .with_children(|head| {
                    head.spawn(ui_kit::text(
                        release.title(),
                        font::HEADING,
                        palette.heading,
                    ));
                    head.spawn(ui_kit::text(
                        format!(" | {}", release.date),
                        font::PLAIN,
                        DATE_COLOR,
                    ));
                });
            for change in release.entries() {
                entry
                    .spawn((
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.padding = UiRect::left(s.px(20.0));
                            n.margin = UiRect::top(s.px(1.0));
                        }),
                    ))
                    .with_children(|item| {
                        item.spawn((
                            ui_kit::text("•", font::PLAIN, palette.text),
                            ScaledNode::new(|n, s| n.width = s.px(12.0)),
                        ));
                        spawn_rich_text(
                            item,
                            &change,
                            font::PLAIN,
                            palette.text,
                            Node {
                                flex_shrink: 1.0,
                                ..default()
                            },
                        );
                    });
            }
        });
}

fn scroll(mut wheel: MessageReader<MouseWheel>, mut list: Single<&mut ScrollPosition, With<List>>) {
    for event in wheel.read() {
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * LINE_PIXELS,
            MouseScrollUnit::Pixel => event.y,
        };
        // La mise en page ramène la position dans les bornes du panneau.
        list.y = (list.y - dy).max(0.0);
    }
}

/// Versions de Shapez.rust, de la plus récente à la plus ancienne (dates de fusion
/// des pull requests).
pub const CHANGELOG: &[Release] = &[
    // #44 et ce changement, #42, #43.
    Release {
        id: "saves",
        date: "14.12.2026",
    },
    // Lots L1, L2, L3, L5, L6 (#37 à #41).
    Release {
        id: "menus",
        date: "14.12.2026",
    },
    // Fondations des menus (#32), lots L4, L7, L8, L9 (#33 à #36).
    Release {
        id: "menusBase",
        date: "13.12.2026",
    },
    // #31.
    Release {
        id: "logo",
        date: "13.12.2026",
    },
    // #28 à #30.
    Release {
        id: "look",
        date: "13.12.2026",
    },
    Release {
        id: "m10",
        date: "26.11.2026",
    },
    Release {
        id: "m9",
        date: "26.11.2026",
    },
    Release {
        id: "m8",
        date: "25.11.2026",
    },
    Release {
        id: "m7",
        date: "25.11.2026",
    },
    Release {
        id: "m6",
        date: "25.11.2026",
    },
    Release {
        id: "m5",
        date: "25.11.2026",
    },
    Release {
        id: "m4",
        date: "25.11.2026",
    },
    Release {
        id: "m3",
        date: "25.11.2026",
    },
    Release {
        id: "m2",
        date: "25.11.2026",
    },
    Release {
        id: "m1",
        date: "25.11.2026",
    },
    Release {
        id: "m0",
        date: "25.11.2026",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Translations, screens::about::rich_spans};

    fn port(text: &str) -> Translations {
        let mut tr = Translations::default();
        tr.merge_yaml(text);
        tr
    }

    #[test]
    fn changelog_lists_the_port_releases() {
        assert_eq!(CHANGELOG.first().map(|r| r.id), Some("saves"));
        assert_eq!(CHANGELOG.last().map(|r| r.id), Some("m0"));
        let mut ids: Vec<_> = CHANGELOG.iter().map(|r| r.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CHANGELOG.len(), "identifiants en double");
        for release in CHANGELOG {
            let parts: Vec<_> = release.date.split('.').collect();
            assert_eq!(parts.len(), 3, "{}", release.date);
            assert!(
                parts.iter().all(|p| p.parse::<u32>().is_ok()),
                "{}",
                release.date
            );
        }
    }

    /// Chaque version a un titre et des changements en anglais et en français, sans
    /// balise visible une fois rendus.
    #[test]
    fn every_release_is_translated() {
        for (lang, text) in [
            ("en", include_str!("../../i18n/port-en.yaml")),
            ("fr", include_str!("../../i18n/port-fr.yaml")),
        ] {
            let tr = port(text);
            for release in CHANGELOG {
                let key = |k: &str| format!("port.changelog.{}.{k}", release.id);
                assert!(tr.raw(&key("title")).is_some(), "{lang} {}", release.id);
                let entries: Vec<_> = (0..)
                    .map_while(|i| tr.raw(&key(&format!("entries.{i}"))))
                    .collect();
                assert!(!entries.is_empty(), "{lang} {}", release.id);
                for entry in entries {
                    let spans = rich_spans(entry);
                    assert!(!spans.is_empty(), "{entry}");
                    assert!(spans.iter().all(|(text, _)| !text.contains('<')), "{entry}");
                }
            }
        }
    }
}
