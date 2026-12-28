//! Dialogue des statistiques (G, port de `hud/parts/statistics.js`,
//! `statistics_handle.js` et `ingame_hud/statistics.scss`).
//!
//! Onglets PRODUCTION / ARRIVAGE / STOCK avec leur phrase d'explication, puis à droite
//! l'unité (seconde, minute, heure), le tri et l'affichage en liste ou en grille. En
//! liste, chaque forme a sa courbe sur l'historique de `shapez_sim::analytics` et son
//! débit ; en grille, une tuile forme + nombre. Comme dans le JS, la liste est
//! recalculée régulièrement (pas à chaque image) et les nœuds ne sont reconstruits que
//! si l'ordre des formes change.

use std::time::Duration;

use bevy::{
    asset::RenderAssetUsages,
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_core::ShapeId;
use shapez_sim::analytics::{DataSource, SLICE_SECONDS, SLICES};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    hud::shop::{OpenPanel, PanelDialog, glyph_safe, sync_panel_dialog},
    i18n::{format_big_number, t, tf},
    persistence::settings::Settings,
    render::shape_textures::ShapeTextures,
    sim::Sim,
    theme::ThemeId,
    ui_kit::{DialogSpec, Modal, RADIUS, UiPalette, font, text, upper},
};

/// `enumDisplayMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    /// Une ligne par forme, avec la courbe.
    #[default]
    Detailed,
    /// Grille de tuiles.
    Icons,
}

/// `statisticsUnitsSeconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    Second,
    Minute,
    Hour,
}

impl Unit {
    pub fn seconds(self) -> f64 {
        match self {
            Self::Second => 1.0,
            Self::Minute => 60.0,
            Self::Hour => 3600.0,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Second => "second",
            Self::Minute => "minute",
            Self::Hour => "hour",
        }
    }

    /// `iterateUnit`.
    pub fn next(self) -> Self {
        match self {
            Self::Second => Self::Minute,
            Self::Minute => Self::Hour,
            Self::Hour => Self::Second,
        }
    }
}

/// Réglages du dialogue, gardés d'une ouverture à l'autre (comme les attributs
/// `data-*` du JS, qui vivent tant que la partie).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatsView {
    pub source: DataSource,
    pub mode: DisplayMode,
    pub sorted: bool,
    pub unit: Unit,
}

impl Default for StatsView {
    fn default() -> Self {
        Self {
            source: DataSource::Produced,
            mode: DisplayMode::Detailed,
            sorted: true,
            unit: Unit::Second,
        }
    }
}

/// Bouton d'en-tête.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    Source(DataSource),
    Unit,
    Sorted,
    Mode(DisplayMode),
}

impl Filter {
    /// Opacité du bouton (`opacity: 0.25`, 1 si actif, 0.8 pour l'unité).
    fn opacity(self, view: &StatsView) -> f32 {
        let active = match self {
            Self::Source(s) => s == view.source,
            Self::Unit => return 0.8,
            Self::Sorted => view.sorted,
            Self::Mode(m) => m == view.mode,
        };
        if active { 1.0 } else { 0.25 }
    }
}

#[derive(Component, Debug)]
struct Explanation;

/// Zone défilante des formes.
#[derive(Component, Debug)]
struct StatsContent;

/// Compteur d'une forme.
#[derive(Component, Debug, Clone, Copy)]
struct Counter(ShapeId);

/// Courbe d'une forme et dernières valeurs dessinées.
#[derive(Component, Debug, Clone)]
struct Graph {
    shape: ShapeId,
    image: Handle<Image>,
    drawn: Vec<u64>,
}

/// Réglages, thème et formes (épinglées ou non) dans l'ordre d'affichage.
type ListModel = (StatsView, ThemeId, Vec<(ShapeId, bool)>);

/// Modèle affiché : les nœuds ne sont reconstruits que s'il change.
#[derive(Resource, Debug, Default, PartialEq)]
struct Shown(Option<ListModel>);

/// Rafraîchissement de la liste et des courbes (le JS reconstruit chaque seconde).
#[derive(Resource, Debug)]
struct Refresh(Timer);

impl Default for Refresh {
    fn default() -> Self {
        Self(Timer::new(Duration::from_millis(500), TimerMode::Repeating))
    }
}

