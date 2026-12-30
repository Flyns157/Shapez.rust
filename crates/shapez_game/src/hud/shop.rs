//! Dialogue des améliorations (F, port de `hud/parts/shop.js` et `ingame_hud/shop.scss`),
//! et ouverture des panneaux de la partie (améliorations, statistiques).
//!
//! Le dialogue est un [`ui_kit`](crate::ui_kit) modal : une carte par famille
//! d'améliorations, avec le palier en chiffres romains ou arabes, le gain de vitesse, chaque
//! forme requise (épingle, bouton « i » vers le dialogue des couches, barre de
//! progression) et le bouton AMÉLIORER. La carte n'est reconstruite que lorsque sa
//! structure change (palier et ses chiffres, épingles, achat possible) ; les compteurs et
//! les barres suivent le stock à chaque image. En mode créatif, des boutons changent le palier
//! d'une famille, ou de toutes à la fois, de 1 ou de 10.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_core::ShapeDef;
use shapez_sim::{
    placement::SimCommand,
    units::IMPROVEMENT_ONE,
    upgrades::{TIER_COUNT, UpgradeKind},
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    hud::shape_viewer::ViewShapeDetails,
    i18n::{format_big_number, t, tf, upgrade_name},
    input::camera::CameraSet,
    input::editing_ui::Editor,
    input::keybindings::{Action, just_pressed},
    persistence::settings::{Settings, TierNumerals},
    render::shape_textures::ShapeTextures,
    sim::Sim,
    state::MenuOverlay,
    theme::ThemeId,
    ui_kit::{
        ButtonStyle, DialogDismissed, DialogSpec, HoverFade, InGameDialog, Modal, OledLighten,
        RADIUS, UiPalette, colors, font, spawn_dialog, styled_button, text, upper,
    },
};

/// Panneaux ouverts. Un seul à la fois, comme dans le JS.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum OpenPanel {
    #[default]
    None,
    Shop,
    Statistics,
    /// Collection de plans ; elle s'ouvre aussi dans le menu principal.
    Blueprints,
}

impl OpenPanel {
    pub fn is_open(self) -> bool {
        self != Self::None
    }

    /// Touche du panneau : ouvre, ferme, ou passe d'un panneau à l'autre.
    fn toggle(&mut self, panel: Self) {
        *self = if *self == panel { Self::None } else { panel };
    }
}

/// Touches F et G quand aucun panneau n'est ouvert (les entrées de la partie sont
/// permises). Panneau ouvert, c'est `panel_keys_open` qui les traite.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PanelKeys;

/// Racine (voile) d'un dialogue de panneau : le fermer par la croix ou Échap remet
/// [`OpenPanel`] à `None`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelDialog(pub OpenPanel);

#[derive(Debug, Default)]
pub struct ShopPlugin;

