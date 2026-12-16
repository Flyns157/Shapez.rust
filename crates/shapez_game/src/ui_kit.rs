//! Composants d'interface communs aux menus, repris des feuilles de style du jeu
//! d'origine (`css/variables.scss`, `css/common.scss`, `css/ingame_hud/dialogs.scss`,
//! `css/states/settings.scss`) : palette, boutons, dialogues modaux, interrupteurs,
//! curseurs, en-têtes d'écran, onglets et lignes de réglage.
//!
//! Les tailles sont celles du CSS (`@include S(width, 30px)`) : elles passent par
//! [`ScaledNode`] et [`ScaledFont`], comme le HUD. Les captures de référence sont dans
//! `reference-ui/` (fichiers du projet) ; voir aussi `docs/ui-kit.md`.
//!
//! Usage type :
//!
//! ```ignore
//! // Un bouton bleu ; l'action se traite dans un observateur `On<Activate>`.
//! parent.spawn((MyAction::Play, styled_button(ButtonStyle::Blue, t("mainMenu.play"), 14.0)));
//! // Un dialogue de choix ; le choix arrive en `ChoiceMade` sur l'entité du dialogue.
//! let dialog = spawn_choice_dialog(&mut commands, t("settings.labels.theme.title"), labels, current);
//! commands.entity(dialog).observe(|made: On<ChoiceMade>, mut settings: ResMut<Settings>| { /* … */ });
//! ```

use bevy::{
    ecs::{event::EntityEvent, system::SystemParam},
    input::InputSystems,
    picking::hover::Hovered,
    prelude::*,
    ui::{Checked, InteractionDisabled},
    ui_widgets::{
        Activate, ActivateOnPress, Button, Checkbox, Slider, SliderRange, SliderThumb, SliderValue,
        checkbox_self_update, slider_self_update,
    },
};

use crate::{
    hud_scale::{HudScale, ScaledFont, ScaledNode},
    settings::Settings,
    state::MenuOverlay,
    theme::ThemeId,
};

/// Couleurs de `variables.scss`.
pub mod colors {
    use bevy::prelude::Color;

    /// `$mainBgColor`.
    pub const MAIN_BG: Color = Color::srgb_u8(0xde, 0xe1, 0xea);
    /// `$accentColorBright`.
    pub const ACCENT_BRIGHT: Color = Color::srgb_u8(0xe1, 0xe4, 0xed);
    /// `$accentColorDark`.
    pub const ACCENT_DARK: Color = Color::srgb_u8(0x7d, 0x80, 0x8a);
    /// `$colorGreenBright`.
    pub const GREEN: Color = Color::srgb_u8(0x66, 0xbb, 0x6a);
    /// `$colorBlueBright`.
    pub const BLUE: Color = Color::srgb_u8(74, 151, 223);
    /// `$colorRedBright`.
    pub const RED: Color = Color::srgb_u8(0xef, 0x50, 0x72);
    /// `$colorOrangeBright`.
    pub const ORANGE: Color = Color::srgb_u8(0xef, 0x9d, 0x50);
    /// `$themeColor`.
    pub const THEME: Color = Color::srgb_u8(0x39, 0x37, 0x47);
    /// `$modsColor`.
    pub const MODS: Color = Color::srgb_u8(214, 60, 228);
    /// `$ingameHudBg`.
    pub const INGAME_HUD_BG: Color = Color::srgba(
        0x33 as f32 / 255.0,
        0x34 as f32 / 255.0,
        0x3b as f32 / 255.0,
        0.9,
    );
    /// `$modalDialogBg` : voile derrière les dialogues.
    pub const MODAL_VEIL: Color = Color::srgba(160.0 / 255.0, 165.0 / 255.0, 180.0 / 255.0, 0.8);
    /// `$darkModeGameBackground`.
    pub const DARK_MODE_BG: Color = Color::srgb_u8(0x53, 0x58, 0x66);
    /// Bouton désactivé (`.styledButton` grisé).
    pub const DISABLED: Color = Color::srgb_u8(0xc8, 0xcb, 0xd3);
}