/// Formes affichées au plus (`Math.min(entries.length, 200)`).
const MAX_ENTRIES: usize = 200;

/// Taille logique d'une courbe (`w`, `h` de `statistics_handle.js`) et sa résolution.
const GRAPH_W: f32 = 270.0;
const GRAPH_H: f32 = 40.0;
const GRAPH_DPI: f32 = 2.0;

const GRAPH_FILL: [u8; 3] = [0xbe, 0xe0, 0xdb];
const GRAPH_STROKE: [u8; 3] = [0x66, 0xcc, 0xbc];

/// Fond des boutons de l'en-tête (`#44484a` ; en sombre, `$darkModeControlsBackground`
/// éclairci de 10 %).
fn filter_bg(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => Color::srgb_u8(0x44, 0x48, 0x4a),
        ThemeId::Dark => Color::srgb_u8(0x5d, 0x62, 0x73),
        ThemeId::Oled => Color::srgb_u8(0x2a, 0x2c, 0x35),
    }
}

#[derive(Debug, Default)]
pub struct StatisticsPlugin;

impl Plugin for StatisticsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StatsView>()
            .init_resource::<Shown>()
            .init_resource::<Refresh>()
            .add_observer(on_filter)
            .add_systems(
                Update,
                (sync_dialog, sync_filters, update_list, scroll)
                    .chain()
                    .after(crate::hud::shop::PanelKeys)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// `formatBigNumber` pour un débit : deux décimales sous 10, une sous 50, puis
/// entiers avec suffixes (`1.2k`).
pub fn format_rate(value: f64) -> String {
    let value = value.max(0.0);
    if value.fract() != 0.0 && value < 10.0 {
        format!("{value:.2}")
    } else if value.fract() != 0.0 && value < 50.0 {
        format!("{value:.1}")
    } else {
        format_big_number(value.floor().min(f64::from(u32::MAX)) as u32)
    }
}

/// Ordre du JS : formes épinglées d'abord ; puis, triées, par nombre décroissant ;
/// à égalité ou sans tri, par code court décroissant (`b.localeCompare(a)`). Le
/// dernier champ accompagne l'entrée sans compter dans l'ordre.
pub fn sort_entries<T>(entries: &mut [(String, u64, bool, T)], sorted: bool) {
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2).then_with(|| {
            if !sorted || a.1 == b.1 {
                b.0.cmp(&a.0)
            } else {
                b.1.cmp(&a.1)
            }
        })
    });
}

/// Valeurs de la courbe, de la plus ancienne à la plus récente tranche complète
/// (`getPastShapeRate(…, statisticsGraphSlices - i - 2)`).
fn graph_values(sim: &Sim, source: DataSource, shape: ShapeId) -> Vec<u64> {
    (0..SLICES - 2)
        .map(|i| sim.hub.analytics.past_count(source, shape, SLICES - i - 2))
        .collect()
}

