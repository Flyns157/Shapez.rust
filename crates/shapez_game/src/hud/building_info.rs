//! Panneau d'information du bâtiment en cours de placement (port de
//! `buildingInfoElements` et `rerenderInfoDialog` dans `hud/parts/building_placer.js`,
//! style `#ingame_HUD_PlacementHints` de `ingame_hud/building_placer.scss`).
//!
//! Quand un bâtiment est sélectionné ([`PlacementState::selected`]), un panneau sombre
//! s'affiche en haut à droite, sous les boutons du HUD : nom en capitales, description
//! (`buildings.<id>.<variante>.description`), statistiques en vert (vitesse, portée,
//! stockage : `getAdditionalStatistics` de chaque bâtiment), « Raccourci : » avec la
//! touche, et à droite l'image `ui/building_tutorials/<id>[-<variante>].png`.
//!
//! Avec le réglage `compact_building_info`, seuls le nom, les statistiques et le
//! raccourci restent (classe `.compact`). Comme le JS (`trackHover`), le panneau devient
//! presque transparent quand le curseur passe dessus, et il est masqué sous 700 px de
//! large (`StyleBelowWidth(700px)`).

use bevy::{prelude::*, window::PrimaryWindow};
use shapez_sim::{
    building::{BuildingKind, Variant, tunnel_range},
    factory::STORAGE_CAPACITY,
    units::{IMPROVEMENT_ONE, ProcessorKind, SECOND, Upgrades},
};

use crate::{
    AppState,
    hud::click_through::ClickThrough,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::{building_name, decimal, format_big_number, t, t_raw, tf, variant_key},
    input::placement_ui::{PlacementState, toolbar_key},
    persistence::settings::Settings,
    sim::Sim,
    ui_kit::{RADIUS, UiPalette, font, upper},
};

/// Texte de la description (`.description { color: #bbb }`).
const DESCRIPTION: Color = Color::srgb_u8(0xbb, 0xbb, 0xbb);
/// `lighten($colorGreenBright, 10)` des libellés de statistiques et du raccourci.
const STAT_GREEN: Color = Color::srgb_u8(0x89, 0xcb, 0x8c);
/// Texte des touches (`$accentColorDark`).
const KEY_TEXT: Color = Color::srgb_u8(0x7d, 0x80, 0x8a);
/// Opacité du panneau survolé (`&.hovered { opacity: 0.1 }`).
const HOVERED_ALPHA: f32 = 0.1;
/// Largeur logique sous laquelle le panneau est masqué.
const MIN_WINDOW_WIDTH: f32 = 700.0;

/// Images de `res/ui/building_tutorials` : on ne charge que celles qui existent.
const TUTORIAL_IMAGES: &[&str] = &[
    "analyzer",
    "balancer",
    "balancer-merger",
    "balancer-splitter",
    "belt",
    "comparator",
    "constant_signal",
    "cutter",
    "cutter-quad",
    "display",
    "item_producer",
    "lever",
    "logic_gate-and",
    "logic_gate-not",
    "logic_gate-or",
    "logic_gate-xor",
    "miner",
    "miner-chainable",
    "mixer",
    "painter",
    "painter-double",
    "painter-mirrored",
    "painter-quad",
    "reader",
    "rotater",
    "rotater-ccw",
    "rotater-rotate180",
    "stacker",
    "storage",
    "transistor",
    "trash",
    "underground_belt",
    "underground_belt-tier2",
    "virtual_processor-cutter",
    "virtual_processor-painter",
    "virtual_processor-rotater",
    "virtual_processor-stacker",
    "virtual_processor-unstacker",
    "wire",
    "wire-second",
    "wire_tunnel",
];

/// Statistique d'un bâtiment (`getAdditionalStatistics`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stat {
    /// Débit en objets par seconde ; `double` ajoute « (×2) » (peintre double).
    Speed { per_second: f64, double: bool },
    /// Portée d'un tunnel, en cases.
    Range(i32),
    /// Capacité d'un stockage.
    Storage(u32),
}