/// Couleurs des menus selon le thème (`DarkThemeOverride` du CSS).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Fond des écrans (`$mainBgColor`).
    pub page_bg: Color,
    /// Grand panneau blanc des écrans (options, contrôles, mods).
    pub panel_bg: Color,
    /// Ligne de réglage, onglet inactif, carte de sauvegarde.
    pub row_bg: Color,
    /// Titres (« OPTIONS », « LANGUE »).
    pub heading: Color,
    /// Texte courant.
    pub text: Color,
    /// Texte secondaire (descriptions, dates).
    pub text_dim: Color,
    /// Fond des dialogues (`$dialogBgColor`).
    pub dialog_bg: Color,
    /// Interrupteur éteint.
    pub toggle_off: Color,
    /// Interrupteur allumé.
    pub toggle_on: Color,
    /// Rail des curseurs.
    pub slider_track: Color,
    /// Choix non sélectionné dans un dialogue de liste.
    pub choice_bg: Color,
}

pub const LIGHT: Palette = Palette {
    page_bg: colors::MAIN_BG,
    panel_bg: Color::WHITE,
    row_bg: Color::srgb_u8(0xec, 0xed, 0xf1),
    heading: Color::srgb_u8(0x55, 0x55, 0x5a),
    text: Color::srgb_u8(0x66, 0x66, 0x6b),
    text_dim: Color::srgb_u8(0xaa, 0xaa, 0xb0),
    dialog_bg: Color::srgb_u8(0xfd, 0xfd, 0xfe),
    toggle_off: Color::srgb_u8(0xdd, 0xdf, 0xe5),
    toggle_on: Color::srgb_u8(0x39, 0x3a, 0x42),
    slider_track: Color::srgb_u8(0xdd, 0xdf, 0xe5),
    choice_bg: Color::srgb_u8(0xec, 0xed, 0xee),
};

pub const DARK: Palette = Palette {
    page_bg: Color::srgb_u8(0x3e, 0x3f, 0x47),
    panel_bg: Color::srgb_u8(0x4a, 0x4c, 0x55),
    row_bg: Color::srgb_u8(0x55, 0x58, 0x5f),
    heading: Color::srgb_u8(0xee, 0xee, 0xf0),
    text: Color::srgb_u8(0xcc, 0xcc, 0xcc),
    text_dim: Color::srgb_u8(0x99, 0x9a, 0xa0),
    dialog_bg: Color::srgb_u8(0x4a, 0x4c, 0x55),
    toggle_off: Color::srgb_u8(0x6a, 0x6d, 0x75),
    toggle_on: colors::GREEN,
    slider_track: Color::srgb_u8(0x6a, 0x6d, 0x75),
    choice_bg: Color::srgb_u8(0x5a, 0x5d, 0x65),
};

/// Palette du thème choisi dans les paramètres.
pub fn palette(theme: ThemeId) -> &'static Palette {
    match theme {
        ThemeId::Light => &LIGHT,
        ThemeId::Dark => &DARK,
    }
}

/// Palette courante, à demander dans un système : `ui: UiPalette`.
#[derive(SystemParam)]
#[expect(
    missing_debug_implementations,
    reason = "les SystemParam empruntent le monde et n'ont pas de Debug utile"
)]
pub struct UiPalette<'w> {
    settings: Res<'w, Settings>,
}

impl UiPalette<'_> {
    pub fn get(&self) -> &'static Palette {
        palette(self.settings.theme)
    }
}

/// Tailles de police de `variables.scss`, en pixels CSS.
pub mod font {
    pub const SUPER_HEADING: f32 = 25.0;
    pub const HEADING: f32 = 19.0;
    pub const TEXT: f32 = 16.0;
    pub const PLAIN: f32 = 13.0;
    pub const SMALL: f32 = 10.0;
    pub const BUTTON: f32 = 14.0;
}

