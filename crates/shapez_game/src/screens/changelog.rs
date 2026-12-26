//! Écran de l'historique des versions (port de `states/changelog.js` et
//! `css/states/changelog.scss`), état `AppState::Changelog`, ouvert depuis le menu
//! principal : panneau blanc défilant, une entrée par version avec sa date et ses
//! changements. Ce sont les versions de Shapez.rust, pas celles du jeu d'origine : elles
//! viennent toutes de `CHANGELOG.md`, intégré à la compilation et lu par
//! [`parse_changelog`]. Le modifier suffit donc à changer cet écran.

use std::sync::LazyLock;

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{current_language, t},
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

/// `CHANGELOG.md`, seule source de l'historique. Cargo recompile quand il change.
const CHANGELOG_FILE: &str = include_str!("../../../../CHANGELOG.md");

/// Versions de `CHANGELOG.md`, dans l'ordre du fichier (de la plus récente à la plus
/// ancienne).
static CHANGELOG: LazyLock<Vec<Release>> = LazyLock::new(|| parse_changelog(CHANGELOG_FILE));

/// Une version : `## 0.5.0 – 2026-12-17`, ou `## Non publié`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Release {
    /// Numéro de version ; `None` pour les changements pas encore publiés.
    version: Option<String>,
    /// Date de publication, comme dans le fichier (`2026-12-17`).
    date: Option<String>,
    french: Vec<Section>,
    /// Bloc `<details>` « English ».
    english: Vec<Section>,
}

/// Un groupe de changements : `### Ajouts` et sa liste à puces.
#[derive(Debug, Default, PartialEq, Eq)]
struct Section {
    title: String,
    entries: Vec<String>,
}

impl Release {
    /// Changements en français si le jeu l'est, sinon en anglais. Sans traduction, le
    /// français vaut mieux que rien.
    fn sections(&self, french: bool) -> &[Section] {
        if french || self.english.is_empty() {
            &self.french
        } else {
            &self.english
        }
    }

    /// « 0.5.0 », ou « Non publié » traduit.
    fn title(&self) -> String {
        self.version
            .clone()
            .unwrap_or_else(|| t("port.changelog.unreleased"))
    }

    /// `2026-12-17` au format de l'original : `17.12.2026`.
    fn display_date(&self) -> Option<String> {
        let mut parts: Vec<_> = self.date.as_deref()?.split('-').collect();
        parts.reverse();
        Some(parts.join("."))
    }
}

/// Lit le format de `CHANGELOG.md` décrit dans `CONTRIBUTING.md`. Le texte avant la
/// première version et les versions sans changement sont ignorés.
fn parse_changelog(text: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    let mut in_english = false;
    for line in text.lines().map(str::trim) {
        if let Some(heading) = line.strip_prefix("## ") {
            in_english = false;
            releases.push(parse_heading(heading));
            continue;
        }
        let Some(release) = releases.last_mut() else {
            continue;
        };
        let sections = if in_english {
            &mut release.english
        } else {
            &mut release.french
        };
        if line == "<summary>English</summary>" {
            in_english = true;
        } else if line == "</details>" {
            in_english = false;
        } else if line.is_empty() || line == "<details>" {
        } else if let Some(title) = line.strip_prefix("### ") {
            sections.push(Section {
                title: title.trim().to_owned(),
                entries: Vec::new(),
            });
        } else if let Some(entry) = line.strip_prefix("- ") {
            // Liste sans titre : section anonyme.
            if sections.is_empty() {
                sections.push(Section::default());
            }
            if let Some(section) = sections.last_mut() {
                section.entries.push(entry.trim().to_owned());
            }
        } else if let Some(entry) = sections.last_mut().and_then(|s| s.entries.last_mut()) {
            // Suite d'un changement coupé sur plusieurs lignes.
            entry.push(' ');
            entry.push_str(line);
        }
    }
    for release in &mut releases {
        for sections in [&mut release.french, &mut release.english] {
            for entry in sections.iter_mut().flat_map(|s| &mut s.entries) {
                *entry = entry_html(entry);
            }
            sections.retain(|s| !s.entries.is_empty());
        }
    }
    releases.retain(|r| !r.french.is_empty() || !r.english.is_empty());
    releases
}

fn parse_heading(heading: &str) -> Release {
    let (name, date) = match heading.split_once(" – ") {
        Some((name, date)) => (name.trim(), Some(date.trim().to_owned())),
        None => (heading.trim(), None),
    };
    Release {
        version: name
            .starts_with(|c: char| c.is_ascii_digit())
            .then(|| name.to_owned()),
        date,
        ..default()
    }
}

/// Markdown d'un changement vers le petit HTML de `rich_spans` : `**gras**`, accents
/// graves retirés, et sans les numéros de pull request finaux (`(#93, #94).`), utiles
/// sur GitHub seulement.
fn entry_html(markdown: &str) -> String {
    let mut text = markdown.to_owned();
    while let Some((start, len)) = find_references(&text) {
        text.replace_range(start..start + len, "");
    }
    let text = text
        .replace('`', "")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut out = String::with_capacity(text.len());
    for (i, piece) in text.split("**").enumerate() {
        if i > 0 {
            out.push_str(if i % 2 == 1 { "<strong>" } else { "</strong>" });
        }
        out.push_str(piece);
    }
    out
}

/// Position et longueur du premier ` (#93, #94)`, espace compris.
fn find_references(text: &str) -> Option<(usize, usize)> {
    text.match_indices(" (#").find_map(|(start, _)| {
        let len = text[start..].find(')')? + 1;
        text[start + 2..start + len - 1]
            .split(", ")
            .all(|r| {
                r.strip_prefix('#')
                    .is_some_and(|n| n.parse::<u32>().is_ok())
            })
            .then_some((start, len))
    })
}