impl Plugin for ShopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OpenPanel>()
            .add_systems(OnExit(AppState::InGame), |mut open: ResMut<OpenPanel>| {
                *open = OpenPanel::None;
            })
            .add_observer(on_activate)
            .add_observer(on_dismissed)
            .add_systems(
                Update,
                (
                    panel_keys.in_set(PanelKeys).before(CameraSet),
                    panel_keys_open.after(PanelKeys),
                    sync_shop,
                    update_counts,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Chiffres romains des paliers (`getRomanNumber`).
fn roman(mut n: usize) -> String {
    const TABLE: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for (value, digits) in TABLE {
        while n >= value {
            s.push_str(digits);
            n -= value;
        }
    }
    s
}

/// Palier affiché au joueur (« Niveau II » ou « Niveau 2 ») pour `level` améliorations
/// achetées : le premier palier est 1.
pub fn tier_label(level: usize, numerals: TierNumerals) -> String {
    let tier = level + 1;
    let number = match numerals {
        TierNumerals::Roman => roman(tier),
        TierNumerals::Arabic => tier.to_string(),
    };
    tf("ingame.shop.tier", &[("x", &number)])
}

/// Multiplicateur de vitesse à deux décimales (`toFixed(2)` du JS, sans séparateur
/// traduit).
fn multiplier(improvement: u64) -> String {
    format!("{:.2}", improvement as f64 / IMPROVEMENT_ONE as f64)
}

/// Remplace les caractères absents de la police du jeu (Barlow) que les traductions
/// utilisent ici : la flèche `→` des descriptions et l'espace fine insécable des
/// unités (`0.40 ⁄ s`). Le JS les obtient par la police de secours du navigateur.
pub fn glyph_safe(text: &str) -> String {
    text.replace('\u{2192}', "->").replace('\u{202F}', "")
}

/// Fond du badge de palier (`.tier[data-tier]` de `shop.scss`), selon le palier
/// actuel (0 = « NIVEAU I »).
pub fn tier_color(level: usize) -> Color {
    match level {
        0 => Color::srgb_u8(73, 186, 190),
        1 => Color::srgb_u8(88, 110, 207),
        2 => Color::srgb_u8(189, 100, 192),
        3 => Color::srgb_u8(117, 192, 98),
        4 => Color::srgb_u8(243, 77, 48),
        5 => Color::srgb_u8(255, 209, 6),
        6 => Color::srgb_u8(44, 41, 46),
        _ => colors::GREEN,
    }
}

/// Couleurs propres au dialogue, selon le thème.
struct ShopColors {
    card: Color,
    title: Color,
    amount_bg: Color,
    amount_text: Color,
    progress: Color,
}

fn shop_colors(theme: ThemeId) -> ShopColors {
    match theme {
        ThemeId::Light => ShopColors {
            card: Color::srgb_u8(0xee, 0xee, 0xee),
            title: Color::srgb_u8(0x55, 0x55, 0x5a),
            amount_bg: Color::srgb_u8(0xe2, 0xe4, 0xe6),
            amount_text: Color::srgb_u8(0x55, 0x55, 0x5a),
            progress: Color::srgb_u8(0xbd, 0xbf, 0xca),
        },
        // Le JS pose `$darkModeControlsBackground` sur un dialogue plus sombre ; le
        // dialogue du kit étant plus clair, la carte prend le fond des lignes du kit.
        ThemeId::Dark => ShopColors {
            card: crate::ui_kit::DARK.row_bg,
            title: Color::WHITE,
            amount_bg: Color::srgb_u8(0x33, 0x34, 0x38),
            amount_text: Color::WHITE,
            progress: Color::srgb_u8(0x8c, 0x8d, 0x96),
        },
        ThemeId::Oled => ShopColors {
            card: crate::ui_kit::OLED.row_bg,
            title: crate::ui_kit::OLED.heading,
            amount_bg: Color::BLACK,
            amount_text: crate::ui_kit::OLED.heading,
            progress: Color::srgb_u8(0x4a, 0x4d, 0x58),
        },
    }
}

// ---------------------------------------------------------------------------
// Ouverture et fermeture

fn panel_keys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    mut open: ResMut<OpenPanel>,
) {
    if just_pressed(&keys, Action::MenuOpenShop) {
        open.toggle(OpenPanel::Shop);
    } else if just_pressed(&keys, Action::MenuOpenStats) {
        open.toggle(OpenPanel::Statistics);
    } else if settings.blueprint_library && just_pressed(&keys, Action::MenuOpenBlueprints) {
        open.toggle(OpenPanel::Blueprints);
    }
}

/// Panneau ouvert : son dialogue est modal, donc [`PanelKeys`] ne tourne plus. Ses
/// touches le referment (ou passent à l'autre panneau), tant qu'aucun dialogue ne
/// s'est ouvert par-dessus (couches). Échap est traité par le dialogue lui-même.
fn panel_keys_open(
    keys: Res<ButtonInput<KeyCode>>,
    mut open: ResMut<OpenPanel>,
    overlay: Res<MenuOverlay>,
    panels: Query<(), With<PanelDialog>>,
    modals: Query<(), With<Modal>>,
) {
    if open.is_changed() || !open.is_open() || overlay.is_open() {
        return;
    }
    // La collection a un champ de recherche : les lettres s'y écrivent.
    if *open == OpenPanel::Blueprints || panels.is_empty() || modals.iter().count() > 1 {
        return;
    }
    if just_pressed(&keys, Action::MenuOpenShop) {
        open.toggle(OpenPanel::Shop);
    } else if just_pressed(&keys, Action::MenuOpenStats) {
        open.toggle(OpenPanel::Statistics);
    }
}

fn on_dismissed(
    dismissed: On<DialogDismissed>,
    panels: Query<&PanelDialog>,
    mut open: ResMut<OpenPanel>,
) {
    if let Ok(&PanelDialog(panel)) = panels.get(dismissed.event_target())
        && *open == panel
    {
        *open = OpenPanel::None;
    }
}

/// Ouvre ou ferme le dialogue du panneau `panel` pour suivre [`OpenPanel`]. Renvoie
/// la zone de contenu d'un dialogue qui vient d'être ouvert.
pub fn sync_panel_dialog(
    commands: &mut Commands,
    open: OpenPanel,
    panel: OpenPanel,
    existing: Option<Entity>,
    spec: impl FnOnce() -> DialogSpec,
    palette: &crate::ui_kit::Palette,
) -> Option<Entity> {
    match (open == panel, existing) {
        (true, None) => {
            let parts = spawn_dialog(commands, palette, spec());
            commands
                .entity(parts.root)
                .insert((PanelDialog(panel), InGameDialog));
            // Pas de rangée de boutons : elle ne laisserait qu'une marge vide.
            commands.entity(parts.buttons).insert(Node {
                display: Display::None,
                ..default()
            });
            Some(parts.content)
        }
        (false, Some(root)) => {
            commands.entity(root).try_despawn();
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Dialogue

/// Zone de contenu du dialogue des améliorations.
#[derive(Component, Debug)]
struct ShopContent;

/// Carte d'une famille, avec la structure affichée.
#[derive(Component, Debug, Default, PartialEq)]
struct ShopCard {
    kind: Option<UpgradeKind>,
    shown: Option<CardModel>,
}

/// Ce qui oblige à reconstruire une carte.
#[derive(Debug, Clone, PartialEq)]
struct CardModel {
    level: usize,
    /// Pour chaque forme requise : (code court, quantité, épinglée, objectif).
    requirements: Vec<(&'static str, u64, bool, bool)>,
    affordable: bool,
    /// Boutons du mode créatif.
    creative: bool,
    numerals: TierNumerals,
    theme: ThemeId,
}

#[derive(Component, Debug, Clone, Copy)]
struct BuyButton(UpgradeKind);

/// Bouton du mode créatif : change des paliers sans rien payer.
#[derive(Component, Debug, Clone, Copy)]
struct TierButton {
    /// Famille, ou `None` pour toutes à la fois.
    kind: Option<UpgradeKind>,
    change: TierChange,
}

#[derive(Debug, Clone, Copy)]
enum TierChange {
    /// Ajoute ou retire des paliers, sans dépasser les bornes.
    Add(isize),
    Max,
    Reset,
}

impl TierChange {
    /// Palier obtenu depuis `level`.
    fn apply(self, level: usize) -> usize {
        match self {
            Self::Add(n) => level.saturating_add_signed(n).min(TIER_COUNT),
            Self::Max => TIER_COUNT,
            Self::Reset => 0,
        }
    }
}

/// Boutons « -- », « - », « + » et « ++ ». Le signe moins (U+2212) évite la ligature de la
/// police, qui réunit deux tirets en un seul trait.
const TIER_STEPS: [(&str, isize); 4] = [
    ("\u{2212}\u{2212}", -10),
    ("\u{2212}", -1),
    ("+", 1),
    ("++", 10),
];

/// Boutons qui changent le palier d'une famille, ou de toutes. `level` est le palier de la
/// famille : un bouton sans effet est grisé.
fn spawn_tier_buttons(
    commands: &mut Commands,
    parent: Entity,
    kind: Option<UpgradeKind>,
    level: Option<usize>,
) {
    let row = commands
        .spawn((
            Node::default(),
            ScaledNode::new(|n, s| n.column_gap = s.px(5.0)),
            ChildOf(parent),
        ))
        .id();
    for (label, step) in TIER_STEPS {
        let change = TierChange::Add(step);
        let style = if level.is_some_and(|level| change.apply(level) == level) {
            ButtonStyle::Disabled
        } else {
            ButtonStyle::Blue
        };
        commands
            .spawn((
                TierButton { kind, change },
                styled_button(style, label, font::PLAIN),
                ChildOf(row),
            ))
            .insert(ScaledNode::new(|n, s| {
                n.width = s.px(24.0);
                n.height = s.px(24.0);
                n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
            }));
    }
}

/// Rangée du mode créatif qui change toutes les familles à la fois.
fn spawn_all_tiers(commands: &mut Commands, content: Entity, theme: ThemeId) {
    let c = shop_colors(theme);
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(10.0), s.px(4.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(c.card),
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        text(t("port.creative.allUpgrades"), font::PLAIN, c.title),
        ChildOf(row),
    ));
    spawn_tier_buttons(commands, row, None, None);
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(2.0)),
            ChildOf(row),
        ))
        .id();
    for (change, label) in [
        (TierChange::Max, "port.creative.maxUpgrades"),
        (TierChange::Reset, "port.creative.resetUpgrades"),
    ] {
        commands
            .spawn((
                TierButton { kind: None, change },
                styled_button(ButtonStyle::Blue, t(label), 0.8 * font::SMALL),
                ChildOf(column),
            ))
            .insert(ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(8.0), s.px(1.5));
                n.border_radius = BorderRadius::all(s.px(0.5 * RADIUS));
            }));
    }
}

