//! Tutoriel des premiers niveaux (port de `hud/parts/interactive_tutorial.js` et
//! `ingame_hud/interactive_tutorial.scss`), avec le réglage `offerHints`.
//!
//! Un panneau en bas à gauche dit quoi faire, avec une animation, aux niveaux 1, 2, 3 et
//! 21. L'étape ([`steps`]) dépend de ce qui est posé sur la carte. Le bâtiment à prendre est
//! mis en évidence dans la barre (`toolbar_ui.rs`) et, une fois en main, la carte montre où
//! le poser ([`guides`]). Aux niveaux 3 à 11, un bouton ouvre la vidéo du niveau
//! ([`video_hints`]). Le mode créatif n'a pas de tutoriel ([`is_offered`]).

mod gif;
mod guides;
mod steps;
mod video_hints;

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    text::{LetterSpacing, LineHeight},
    window::PrimaryWindow,
};

pub use self::gif::FreezeGifs;
use self::gif::GifPlayer;
pub use self::steps::TutorialStep;
use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::building_info::{Segment, rich_text},
    hud::hud_scale::{HudScale, ScaledFont, ScaledNode},
    hud::unlock_notification::ease,
    i18n::{t, t_raw},
    persistence::settings::Settings,
    sim::{Sim, SimEventMsg, SimEventsSet},
    ui_kit::{RADIUS, colors, font, text, upper},
};

/// Largeur du texte et côté de l'animation, puis marge intérieure, en pixels CSS.
const WIDTH: f32 = 150.0;
const PADDING: f32 = 7.0;
/// Largeur totale du panneau (`box-sizing: content-box`).
pub const PANEL_WIDTH: f32 = WIDTH + 2.0 * PADDING;

/// Durée de l'aller-retour du panneau à chaque étape (`0.5s ease-in-out`).
const SLIDE_SECONDS: f32 = 0.5;
/// Les livraisons ne préviennent pas : l'étape est aussi revue à cet intervalle.
const CHECK_SECONDS: f32 = 0.25;

/// Interligne (`10px/13px`) et espace entre les lettres (`0.01em`) des textes du panneau.
const LINE_HEIGHT: LineHeight = LineHeight::RelativeToFont(1.3);
const LETTER_SPACING: f32 = 0.01 * font::SMALL;

const TITLE_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.5);
const TEXT_COLOR: Color = Color::srgb_u8(0xee, 0xee, 0xee);

/// Étape affichée ; `None` sans tutoriel.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CurrentStep(pub Option<TutorialStep>);

/// [`CurrentStep`] est à jour après ce set.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TutorialSet;

#[derive(Debug, Default)]
pub struct TutorialPlugin;

impl Plugin for TutorialPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CurrentStep>()
            .add_systems(OnExit(AppState::InGame), |mut step: ResMut<CurrentStep>| {
                step.0 = None;
            })
            .add_systems(
                Update,
                (
                    update_step.in_set(TutorialSet).after(SimEventsSet),
                    show_step,
                    place_bottom_left,
                    space_letters,
                    slide,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
        gif::build(app);
        guides::build(app);
        video_hints::build(app);
    }
}

/// Les aides de début de partie sont-elles proposées ? Jamais en mode créatif.
pub fn is_offered(settings: &Settings, sim: &Sim) -> bool {
    settings.offer_hints && !sim.mode().is_creative()
}

/// Animation d'une étape, relative au dossier des assets.
fn animation_path(step: TutorialStep) -> String {
    format!("ui/interactive_tutorial/{}.gif", step.id())
}