/// Dessine la courbe comme `statistics_handle.js` : aire remplie en `#bee0db` sous un
/// trait de 1,5 px en `#66ccbc`, de la plus ancienne valeur (à gauche) à la plus
/// récente, prolongée jusqu'au bord droit ; la plus grande valeur (au moins 1) touche
/// le haut. Image RGBA de `w × h` pixels logiques, à `scale` pixels par unité.
pub fn graph_rgba(values: &[u64], w: f32, h: f32, scale: f32) -> (u32, u32, Vec<u8>) {
    let width = (w * scale).round() as u32;
    let height = (h * scale).round() as u32;
    let mut data = vec![0u8; (width * height * 4) as usize];
    if values.is_empty() {
        return (width, height, data);
    }
    let max = values.iter().copied().max().unwrap_or(0).max(1) as f32;
    let slice_width = w / (SLICES as f32 - 1.0);
    // Ligne brisée : bord gauche à 0,75, un point par tranche, puis le bord droit.
    let mut points: Vec<Vec2> = Vec::with_capacity(values.len() + 3);
    let y_of = |v: u64| ((1.0 - v as f32 / max) * h).clamp(0.75, h - 0.75);
    points.push(Vec2::new(0.75, h + 5.0));
    points.push(Vec2::new(0.75, y_of(values[0])));
    for (i, &v) in values.iter().enumerate() {
        points.push(Vec2::new(i as f32 * slice_width, y_of(v)));
    }
    points.push(Vec2::new(w + 100.0, y_of(values[values.len() - 1])));
    let half_line = 0.75;
    for py in 0..height {
        for px in 0..width {
            let p = Vec2::new((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            // Hauteur de la courbe en x, pour le remplissage (anticrénelé en y).
            let curve = curve_y(&points[1..], p.x);
            let fill = if p.x < 0.75 {
                0.0
            } else {
                ((p.y - curve) * scale + 0.5).clamp(0.0, 1.0)
            };
            // Trait : distance aux segments voisins de x.
            let mut d = f32::MAX;
            for seg in points.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                if p.x < a.x.min(b.x) - 2.0 || p.x > a.x.max(b.x) + 2.0 {
                    continue;
                }
                d = d.min(segment_distance(p, a, b));
            }
            let stroke = ((half_line - d) * scale + 0.5).clamp(0.0, 1.0);
            // Le JS trace le trait puis remplit par-dessus.
            let mut rgba = [0.0f32; 4];
            blend(&mut rgba, GRAPH_STROKE, stroke);
            blend(&mut rgba, GRAPH_FILL, fill);
            let i = ((py * width + px) * 4) as usize;
            for c in 0..3 {
                let straight = if rgba[3] > 0.0 {
                    rgba[c] / rgba[3]
                } else {
                    0.0
                };
                data[i + c] = (straight * 255.0).round() as u8;
            }
            data[i + 3] = (rgba[3] * 255.0).round() as u8;
        }
    }
    (width, height, data)
}

/// Mélange « par-dessus » en alpha prémultiplié.
pub(super) fn blend(dst: &mut [f32; 4], color: [u8; 3], alpha: f32) {
    for c in 0..3 {
        dst[c] = f32::from(color[c]) / 255.0 * alpha + dst[c] * (1.0 - alpha);
    }
    dst[3] = alpha + dst[3] * (1.0 - alpha);
}

/// Ordonnée de la ligne brisée (abscisses croissantes) en `x`.
fn curve_y(points: &[Vec2], x: f32) -> f32 {
    for seg in points.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        if x <= b.x {
            if b.x <= a.x {
                return b.y;
            }
            let t = ((x - a.x) / (b.x - a.x)).clamp(0.0, 1.0);
            return a.y + (b.y - a.y) * t;
        }
    }
    points.last().map_or(0.0, |p| p.y)
}

pub(super) fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len = ab.length_squared();
    let t = if len == 0.0 {
        0.0
    } else {
        ((p - a).dot(ab) / len).clamp(0.0, 1.0)
    };
    p.distance(a + ab * t)
}

fn graph_image(values: &[u64]) -> Image {
    let (width, height, data) = graph_rgba(values, GRAPH_W, GRAPH_H, GRAPH_DPI);
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
}

fn source_id(source: DataSource) -> &'static str {
    match source {
        DataSource::Produced => "produced",
        DataSource::Delivered => "delivered",
        DataSource::Stored => "stored",
    }
}

// ---------------------------------------------------------------------------
// Dialogue