/// Épingle d'une forme requise : un clic l'épingle ou la désépingle.
#[derive(Component, Debug, Clone, Copy)]
struct PinButton(ShapeDef);

/// Bouton « i » : ouvre le dialogue des couches.
#[derive(Component, Debug, Clone, Copy)]
struct InfoButton(ShapeDef);

/// Texte « 4.2k / 30 » d'une forme requise.
#[derive(Component, Debug, Clone, Copy)]
struct AmountLabel {
    def: ShapeDef,
    required: u64,
}

/// Remplissage de la barre de progression d'une forme requise.
#[derive(Component, Debug, Clone, Copy)]
struct ProgressFill {
    def: ShapeDef,
    required: u64,
}

fn card_model(sim: &Sim, kind: UpgradeKind, settings: &Settings) -> CardModel {
    let hub = &sim.hub;
    let goal = sim.registry.get(hub.goal().shape).short_key();
    let requirements = hub
        .next_tier(kind)
        .map(|tier| {
            tier.required
                .iter()
                .map(|&(key, amount)| {
                    let def = ShapeDef::from_const_key(key);
                    let pinned = sim
                        .registry
                        .find(&def)
                        .is_some_and(|id| sim.marks.is_pinned(id));
                    (key, amount, pinned, key == goal)
                })
                .collect()
        })
        .unwrap_or_default();
    CardModel {
        level: hub.upgrade_level(kind),
        requirements,
        affordable: hub.can_unlock_upgrade(kind, &sim.registry),
        creative: sim.mode().is_creative(),
        numerals: settings.upgrade_tier_numerals,
        theme: settings.theme,
    }
}