/// Cherche l'étape en cours quand un bâtiment ou le niveau change, sinon de temps en
/// temps : au niveau 21, il faut parcourir toute l'usine.
fn update_step(
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    mut sim: ResMut<Sim>,
    mut events: MessageReader<SimEventMsg>,
    mut step: ResMut<CurrentStep>,
    mut sfx: MessageWriter<PlaySfx>,
    mut since_check: Local<f32>,
) {
    *since_check += time.delta_secs();
    let changed = events.read().count() > 0 || settings.is_changed();
    if !changed && *since_check < CHECK_SECONDS {
        return;
    }
    *since_check = 0.0;
    // Lire la carte peut générer des chunks, ce qui ne change pas la partie.
    let sim = sim.bypass_change_detection();
    let current = CurrentStep(
        is_offered(&settings, sim)
            .then(|| steps::current_step(&mut sim.0))
            .flatten(),
    );
    if step.set_if_neq(current) && current.0.is_some() {
        sfx.write(PlaySfx(Sfx::TutorialStep));
    }
}

/// Élément ancré en bas à gauche, à 10 px du bord, ou à 50 px sur une fenêtre étroite où
/// la barre des bâtiments passerait dessous (`StyleBelowWidth(1430px)`).
#[derive(Component, Debug)]
struct BottomLeft;

fn bottom_margin(window_width: f32) -> f32 {
    if window_width <= 1430.0 { 50.0 } else { 10.0 }
}

fn place_bottom_left(
    window: Query<&Window, With<PrimaryWindow>>,
    scale: Res<HudScale>,
    mut nodes: Query<&mut Node, With<BottomLeft>>,
) {
    let width = window.single().map_or(f32::INFINITY, Window::width);
    let bottom = scale.px(bottom_margin(width));
    for mut node in &mut nodes {
        if node.bottom != bottom {
            node.bottom = bottom;
        }
    }
}

/// Texte du panneau, dont les lettres sont espacées selon l'échelle.
#[derive(Component, Debug)]
struct SpacedLetters;

fn space_letters(scale: Res<HudScale>, mut texts: Query<&mut LetterSpacing, With<SpacedLetters>>) {
    let wanted = LetterSpacing::Px(LETTER_SPACING * scale.0);
    for mut spacing in &mut texts {
        if *spacing != wanted {
            *spacing = wanted;
        }
    }
}

/// Panneau du tutoriel, refait à chaque étape.
#[derive(Component, Debug, Default)]
struct Panel {
    /// Secondes réelles depuis le changement d'étape.
    age: f32,
}

fn show_step(
    mut commands: Commands,
    step: Res<CurrentStep>,
    assets: Res<AssetServer>,
    panels: Query<Entity, With<Panel>>,
) {
    if !step.is_changed() {
        return;
    }
    for panel in &panels {
        commands.entity(panel).despawn();
    }
    if let Some(step) = step.0 {
        spawn_panel(&mut commands, &assets, step);
    }
}

fn spawn_panel(commands: &mut Commands, assets: &AssetServer, step: TutorialStep) {
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            Panel::default(),
            BottomLeft,
            // Prend la souris, comme `pointer-events: all`.
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.left = s.px(10.0);
                n.width = s.px(PANEL_WIDTH);
                n.padding = UiRect::all(s.px(PADDING));
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            UiTransform::default(),
            BackgroundColor(colors::INGAME_HUD_BG),
        ))
        .with_children(|panel| {
            panel.spawn((
                text(
                    upper(t("ingame.interactiveTutorial.title")),
                    font::SMALL,
                    TITLE_COLOR,
                ),
                LINE_HEIGHT,
                SpacedLetters,
            ));
            panel
                .spawn((
                    text("", font::SMALL, TEXT_COLOR),
                    LINE_HEIGHT,
                    SpacedLetters,
                ))
                .with_children(|desc| {
                    for Segment { text, strong } in description(step) {
                        desc.spawn((
                            TextSpan::new(text),
                            TextFont {
                                weight: if strong {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                },
                                ..default()
                            },
                            ScaledFont(font::SMALL),
                            LINE_HEIGHT,
                            SpacedLetters,
                            TextColor(if strong { colors::BLUE } else { TEXT_COLOR }),
                        ));
                    }
                });
            panel.spawn((
                GifPlayer::new(assets.load(animation_path(step))),
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.margin = UiRect::top(s.px(5.0));
                    n.width = s.px(WIDTH);
                    n.height = s.px(WIDTH);
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
            ));
        });
}