fn sync_dialog(
    mut commands: Commands,
    open: Res<OpenPanel>,
    view: Res<StatsView>,
    ui: UiPalette,
    assets: Res<AssetServer>,
    dialogs: Query<(Entity, &PanelDialog)>,
    mut shown: ResMut<Shown>,
    mut refresh: ResMut<Refresh>,
) {
    let existing = dialogs
        .iter()
        .find(|(_, d)| d.0 == OpenPanel::Statistics)
        .map(|(e, _)| e);
    let Some(content) = sync_panel_dialog(
        &mut commands,
        *open,
        OpenPanel::Statistics,
        existing,
        || DialogSpec::new(t("ingame.statistics.title")).width(500.0 + 24.0),
        ui.get(),
    ) else {
        return;
    };
    // Nouvelle ouverture : tout sera reconstruit au prochain passage.
    shown.0 = None;
    let duration = refresh.0.duration();
    refresh.0.set_elapsed(duration);

    let header = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let sources = commands.spawn((Node::default(), ChildOf(header))).id();
    let list = [
        DataSource::Produced,
        DataSource::Delivered,
        DataSource::Stored,
    ];
    for (i, source) in list.into_iter().enumerate() {
        let label = upper(t(&format!(
            "ingame.statistics.dataSources.{}.title",
            source_id(source)
        )));
        spawn_filter(
            &mut commands,
            sources,
            Filter::Source(source),
            FilterFace::Text(label),
            corners(i, list.len()),
            &view,
        );
    }
    let display = commands.spawn((Node::default(), ChildOf(header))).id();
    let buttons = [
        (Filter::Unit, "ui/icons/toggle_unit.png", 15.0, true),
        (Filter::Sorted, "ui/icons/display_sorted.png", 11.5, false),
        (
            Filter::Mode(DisplayMode::Detailed),
            "ui/icons/display_list.png",
            15.0,
            true,
        ),
        (
            Filter::Mode(DisplayMode::Icons),
            "ui/icons/display_icons.png",
            11.5,
            false,
        ),
    ];
    for (filter, icon, size, left) in buttons {
        let button = spawn_filter(
            &mut commands,
            display,
            filter,
            FilterFace::Icon(assets.load(icon), size),
            if left { Corners::Left } else { Corners::Right },
            &view,
        );
        if filter == Filter::Sorted {
            commands
                .entity(button)
                .insert(ScaledNode::new(filter_layout(Corners::Right, true, 5.0)));
        }
    }
    commands.spawn((
        Explanation,
        text(String::new(), font::SMALL, Color::srgb_u8(0xaa, 0xaa, 0xaa)),
        ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(5.0))),
        ChildOf(content),
    ));
    commands.spawn((
        StatsContent,
        Node {
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollPosition::default(),
        ScaledNode::new(|n, s| {
            n.margin = UiRect::top(s.px(10.0));
            n.height = s.px(350.0);
            n.padding = UiRect::right(s.px(4.0));
        }),
        ChildOf(content),
    ));
}

#[derive(Debug, Clone, Copy)]
enum Corners {
    Left,
    Right,
    Both,
    None,
}

fn corners(index: usize, count: usize) -> Corners {
    match (index == 0, index + 1 == count) {
        (true, true) => Corners::Both,
        (true, false) => Corners::Left,
        (false, true) => Corners::Right,
        (false, false) => Corners::None,
    }
}

enum FilterFace {
    Text(String),
    Icon(Handle<Image>, f32),
}

/// Disposition d'un bouton d'en-tête : 20 px de haut, coins arrondis aux extrémités
/// du groupe ; les icônes n'ont pas de marge horizontale mais 30 px de large.
fn filter_layout(
    corners: Corners,
    icon: bool,
    margin_right: f32,
) -> impl Fn(&mut Node, crate::hud::hud_scale::HudScale) + Send + Sync + 'static {
    move |n, s| {
        n.height = s.px(20.0);
        n.min_width = s.px(30.0);
        n.padding = UiRect::axes(s.px(if icon { 0.0 } else { 10.0 }), s.px(1.0));
        n.margin = UiRect::right(s.px(margin_right));
        let r = s.px(RADIUS);
        let zero = px(0);
        n.border_radius = match corners {
            Corners::Left => BorderRadius::new(r, zero, zero, r),
            Corners::Right => BorderRadius::new(zero, r, r, zero),
            Corners::Both => BorderRadius::all(r),
            Corners::None => BorderRadius::ZERO,
        };
    }
}

fn spawn_filter(
    commands: &mut Commands,
    parent: Entity,
    filter: Filter,
    face: FilterFace,
    corners: Corners,
    view: &StatsView,
) -> Entity {
    let alpha = filter.opacity(view);
    let icon = matches!(face, FilterFace::Icon(..));
    let button = commands
        .spawn((
            filter,
            Button,
            ActivateOnPress,
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(filter_layout(corners, icon, 0.0)),
            // Couleur du thème posée par `sync_filters` dès l'ouverture.
            BackgroundColor(filter_bg(ThemeId::Light).with_alpha(alpha)),
            ChildOf(parent),
        ))
        .id();
    match face {
        FilterFace::Text(label) => {
            commands.spawn((
                text(label, font::PLAIN, Color::WHITE),
                TextLayout::no_wrap(),
                ChildOf(button),
            ));
        }
        FilterFace::Icon(image, size) => {
            commands.spawn((
                ImageNode::new(image),
                Node::default(),
                ScaledNode::new(move |n, s| {
                    n.width = s.px(size);
                    n.height = s.px(size);
                }),
                ChildOf(button),
            ));
        }
    }
    button
}