fn sync_shop(
    mut commands: Commands,
    open: Res<OpenPanel>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    ui: UiPalette,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    dialogs: Query<(Entity, &PanelDialog)>,
    mut cards: Query<(Entity, &mut ShopCard)>,
) {
    let existing = dialogs
        .iter()
        .find(|(_, d)| d.0 == OpenPanel::Shop)
        .map(|(e, _)| e);
    if let Some(content) = sync_panel_dialog(
        &mut commands,
        *open,
        OpenPanel::Shop,
        existing,
        // `.content` : 500 px plus 10 px de marge à droite, et 12 px de bord de carte. Le
        // mode créatif ajoute la place de ses boutons à côté des formes requises.
        || {
            let extra = if sim.mode().is_creative() { 80.0 } else { 0.0 };
            DialogSpec::new(t("ingame.shop.title")).width(500.0 + 10.0 + 24.0 + extra)
        },
        ui.get(),
    ) {
        commands.entity(content).insert((
            ShopContent,
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(4.0);
                n.padding = UiRect::right(s.px(10.0));
            }),
        ));
        if sim.mode().is_creative() {
            spawn_all_tiers(&mut commands, content, settings.theme);
        }
        for kind in UpgradeKind::ALL {
            commands.spawn((
                ShopCard {
                    kind: Some(kind),
                    shown: None,
                },
                ChildOf(content),
            ));
        }
        return;
    }
    if *open != OpenPanel::Shop {
        return;
    }
    for (entity, mut card) in &mut cards {
        let Some(kind) = card.kind else { continue };
        let model = card_model(&sim, kind, &settings);
        if card.shown.as_ref() == Some(&model) {
            continue;
        }
        card.shown = Some(model.clone());
        commands.entity(entity).despawn_children();
        build_card(
            &mut commands,
            entity,
            kind,
            &model,
            &sim,
            &assets,
            &mut textures,
            &mut images,
        );
    }
}

