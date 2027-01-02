//! Informations de débogage en bas à droite, avec F4 (par défaut, réassignable) :
//! `hud/parts/debug_info.js` et `debug_info.scss`. Des lignes en texte blanc gras
//! ombré, sans fond : nombre de ticks écoulés (absent du JS), fréquence des ticks,
//! durée moyenne d'un tick, images par seconde et version (`version @ environnement @
//! commit`). Caché au lancement, comme dans le jeu d'origine ; son état reste le même
//! d'une partie à l'autre tant que le jeu est ouvert.
//!
//! Chaque appui passe à l'étape suivante de [`DebugInfo`] : les valeurs, puis le graphique
//! des images par seconde, puis celui du temps de calcul d'un tick, puis plus rien. Les
//! graphiques n'existent pas dans le jeu d'origine.

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    text::LineHeight,
};

use crate::{
    AppState,
    hud::{
        debug_graphs::{GRAPH_SIZE, History, SAMPLES},
        hud_scale::ScaledNode,
    },
    i18n::tf,
    input::keybindings::{Action, just_pressed},
    persistence::settings::Settings,
    sim::{Sim, TickDuration, fixed_hz},
};

/// Intervalle entre deux mesures, et entre deux mises à jour du texte
/// (`UPDATE_INTERVAL_SECONDS` du JS).
const UPDATE_INTERVAL: f32 = 0.25;

/// `font-size` et `line-height` de `debug_info.scss`, en pixels non mis à l'échelle.
const FONT_SIZE: f32 = 15.0;

/// `grid-gap` de `debug_info.scss`.
const LINE_GAP: f32 = 2.0;

/// Taille des légendes des graphiques.
const CAPTION_SIZE: f32 = 11.0;

#[derive(Debug, Default)]
pub struct FpsCounterPlugin;

impl Plugin for FpsCounterPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        }
        app.init_resource::<DebugInfo>()
            .init_resource::<Histories>()
            .add_systems(OnEnter(AppState::InGame), spawn_counter)
            .add_systems(
                Update,
                (cycle_info, update_counter)
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Ce qui est affiché ; chaque étape garde ce que montrait la précédente.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
enum DebugInfo {
    #[default]
    Hidden,
    /// Les valeurs du moment.
    Values,
    /// En plus, le graphique des images par seconde.
    FpsGraph,
    /// En plus, le graphique du temps de calcul d'un tick.
    AllGraphs,
}

impl DebugInfo {
    /// Étape suivante, au prochain appui.
    fn next(self) -> Self {
        match self {
            Self::Hidden => Self::Values,
            Self::Values => Self::FpsGraph,
            Self::FpsGraph => Self::AllGraphs,
            Self::AllGraphs => Self::Hidden,
        }
    }

    fn visibility(self) -> Visibility {
        if self == Self::Hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        }
    }

    fn shows(self, graph: Graph) -> bool {
        match graph {
            Graph::Fps => matches!(self, Self::FpsGraph | Self::AllGraphs),
            Graph::Tick => self == Self::AllGraphs,
        }
    }

    /// Un graphique caché ne prend pas de place entre les lignes.
    fn display(self, graph: Graph) -> Display {
        if self.shows(graph) {
            Display::Flex
        } else {
            Display::None
        }
    }
}

/// Mesures de la partie en cours. Elles continuent quand rien n'est affiché : un
/// graphique qui s'ouvre montre déjà les dernières secondes.
#[derive(Resource, Debug, Default)]
struct Histories {
    fps: History,
    tick: History,
    /// Temps réel et images depuis la dernière mesure.
    elapsed: f32,
    frames: u32,
}

impl Histories {
    /// Compte une image ; vrai quand une nouvelle mesure vient d'être ajoutée.
    fn frame(&mut self, delta: f32, tick: Option<&mut TickDuration>) -> bool {
        self.elapsed += delta;
        self.frames += 1;
        if self.elapsed < UPDATE_INTERVAL {
            return false;
        }
        self.fps
            .push(Some(f64::from(self.frames) / f64::from(self.elapsed)));
        self.tick.push(tick.and_then(TickDuration::take_recent));
        self.elapsed = 0.0;
        self.frames = 0;
        true
    }
}

/// Racine des informations de débogage.
#[derive(Component, Debug)]
struct FpsCounter;

/// Graphique, sur le nœud qui porte son image.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Graph {
    Fps,
    Tick,
}

impl Graph {
    fn color(self) -> [u8; 3] {
        match self {
            Self::Fps => [0x66, 0xcc, 0xbc],
            Self::Tick => [0xff, 0xb3, 0x4d],
        }
    }

