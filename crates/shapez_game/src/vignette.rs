//! Effet de vignette (port de `hud/parts/vignette_overlay.js` et
//! `ingame_hud/vignette_overlay.scss`) : l'image `ui/vignette.png` étirée sur tout
//! l'écran de la partie, sous le reste du HUD et sans capter la souris. Elle suit le
//! réglage `vignette` et, comme dans le CSS, disparaît avec le thème sombre.

use bevy::{picking::Pickable, prelude::*};

use crate::{AppState, settings::Settings, theme::ThemeId};

/// Sous tous les éléments du HUD.
const VIGNETTE_Z: i32 = -100;

/// Le calque de la vignette.
#[derive(Component, Debug)]
struct Vignette;

#[derive(Debug, Default)]
pub struct VignettePlugin;

impl Plugin for VignettePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_vignette)
            .add_systems(Update, show_vignette.run_if(in_state(AppState::InGame)));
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
            ..default()
        },
        // `center center / cover` : l'image couvre l'écran ; elle est floue et
        // symétrique, l'étirer ne se voit pas.
        ImageNode::new(assets.load("ui/vignette.png")),
        GlobalZIndex(VIGNETTE_Z),
        Pickable::IGNORE,
        visibility(&settings),
    ));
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
