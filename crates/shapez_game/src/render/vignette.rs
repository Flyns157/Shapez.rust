//! Effet de vignette (port de `hud/parts/vignette_overlay.js` et
//! `ingame_hud/vignette_overlay.scss`) : l'image `ui/vignette.png` étirée sur tout
//! l'écran de la partie, sous le reste du HUD et sans capter la souris. Elle suit le
//! réglage `vignette` et, comme dans le CSS, disparaît avec le thème sombre.
//!
//! `background: center center / cover` : l'image garde ses proportions et couvre tout
//! l'écran, le surplus étant rogné. Sans cela, Bevy la dessinait à ses proportions
//! (16:9) au milieu d'un écran plus large, d'où des bandes claires sur les côtés.

use bevy::{
    picking::Pickable,
    prelude::*,
    ui::{UiSystems, widget::NodeImageMode},
    window::PrimaryWindow,
};

use crate::{AppState, persistence::settings::Settings, theme::ThemeId};

/// Sous tous les éléments du HUD.
const VIGNETTE_Z: i32 = -100;

/// Proportions de `ui/vignette.png` (192 × 108).
const IMAGE_ASPECT: f32 = 192.0 / 108.0;

/// Le calque de la vignette (plein écran, rogne l'image).
#[derive(Component, Debug)]
struct Vignette;

/// Image dimensionnée comme `background-size: cover` centré : elle couvre son parent
/// (qui doit rogner, `Overflow::clip()`) en gardant ses proportions (largeur /
/// hauteur). Le parent doit avoir les proportions de la fenêtre (plein écran).
#[derive(Component, Debug, Clone, Copy)]
pub struct CoverImage(pub f32);

/// Proportions de `ui/vignette-strong.png` (192 × 108), vignette du menu principal.
pub const STRONG_ASPECT: f32 = 192.0 / 108.0;

/// Rectangle de l'image en pourcentage de l'écran (gauche, haut, largeur, hauteur)
/// pour `cover` : la plus petite taille aux proportions de l'image qui couvre un écran
/// de proportions `screen_aspect` (largeur / hauteur), centrée.
pub fn cover_rect(screen_aspect: f32, image_aspect: f32) -> (f32, f32, f32, f32) {
    if !(screen_aspect.is_finite() && screen_aspect > 0.0) {
        return (0.0, 0.0, 100.0, 100.0);
    }
    if screen_aspect > image_aspect {
        // Écran plus large : pleine largeur, l'image déborde en haut et en bas.
        let h = 100.0 * screen_aspect / image_aspect;
        (0.0, (100.0 - h) / 2.0, 100.0, h)
    } else {
        let w = 100.0 * image_aspect / screen_aspect;
        ((100.0 - w) / 2.0, 0.0, w, 100.0)
    }
}

#[derive(Debug, Default)]
pub struct VignettePlugin;

impl Plugin for VignettePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_vignette)
            .add_systems(Update, show_vignette.run_if(in_state(AppState::InGame)))
            .add_systems(PostUpdate, fit_cover_images.before(UiSystems::Prepare));
    }
}

/// La vignette est-elle affichée pour ces réglages ?
pub fn vignette_shown(settings: &Settings) -> bool {
    settings.vignette && settings.theme != ThemeId::Dark
}

fn spawn_vignette(mut commands: Commands, assets: Res<AssetServer>, settings: Res<Settings>) {
    commands.spawn((
        Vignette,
        DespawnOnExit(AppState::InGame),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            overflow: Overflow::clip(),
            ..default()
        },
        GlobalZIndex(VIGNETTE_Z),
        Pickable::IGNORE,
        visibility(&settings),
        children![(
            CoverImage(IMAGE_ASPECT),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ImageNode::new(assets.load("ui/vignette.png")).with_mode(NodeImageMode::Stretch),
            Pickable::IGNORE,
        )],
    ));
}

/// Recalcule le rectangle `cover` des images selon les proportions de la fenêtre.
fn fit_cover_images(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut images: Query<(&mut Node, &CoverImage)>,
) {
    let Some(window) = window else {
        return;
    };
    let screen = window.width() / window.height();
    for (mut node, cover) in &mut images {
        let (left, top, width, height) = cover_rect(screen, cover.0);
        let wanted = (
            Val::Percent(left),
            Val::Percent(top),
            Val::Percent(width),
            Val::Percent(height),
        );
        if (node.left, node.top, node.width, node.height) != wanted {
            (node.left, node.top, node.width, node.height) = wanted;
        }
    }
}

fn visibility(settings: &Settings) -> Visibility {
    if vignette_shown(settings) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn show_vignette(settings: Res<Settings>, mut vignette: Query<&mut Visibility, With<Vignette>>) {
    if !settings.is_changed() {
        return;
    }
    for mut v in &mut vignette {
        v.set_if_neq(visibility(&settings));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_fills_the_screen_and_keeps_the_aspect() {
        // Écran 16:9 : exactement plein écran.
        let (l, t, w, h) = cover_rect(16.0 / 9.0, IMAGE_ASPECT);
        assert!(l.abs() < 1e-3 && t.abs() < 1e-3);
        assert!((w - 100.0).abs() < 1e-3 && (h - 100.0).abs() < 1e-3);
        // Ultra-large 3440 × 1440 : pleine largeur, rognée en haut et en bas.
        let aspect = 3440.0 / 1440.0;
        let (l, t, w, h) = cover_rect(aspect, IMAGE_ASPECT);
        assert_eq!((l, w), (0.0, 100.0));
        assert!(h > 100.0 && (t + h / 2.0 - 50.0).abs() < 1e-3);
        assert!(((w * aspect) / h - IMAGE_ASPECT).abs() < 1e-3);
        // Écran haut : pleine hauteur, rognée sur les côtés.
        let (l, t, w, h) = cover_rect(0.75, IMAGE_ASPECT);
        assert_eq!((t, h), (0.0, 100.0));
        assert!(w > 100.0 && (l + w / 2.0 - 50.0).abs() < 1e-3);
    }

    #[test]
    fn vignette_follows_the_setting_and_the_theme() {
        let mut settings = Settings::default();
        // Valeur par défaut du JS : activée, en thème clair.
        assert!(vignette_shown(&settings));
        settings.vignette = false;
        assert!(!vignette_shown(&settings));
        settings.vignette = true;
        settings.theme = ThemeId::Dark;
        assert!(!vignette_shown(&settings));
    }
}