    fn history(self, histories: &Histories) -> &History {
        match self {
            Self::Fps => &histories.fps,
            Self::Tick => &histories.tick,
        }
    }

    /// Légende du haut du graphique : « 60 IPS », « 0.3 ms ».
    fn scale_label(self, top: f64) -> String {
        let key = match self {
            Self::Fps => "port.hud.graphFps",
            Self::Tick => "port.hud.graphTick",
        };
        tf(key, &[("max", &round(top, 6))])
    }

    /// Moyenne sur la durée du graphique : « moy. 60 IPS », « moy. 0.012 ms » ; un tiret
    /// sans mesure.
    fn average_label(self, average: Option<f64>) -> String {
        let (key, digits) = match self {
            Self::Fps => ("port.hud.graphFpsAverage", 1),
            Self::Tick => ("port.hud.graphTickAverage", 3),
        };
        let average = average.map_or_else(|| "-".to_owned(), |a| round(a, digits));
        tf(key, &[("average", &average)])
    }
}

/// Légende d'un graphique, mise à jour avec lui.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum GraphLabel {
    /// Valeur en haut du graphique.
    Scale(Graph),
    /// Moyenne des mesures affichées.
    Average(Graph),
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

/// Texte blanc ombré, sans fond.
fn text(text: String, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            weight: FontWeight::BOLD,
            ..default()
        },
        LineHeight::Px(size),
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
}

/// Graphique vide : l'échelle en haut à gauche, la durée couverte en bas à gauche et la
/// moyenne à droite, du côté que la courbe occupe le moins : les images par seconde restent
/// près du haut, la durée d'un tick près du bas.
fn graph(graph: Graph, info: DebugInfo) -> impl Bundle {
    let span = (SAMPLES as f32 * UPDATE_INTERVAL).round().to_string();
    let (average_top, average_bottom) = match graph {
        Graph::Fps => (Val::Auto, Val::Px(3.0)),
        Graph::Tick => (Val::Px(3.0), Val::Auto),
    };
    let corner = |top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        left: Val::Px(4.0),
        top,
        bottom,
        ..default()
    };
    (
        graph,
        // L'image vient à la première mise à jour.
        ImageNode::default().with_mode(NodeImageMode::Stretch),
        Node {
            display: info.display(graph),
            width: Val::Px(GRAPH_SIZE.x),
            height: Val::Px(GRAPH_SIZE.y),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                GraphLabel::Scale(graph),
                text(String::new(), CAPTION_SIZE),
                corner(Val::Px(3.0), Val::Auto),
            ),
            (
                text(
                    tf("port.hud.graphSpan", &[("seconds", &span)]),
                    CAPTION_SIZE
                ),
                corner(Val::Auto, Val::Px(3.0)),
            ),
            (
                GraphLabel::Average(graph),
                text(String::new(), CAPTION_SIZE),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(4.0),
                    top: average_top,
                    bottom: average_bottom,
                    ..default()
                },
            ),
        ],
    )
}

fn spawn_counter(mut commands: Commands, info: Res<DebugInfo>) {
    // Les mesures d'une autre partie ne comptent pas pour celle-ci.
    commands.insert_resource(Histories::default());
    let line = |content: String| text(content, FONT_SIZE);
    commands.spawn((
        FpsCounter,
        DespawnOnExit(AppState::InGame),
        info.visibility(),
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
            graph(Graph::Tick, *info),
            (Line::Fps, line(String::new())),
            graph(Graph::Fps, *info),
            line(version_line()),
        ],
    ));
}

/// Passe à l'étape suivante quand la touche est pressée.
fn cycle_info(
    keys: Res<ButtonInput<KeyCode>>,
    mut info: ResMut<DebugInfo>,
    mut counter: Query<&mut Visibility, With<FpsCounter>>,
    mut graphs: Query<(&mut Node, &Graph)>,
) {
    if !just_pressed(&keys, Action::ToggleFpsInfo) {
        return;
    }
    *info = info.next();
    for mut v in &mut counter {
        *v = info.visibility();
    }
    for (mut node, graph) in &mut graphs {
        node.display = info.display(*graph);
    }
}

