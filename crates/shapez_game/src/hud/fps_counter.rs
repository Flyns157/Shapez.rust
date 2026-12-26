//! Informations de débogage en bas à droite, affichées ou cachées avec F4 (par défaut,
//! réassignable) : `hud/parts/debug_info.js` et `debug_info.scss`. Des lignes en
//! texte blanc gras ombré, sans fond : nombre de ticks écoulés (absent du JS), fréquence des
//! ticks, durée moyenne d'un tick, images par seconde et version (`version @ environnement @ commit`). Caché au
//! lancement, comme dans le jeu d'origine ; son état reste le même d'une partie à
//! l'autre tant que le jeu est ouvert.

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    text::LineHeight,
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::tf,
    input::keybindings::{Action, just_pressed},
    persistence::settings::Settings,
    sim::{Sim, TickDuration, fixed_hz},
};

/// Intervalle de mise à jour du texte (`UPDATE_INTERVAL_SECONDS` du JS).
const UPDATE_INTERVAL: f32 = 0.25;

/// `font-size` et `line-height` de `debug_info.scss`, en pixels non mis à l'échelle.
const FONT_SIZE: f32 = 15.0;

/// `grid-gap` de `debug_info.scss`.
const LINE_GAP: f32 = 2.0;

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
struct FpsCounter {
    /// Temps écoulé depuis la dernière mise à jour du texte.
    since_update: f32,
}

/// Ligne du compteur mise à jour périodiquement ; la version ne change pas.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    TickCount,
    TickRate,
    TickDuration,
    Fps,
}

/// « 0.5.0 @ prod @ 8a9f1f7a » (`G_BUILD_VERSION @ G_APP_ENVIRONMENT @
/// G_BUILD_COMMIT_HASH`) : version du `Cargo.toml` et commit lu par `build.rs`.
pub fn version_line() -> String {
    let environment = if cfg!(debug_assertions) {
        "dev"
    } else {
        "prod"
    };
    format!(
        "{} @ {environment} @ {}",
        env!("CARGO_PKG_VERSION"),
        env!("SHAPEZ_BUILD_COMMIT")
    )
}

fn spawn_counter(mut commands: Commands, shown: Res<FpsCounterShown>) {
    let line = |text: String| {
        (
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(FONT_SIZE),
                weight: FontWeight::BOLD,
                ..default()
            },
            LineHeight::Px(FONT_SIZE),
            TextColor(Color::WHITE),
            // `text-shadow: 1px 1px 3px rgba(#000, 0.4)` : Bevy ne floute pas les
            // ombres, l'opacité un peu plus forte compense le flou absent.
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.5),
            },
            TextLayout::new(Justify::Right, LineBreak::NoWrap),
            Pickable::IGNORE,
        )
    };
    commands.spawn((
        FpsCounter {
            // Premier texte dès l'affichage.
            since_update: UPDATE_INTERVAL,
        },
        DespawnOnExit(AppState::InGame),
        visibility(*shown),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: Val::Px(LINE_GAP),
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.bottom = s.px(5.0);
            n.right = s.px(5.0);
        }),
        // Au-dessus des bâtiments et du HUD, sous les dialogues.
        GlobalZIndex(10),
        Pickable::IGNORE,
        children![
            (Line::TickCount, line(String::new())),
            (Line::TickRate, line(String::new())),
            (Line::TickDuration, line(String::new())),
            (Line::Fps, line(String::new())),
            line(version_line()),
        ],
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
    settings: Option<Res<Settings>>,
    tick: Option<Res<TickDuration>>,
    sim: Option<Res<Sim>>,
    mut counter: Query<&mut FpsCounter>,
    mut lines: Query<(&mut Text, &Line)>,
) {
    if !shown.0 {
        return;
    }
    let mut refresh = false;
    for mut state in &mut counter {
        state.since_update += time.delta_secs();
        if state.since_update >= UPDATE_INTERVAL {
            state.since_update = 0.0;
            refresh = true;
        }
    }
    if !refresh {
        return;
    }
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed());
    let rate = fixed_hz(settings.map(|s| s.refresh_rate).unwrap_or_default());
    let ticks = sim.map_or(0, |sim| sim.tick_count());
    let tick_ms = tick.map_or(0.0, |t| t.average_ms);
    for (mut text, line) in &mut lines {
        text.0 = match line {
            Line::TickCount => tf("port.hud.tickCount", &[("ticks", &ticks.to_string())]),
            Line::TickRate => tf("port.hud.tickRate", &[("rate", &rate.to_string())]),
            Line::TickDuration => tf("port.hud.tickDuration", &[("ms", &round(tick_ms, 3))]),
            Line::Fps => fps_label(fps),
        };
    }
}

/// « FPS: 60 (16.67 ms) » ; tirets tant que la mesure manque.
fn fps_label(fps: Option<f64>) -> String {
    let (fps, ms) = values(fps);
    tf("port.hud.fps", &[("fps", &fps), ("ms", &ms)])
}

/// Images par seconde arrondies et durée d'une image en millisecondes.
fn values(fps: Option<f64>) -> (String, String) {
    match fps.filter(|f| *f > 0.0) {
        Some(f) => (format!("{}", f.round()), round(1000.0 / f, 2)),
        None => ("-".to_owned(), "-".to_owned()),
    }
}

/// `round2Digits` / `round3Digits` du JS : arrondi à `digits` décimales, sans zéros
/// inutiles (« 9.9 », pas « 9.90 »).
fn round(value: f64, digits: i32) -> String {
    let factor = 10f64.powi(digits);
    format!("{}", (value * factor).round() / factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_fps_and_give_frame_time() {
        assert_eq!(values(Some(59.6)), ("60".to_owned(), "16.78".to_owned()));
        assert_eq!(values(Some(101.0)), ("101".to_owned(), "9.9".to_owned()));
        assert_eq!(values(Some(0.0)), ("-".to_owned(), "-".to_owned()));
        assert_eq!(values(None), ("-".to_owned(), "-".to_owned()));
    }

    #[test]
    fn round_drops_trailing_zeros_like_the_js() {
        assert_eq!(round(11.32849, 3), "11.328");
        assert_eq!(round(2.5, 3), "2.5");
        assert_eq!(round(0.0, 3), "0");
    }

    #[test]
    fn version_line_uses_the_crate_version_and_commit() {
        let line = version_line();
        assert!(line.starts_with(concat!(env!("CARGO_PKG_VERSION"), " @ ")));
        assert!(line.ends_with(env!("SHAPEZ_BUILD_COMMIT")));
    }
}