/// `$globalBorderRadius`.
pub const RADIUS: f32 = 6.0;

#[derive(Debug, Default)]
pub struct UiKitPlugin;

impl Plugin for UiKitPlugin {
    fn build(&self, app: &mut App) {
        // Les entrées de la partie s'arrêtent sous un overlay ou un dialogue.
        app.configure_sets(
            Update,
            (
                crate::camera::CameraSet,
                crate::placement_ui::PlacementSet,
                crate::editing_ui::EditingSet,
                crate::wires_ui::WiresUiSet,
                crate::shop::PanelKeys,
            )
                .run_if(game_input_allowed),
        )
        .add_systems(PreUpdate, dialog_keys.after(InputSystems))
        .add_systems(
            Update,
            (
                hover_fade,
                sync_toggles,
                sync_sliders,
                cleanup_overlay_dialogs,
                focus_on_open,
            ),
        )
        .add_observer(on_activate);
    }
}

/// Condition : les entrées de la partie (caméra, placement, édition…) sont permises,
/// c'est-à-dire qu'aucun overlay ni dialogue modal n'est ouvert.
pub fn game_input_allowed(
    overlay: Option<Res<MenuOverlay>>,
    modals: Query<(), With<Modal>>,
) -> bool {
    overlay.is_none_or(|o| !o.is_open()) && modals.is_empty()
}

// ---------------------------------------------------------------------------
// Texte

/// Texte à l'échelle de l'interface.
pub fn text(value: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        ScaledFont(size),
        TextColor(color),
    )
}

/// Texte en capitales, comme les titres et boutons du CSS (`text-transform: uppercase`).
pub fn upper(value: impl AsRef<str>) -> String {
    value.as_ref().to_uppercase()
}

// ---------------------------------------------------------------------------
// Survol

/// Le fond (ou l'image) prend cette opacité au survol, comme `&:hover { opacity: 0.9 }`.
#[derive(Component, Debug, Clone, Copy)]
pub struct HoverFade {
    /// Opacité au repos.
    pub rest: f32,
    /// Opacité au survol.
    pub hover: f32,
}

impl Default for HoverFade {
    fn default() -> Self {
        Self {
            rest: 1.0,
            hover: 0.9,
        }
    }
}

type HoverFadeQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static HoverFade,
        &'static Hovered,
        Option<&'static mut BackgroundColor>,
        Option<&'static mut ImageNode>,
        Has<InteractionDisabled>,
    ),
    Or<(Changed<Hovered>, Added<HoverFade>)>,
>;

fn hover_fade(mut nodes: HoverFadeQuery) {
    for (fade, hovered, background, image, disabled) in &mut nodes {
        let alpha = if hovered.get() && !disabled {
            fade.hover
        } else {
            fade.rest
        };
        if let Some(mut background) = background
            && background.0.alpha() > 0.0
        {
            background.0.set_alpha(alpha);
        }
        if let Some(mut image) = image {
            image.color.set_alpha(alpha);
        }
    }
}

// ---------------------------------------------------------------------------
// Boutons

/// Couleurs de `.styledButton` et de ses variantes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Défaut (`$colorBlueBright`).
    Blue,
    /// Confirmation, « Continuer » (`$colorGreenBright`).
    Green,
    /// Danger, « Supprimer », « Annuler » des dialogues de saisie (`$colorRedBright`).
    Red,
    /// Mods (`$modsColor`).
    Mods,
    /// Sombre (`$themeColor`).
    Dark,
    /// Grisé, sans action.
    Disabled,
}

impl ButtonStyle {
    pub fn color(self) -> Color {
        match self {
            Self::Blue => colors::BLUE,
            Self::Green => colors::GREEN,
            Self::Red => colors::RED,
            Self::Mods => colors::MODS,
            Self::Dark => colors::THEME,
            Self::Disabled => colors::DISABLED,
        }
    }
}

