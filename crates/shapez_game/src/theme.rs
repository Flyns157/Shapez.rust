//! Thèmes clair et sombre (`game/themes/*.json`, `applyGameTheme`), et thème OLED propre
//! au portage : couleurs de la carte en partie et du texte du HUD posé directement sur la carte. Les menus gardent
//! leur fond sombre quel que soit le thème.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use shapez_core::Color as ShapeColor;
use shapez_sim::map::MapResource;

use crate::{AppState, persistence::settings::Settings, ui_kit::palette};

/// Thème choisi dans les paramètres (`THEMES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeId {
    /// Le jeu d'origine démarre en clair ; le portage garde le sombre, pour lequel son
    /// HUD a été conçu.
    #[default]
    Dark,
    Light,
    /// Propre au portage : fond en noir pur, dont les pixels sont éteints sur un écran
    /// OLED, et éléments fixes atténués pour ménager la dalle.
    Oled,
}

impl ThemeId {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Oled];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Oled => "oled",
        }
    }

    pub fn colors(self) -> &'static Theme {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
            Self::Oled => &OLED,
        }
    }

    /// Thème à fond sombre : textes clairs, icônes sombres inversées, pas de vignette.
    pub const fn is_dark(self) -> bool {
        match self {
            Self::Dark | Self::Oled => true,
            Self::Light => false,
        }
    }
}

/// Les couleurs reprises du thème JS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// `map.background`.
    pub background: Color,
    /// `map.gridRegular`.
    pub grid: Color,
    /// `map.resources` : forme, rouge, vert, bleu.
    pub resources: [[u8; 3]; 4],
    /// `map.chunkOverview.empty`.
    pub overview_empty: [u8; 3],
    /// `map.chunkOverview.filled` : fond d'un chunk qui contient des bâtiments.
    pub overview_filled: [u8; 3],
    /// `map.chunkOverview.beltColor` : silhouette des convoyeurs.
    pub overview_belt: [u8; 3],
    /// `map.colorBlindPickerTile`.
    pub color_blind_tile: Color,
    /// Texte du HUD sur la carte (le CSS du JS : clair en sombre, foncé en clair).
    pub hud_text: Color,
    /// `map.wires.previewColor` : fond de l'aperçu de la couche wires.
    pub wires_preview: Color,
    /// `map.wires.highlightColor` : réseau survolé sur la couche wires.
    pub wires_highlight: Color,
}

impl Theme {
    pub fn resource_color(&self, resource: MapResource) -> [u8; 3] {
        let [shape, red, green, blue] = self.resources;
        match resource {
            MapResource::Shape(_) => shape,
            MapResource::Color(ShapeColor::Red) => red,
            MapResource::Color(ShapeColor::Green) => green,
            MapResource::Color(_) => blue,
        }
    }
}

pub const DARK: Theme = Theme {
    background: Color::srgb_u8(0x3e, 0x3f, 0x47),
    grid: Color::srgba(1.0, 1.0, 1.0, 0.02),
    resources: [
        [0x5d, 0x5f, 0x6a],
        [0x85, 0x4f, 0x56],
        [0x66, 0x79, 0x64],
        [0x5e, 0x7c, 0xa4],
    ],
    overview_empty: [0x44, 0x48, 0x56],
    overview_filled: [0x64, 0x6b, 0x7d],
    overview_belt: [0x90, 0x96, 0xa3],
    color_blind_tile: Color::srgba(1.0, 1.0, 1.0, 0.5),
    hud_text: Color::WHITE,
    wires_preview: Color::srgba(97.0 / 255.0, 161.0 / 255.0, 152.0 / 255.0, 0.5),
    wires_highlight: Color::srgba(0.0, 0.0, 1.0, 0.5),
};

pub const LIGHT: Theme = Theme {
    background: Color::srgb_u8(0xec, 0xee, 0xf2),
    grid: Color::srgb_u8(0xe3, 0xe7, 0xea),
    resources: [
        [0xe0, 0xe2, 0xe8],
        [0xf3, 0xbc, 0xb6],
        [0xcf, 0xef, 0xa0],
        [0xb2, 0xe0, 0xfa],
    ],
    overview_empty: [0xa6, 0xaf, 0xbb],
    overview_filled: [0xc5, 0xcc, 0xd6],
    overview_belt: [0x77, 0x77, 0x77],
    color_blind_tile: Color::srgba(50.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0, 0.4),
    hud_text: Color::srgb_u8(0x39, 0x3c, 0x45),
    wires_preview: Color::srgba(97.0 / 255.0, 161.0 / 255.0, 152.0 / 255.0, 0.4),
    wires_highlight: Color::srgb_u8(72, 137, 255),
};