fn build_card(
    commands: &mut Commands,
    card: Entity,
    kind: UpgradeKind,
    model: &CardModel,
    sim: &Sim,
    assets: &AssetServer,
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
) {
    let c = shop_colors(model.theme);
    let upgrades = sim.hub.upgrades();
    let current = match kind {
        UpgradeKind::Belt => upgrades.belt,
        UpgradeKind::Miner => upgrades.miner,
        UpgradeKind::Processors => upgrades.processors,
        UpgradeKind::Painting => upgrades.painting,
    };
    let tier = sim.hub.next_tier(kind);
    let description = match tier {
        Some(tier) => tf(
            &format!("shopUpgrades.{}.description", kind.js_id()),
            &[
                ("currentMult", &multiplier(current)),
                ("newMult", &multiplier(current + tier.improvement)),
            ],
        ),
        None => tf(
            "ingame.shop.maximumLevel",
            &[("currentMult", &multiplier(current))],
        ),
    };

    // `.upgrade` : grille de deux rangées (titre, puis exigences et bouton).
    commands.entity(card).insert((
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
        ScaledNode::new(|n, s| {
            // 85 px de contenu plus le rembourrage (`box-sizing: content-box`).
            n.height = s.px(95.0);
            n.padding = UiRect::axes(s.px(10.0), s.px(5.0));
            n.row_gap = s.px(1.0);
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(c.card),
    ));

    let head = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            ScaledNode::new(|n, s| n.height = s.px(20.0)),
            ChildOf(card),
        ))
        .id();
    let title = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(9.0)),
            ChildOf(head),
        ))
        .id();
    commands.spawn((
        Node {
            justify_content: JustifyContent::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.min_width = s.px(50.0);
            n.padding = UiRect::axes(s.px(5.0), s.px(0.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(tier_color(model.level)),
        children![text(
            upper(tier_label(model.level, model.numerals)),
            font::PLAIN,
            Color::WHITE,
        )],
        ChildOf(title),
    ));
    commands.spawn((
        text(upgrade_name(kind), font::PLAIN, c.title),
        ChildOf(title),
    ));
    let description_color = if tier.is_none() {
        colors::GREEN
    } else {
        Color::srgb_u8(0xaa, 0xaa, 0xaa)
    };
    commands.spawn((
        text(glyph_safe(&description), font::PLAIN, description_color),
        ChildOf(head),
    ));

    if tier.is_none() && !model.creative {
        // Niveau maximal : ni exigences ni bouton.
        return;
    }

    let body = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    // En mode créatif, cinq formes requises se serrent pour laisser la place aux boutons.
    let (width, gap) = if model.creative && model.requirements.len() > 4 {
        (64.0, 1.0)
    } else {
        (70.0, 9.0)
    };
    let requirements = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(move |n, s| n.column_gap = s.px(gap)),
            ChildOf(body),
        ))
        .id();
    let required = tier.iter().flat_map(|tier| &tier.required);
    for (&(key, amount), &(_, _, pinned, is_goal)) in required.zip(&model.requirements) {
        let def = ShapeDef::from_const_key(key);
        spawn_requirement(
            commands,
            requirements,
            def,
            amount,
            pinned,
            is_goal,
            width,
            &c,
            assets,
            textures.get_or_render(def, images),
        );
    }
    let actions = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(10.0)),
            ChildOf(body),
        ))
        .id();
    if model.creative {
        spawn_tier_buttons(commands, actions, Some(kind), Some(model.level));
    }
    if tier.is_none() {
        return;
    }
    let style = if model.affordable {
        ButtonStyle::Green
    } else {
        ButtonStyle::Disabled
    };
    commands.spawn((
        BuyButton(kind),
        styled_button(style, t("ingame.shop.buttonUnlock"), font::BUTTON * 1.15),
        ChildOf(actions),
    ));
}