fn on_filter(activate: On<Activate>, filters: Query<&Filter>, mut view: ResMut<StatsView>) {
    let Ok(&filter) = filters.get(activate.event_target()) else {
        return;
    };
    match filter {
        Filter::Source(source) => view.source = source,
        Filter::Unit => view.unit = view.unit.next(),
        Filter::Sorted => view.sorted = !view.sorted,
        Filter::Mode(mode) => view.mode = mode,
    }
}

/// Opacité des boutons et phrase d'explication.
fn sync_filters(
    view: Res<StatsView>,
    settings: Res<Settings>,
    mut filters: Query<(&Filter, &mut BackgroundColor), Without<StatsContent>>,
    mut explanation: Query<&mut Text, With<Explanation>>,
    added: Query<(), Added<Explanation>>,
) {
    if !view.is_changed() && !settings.is_changed() && added.is_empty() {
        return;
    }
    for (filter, mut background) in &mut filters {
        let color = filter_bg(settings.theme).with_alpha(filter.opacity(&view));
        if background.0 != color {
            background.0 = color;
        }
    }
    for mut text in &mut explanation {
        text.0 = t(&format!(
            "ingame.statistics.dataSources.{}.description",
            source_id(view.source)
        ));
    }
}

/// Couleurs des lignes selon le thème.
fn row_colors(theme: ThemeId) -> (Color, Color, Color) {
    match theme {
        // Fond, fond épinglé, compteur.
        ThemeId::Light => (
            Color::srgb_u8(0xf4, 0xf4, 0xf4),
            Color::srgb_u8(0xe3, 0xe5, 0xe9),
            Color::srgb_u8(0x55, 0x59, 0x5a),
        ),
        ThemeId::Dark => (
            crate::ui_kit::DARK.row_bg,
            Color::srgb_u8(0x58, 0x62, 0x74),
            Color::srgb_u8(0xaa, 0xaa, 0xaa),
        ),
        ThemeId::Oled => (
            crate::ui_kit::OLED.row_bg,
            Color::srgb_u8(0x1c, 0x26, 0x38),
            crate::ui_kit::OLED.text_dim,
        ),
    }
}

/// Liste des formes de la source, dans l'ordre d'affichage.
fn entries(sim: &Sim, view: &StatsView) -> Vec<(ShapeId, bool)> {
    let hub = &sim.hub;
    let counts: Vec<(ShapeId, u64)> = match view.source {
        DataSource::Stored => hub.stored_shapes().iter().map(|(&k, &v)| (k, v)).collect(),
        source => hub.analytics.current_counts(source).into_iter().collect(),
    };
    let mut keyed: Vec<(String, u64, bool, ShapeId)> = counts
        .iter()
        .map(|&(id, n)| {
            (
                sim.registry.get(id).short_key(),
                n,
                sim.marks.is_pinned(id),
                id,
            )
        })
        .collect();
    sort_entries(&mut keyed, view.sorted);
    keyed
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|(_, _, pinned, id)| (id, pinned))
        .collect()
}

/// Texte du compteur : stock, ou débit dans l'unité choisie.
fn counter_text(sim: &Sim, view: &StatsView, shape: ShapeId) -> String {
    match view.source {
        DataSource::Stored => {
            format_big_number(u32::try_from(sim.hub.stored(shape)).unwrap_or(u32::MAX))
        }
        source => {
            let rate = sim.hub.analytics.current_count(source, shape) as f64 / SLICE_SECONDS as f64;
            glyph_safe(&tf(
                &format!("ingame.statistics.shapesDisplayUnits.{}", view.unit.id()),
                &[("shapes", &format_rate(rate * view.unit.seconds()))],
            ))
        }
    }
}