/// Bouton en capitales de `.styledButton` (`padding: 3px 10px`, coins de 4,8 px,
/// texte blanc). `font_size` en pixels CSS : 14 pour un bouton normal, plus pour les
/// gros boutons du menu principal. Ajouter son propre marqueur à côté et réagir à
/// [`Activate`].
pub fn styled_button(style: ButtonStyle, label: impl Into<String>, font_size: f32) -> impl Bundle {
    let disabled = style == ButtonStyle::Disabled;
    (
        style,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(10.0), s.px(3.0));
            n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
        }),
        BackgroundColor(style.color()),
        children![(
            text(upper(label.into()), font_size, Color::WHITE),
            TextLayout::no_wrap(),
        )],
        // `InteractionDisabled` empêche `Activate` sur un bouton grisé.
        DisabledIf(disabled),
    )
}

/// Ajoute `InteractionDisabled` si vrai ; à placer dans un bundle.
#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = disabled_if_on_add)]
pub struct DisabledIf(pub bool);

fn disabled_if_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let disabled = world.get::<DisabledIf>(ctx.entity).is_some_and(|d| d.0);
    if disabled {
        world
            .commands()
            .entity(ctx.entity)
            .insert(InteractionDisabled);
    }
}

/// Bouton-icône (engrenage, croix, crayon…) : l'image remplit `size` pixels CSS et
/// s'éclaircit au survol.
pub fn icon_button(image: Handle<Image>, size: f32) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 1.0,
            hover: 0.8,
        },
        ImageNode::new(image),
        Node::default(),
        ScaledNode::new(move |n, s| {
            n.width = s.px(size);
            n.height = s.px(size);
        }),
    )
}

/// Pastille de touche dans le coin d'un bouton de dialogue (`.keybinding` : « ESC »,
/// « ⏎ »). À ajouter comme enfant du bouton.
pub fn key_badge(label: impl Into<String>) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.right = s.px(-2.0);
            n.bottom = s.px(-2.5);
            n.padding = UiRect::axes(s.px(2.0), s.px(0.5));
            n.border_radius = BorderRadius::all(s.px(2.0));
        }),
        BackgroundColor(Color::WHITE),
        children![text(label, 7.0, Color::srgb_u8(0x55, 0x55, 0x55))],
    )
}

// ---------------------------------------------------------------------------
// Dialogues

/// Champ de saisie qui prend le focus clavier à l'image suivante : le clic qui a ouvert
/// le dialogue retire le focus en remontant jusqu'à la fenêtre.
#[derive(Component, Debug)]
pub struct FocusOnOpen;

fn focus_on_open(
    mut commands: Commands,
    fields: Query<Entity, With<FocusOnOpen>>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
) {
    for field in &fields {
        focus.set(field, bevy::input_focus::FocusCause::Auto);
        commands.entity(field).remove::<FocusOnOpen>();
    }
}

/// Racine d'un dialogue modal : voile plein écran et carte centrée. Tant qu'il en
/// existe un, la partie ne reçoit plus d'entrées ([`game_input_allowed`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct Modal {
    /// Échap ferme le dialogue (si aucun bouton ne porte [`DialogKey`] Échap).
    pub close_on_escape: bool,
    /// Ordre d'ouverture : les touches vont au dernier ouvert.
    order: u32,
}