/// Seul le contenu de la carte est allumé : fond et chunks vides en noir pur, grille à
/// peine visible, gisements sombres mais saturés, texte en gris plutôt qu'en blanc.
pub const OLED: Theme = Theme {
    background: Color::BLACK,
    grid: Color::srgb_u8(0x15, 0x16, 0x19),
    resources: [
        [0x34, 0x36, 0x40],
        [0x6b, 0x24, 0x2f],
        [0x2a, 0x55, 0x28],
        [0x20, 0x45, 0x74],
    ],
    overview_empty: [0x00, 0x00, 0x00],
    overview_filled: [0x1e, 0x21, 0x2a],
    overview_belt: [0x72, 0x78, 0x86],
    color_blind_tile: Color::srgba(1.0, 1.0, 1.0, 0.4),
    hud_text: Color::srgb_u8(0xb8, 0xba, 0xc0),
    wires_preview: Color::srgba(97.0 / 255.0, 161.0 / 255.0, 152.0 / 255.0, 0.3),
    // Le bleu pur du thème sombre se verrait à peine sur du noir.
    wires_highlight: Color::srgba(72.0 / 255.0, 137.0 / 255.0, 1.0, 0.6),
};

/// Thème actif ; change avec les paramètres.
pub fn active(settings: &Settings) -> &'static Theme {
    settings.theme.colors()
}

/// Texte posé sur la carte, dont la couleur suit le thème.
#[derive(Component, Debug, Default)]
pub struct ThemedText;

/// Panneau du HUD posé sur la carte, dont le fond suit le thème.
#[derive(Component, Debug, Default)]
#[require(BackgroundColor)]
pub struct ThemedPanel;

#[derive(Debug, Default)]
pub struct ThemePlugin;

impl Plugin for ThemePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(DARK.background))
            .add_systems(Update, (clear_color, themed_text, themed_panels));
    }
}

/// Fond de la carte en partie ; ailleurs, fond sombre, ou noir avec le thème OLED.
fn clear_color(
    settings: Res<Settings>,
    state: Res<State<AppState>>,
    mut clear: ResMut<ClearColor>,
) {
    let wanted = match state.get() {
        AppState::InGame => active(&settings).background,
        _ if settings.theme == ThemeId::Oled => OLED.background,
        _ => DARK.background,
    };
    if clear.0 != wanted {
        clear.0 = wanted;
    }
}

fn themed_text(settings: Res<Settings>, mut texts: Query<(Ref<ThemedText>, &mut TextColor)>) {
    let color = active(&settings).hud_text;
    for (marker, mut text) in &mut texts {
        if (marker.is_added() || settings.is_changed()) && text.0 != color {
            text.0 = color;
        }
    }
}

fn themed_panels(
    settings: Res<Settings>,
    mut panels: Query<(Ref<ThemedPanel>, &mut BackgroundColor)>,
) {
    let color = palette(settings.theme).hud_bg;
    for (marker, mut background) in &mut panels {
        if marker.is_added() || settings.is_changed() {
            background.set_if_neq(BackgroundColor(color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contraste WCAG entre deux couleurs opaques.
    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.to_linear().luminance(), b.to_linear().luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_oled_theme_switches_most_pixels_off() {
        let (map, ui) = (ThemeId::Oled.colors(), palette(ThemeId::Oled));
        assert_eq!(map.background, Color::BLACK);
        assert_eq!(map.overview_empty, [0; 3]);
        assert_eq!(ui.page_bg, Color::BLACK);
        // Aucun texte fixe en blanc pur.
        for text in [map.hud_text, ui.heading, ui.text, ui.text_dim] {
            assert!(text.to_linear().luminance() < 0.75);
        }
    }

    /// Seuil AA (4,5) pour tous les textes sur toutes les surfaces.
    #[test]
    fn the_oled_theme_stays_readable() {
        let ui = palette(ThemeId::Oled);
        assert!(contrast(ThemeId::Oled.colors().hud_text, Color::BLACK) >= 4.5);
        for text in [ui.heading, ui.text, ui.text_dim] {
            for surface in [
                ui.page_bg,
                ui.panel_bg,
                ui.row_bg,
                ui.dialog_bg,
                ui.choice_bg,
            ] {
                let ratio = contrast(text, surface);
                assert!(ratio >= 4.5, "{text:?} sur {surface:?} : {ratio}");
            }
        }
    }

    #[test]
    fn hud_panels_follow_a_theme_change() {
        let mut app = App::new();
        app.init_resource::<Settings>()
            .add_systems(Update, themed_panels);
        let panel = app.world_mut().spawn(ThemedPanel).id();
        for theme in ThemeId::ALL {
            app.world_mut().resource_mut::<Settings>().theme = theme;
            app.update();
            let shown = app.world().get::<BackgroundColor>(panel).unwrap().0;
            assert_eq!(shown, palette(theme).hud_bg);
        }
    }

    #[test]
    fn theme_ids_round_trip_like_the_js_keys() {
        for theme in ThemeId::ALL {
            let json = serde_json::to_string(&theme).unwrap();
            assert_eq!(json, format!("\"{}\"", theme.id()));
            assert_eq!(serde_json::from_str::<ThemeId>(&json).unwrap(), theme);
        }
    }
}