impl Stat {
    /// Libellé (`ingame.buildingPlacement.infoTexts.*`).
    pub fn label(self) -> String {
        t(match self {
            Stat::Speed { .. } => "ingame.buildingPlacement.infoTexts.speed",
            Stat::Range(_) => "ingame.buildingPlacement.infoTexts.range",
            Stat::Storage(_) => "ingame.buildingPlacement.infoTexts.storage",
        })
    }

    /// Valeur formatée comme le JS.
    pub fn value(self) -> String {
        match self {
            Stat::Speed { per_second, double } => format_items_per_second(per_second, double),
            Stat::Range(tiles) => tf(
                "ingame.buildingPlacement.infoTexts.tiles",
                &[("x", &tiles.to_string())],
            ),
            Stat::Storage(n) => format_big_number(n),
        }
    }
}

/// Objets par seconde d'un traitement d'une durée donnée.
pub(crate) fn per_second(duration: u64) -> f64 {
    SECOND as f64 / duration as f64
}

/// `getBeltBaseSpeed` (et `getUndergroundBeltBaseSpeed`) : 2 objets/s × amélioration.
pub(crate) fn belt_speed(upgrades: &Upgrades) -> f64 {
    2.0 * upgrades.belt as f64 / IMPROVEMENT_ONE as f64
}

/// Statistiques affichées pour un bâtiment et sa variante, aux niveaux d'amélioration
/// donnés (`getAdditionalStatistics` de `game/buildings/*.js`).
pub fn stats(kind: BuildingKind, variant: Variant, upgrades: &Upgrades) -> Vec<Stat> {
    use BuildingKind as K;
    let processor = |p: ProcessorKind| Stat::Speed {
        per_second: per_second(upgrades.processor_duration(p)),
        double: false,
    };
    let belt = Stat::Speed {
        per_second: belt_speed(upgrades),
        double: false,
    };
    match kind {
        K::Belt | K::Filter => vec![belt],
        K::UndergroundBelt => vec![Stat::Range(tunnel_range(variant)), belt],
        K::Balancer => {
            // Vitesse du traitement / 2 × 2, ou × 1 pour les fusionneurs et
            // répartiteurs compacts.
            let base = per_second(upgrades.processor_duration(ProcessorKind::Balancer)) / 2.0;
            let multiplier = match variant {
                Variant::Merger
                | Variant::MergerInverse
                | Variant::Splitter
                | Variant::SplitterInverse => 1.0,
                _ => 2.0,
            };
            vec![Stat::Speed {
                per_second: base * multiplier,
                double: false,
            }]
        }
        K::Miner => vec![Stat::Speed {
            per_second: per_second(upgrades.miner_duration()),
            double: false,
        }],
        K::Cutter => vec![processor(if variant == Variant::Quad {
            ProcessorKind::CutterQuad
        } else {
            ProcessorKind::Cutter
        })],
        K::Rotater => vec![processor(match variant {
            Variant::Ccw => ProcessorKind::RotaterCcw,
            Variant::Rotate180 => ProcessorKind::Rotater180,
            _ => ProcessorKind::Rotater,
        })],
        K::Stacker => vec![processor(ProcessorKind::Stacker)],
        K::Mixer => vec![processor(ProcessorKind::Mixer)],
        K::Painter => match variant {
            Variant::Double => vec![Stat::Speed {
                per_second: per_second(upgrades.processor_duration(ProcessorKind::PainterDouble)),
                double: true,
            }],
            Variant::Quad => vec![processor(ProcessorKind::PainterQuad)],
            _ => vec![processor(ProcessorKind::Painter)],
        },
        K::Storage => vec![Stat::Storage(STORAGE_CAPACITY)],
        _ => Vec::new(),
    }
}

/// `round2Digits(x).toString()` : au plus deux décimales, sans zéros inutiles.
fn round2(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let digits = if (rounded * 10.0).fract().abs() > 1e-9 {
        2
    } else if rounded.fract().abs() > 1e-9 {
        1
    } else {
        0
    };
    decimal(rounded, digits)
}

