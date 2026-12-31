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

mod buttons;
mod controls;
mod copy_text;
mod dark_invert;
mod dialogs;
mod screens;
mod search;

use bevy::{
    ecs::system::SystemParam,
    picking::hover::Hovered,
    prelude::*,
    text::{FontFeatureTag, FontFeatures},
    ui::InteractionDisabled,
};

use crate::{
    hud::hud_scale::ScaledFont, persistence::settings::Settings, state::MenuOverlay, theme::ThemeId,
};

pub use self::buttons::{ButtonStyle, icon_button, key_badge, styled_button};
pub use self::controls::{count_slider, slider, toggle};
pub use self::copy_text::{CopyText, copy_text};
pub use self::dark_invert::{DarkThemeInvert, OledLighten};
pub use self::dialogs::{
    ChoiceMade, DialogButtons, DialogClose, DialogDismissed, DialogKey, DialogParts, DialogSpec,
    FocusOnOpen, InGameDialog, Modal, dialog_button, spawn_choice_dialog, spawn_confirm_dialog,
    spawn_dialog,
};
pub use self::screens::{
    back_button, enum_button, header_side, list_scrollbar, screen_header, screen_panel,
    screen_root, screen_title, side_tab, spawn_setting_row,
};
pub use self::search::{
    SearchQuery, clear_field, search_matches, spawn_header_search, spawn_search_field, text_field,
};

/// Couleurs de `variables.scss`.
pub mod colors {
    use bevy::prelude::Color;

    /// `$mainBgColor`.
    pub const MAIN_BG: Color = Color::srgb_u8(0xde, 0xe1, 0xea);
    /// `$colorGreenBright`.
    pub const GREEN: Color = Color::srgb_u8(0x66, 0xbb, 0x6a);
    /// `$colorBlueBright`.
    pub const BLUE: Color = Color::srgb_u8(74, 151, 223);
    /// `$colorRedBright`.
    pub const RED: Color = Color::srgb_u8(0xef, 0x50, 0x72);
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
    /// Voile derrière les dialogues.
    pub veil: Color,
    /// Filet autour des panneaux et des dialogues, là où le fond ne suffit pas à les
    /// détacher.
    pub outline: Color,
    /// Fond des panneaux du HUD posés sur la carte (`$ingameHudBg`).
    pub hud_bg: Color,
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
    veil: colors::MODAL_VEIL,
    outline: Color::NONE,
    hud_bg: colors::INGAME_HUD_BG,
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
    veil: colors::MODAL_VEIL,
    outline: Color::NONE,
    hud_bg: colors::INGAME_HUD_BG,
};

/// Thème OLED : pages en noir pur, surfaces en gris presque noirs séparées par un filet.
pub const OLED: Palette = Palette {
    page_bg: Color::BLACK,
    panel_bg: Color::BLACK,
    row_bg: Color::srgb_u8(0x15, 0x16, 0x1a),
    heading: Color::srgb_u8(0xd6, 0xd7, 0xdc),
    text: Color::srgb_u8(0xb4, 0xb5, 0xba),
    text_dim: Color::srgb_u8(0x86, 0x88, 0x90),
    dialog_bg: Color::BLACK,
    toggle_off: Color::srgb_u8(0x34, 0x36, 0x3e),
    toggle_on: colors::GREEN,
    slider_track: Color::srgb_u8(0x34, 0x36, 0x3e),
    choice_bg: Color::srgb_u8(0x1a, 0x1b, 0x20),
    veil: Color::srgba(0.0, 0.0, 0.0, 0.8),
    outline: Color::srgb_u8(0x2a, 0x2c, 0x33),
    hud_bg: Color::srgba(8.0 / 255.0, 8.0 / 255.0, 10.0 / 255.0, 0.9),
};

/// Palette du thème choisi dans les paramètres.
pub fn palette(theme: ThemeId) -> &'static Palette {
    match theme {
        ThemeId::Light => &LIGHT,
        ThemeId::Dark => &DARK,
        ThemeId::Oled => &OLED,
    }
}

/// Palette courante, à demander dans un système : `ui: UiPalette`.
#[derive(SystemParam)]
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
                crate::input::camera::CameraSet,
                crate::input::placement_ui::PlacementSet,
                crate::input::editing_ui::EditingSet,
                crate::hud::wires_ui::WiresUiSet,
                crate::hud::shop::PanelKeys,
            )
                .run_if(game_input_allowed),
        )
        .add_systems(Update, hover_fade);
        buttons::build(app);
        controls::build(app);
        copy_text::build(app);
        dark_invert::build(app);
        dialogs::build(app);
        search::build(app);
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

/// Réglages de police d'un code court : sans ligatures, car la police du jeu fondrait
/// « -- » (quart vide) en un seul tiret long.
pub fn code_features() -> FontFeatures {
    [
        FontFeatureTag::STANDARD_LIGATURES,
        FontFeatureTag::CONTEXTUAL_LIGATURES,
        FontFeatureTag::DISCRETIONARY_LIGATURES,
        FontFeatureTag::CONTEXTUAL_ALTERNATES,
    ]
    .into_iter()
    .fold(FontFeatures::builder(), |features, tag| {
        features.set(tag, 0)
    })
    .build()
}

/// [`text`] pour un code court, ou une phrase qui en cite un.
pub fn code_text(value: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            font_features: code_features(),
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
