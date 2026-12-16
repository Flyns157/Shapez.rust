//! Compteur d'images par seconde en bas à droite, affiché ou caché avec F4 (par
//! défaut, réassignable) : la ligne « FPS » de `hud/parts/debug_info.js` et
//! `debug_info.scss`. Caché au lancement, comme dans le jeu d'origine ; son état reste
//! le même d'une partie à l'autre tant que le jeu est ouvert.

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
};

use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::tf,
    input::keybindings::{Action, just_pressed},
};

/// Intervalle de mise à jour du texte (`UPDATE_INTERVAL_SECONDS` du JS).
const UPDATE_INTERVAL: f32 = 0.25;

#[derive(Debug, Default)]
pub struct FpsCounterPlugin;

impl Plugin for FpsCounterPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        }
        app.init_resource::<FpsCounterShown>()
            .add_systems(OnEnter(AppState::InGame), spawn_counter)
            .add_systems(
                Update,
                (toggle_counter, update_counter)
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Vrai quand le compteur est affiché.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FpsCounterShown(pub bool);

#[derive(Component, Debug)]
struct FpsCounter;

#[derive(Component, Debug)]
struct FpsText {
    /// Temps écoulé depuis la dernière mise à jour du texte.
    since_update: f32,
}

fn spawn_counter(mut commands: Commands, shown: Res<FpsCounterShown>) {
    commands.spawn((
        FpsCounter,
        DespawnOnExit(AppState::InGame),
        visibility(*shown),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.bottom = s.px(5.0);
            n.right = s.px(5.0);
            n.padding = UiRect::axes(s.px(4.0), s.px(2.0));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        // Fond sombre (`code` de `debug_info.scss`) : le texte blanc reste lisible en
        // thème clair.
        BackgroundColor(Color::srgba(0.2, 0.2, 0.2, 0.75)),
        // Au-dessus des bâtiments et du HUD, sous les dialogues.
        GlobalZIndex(10),
        Pickable::IGNORE,
        children![(
            FpsText {
                // Premier texte dès l'affichage.
                since_update: UPDATE_INTERVAL,
            },
            Text::new(""),
            TextFont {
                weight: FontWeight::BOLD,
                ..default()
            },
            ScaledFont(13.0),
            TextColor(Color::WHITE),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.4),
            },
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )],
    ));
}

fn visibility(shown: FpsCounterShown) -> Visibility {
    if shown.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn toggle_counter(
    keys: Res<ButtonInput<KeyCode>>,
    mut shown: ResMut<FpsCounterShown>,
    mut counter: Query<&mut Visibility, With<FpsCounter>>,
) {
    if !just_pressed(&keys, Action::ToggleFpsInfo) {
        return;
    }
    shown.0 = !shown.0;
    for mut v in &mut counter {
        *v = visibility(*shown);
    }
}

fn update_counter(
    time: Res<Time<Real>>,
    shown: Res<FpsCounterShown>,
    diagnostics: Res<DiagnosticsStore>,
    mut texts: Query<(&mut Text, &mut FpsText)>,
) {
    if !shown.0 {
        return;
    }
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed());
    for (mut text, mut state) in &mut texts {
        state.since_update += time.delta_secs();
        if state.since_update < UPDATE_INTERVAL {
            continue;
        }
        state.since_update = 0.0;
        text.0 = label(fps);
    }
}

/// « FPS: 60 (16.67 ms) » ; tirets tant que la mesure manque.
fn label(fps: Option<f64>) -> String {
    let (fps, ms) = values(fps);
    tf("port.hud.fps", &[("fps", &fps), ("ms", &ms)])
}

/// Images par seconde arrondies et durée d'une image en millisecondes.
fn values(fps: Option<f64>) -> (String, String) {
    match fps.filter(|f| *f > 0.0) {
        Some(f) => (format!("{}", f.round()), format!("{:.2}", 1000.0 / f)),
        None => ("-".to_owned(), "-".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_fps_and_give_frame_time() {
        assert_eq!(values(Some(59.6)), ("60".to_owned(), "16.78".to_owned()));
        assert_eq!(values(Some(0.0)), ("-".to_owned(), "-".to_owned()));
        assert_eq!(values(None), ("-".to_owned(), "-".to_owned()));
    }
}