/// `formatItemsPerSecond` de `core/utils.js`.
pub fn format_items_per_second(speed: f64, double: bool) -> String {
    let mut out = if (speed - 1.0).abs() < 1e-9 {
        t("ingame.buildingPlacement.infoTexts.oneItemPerSecond")
    } else {
        tf(
            "ingame.buildingPlacement.infoTexts.itemsPerSecond",
            &[("x", &round2(speed))],
        )
    };
    if double {
        out.push_str("  ");
        out.push_str(&t(
            "ingame.buildingPlacement.infoTexts.itemsPerSecondDouble",
        ));
    }
    out
}

/// Nom de l'image du tutoriel (`building_tutorials/<id>[-<variante>].png`), si elle
/// existe. Les variantes par défaut des portes logiques et des processeurs virtuels
/// n'ont d'image que sous leur nom explicite (`-and`, `-cutter`).
pub fn tutorial_image(kind: BuildingKind, variant: Variant) -> Option<String> {
    let id = kind.js_id();
    let name = match (kind, variant) {
        (BuildingKind::LogicGate, Variant::Default) => format!("{id}-and"),
        (BuildingKind::VirtualProcessor, Variant::Default) => format!("{id}-cutter"),
        (_, Variant::Default) => id.to_owned(),
        _ => format!("{id}-{}", variant_key(kind, variant)),
    };
    TUTORIAL_IMAGES
        .contains(&name.as_str())
        .then(|| format!("ui/building_tutorials/{name}.png"))
}

/// Morceau de description : texte normal ou `<strong>` (blanc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub strong: bool,
}

/// Découpe le HTML simple des descriptions : `<strong>` passe en blanc, `<br>` devient
/// un retour à la ligne, les autres balises sont retirées.
pub fn rich_text(html: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut strong = false;
    let mut rest = html;
    let push = |text: &str, strong: bool, out: &mut Vec<Segment>| {
        if text.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(last) if last.strong == strong => last.text.push_str(text),
            _ => out.push(Segment {
                text: text.to_owned(),
                strong,
            }),
        }
    };
    while let Some(start) = rest.find('<') {
        push(&rest[..start], strong, &mut out);
        let Some(end) = rest[start..].find('>') else {
            push(&rest[start..], strong, &mut out);
            rest = "";
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();
        match tag.trim_end_matches('/').trim() {
            "strong" | "b" => strong = true,
            "/strong" | "/b" => strong = false,
            "br" => push("\n", strong, &mut out),
            _ => {}
        }
        rest = &rest[start + end + 1..];
    }
    push(rest, strong, &mut out);
    out
}

/// Ce que montre le panneau ; il est reconstruit quand ce contenu change.
#[derive(Debug, Clone, PartialEq)]
struct InfoContent {
    name: String,
    description: Vec<Segment>,
    stats: Vec<(String, String)>,
    hotkey: Option<String>,
    image: Option<String>,
    compact: bool,
}

impl InfoContent {
    fn new(kind: BuildingKind, variant: Variant, upgrades: &Upgrades, compact: bool) -> Self {
        let description = t_raw(&format!(
            "buildings.{}.{}.description",
            kind.js_id(),
            variant_key(kind, variant)
        ));
        Self {
            name: upper(building_name(kind, variant)),
            description: rich_text(&description),
            stats: stats(kind, variant, upgrades)
                .into_iter()
                .map(|s| (s.label(), s.value()))
                .collect(),
            hotkey: toolbar_key(kind),
            image: tutorial_image(kind, variant),
            compact,
        }
    }
}

/// Racine du panneau.
#[derive(Component, Debug)]
pub(super) struct BuildingInfoPanel;

/// Fond blanc d'une touche, effacé avec le panneau.
#[derive(Component, Debug)]
struct KeyBadge;

#[derive(Debug, Default)]
pub struct BuildingInfoPlugin;

impl Plugin for BuildingInfoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (update_panel, fade_on_hover)
                .chain()
                .run_if(in_state(AppState::InGame)),
        );
    }
}