fn update_list(
    mut commands: Commands,
    time: Res<Time>,
    open: Res<OpenPanel>,
    view: Res<StatsView>,
    sim: Res<Sim>,
    settings: Res<Settings>,
    content: Query<Entity, With<StatsContent>>,
    mut shown: ResMut<Shown>,
    mut refresh: ResMut<Refresh>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    mut counters: Query<(&Counter, &mut Text)>,
    mut graphs: Query<&mut Graph>,
) {
    if *open != OpenPanel::Statistics {
        return;
    }
    let Ok(content) = content.single() else {
        return;
    };
    refresh.0.tick(time.delta());
    if !refresh.0.just_finished() && !view.is_changed() && shown.0.is_some() {
        return;
    }
    let list = entries(&sim, &view);
    let model = Some((*view, settings.theme, list.clone()));
    if shown.0 != model {
        shown.0 = model;
        rebuild(
            &mut commands,
            content,
            &sim,
            &view,
            settings.theme,
            &list,
            &mut textures,
            &mut images,
        );
        return;
    }
    // Même liste : compteurs et courbes seulement.
    for (&Counter(shape), mut text) in &mut counters {
        let value = counter_text(&sim, &view, shape);
        if text.0 != value {
            text.0 = value;
        }
    }
    for mut graph in &mut graphs {
        let values = graph_values(&sim, view.source, graph.shape);
        if values != graph.drawn {
            if let Some(mut image) = images.get_mut(&graph.image) {
                *image = graph_image(&values);
            }
            graph.drawn = values;
        }
    }
}

fn rebuild(
    commands: &mut Commands,
    scroll: Entity,
    sim: &Sim,
    view: &StatsView,
    theme: ThemeId,
    list: &[(ShapeId, bool)],
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
) {
    let (row_bg, pinned_bg, counter_color) = row_colors(theme);
    let detailed = view.mode == DisplayMode::Detailed;
    // La zone défilante garde sa taille ; la liste est un enfant reconstruit.
    let mut node = Node {
        width: percent(100),
        min_height: percent(100),
        flex_shrink: 0.0,
        align_content: AlignContent::FlexStart,
        ..default()
    };
    if list.is_empty() {
        node.justify_content = JustifyContent::Center;
        node.align_items = AlignItems::Center;
    } else if detailed {
        node.flex_direction = FlexDirection::Column;
    } else {
        node.display = Display::Grid;
        node.grid_template_columns = RepeatedGridTrack::flex(6, 1.0);
    }
    let mode = view.mode;
    let empty = list.is_empty();
    commands.entity(scroll).despawn_children();
    let content = commands
        .spawn((
            node,
            ScaledNode::new(move |n, s| {
                if empty {
                    return;
                }
                if mode == DisplayMode::Detailed {
                    n.row_gap = s.px(4.0);
                } else {
                    // Rangées de 73 px pour des tuiles de 60 px.
                    n.column_gap = s.px(3.0);
                    n.row_gap = s.px(13.0);
                }
            }),
            ChildOf(scroll),
        ))
        .id();
    if empty {
        commands.spawn((
            text(
                t("ingame.statistics.noShapesProduced"),
                font::PLAIN,
                Color::srgb_u8(0xaa, 0xaa, 0xaa),
            ),
            ChildOf(content),
        ));
        return;
    }
    for &(shape, pinned) in list {
        let icon = textures.get_or_render(*sim.registry.get(shape), images);
        let bg = if pinned { pinned_bg } else { row_bg };
        let value = counter_text(sim, view, shape);
        if detailed {
            let values = graph_values(sim, view.source, shape);
            let image = images.add(graph_image(&values));
            let row = commands
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.padding = UiRect::all(s.px(10.0));
                        n.height = s.px(60.0);
                        n.column_gap = s.px(15.0);
                        n.border_radius = BorderRadius::all(s.px(RADIUS));
                    }),
                    BackgroundColor(bg),
                    ChildOf(content),
                ))
                .id();
            commands.spawn((shape_icon(icon), ChildOf(row)));
            commands.spawn((
                Graph {
                    shape,
                    image: image.clone(),
                    drawn: values,
                },
                ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                Node::default(),
                ScaledNode::new(|n, s| {
                    // Toile de 270 × 40 avec 4 px de bord transparent, remontée de 3 px.
                    n.width = s.px(262.0);
                    n.height = s.px(32.0);
                    n.margin = UiRect::new(s.px(4.0), s.px(4.0), s.px(1.0), s.px(4.0));
                }),
                ChildOf(row),
            ));
            commands.spawn((
                Node {
                    flex_grow: 1.0,
                    justify_content: JustifyContent::FlexEnd,
                    ..default()
                },
                children![(Counter(shape), text(value, font::HEADING, counter_color))],
                ChildOf(row),
            ));
        } else {
            commands.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::all(s.px(5.0));
                    n.height = s.px(60.0);
                    n.row_gap = s.px(5.0);
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                BackgroundColor(bg),
                children![
                    shape_icon(icon),
                    (
                        Counter(shape),
                        text(value, font::SMALL, counter_color),
                        Node {
                            align_self: AlignSelf::FlexEnd,
                            ..default()
                        },
                    ),
                ],
                ChildOf(content),
            ));
        }
    }
}