/// Contenu défilant du panneau.
#[derive(Component, Debug)]
struct List;

fn spawn_screen(mut commands: Commands, ui: UiPalette) {
    let palette = ui.get();
    let french = current_language().is_some_and(|l| l.id == "fr");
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
                    for release in CHANGELOG.iter() {
                        spawn_release(list, release, french, palette);
                    }
                });
        });
    });
}

/// `.entry` : « 0.5.0 | 17.12.2026 », puis une liste à puces par groupe de changements.
fn spawn_release(
    list: &mut ChildSpawnerCommands,
    release: &Release,
    french: bool,
    palette: &ui_kit::Palette,
) {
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
                    if let Some(date) = release.display_date() {
                        head.spawn(ui_kit::text(format!(" | {date}"), font::PLAIN, DATE_COLOR));
                    }
                });
            for section in release.sections(french) {
                if !section.title.is_empty() {
                    entry.spawn((
                        ui_kit::text(&section.title, font::TEXT, palette.heading),
                        ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(8.0))),
                    ));
                }
                for change in &section.entries {
                    spawn_change(entry, change, palette);
                }
            }
        });
}

/// Une puce de la liste.
fn spawn_change(entry: &mut ChildSpawnerCommands, change: &str, palette: &ui_kit::Palette) {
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
                change,
                font::PLAIN,
                palette.text,
                Node {
                    flex_shrink: 1.0,
                    ..default()
                },
            );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::about::rich_spans;

    #[test]
    fn parses_releases_sections_and_languages() {
        let releases = parse_changelog(
            "# Titre\n\nIntro.\n- ignoré\n\n## Non publié\n\n## 1.2.0 – 2027-01-05\n\n\
             ### Ajouts\n\n- Un `code` **fort** (#1, #2).\n- Une ligne\n  coupée (voir a < b).\n\n\
             <details>\n<summary>English</summary>\n\n### Added\n\n- One.\n- Two.\n\n</details>\n\n\
             ## 1.1.0\n\n- Sans titre.\n",
        );
        let section = |title: &str, entries: &[&str]| Section {
            title: title.to_owned(),
            entries: entries.iter().map(|&e| e.to_owned()).collect(),
        };
        assert_eq!(
            releases,
            [
                Release {
                    version: Some("1.2.0".to_owned()),
                    date: Some("2027-01-05".to_owned()),
                    french: vec![section(
                        "Ajouts",
                        &[
                            "Un code <strong>fort</strong>.",
                            "Une ligne coupée (voir a &lt; b).",
                        ],
                    )],
                    english: vec![section("Added", &["One.", "Two."])],
                },
                Release {
                    version: Some("1.1.0".to_owned()),
                    french: vec![section("", &["Sans titre."])],
                    ..default()
                },
            ]
        );
        assert_eq!(releases[0].display_date().as_deref(), Some("05.01.2027"));
        assert_eq!(releases[0].sections(false)[0].title, "Added");
        assert_eq!(releases[0].sections(true)[0].title, "Ajouts");
        // Pas encore traduite : le français.
        assert_eq!(releases[1].sections(false), releases[1].french);
    }

    /// Les changements pas encore publiés s'affichent dès qu'il y en a.
    #[test]
    fn unreleased_changes_have_no_version() {
        let releases = parse_changelog("## Non publié\n\n### Ajouts\n\n- Nouveau.\n");
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].version, None);
    }

    /// La version compilée est la plus récente de `CHANGELOG.md`, et les versions sont
    /// des numéros SemVer décroissants, datés une fois publiés.
    #[test]
    fn changelog_matches_the_game_version() {
        let versions: Vec<_> = CHANGELOG
            .iter()
            .filter_map(|r| r.version.as_deref())
            .collect();
        assert_eq!(versions.first(), Some(&env!("CARGO_PKG_VERSION")));
        assert_eq!(versions.last(), Some(&"0.1.0"));
        let numbers: Vec<Vec<u32>> = versions
            .iter()
            .map(|v| v.split('.').map(|n| n.parse().expect(v)).collect())
            .collect();
        assert!(numbers.iter().all(|n| n.len() == 3), "{versions:?}");
        assert!(numbers.is_sorted_by(|a, b| a > b), "{versions:?}");
        for release in CHANGELOG.iter().filter(|r| r.version.is_some()).skip(1) {
            let date = release.date.as_deref().expect("version publiée sans date");
            let lengths: Vec<_> = date.split('-').map(str::len).collect();
            assert_eq!(lengths, [4, 2, 2], "{date}");
        }
    }

    /// Chaque version a les mêmes changements en français et en anglais, sans balise
    /// visible une fois rendus.
    #[test]
    fn every_release_is_translated() {
        for release in CHANGELOG.iter() {
            let shape = |s: &[Section]| s.iter().map(|s| s.entries.len()).collect::<Vec<_>>();
            assert_eq!(
                shape(&release.french),
                shape(&release.english),
                "{:?} : autant de groupes et de changements dans les deux langues",
                release.version
            );
            for entry in [&release.french, &release.english]
                .into_iter()
                .flatten()
                .flat_map(|s| &s.entries)
            {
                assert!(!entry.contains("(#"), "{entry}");
                let spans = rich_spans(entry);
                assert!(!spans.is_empty(), "{entry}");
                assert!(spans.iter().all(|(text, _)| !text.contains('<')), "{entry}");
            }
        }
    }
}
