//! Ouverture d'une sauvegarde et écran de chargement (`game/game_loading_overlay.js`,
//! `.gameLoadingOverlay` de `css/states/ingame.scss`).
//!
//! La lecture et le décodage tournent sur l'`AsyncComputeTaskPool` : le menu reste
//! animé pendant qu'une grosse sauvegarde se charge. Écart assumé avec l'original, qui
//! affiche l'écran à chaque ouverture : il n'apparaît ici que si le chargement dépasse
//! [`SHOW_AFTER`], pour ne pas faire clignoter les petites parties. Une fois affiché, il
//! reste jusqu'à la première image de la partie, le temps que le monde soit mis en place.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use shapez_save::storage::SaveDir;
use shapez_sim::SimWorld;
use web_time::{Duration, Instant};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{t, t_raw},
    persistence::settings::Settings,
    sim::NextGame,
    theme::ThemeId,
    ui_kit::{self, font, text, upper},
};

use super::{dialogs::show_info, load_game};

/// Délai avant d'afficher l'écran de chargement.
const SHOW_AFTER: Duration = Duration::from_millis(400);

/// Au-dessus du menu, de ses dialogues et des fenêtres de la partie (`z-index: 9999`).
const Z_INDEX: i32 = 9999;

/// Fond (`$mainBgColor`, `$darkModeGameBackground` en thème sombre).
const BG_DARK: Color = Color::srgb_u8(0x53, 0x58, 0x66);
/// Texte « CHARGEMENT » (`.prefab_LoadingTextWithAnim`).
const LABEL: Color = Color::srgb_u8(0x39, 0x37, 0x47);
/// Astuce (`.prefab_GameHint`) ; en thème sombre `lighten($darkModeGameBackground, 50)`.
const HINT: Color = Color::srgb_u8(0x66, 0x66, 0x66);
const HINT_DARK: Color = Color::srgb_u8(0xd8, 0xda, 0xe0);

/// Côté du disque animé (`::after`, 35 px).
const SPINNER: f32 = 35.0;
/// Durée d'une oscillation du texte et du disque (`1.5s ease-in-out infinite`).
const WOBBLE_PERIOD: f32 = 1.5;

/// Quarts de disque de `loading.svg` : couleur, angle de départ et durée d'un tour.
const ARCS: [(Color, f32, f32); 4] = [
    (
        Color::srgba(
            0x1d as f32 / 255.0,
            0x3f as f32 / 255.0,
            0x72 as f32 / 255.0,
            0.8,
        ),
        0.0,
        1.315_789_5,
    ),
    (
        Color::srgba(
            0x56 as f32 / 255.0,
            0x99 as f32 / 255.0,
            0xd2 as f32 / 255.0,
            0.8,
        ),
        90.0,
        1.754_386,
    ),
    (
        Color::srgba(
            0xd8 as f32 / 255.0,
            0xeb as f32 / 255.0,
            0xf9 as f32 / 255.0,
            0.8,
        ),
        180.0,
        2.631_579,
    ),
    (
        Color::srgba(
            0x71 as f32 / 255.0,
            0xc2 as f32 / 255.0,
            0xcc as f32 / 255.0,
            0.8,
        ),
        270.0,
        5.263_158,
    ),
];

pub(super) fn build(app: &mut App) {
    app.add_systems(Startup, make_quarter)
        .add_systems(Update, poll_load.run_if(in_state(AppState::MainMenu)))
        .add_systems(Update, (spin, wobble))
        // Le monde est en place dès la première image de la partie.
        .add_systems(Update, remove_overlay.run_if(in_state(AppState::InGame)));
}

/// Sauvegarde en cours d'ouverture.
#[derive(Resource, Debug)]
pub(super) struct PendingLoad {
    name: String,
    started: Instant,
    task: Task<Result<SimWorld, String>>,
}

/// Lance l'ouverture de la sauvegarde `name` en tâche de fond.
pub(super) fn start(commands: &mut Commands, dir: Option<&SaveDir>, name: &str) {
    let dir = dir.cloned();
    let file = name.to_owned();
    let task = AsyncComputeTaskPool::get().spawn(async move { load_game(dir.as_ref(), &file) });
    commands.insert_resource(PendingLoad {
        name: name.to_owned(),
        started: Instant::now(),
        task,
    });
}

/// Écran de chargement affiché.
#[derive(Component, Debug)]
struct LoadingOverlay;

/// Disque qui oscille : seul le disque bouge dans le jeu d'origine, le texte reste fixe.
#[derive(Component, Debug)]
struct Wobble {
    age: f32,
}

/// Quart de disque qui tourne d'un tour toutes les `period` secondes.
#[derive(Component, Debug)]
struct SpinnerArc {
    start: f32,
    period: f32,
    age: f32,
}

/// Image d'un quart de disque blanc (en haut à droite), teinté par chaque [`SpinnerArc`].
#[derive(Resource, Debug)]
struct QuarterImage(Handle<Image>);

fn make_quarter(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(QuarterImage(images.add(quarter_image(128))));
}