impl Modal {
    /// Modal ouvert maintenant, au-dessus des autres, pour une fenêtre qui ne passe pas
    /// par [`spawn_dialog`] (fenêtre plein écran de fin de niveau…).
    pub fn new(close_on_escape: bool) -> Self {
        Self {
            close_on_escape,
            order: DIALOG_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

/// Le dialogue appartient à la partie : il disparaît quand on la quitte.
#[derive(Component, Debug)]
pub struct InGameDialog;

/// Contenu de la carte d'un dialogue, sous le titre : y ajouter textes et boutons.
#[derive(Component, Debug)]
pub struct DialogContent {
    pub dialog: Entity,
}

/// Rangée des boutons d'un dialogue, alignée à droite.
#[derive(Component, Debug)]
pub struct DialogButtons {
    pub dialog: Entity,
}

/// La touche active ce bouton du dialogue le plus récent (Échap pour « Annuler »,
/// Entrée pour « OK »).
#[derive(Component, Debug, Clone, Copy)]
pub struct DialogKey(pub KeyCode);

/// Croix ou bouton qui ferme le dialogue `0`.
#[derive(Component, Debug, Clone, Copy)]
pub struct DialogClose(pub Entity);

/// Envoyé sur l'entité du dialogue quand il est fermé sans choix (croix, Échap).
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct DialogDismissed {
    pub entity: Entity,
}

/// Envoyé sur l'entité d'un dialogue de choix quand une option est prise.
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct ChoiceMade {
    pub entity: Entity,
    pub index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
struct ChoiceOption {
    dialog: Entity,
    index: usize,
}

/// Description d'un dialogue (`Dialog` de `core/modal_dialog_elements.js`).
#[derive(Debug, Clone)]
pub struct DialogSpec {
    pub title: String,
    /// Paragraphes sous le titre (peut être vide).
    pub text: Vec<String>,
    /// Croix en haut à droite et Échap pour fermer.
    pub closable: bool,
    /// Largeur de la carte en pixels CSS (370 : mesurée sur les captures).
    pub width: f32,
}

impl DialogSpec {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: Vec::new(),
            closable: true,
            width: 370.0,
        }
    }

    pub fn text(mut self, paragraph: impl Into<String>) -> Self {
        self.text.push(paragraph.into());
        self
    }

    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
}

/// Entités d'un dialogue ouvert.
#[derive(Debug, Clone, Copy)]
pub struct DialogParts {
    /// Racine (voile) : la despawner ferme le dialogue.
    pub root: Entity,
    /// Zone de contenu, après les paragraphes.
    pub content: Entity,
    /// Rangée des boutons.
    pub buttons: Entity,
}

static DIALOG_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Ouvre un dialogue modal. Le thème vient de `palette`.
pub fn spawn_dialog(commands: &mut Commands, palette: &Palette, spec: DialogSpec) -> DialogParts {
    let modal = Modal::new(spec.closable);
    let order = modal.order;
    let root = commands
        .spawn((
            modal,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(colors::MODAL_VEIL),
            GlobalZIndex(1000 + order as i32),
        ))
        .id();
    let width = spec.width;
    let card = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.width = s.px(width);
                n.padding = UiRect::all(s.px(12.0));
                n.row_gap = s.px(8.0);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(palette.dialog_bg),
            BoxShadow::new(
                Color::srgba(0.0, 0.0, 0.0, 0.15),
                px(0),
                px(2),
                px(0),
                px(8),
            ),
            ChildOf(root),
        ))
        .id();
    // Titre et croix.
    let title_row = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(10.0)),
            ChildOf(card),
        ))
        .id();
    commands.spawn((
        text(upper(&spec.title), font::HEADING, palette.heading),
        Node {
            flex_shrink: 1.0,
            ..default()
        },
        ChildOf(title_row),
    ));
    if spec.closable {
        commands.spawn((
            DialogClose(root),
            ChildOf(title_row),
            CloseIcon,
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade {
                rest: 1.0,
                hover: 0.7,
            },
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(18.0);
                n.height = s.px(18.0);
            }),
        ));
    }
    for paragraph in &spec.text {
        commands.spawn((
            text(paragraph.clone(), font::PLAIN, palette.text),
            ChildOf(card),
        ));
    }
    let content = commands
        .spawn((
            DialogContent { dialog: root },
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(4.0)),
            ChildOf(card),
        ))
        .id();
    let buttons = commands
        .spawn((
            DialogButtons { dialog: root },
            Node {
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(5.0);
                n.margin = UiRect::top(s.px(4.0));
            }),
            ChildOf(card),
        ))
        .id();
    DialogParts {
        root,
        content,
        buttons,
    }
}