fn shape_icon(image: Handle<Image>) -> impl Bundle {
    (
        ImageNode::new(image),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(40.0);
            n.height = s.px(40.0);
        }),
    )
}

/// Molette : fait défiler la liste tant que le dialogue est au premier plan.
fn scroll(
    mut wheel: MessageReader<MouseWheel>,
    open: Res<OpenPanel>,
    modals: Query<(), With<Modal>>,
    mut list: Query<&mut ScrollPosition, With<StatsContent>>,
) {
    let usable = *open == OpenPanel::Statistics && modals.iter().count() == 1;
    for event in wheel.read() {
        if !usable {
            continue;
        }
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * 40.0,
            MouseScrollUnit::Pixel => event.y,
        };
        for mut position in &mut list {
            position.y = (position.y - dy).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_follow_format_big_number() {
        assert_eq!(format_rate(0.4), "0.40");
        assert_eq!(format_rate(1.2), "1.20");
        assert_eq!(format_rate(12.34), "12.3");
        assert_eq!(format_rate(72.0), "72");
        assert_eq!(format_rate(3.0), "3");
    }

    #[test]
    fn units_cycle() {
        assert_eq!(Unit::Second.next(), Unit::Minute);
        assert_eq!(Unit::Hour.next(), Unit::Second);
        assert_eq!(Unit::Minute.seconds(), 60.0);
    }

    #[test]
    fn pinned_first_then_count_then_key() {
        let mut e = vec![
            ("A".to_string(), 5, false, ()),
            ("B".to_string(), 9, false, ()),
            ("C".to_string(), 1, true, ()),
            ("D".to_string(), 5, false, ()),
        ];
        sort_entries(&mut e, true);
        let keys: Vec<_> = e.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(keys, ["C", "B", "D", "A"]);
        sort_entries(&mut e, false);
        let keys: Vec<_> = e.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(keys, ["C", "D", "B", "A"]);
    }

    #[test]
    fn graph_spike_on_the_right() {
        // Historique vide sauf la dernière tranche : la courbe est collée en bas
        // puis monte tout à droite, comme sur la capture de référence.
        let mut values = vec![0; SLICES - 2];
        *values.last_mut().unwrap() = 4;
        let (w, h, data) = graph_rgba(&values, GRAPH_W, GRAPH_H, 1.0);
        assert_eq!((w, h), (270, 40));
        let alpha = |x: u32, y: u32| data[((y * w + x) * 4 + 3) as usize];
        // À gauche, le haut est vide et le bas rempli.
        assert_eq!(alpha(100, 5), 0);
        assert!(alpha(100, 39) > 0);
        // Tout à droite, la courbe est en haut : rempli sous le sommet.
        assert!(alpha(268, 20) > 200);
    }

    #[test]
    fn graph_of_constant_values_is_full() {
        let values = vec![3; SLICES - 2];
        let (w, _, data) = graph_rgba(&values, GRAPH_W, GRAPH_H, 1.0);
        let alpha = |x: u32, y: u32| data[((y * w + x) * 4 + 3) as usize];
        assert!(alpha(135, 20) > 200);
    }
}