fn update_panel(
    mut commands: Commands,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    panels: Query<Entity, With<BuildingInfoPanel>>,
    mut shown: Local<Option<InfoContent>>,
) {
    let wide_enough = window.is_none_or(|w| w.width() >= MIN_WINDOW_WIDTH);
    let wanted = state.selected.filter(|_| wide_enough).map(|kind| {
        let variant = state.current_variant(kind, &sim);
        InfoContent::new(
            kind,
            variant,
            &sim.hub.upgrades(),
            settings.compact_building_info,
        )
    });
    // Le panneau a pu disparaître avec la partie : on le reconstruit alors.
    if *shown == wanted && panels.iter().len() == usize::from(wanted.is_some()) {
        return;
    }
    for entity in &panels {
        commands.entity(entity).despawn();
    }
    if let Some(content) = &wanted {
        spawn_panel(&mut commands, &assets, content);
    }
    *shown = wanted;
}

fn small_text(value: impl Into<String>, color: Color, bold: bool) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(font::SMALL),
            weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            ..default()
        },
        ScaledFont(font::SMALL),
        TextColor(color),
    )
}

/// Touche (`.keybinding` de `common.scss`).
pub(super) fn key_badge(label: String) -> impl Bundle {
    (
        KeyBadge,
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.min_width = s.px(12.0);
            n.height = s.px(12.0);
            n.padding = UiRect::new(s.px(3.0), s.px(3.0), s.px(1.5), s.px(2.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS / 2.0));
            n.margin = UiRect::left(s.px(5.0));
        }),
        BackgroundColor(Color::WHITE),
        children![(
            Text::new(label.to_uppercase()),
            TextFont {
                weight: FontWeight::BOLD,
                ..default()
            },
            ScaledFont(9.0),
            TextColor(KEY_TEXT),
            TextLayout::no_wrap(),
        )],
    )
}

fn spawn_panel(commands: &mut Commands, assets: &AssetServer, content: &InfoContent) {
    let compact = content.compact;
    commands
        .spawn((
            BuildingInfoPanel,
            DespawnOnExit(AppState::InGame),
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Stretch,
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.top = s.px(60.0);
                n.right = s.px(10.0);
                n.padding = UiRect::all(s.px(6.0));
                n.column_gap = s.px(5.0);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
                n.width = if compact { Val::Auto } else { s.px(240.0) };
            }),
            // `fade_on_hover` pose le fond, selon le thème.
            BackgroundColor::default(),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        min_width: px(0),
                        ..default()
                    },
                ))
                .with_children(|left| {
                    // `.buildingLabel` : texte simple, blanc, en capitales.
                    left.spawn((
                        Text::new(content.name.clone()),
                        TextFont {
                            font_size: FontSize::Px(font::PLAIN),
                            ..default()
                        },
                        ScaledFont(font::PLAIN),
                        TextColor(Color::WHITE),
                        ScaledNode::new(|n, s| n.margin = UiRect::bottom(s.px(2.0))),
                    ));
                    if !compact {
                        let mut first = content.description.iter();
                        let head = first.next().cloned().unwrap_or(Segment {
                            text: String::new(),
                            strong: false,
                        });
                        let color = |strong| if strong { Color::WHITE } else { DESCRIPTION };
                        left.spawn((
                            small_text(head.text, color(head.strong), head.strong),
                            Node {
                                flex_grow: 1.0,
                                ..default()
                            },
                        ))
                        .with_children(|text| {
                            for seg in first {
                                text.spawn((
                                    TextSpan::new(seg.text.clone()),
                                    TextFont {
                                        font_size: FontSize::Px(font::SMALL),
                                        weight: if seg.strong {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::NORMAL
                                        },
                                        ..default()
                                    },
                                    ScaledFont(font::SMALL),
                                    TextColor(color(seg.strong)),
                                ));
                            }
                        });
                    }
                    // `.additionalInfo` : grille « libellé : valeur ».
                    if !content.stats.is_empty() {
                        left.spawn((
                            Node {
                                display: Display::Grid,
                                grid_template_columns: vec![
                                    GridTrack::auto(),
                                    GridTrack::flex(1.0),
                                ],
                                ..default()
                            },
                            ScaledNode::new(move |n, s| {
                                n.margin = UiRect::top(s.px(if compact { 0.0 } else { 8.0 }));
                            }),
                        ))
                        .with_children(|grid| {
                            for (label, value) in &content.stats {
                                grid.spawn((
                                    small_text(format!("{label}:"), STAT_GREEN, true),
                                    ScaledNode::new(|n, s| n.margin = UiRect::right(s.px(5.0))),
                                ));
                                grid.spawn(small_text(value.clone(), DESCRIPTION, false));
                            }
                        });
                    }
                    // `.hotkey` : « Raccourci : » puis la touche.
                    if let Some(key) = &content.hotkey {
                        let template = t_raw("ingame.buildingPlacement.hotkeyLabel");
                        let (before, after) =
                            template.split_once("<key>").unwrap_or((&template, ""));
                        left.spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(1.0))),
                        ))
                        .with_children(|row| {
                            row.spawn(small_text(before.trim_end(), STAT_GREEN, true));
                            row.spawn(key_badge(key.clone()));
                            if !after.trim().is_empty() {
                                row.spawn(small_text(after.to_owned(), STAT_GREEN, true));
                            }
                        });
                    }
                });
            // `.buildingImage` : 100 × 100, coins arrondis.
            if !compact && let Some(path) = &content.image {
                panel.spawn((
                    Pickable::IGNORE,
                    ImageNode::new(assets.load(path.clone())),
                    Node {
                        flex_shrink: 0.0,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.width = s.px(100.0);
                        n.height = s.px(100.0);
                        n.border_radius = BorderRadius::all(s.px(RADIUS));
                    }),
                ));
            }
        });
}