/// Croix de fermeture : image chargée à l'ajout (pas d'`AssetServer` dans `Commands`).
#[derive(Component, Debug)]
#[component(on_add = close_icon_on_add)]
struct CloseIcon;

fn close_icon_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let image = world.resource::<AssetServer>().load("ui/icons/close.png");
    world
        .commands()
        .entity(ctx.entity)
        .insert(ImageNode::new(image));
}

/// Bouton de dialogue (`.styledButton` dans `.buttons`), avec la pastille de touche si
/// `key` est donnée (Échap → « ESC », Entrée → « ⏎ »).
pub fn dialog_button(
    style: ButtonStyle,
    label: impl Into<String>,
    key: Option<KeyCode>,
) -> impl Bundle {
    let badge = key.map(|k| match k {
        KeyCode::Escape => "ESC".to_string(),
        KeyCode::Enter => "⏎".to_string(),
        other => format!("{other:?}"),
    });
    (
        styled_button(style, label, font::BUTTON * 1.15),
        DialogKeyOpt(key),
        BadgeOpt(badge),
    )
}

#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = dialog_key_on_add)]
struct DialogKeyOpt(Option<KeyCode>);

fn dialog_key_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    if let Some(key) = world.get::<DialogKeyOpt>(ctx.entity).and_then(|k| k.0) {
        world.commands().entity(ctx.entity).insert(DialogKey(key));
    }
}

#[derive(Component, Debug, Clone)]
#[component(on_add = badge_on_add)]
struct BadgeOpt(Option<String>);

fn badge_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    if let Some(label) = world.get::<BadgeOpt>(ctx.entity).and_then(|b| b.0.clone()) {
        world
            .commands()
            .spawn((key_badge(label), ChildOf(ctx.entity)));
    }
}