/// Mesure en continu ; met à jour ce qui est affiché à chaque mesure, et aussitôt après
/// un appui.
fn update_counter(
    time: Res<Time<Real>>,
    info: Res<DebugInfo>,
    diagnostics: Res<DiagnosticsStore>,
    settings: Option<Res<Settings>>,
    mut histories: ResMut<Histories>,
    mut tick: Option<ResMut<TickDuration>>,
    sim: Option<Res<Sim>>,
    mut images: ResMut<Assets<Image>>,
    mut lines: Query<(&mut Text, &Line), Without<GraphLabel>>,
    mut graphs: Query<(&mut ImageNode, &Graph)>,
    mut labels: Query<(&mut Text, &GraphLabel)>,
) {
    let measured = histories.frame(time.delta_secs(), tick.as_deref_mut());
    if *info == DebugInfo::Hidden || !(measured || info.is_changed()) {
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
    for (mut node, graph) in &mut graphs {
        if info.shows(*graph) {
            // L'ancienne image est libérée avec sa dernière poignée.
            node.image = images.add(graph.history(&histories).draw(graph.color()));
        }
    }
    for (mut text, label) in &mut labels {
        let (GraphLabel::Scale(graph) | GraphLabel::Average(graph)) = *label;
        if !info.shows(graph) {
            continue;
        }
        let history = graph.history(&histories);
        text.0 = match label {
            GraphLabel::Scale(_) => graph.scale_label(history.scale_top()),
            GraphLabel::Average(_) => graph.average_label(history.average()),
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
    fn key_cycles_values_then_each_graph_then_nothing() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<DebugInfo>()
            .add_systems(Startup, spawn_counter)
            .add_systems(Update, cycle_info);
        app.update();
        // Visible, graphique des images par seconde, graphique du tick.
        for expected in [
            (true, false, false),
            (true, true, false),
            (true, true, true),
            (false, false, false),
            (true, false, false),
        ] {
            let world = app.world_mut();
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::F4);
            app.update();
            let world = app.world_mut();
            let visible = world
                .query_filtered::<&Visibility, With<FpsCounter>>()
                .single(world)
                .is_ok_and(|v| *v != Visibility::Hidden);
            let shown = |world: &mut World, wanted: Graph| {
                world
                    .query::<(&Node, &Graph)>()
                    .iter(world)
                    .any(|(node, graph)| *graph == wanted && node.display != Display::None)
            };
            let fps = shown(world, Graph::Fps);
            let tick = shown(world, Graph::Tick);
            assert_eq!((visible, fps, tick), expected);
        }
    }

    #[test]
    fn graphs_sit_right_below_their_value() {
        let mut app = App::new();
        app.init_resource::<DebugInfo>()
            .add_systems(Startup, spawn_counter);
        app.update();
        let world = app.world_mut();
        let children: Vec<Entity> = world
            .query_filtered::<&Children, With<FpsCounter>>()
            .single(world)
            .expect("compteur affiché")
            .to_vec();
        let line = |i: usize| world.get::<Line>(children[i]).copied();
        let graph = |i: usize| world.get::<Graph>(children[i]).copied();
        assert_eq!(line(2), Some(Line::TickDuration));
        assert_eq!(graph(3), Some(Graph::Tick));
        assert_eq!(line(4), Some(Line::Fps));
        assert_eq!(graph(5), Some(Graph::Fps));
        // La version, seule ligne fixe, reste la dernière.
        assert_eq!(children.len(), 7);
    }

    #[test]
    fn each_graph_has_its_average_label() {
        let mut app = App::new();
        app.init_resource::<DebugInfo>()
            .add_systems(Startup, spawn_counter);
        app.update();
        let world = app.world_mut();
        for graph in [Graph::Fps, Graph::Tick] {
            let parents: Vec<Option<Graph>> = world
                .query::<(&GraphLabel, &ChildOf)>()
                .iter(world)
                .filter(|(label, _)| **label == GraphLabel::Average(graph))
                .map(|(_, parent)| world.get::<Graph>(parent.parent()).copied())
                .collect();
            assert_eq!(parents, [Some(graph)]);
        }
    }

    #[test]
    fn samples_average_the_frames_of_each_interval() {
        let mut histories = Histories::default();
        let measured = (0..16)
            .filter(|_| histories.frame(1.0 / 32.0, None))
            .count();
        assert_eq!(measured, 2);
        let mut expected = History::default();
        expected.push(Some(32.0));
        expected.push(Some(32.0));
        assert_eq!(histories.fps, expected);
    }

    #[test]
    fn version_line_uses_the_crate_version_and_commit() {
        let line = version_line();
        assert!(line.starts_with(concat!(env!("CARGO_PKG_VERSION"), " @ ")));
        assert!(line.ends_with(env!("SHAPEZ_BUILD_COMMIT")));
    }
}