/// Quart de disque de rayon `0,4 × side` (`scale(0.8)` du SVG) centré dans l'image,
/// bord lissé sur un pixel.
fn quarter_image(side: u32) -> Image {
    let center = side as f32 / 2.0;
    let radius = side as f32 * 0.4;
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - center, center - (y as f32 + 0.5));
            let edge = |d: f32| (d + 0.5).clamp(0.0, 1.0);
            let coverage = edge(radius - dx.hypot(dy)) * edge(dx) * edge(dy);
            data.extend_from_slice(&[255, 255, 255, (coverage * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Relève la sauvegarde décodée, affiche l'écran si elle tarde, et lance la partie.
fn poll_load(
    mut commands: Commands,
    pending: Option<ResMut<PendingLoad>>,
    overlays: Query<Entity, With<LoadingOverlay>>,
    settings: Res<Settings>,
    quarter: Res<QuarterImage>,
    mut next_game: ResMut<NextGame>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Some(mut pending) = pending else {
        return;
    };
    let Some(result) = check_ready(&mut pending.task) else {
        if overlays.is_empty() && pending.started.elapsed() >= SHOW_AFTER {
            spawn_overlay(&mut commands, settings.theme, &quarter.0);
        }
        return;
    };
    commands.remove_resource::<PendingLoad>();
    match result {
        Ok(world) => {
            *next_game = NextGame::Load {
                name: std::mem::take(&mut pending.name),
                world: Box::new(world),
            };
            next.set(AppState::InGame);
        }
        Err(e) => {
            for overlay in &overlays {
                commands.entity(overlay).despawn();
            }
            show_info(
                &mut commands,
                ui_kit::palette(settings.theme),
                t("dialogs.gameLoadFailure.title"),
                format!("{}\n\n{e}", t("dialogs.gameLoadFailure.text")),
            );
        }
    }
}

fn remove_overlay(mut commands: Commands, overlays: Query<Entity, With<LoadingOverlay>>) {
    for overlay in &overlays {
        commands.entity(overlay).despawn();
    }
}

fn spawn_overlay(commands: &mut Commands, theme: ThemeId, quarter: &Handle<Image>) {
    let dark = theme.is_dark();
    let root = commands
        .spawn((
            LoadingOverlay,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(match theme {
                ThemeId::Dark => BG_DARK,
                ThemeId::Light => ui_kit::colors::MAIN_BG,
                ThemeId::Oled => Color::BLACK,
            }),
            GlobalZIndex(Z_INDEX),
        ))
        .id();
    let row = commands
        .spawn((
            ChildOf(root),
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            children![text(
                upper(t("global.loading")),
                font::TEXT,
                if dark { Color::WHITE } else { LABEL },
            )],
        ))
        .id();
    let spinner = commands
        .spawn((
            ChildOf(row),
            Wobble { age: 0.0 },
            Node::default(),
            UiTransform::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(SPINNER);
                n.height = s.px(SPINNER);
            }),
        ))
        .id();
    for (color, start, period) in ARCS {
        commands.spawn((
            ChildOf(spinner),
            SpinnerArc {
                start,
                period,
                age: 0.0,
            },
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            ImageNode::new(quarter.clone()).with_color(color),
            UiTransform::from_rotation(Rot2::degrees(start)),
        ));
    }
    if let Some(hint) = random_tip() {
        commands.spawn((
            ChildOf(root),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.left = s.px(20.0);
                n.right = s.px(20.0);
                n.bottom = s.px(40.0);
            }),
            text(hint, font::PLAIN, if dark { HINT_DARK } else { HINT }),
            TextLayout::justify(Justify::Center),
        ));
    }
}

/// Astuce au hasard (`randomChoice(T.tips)`), si les traductions en ont.
fn random_tip() -> Option<String> {
    let count = (0..).take_while(|i| has_tip(*i)).count();
    if count == 0 {
        return None;
    }
    let nanos = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos() as usize);
    Some(t(&format!("tips.{}", nanos % count)))
}

fn has_tip(i: usize) -> bool {
    let key = format!("tips.{i}");
    t_raw(&key) != key
}

/// Tour des quarts de disque (`animateTransform` de `loading.svg`).
fn spin(time: Res<Time<Real>>, mut arcs: Query<(&mut SpinnerArc, &mut UiTransform)>) {
    for (mut arc, mut transform) in &mut arcs {
        arc.age += time.delta_secs();
        let turn = (arc.age / arc.period).fract();
        transform.rotation = Rot2::degrees(arc.start + 360.0 * turn);
    }
}

/// Oscillation du disque : à mi-parcours, `scale(1.2) rotate(160deg)`.
fn wobble(time: Res<Time<Real>>, mut spinners: Query<(&mut Wobble, &mut UiTransform)>) {
    for (mut spinner, mut transform) in &mut spinners {
        spinner.age += time.delta_secs();
        let f = wobble_amount(spinner.age);
        transform.scale = Vec2::splat(1.0 + 0.2 * f);
        transform.rotation = Rot2::degrees(160.0 * f);
    }
}

/// Avancée vers l'image clé de 50 % (0 au repos, 1 au sommet), en `ease-in-out`.
fn wobble_amount(age: f32) -> f32 {
    let phase = (age / WOBBLE_PERIOD).fract() * 2.0;
    let x = if phase <= 1.0 { phase } else { 2.0 - phase };
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wobble_peaks_halfway_and_rests_at_each_cycle() {
        assert!(wobble_amount(0.0).abs() < 1e-6);
        assert!((wobble_amount(WOBBLE_PERIOD / 2.0) - 1.0).abs() < 1e-6);
        assert!(wobble_amount(WOBBLE_PERIOD * 0.999) < 1e-3);
        assert!((wobble_amount(WOBBLE_PERIOD / 4.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn quarter_fills_the_top_right_quadrant_only() {
        let image = quarter_image(100);
        let data = image.data.expect("pixels");
        let alpha = |x: usize, y: usize| data[(y * 100 + x) * 4 + 3];
        assert_eq!(alpha(70, 30), 255);
        assert_eq!(alpha(30, 30), 0);
        assert_eq!(alpha(70, 70), 0);
        assert_eq!(alpha(95, 5), 0, "hors du rayon");
    }
}