/// Dialogue de choix en grille de deux colonnes (`EnumSetting.modify`, choix de la
/// langue) : l'option courante est en bleu. Le choix arrive en [`ChoiceMade`] sur
/// l'entité renvoyée ; le dialogue se ferme ensuite tout seul.
pub fn spawn_choice_dialog(
    commands: &mut Commands,
    palette: &Palette,
    title: impl Into<String>,
    options: Vec<String>,
    selected: Option<usize>,
) -> Entity {
    let parts = spawn_dialog(commands, palette, DialogSpec::new(title));
    let grid = commands
        .spawn((
            // Une longue liste (langues) défile au lieu de sortir de l'écran.
            bevy::ui_widgets::ScrollArea,
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                max_height: vh(70),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(5.0);
                n.column_gap = s.px(5.0);
            }),
            ChildOf(parts.content),
        ))
        .id();
    for (index, label) in options.into_iter().enumerate() {
        let active = selected == Some(index);
        let (bg, fg) = if active {
            (colors::BLUE, Color::WHITE)
        } else {
            (palette.choice_bg, palette.text)
        };
        commands.spawn((
            ChoiceOption {
                dialog: parts.root,
                index,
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
                n.padding = UiRect::axes(s.px(9.0), s.px(9.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(bg),
            children![text(label, font::TEXT * 0.85, fg)],
            ChildOf(grid),
        ));
    }
    parts.root
}

/// Dialogue « Oui / Non » courant (`showWarning`, confirmation de suppression) :
/// renvoie le dialogue ; `Activate` sur les boutons marqués `marker_*` à traiter par
/// l'appelant, qui ferme ensuite le dialogue (`commands.entity(root).despawn()`).
pub fn spawn_confirm_dialog(
    commands: &mut Commands,
    palette: &Palette,
    spec: DialogSpec,
    cancel: (impl Bundle, String),
    confirm: (impl Bundle, String, ButtonStyle),
) -> DialogParts {
    let parts = spawn_dialog(commands, palette, spec.closable(false));
    commands.spawn((
        cancel.0,
        DialogClose(parts.root),
        dialog_button(ButtonStyle::Green, cancel.1, Some(KeyCode::Escape)),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        confirm.0,
        dialog_button(confirm.2, confirm.1, Some(KeyCode::Enter)),
        ChildOf(parts.buttons),
    ));
    parts
}

fn on_activate(
    activate: On<Activate>,
    closers: Query<&DialogClose>,
    options: Query<&ChoiceOption>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    if let Ok(&DialogClose(dialog)) = closers.get(target) {
        commands.trigger(DialogDismissed { entity: dialog });
        commands.entity(dialog).try_despawn();
    } else if let Ok(&ChoiceOption { dialog, index }) = options.get(target) {
        commands.trigger(ChoiceMade {
            entity: dialog,
            index,
        });
        commands.entity(dialog).try_despawn();
    } else {
        return;
    }
    // Le clic qui ferme le dialogue s'arrête là : sans le dialogue, la partie le
    // verrait encore dans la même image (pose, glisser de la caméra, clic d'édition).
    mouse.clear_just_pressed(MouseButton::Left);
}

/// Échap et Entrée vont au dialogue le plus récent, puis sont retirées de l'entrée
/// pour que le reste du jeu (menu pause, retour d'écran) ne les voie pas.
fn dialog_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    modals: Query<(Entity, &Modal)>,
    keyed: Query<(Entity, &DialogKey)>,
    parents: Query<&ChildOf>,
    mut commands: Commands,
) {
    let Some((top, modal)) = modals.iter().max_by_key(|(_, m)| m.order) else {
        return;
    };
    for key in [KeyCode::Escape, KeyCode::Enter, KeyCode::NumpadEnter] {
        if !keys.just_pressed(key) {
            continue;
        }
        let wanted = if key == KeyCode::NumpadEnter {
            KeyCode::Enter
        } else {
            key
        };
        let button = keyed
            .iter()
            .find(|(e, k)| k.0 == wanted && parents.iter_ancestors(*e).any(|a| a == top));
        if let Some((button, _)) = button {
            commands.trigger(Activate { entity: button });
        } else if key == KeyCode::Escape && modal.close_on_escape {
            commands.trigger(DialogDismissed { entity: top });
            commands.entity(top).try_despawn();
        }
        keys.clear_just_pressed(key);
    }
}

/// Les dialogues de la partie se ferment avec elle.
fn cleanup_overlay_dialogs(
    state: Res<State<crate::AppState>>,
    dialogs: Query<Entity, With<InGameDialog>>,
    mut commands: Commands,
) {
    if *state.get() != crate::AppState::InGame {
        for dialog in &dialogs {
            commands.entity(dialog).try_despawn();
        }
    }
}

// ---------------------------------------------------------------------------
// Interrupteur et curseur

/// Interrupteur des paramètres (`.value.checkbox`) : un clic envoie
/// `ValueChange<bool>` sur l'entité, et l'état visuel suit le composant `Checked`.
#[derive(Component, Debug)]
pub struct Toggle;

#[derive(Component, Debug)]
struct ToggleKnob;

pub fn toggle(on: bool) -> impl Bundle {
    (
        Toggle,
        Checkbox,
        CheckedIf(on),
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(32.0);
            n.height = s.px(17.0);
            n.padding = UiRect::all(s.px(2.5));
            n.border_radius = BorderRadius::all(s.px(9.0));
        }),
        BackgroundColor(LIGHT.toggle_off),
        children![(
            ToggleKnob,
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(12.0);
                n.height = s.px(12.0);
                n.border_radius = BorderRadius::all(s.px(6.0));
            }),
            BackgroundColor(Color::WHITE),
        )],
    )
}