/// Le panneau s'efface sous le curseur pour laisser voir la carte (`trackHover`).
fn fade_on_hover(
    palette: UiPalette,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut panels: Query<
        (
            &ComputedNode,
            &UiGlobalTransform,
            &mut BackgroundColor,
            &Children,
        ),
        With<BuildingInfoPanel>,
    >,
    children: Query<&Children>,
    mut texts: Query<&mut TextColor>,
    mut images: Query<&mut ImageNode>,
    mut badges: Query<&mut BackgroundColor, (With<KeyBadge>, Without<BuildingInfoPanel>)>,
) {
    let cursor = window.and_then(|w| w.physical_cursor_position());
    let hud_bg = palette.get().hud_bg;
    for (node, transform, mut background, kids) in &mut panels {
        let hovered = cursor.is_some_and(|c| node.contains_point(*transform, c));
        let alpha = if hovered { HOVERED_ALPHA } else { 1.0 };
        let base = hud_bg.alpha();
        let wanted = hud_bg.with_alpha(base * alpha);
        if background.0 == wanted {
            continue;
        }
        background.0 = wanted;
        // L'image disparaît complètement (`.hovered .buildingImage { opacity: 0 }`).
        let image_alpha = if hovered { 0.0 } else { 1.0 };
        let mut stack: Vec<Entity> = kids.iter().collect();
        while let Some(entity) = stack.pop() {
            if let Ok(mut color) = texts.get_mut(entity) {
                color.0.set_alpha(alpha);
            }
            if let Ok(mut color) = badges.get_mut(entity) {
                color.0.set_alpha(alpha);
            }
            if let Ok(mut image) = images.get_mut(entity) {
                image.color.set_alpha(image_alpha);
            }
            if let Ok(grand) = children.get(entity) {
                stack.extend(grand.iter());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speed(stats: &[Stat]) -> f64 {
        stats
            .iter()
            .find_map(|s| match s {
                Stat::Speed { per_second, .. } => Some(*per_second),
                _ => None,
            })
            .expect("vitesse")
    }

    #[test]
    fn base_speeds_match_the_original_info_panel() {
        let u = Upgrades::default();
        // Valeurs affichées par le jeu d'origine au début d'une partie.
        assert_eq!(speed(&stats(BuildingKind::Belt, Variant::Default, &u)), 2.0);
        assert_eq!(
            speed(&stats(BuildingKind::Miner, Variant::Default, &u)),
            0.4
        );
        assert_eq!(
            speed(&stats(BuildingKind::Cutter, Variant::Default, &u)),
            0.5
        );
        assert_eq!(
            speed(&stats(BuildingKind::Rotater, Variant::Default, &u)),
            2.0
        );
        assert_eq!(
            speed(&stats(BuildingKind::Balancer, Variant::Default, &u)),
            4.0
        );
        assert_eq!(
            speed(&stats(BuildingKind::Balancer, Variant::Merger, &u)),
            2.0
        );
        assert_eq!(
            speed(&stats(BuildingKind::Stacker, Variant::Default, &u)),
            0.25
        );
        assert_eq!(
            speed(&stats(BuildingKind::Mixer, Variant::Default, &u)),
            0.4
        );
        let double = stats(BuildingKind::Painter, Variant::Double, &u);
        assert!(matches!(double[0], Stat::Speed { double: true, .. }));
        assert_eq!(speed(&double), 0.25);
    }

    #[test]
    fn speeds_follow_upgrades() {
        let u = Upgrades {
            belt: 15_000,
            ..Upgrades::default()
        };
        assert_eq!(speed(&stats(BuildingKind::Belt, Variant::Default, &u)), 3.0);
    }

    #[test]
    fn tunnels_show_range_then_speed_and_storage_its_capacity() {
        let u = Upgrades::default();
        assert_eq!(
            stats(BuildingKind::UndergroundBelt, Variant::Tier2, &u)[0],
            Stat::Range(9)
        );
        assert_eq!(
            stats(BuildingKind::Storage, Variant::Default, &u),
            vec![Stat::Storage(5000)]
        );
        assert!(stats(BuildingKind::Display, Variant::Default, &u).is_empty());
    }

    #[test]
    fn rounding_keeps_at_most_two_digits_like_round2digits() {
        // Le séparateur dépend des textes chargés, que d'autres tests changent.
        crate::i18n::tests::use_test_translations();
        assert_eq!(round2(2.0), "2");
        assert_eq!(round2(0.4), "0,4");
        assert_eq!(round2(1.0 / 3.0), "0,33");
    }

    #[test]
    fn tutorial_images_follow_the_variant() {
        assert_eq!(
            tutorial_image(BuildingKind::Belt, Variant::Default).as_deref(),
            Some("ui/building_tutorials/belt.png")
        );
        assert_eq!(
            tutorial_image(BuildingKind::Cutter, Variant::Quad).as_deref(),
            Some("ui/building_tutorials/cutter-quad.png")
        );
        assert_eq!(
            tutorial_image(BuildingKind::LogicGate, Variant::Default).as_deref(),
            Some("ui/building_tutorials/logic_gate-and.png")
        );
        // Pas d'image pour les variantes inversées : rien n'est chargé.
        assert_eq!(
            tutorial_image(BuildingKind::Balancer, Variant::MergerInverse),
            None
        );
    }

    #[test]
    fn the_panel_highlights_the_strong_part_of_a_translation() {
        crate::i18n::tests::use_test_translations();
        let upgrades = Upgrades::default();
        let info = InfoContent::new(BuildingKind::Cutter, Variant::Default, &upgrades, false);
        let strong: Vec<_> = info.description.iter().filter(|s| s.strong).collect();
        assert_eq!(strong.len(), 1);
        assert_eq!(strong[0].text, "Gare au blocage !");
    }

    #[test]
    fn descriptions_keep_strong_parts_apart() {
        let segs = rich_text("Coupe une forme. <strong>Si vous</strong> voulez<br>plus.");
        assert_eq!(
            segs,
            vec![
                Segment {
                    text: "Coupe une forme. ".into(),
                    strong: false
                },
                Segment {
                    text: "Si vous".into(),
                    strong: true
                },
                Segment {
                    text: " voulez\nplus.".into(),
                    strong: false
                },
            ]
        );
    }
}