/// Consigne traduite. Les espaces qui suivent un `<br>` disparaissaient en HTML.
fn description(step: TutorialStep) -> Vec<Segment> {
    let raw = t_raw(&format!("ingame.interactiveTutorial.hints.{}", step.id()));
    let lines: Vec<&str> = raw.split("<br>").map(str::trim).collect();
    rich_text(&lines.join("<br>"))
}

/// Le panneau sort par la gauche puis revient, à chaque étape.
fn slide(time: Res<Time<Real>>, mut panels: Query<(&mut Panel, &mut UiTransform)>) {
    for (mut panel, mut transform) in &mut panels {
        if panel.age > SLIDE_SECONDS {
            continue;
        }
        let offset = slide_offset(panel.age / SLIDE_SECONDS);
        transform.translation = Val2::new(percent(-100.0 * offset), Val::ZERO);
        panel.age += time.delta_secs();
        if panel.age > SLIDE_SECONDS {
            transform.translation = Val2::ZERO;
        }
    }
}

/// Part de sa largeur dont le panneau est sorti, à la fraction `f` de l'animation.
fn slide_offset(f: f32) -> f32 {
    ease(1.0 - (2.0 * f.clamp(0.0, 1.0) - 1.0).abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use shapez_core::{Rotation, TilePos};
    use shapez_sim::{
        SimWorld,
        building::BuildingKind,
        mode::GameOptions,
        placement::{Placement, SimCommand},
    };

    fn app(offer_hints: bool) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<self::gif::GifFile>()
            .add_message::<SimEventMsg>()
            .add_message::<PlaySfx>()
            .init_resource::<CurrentStep>()
            .insert_resource(Sim(SimWorld::new_game(1)))
            .insert_resource(Settings {
                offer_hints,
                ..default()
            })
            .add_systems(Update, (update_step, show_step).chain());
        app
    }

    fn panels(app: &mut App) -> usize {
        let mut panels = app.world_mut().query::<&Panel>();
        panels.iter(app.world()).count()
    }

    #[test]
    fn placing_the_building_moves_to_the_next_step() {
        let mut app = app(true);
        app.update();
        let step = |app: &App| app.world().resource::<CurrentStep>().0;
        assert_eq!(step(&app), Some(TutorialStep::Extractor));
        assert_eq!(panels(&mut app), 1);

        let mut sim = app.world_mut().resource_mut::<Sim>();
        let miner = Placement::new(BuildingKind::Miner, TilePos::new(-8, 5), Rotation::R0);
        sim.apply(SimCommand::Place(miner)).unwrap();
        let events: Vec<_> = sim.drain_events().map(SimEventMsg).collect();
        app.world_mut().write_message_batch(events);
        app.update();
        assert_eq!(step(&app), Some(TutorialStep::Conveyor));
        assert_eq!(panels(&mut app), 1);
    }

    #[test]
    fn nothing_shows_without_the_hints_setting() {
        let mut app = app(false);
        app.update();
        assert_eq!(app.world().resource::<CurrentStep>().0, None);
        assert_eq!(panels(&mut app), 0);
    }

    #[test]
    fn creative_games_have_no_tutorial() {
        let mut app = app(true);
        let world = SimWorld::new_game_with(GameOptions::creative(1));
        app.insert_resource(Sim(world));
        app.update();
        assert_eq!(app.world().resource::<CurrentStep>().0, None);
        assert_eq!(panels(&mut app), 0);
    }

    #[test]
    fn the_panel_goes_out_and_comes_back() {
        assert_eq!(slide_offset(0.0), 0.0);
        assert_eq!(slide_offset(0.5), 1.0);
        assert_eq!(slide_offset(1.0), 0.0);
    }

    #[test]
    fn a_narrow_window_raises_the_panel_above_the_toolbar() {
        assert_eq!(bottom_margin(1920.0), 10.0);
        assert_eq!(bottom_margin(1280.0), 50.0);
    }
}