/// Pose `Checked` à l'ajout si vrai, et branche la mise à jour automatique de la case.
#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = checked_if_on_add)]
pub struct CheckedIf(pub bool);

fn checked_if_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let on = world.get::<CheckedIf>(ctx.entity).is_some_and(|c| c.0);
    let mut commands = world.commands();
    let mut entity = commands.entity(ctx.entity);
    entity.observe(checkbox_self_update);
    if on {
        entity.insert(Checked);
    }
}

fn sync_toggles(
    ui: UiPalette,
    toggles: Query<(Entity, Has<Checked>, &Children), With<Toggle>>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut knobs: Query<&mut Node, With<ToggleKnob>>,
    scale: Res<HudScale>,
) {
    let palette = ui.get();
    for (toggle, on, children) in &toggles {
        let wanted = if on {
            palette.toggle_on
        } else {
            palette.toggle_off
        };
        if let Ok(mut background) = backgrounds.get_mut(toggle)
            && background.0 != wanted
        {
            background.0 = wanted;
        }
        for child in children.iter() {
            if let Ok(mut knob) = knobs.get_mut(child) {
                let margin = if on {
                    UiRect::left(scale.px(15.0))
                } else {
                    UiRect::ZERO
                };
                if knob.margin != margin {
                    knob.margin = margin;
                }
            }
        }
    }
}

/// Curseur des paramètres (`RangeSetting` : rail fin, pastille sombre, valeur en
/// pourcentage à gauche, gérée par l'appelant). Envoie `ValueChange<f32>` (0 à 1).
#[derive(Component, Debug)]
pub struct RangeSlider;

pub fn slider(value: f32) -> impl Bundle {
    (
        RangeSlider,
        Slider::default(),
        SliderValue(value.clamp(0.0, 1.0)),
        SliderRange::new(0.0, 1.0),
        SelfUpdatingSlider,
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(100.0);
            n.height = s.px(10.0);
        }),
        children![
            // Rail.
            (
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.height = s.px(5.0);
                    n.border_radius = BorderRadius::all(s.px(2.5));
                }),
                BackgroundColor(LIGHT.slider_track),
                SliderTrack,
            ),
            // Pastille : `left` suit la valeur.
            (
                SliderThumb,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(9.0);
                    n.height = s.px(9.0);
                    n.border_radius = BorderRadius::all(s.px(4.5));
                }),
                BackgroundColor(colors::THEME),
            ),
        ],
    )
}

#[derive(Component, Debug)]
struct SliderTrack;

#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = self_updating_slider_on_add)]
struct SelfUpdatingSlider;

fn self_updating_slider_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    world
        .commands()
        .entity(ctx.entity)
        .observe(slider_self_update);
}

type ThumbQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Node, &'static ComputedNode),
    (With<SliderThumb>, Without<SliderTrack>),
>;

fn sync_sliders(
    ui: UiPalette,
    sliders: Query<(&SliderValue, &SliderRange, &ComputedNode, &Children), With<RangeSlider>>,
    mut thumbs: ThumbQuery,
    mut tracks: Query<&mut BackgroundColor, With<SliderTrack>>,
) {
    let palette = ui.get();
    for (value, range, computed, children) in &sliders {
        for child in children.iter() {
            if let Ok((mut thumb, thumb_size)) = thumbs.get_mut(child) {
                let travel = (computed.size().x - thumb_size.size().x).max(0.0)
                    * computed.inverse_scale_factor();
                let left = px(range.thumb_position(value.0) * travel);
                if thumb.left != left {
                    thumb.left = left;
                }
            } else if let Ok(mut track) = tracks.get_mut(child)
                && track.0 != palette.slider_track
            {
                track.0 = palette.slider_track;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Écrans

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
        .insert(ImageNode::new(image));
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
        .insert(ImageNode::new(image));
}