/// `.requirement` : forme de 40 px, épingle et « i » à droite, barre de progression
/// dessous ; `width` pixels de large (70 dans le JS).
fn spawn_requirement(
    commands: &mut Commands,
    parent: Entity,
    def: ShapeDef,
    amount: u64,
    pinned: bool,
    is_goal: bool,
    width: f32,
    c: &ShopColors,
    assets: &AssetServer,
    shape: Handle<Image>,
) {
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(move |n, s| n.width = s.px(width)),
            ChildOf(parent),
        ))
        .id();
    commands.spawn((
        ImageNode::new(shape),
        Node::default(),
        ScaledNode::new(|n, s| {
            n.width = s.px(40.0);
            n.height = s.px(40.0);
        }),
        ChildOf(column),
    ));

    // Épingle : déjà épinglée → « désépingler » ; objectif courant → repère, inactif.
    let (icon, rest) = if is_goal {
        ("ui/icons/current_goal_marker.png", 0.6)
    } else if pinned {
        ("ui/icons/unpin_shape.png", 0.6)
    } else {
        ("ui/icons/pin.png", 0.6)
    };
    let mut pin = commands.spawn((
        ImageNode::new(assets.load(icon)).with_color(Color::WHITE.with_alpha(rest)),
        OledLighten,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(12.0);
            n.height = s.px(12.0);
            n.top = s.px(2.0);
            n.right = s.px(2.0);
        }),
        ChildOf(column),
    ));
    if !is_goal {
        pin.insert((
            PinButton(def),
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade {
                rest,
                hover: rest + 0.1,
            },
        ));
    }
    commands.spawn((
        InfoButton(def),
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 0.5,
            hover: 0.6,
        },
        ImageNode::new(assets.load("ui/icons/info_button.png"))
            .with_color(Color::WHITE.with_alpha(0.5)),
        OledLighten,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(11.0);
            n.height = s.px(11.0);
            n.top = s.px(17.0);
            n.right = s.px(2.5);
        }),
        ChildOf(column),
    ));

    // `.amount` et son `.progressBar`.
    let bar = commands
        .spawn((
            Node {
                width: percent(100),
                justify_content: JustifyContent::Center,
                overflow: Overflow::clip(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.margin = UiRect::top(s.px(4.0));
                n.min_width = s.px(50.0);
                n.padding = UiRect::new(s.px(0.0), s.px(0.0), s.px(1.0), s.px(2.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(c.amount_bg),
            ChildOf(column),
        ))
        .id();
    commands.spawn((
        ProgressFill {
            def,
            required: amount,
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            bottom: px(0),
            width: percent(0),
            ..default()
        },
        ScaledNode::new(|n, s| n.border_radius = BorderRadius::all(s.px(RADIUS))),
        BackgroundColor(c.progress),
        ChildOf(bar),
    ));
    commands.spawn((
        AmountLabel {
            def,
            required: amount,
        },
        text(String::new(), font::SMALL, c.amount_text),
        ChildOf(bar),
    ));
}

/// `renderCountsAndStatus` : compteurs et barres, à chaque image.
fn update_counts(
    open: Res<OpenPanel>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    mut labels: Query<(&AmountLabel, &mut Text)>,
    mut fills: Query<(&ProgressFill, &mut Node, &mut BackgroundColor)>,
) {
    if *open != OpenPanel::Shop {
        return;
    }
    let stored = |def: &ShapeDef| sim.registry.find(def).map_or(0, |id| sim.hub.stored(id));
    for (label, mut text) in &mut labels {
        let value = format!("{} / {}", big(stored(&label.def)), big(label.required));
        if text.0 != value {
            text.0 = value;
        }
    }
    let base = shop_colors(settings.theme).progress;
    for (fill, mut node, mut background) in &mut fills {
        let progress = progress(stored(&fill.def), fill.required);
        let width = percent(progress * 100.0);
        if node.width != width {
            node.width = width;
        }
        let color = if progress >= 1.0 { colors::GREEN } else { base };
        if background.0 != color {
            background.0 = color;
        }
    }
}

/// Part de la quantité requise déjà en stock, plafonnée à 1.
fn progress(have: u64, required: u64) -> f32 {
    if required == 0 {
        1.0
    } else {
        (have as f32 / required as f32).min(1.0)
    }
}

fn big(n: u64) -> String {
    format_big_number(u32::try_from(n).unwrap_or(u32::MAX))
}

fn on_activate(
    activate: On<Activate>,
    buy: Query<&BuyButton>,
    tiers: Query<&TierButton>,
    pins: Query<&PinButton>,
    infos: Query<&InfoButton>,
    // Absent hors partie (boutons du menu principal).
    sim: Option<ResMut<Sim>>,
    mut editor: ResMut<Editor>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    if let Ok(&InfoButton(def)) = infos.get(target) {
        commands.trigger(ViewShapeDetails(def));
        return;
    }
    let Some(mut sim) = sim else { return };
    if let Ok(&BuyButton(kind)) = buy.get(target) {
        // Refus silencieux si les formes manquent : le bouton est alors grisé.
        let _ = sim.apply(SimCommand::UnlockUpgrade(kind));
    } else if let Ok(&TierButton { kind, change }) = tiers.get(target) {
        let commands: Vec<SimCommand> = UpgradeKind::ALL
            .into_iter()
            .filter(|&k| kind.is_none_or(|kind| kind == k))
            .map(|kind| SimCommand::SetUpgradeLevel {
                kind,
                level: change.apply(sim.hub.upgrade_level(kind)),
            })
            .collect();
        editor.record(sim.apply_all(commands));
    } else if let Ok(&PinButton(def)) = pins.get(target) {
        let id = sim.registry.intern(def);
        sim.marks.toggle_pin(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roman_numerals() {
        assert_eq!(roman(1), "I");
        assert_eq!(roman(4), "IV");
        assert_eq!(roman(14), "XIV");
        assert_eq!(roman(999), "CMXCIX");
    }

    #[test]
    fn tier_numerals_follow_the_setting_and_rebuild_the_card() {
        crate::i18n::tests::use_test_translations();
        assert_eq!(tier_label(3, TierNumerals::Roman), "Tier IV");
        assert_eq!(tier_label(3, TierNumerals::Arabic), "Tier 4");
        assert_eq!(tier_label(0, TierNumerals::Arabic), "Tier 1");

        // Changer le réglage change le modèle, donc la carte ouverte se reconstruit.
        let sim = Sim::default();
        let model = |upgrade_tier_numerals| {
            let settings = Settings {
                upgrade_tier_numerals,
                ..Settings::default()
            };
            card_model(&sim, UpgradeKind::ALL[0], &settings)
        };
        assert_ne!(model(TierNumerals::Roman), model(TierNumerals::Arabic));
    }

    /// La largeur du dialogue créatif est prévue pour cinq formes requises.
    #[test]
    fn tiers_ask_for_at_most_five_shapes() {
        let most = UpgradeKind::ALL
            .into_iter()
            .flat_map(shapez_sim::upgrades::tiers)
            .map(|tier| tier.required.len())
            .max();
        assert_eq!(most, Some(5));
    }

    #[test]
    fn creative_buttons_stay_within_the_tiers() {
        let after = |level| TIER_STEPS.map(|(_, step)| TierChange::Add(step).apply(level));
        assert_eq!(after(0), [0, 0, 1, 10]);
        assert_eq!(after(50), [40, 49, 51, 60]);
        assert_eq!(
            after(TIER_COUNT),
            [TIER_COUNT - 10, TIER_COUNT - 1, TIER_COUNT, TIER_COUNT]
        );
        assert_eq!(TierChange::Max.apply(3), TIER_COUNT);
        assert_eq!(TierChange::Reset.apply(3), 0);
    }

    #[test]
    fn multiplier_has_two_decimals() {
        assert_eq!(multiplier(IMPROVEMENT_ONE), "1.00");
        assert_eq!(multiplier(IMPROVEMENT_ONE * 3 / 2), "1.50");
    }

    #[test]
    fn missing_glyphs_are_replaced() {
        assert_eq!(
            glyph_safe("×1.00\u{a0}\u{2192}\u{a0}×1.50"),
            "×1.00\u{a0}->\u{a0}×1.50"
        );
        assert_eq!(glyph_safe("0.40\u{202f}\u{2044}\u{202f}s"), "0.40\u{2044}s");
    }

    #[test]
    fn progress_is_capped() {
        assert_eq!(progress(0, 300), 0.0);
        assert_eq!(progress(150, 300), 0.5);
        assert_eq!(progress(4200, 30), 1.0);
        assert_eq!(progress(0, 0), 1.0);
    }

    #[test]
    fn panel_keys_toggle_and_switch() {
        let mut open = OpenPanel::None;
        open.toggle(OpenPanel::Shop);
        assert_eq!(open, OpenPanel::Shop);
        open.toggle(OpenPanel::Statistics);
        assert_eq!(open, OpenPanel::Statistics);
        open.toggle(OpenPanel::Statistics);
        assert_eq!(open, OpenPanel::None);
    }
}
