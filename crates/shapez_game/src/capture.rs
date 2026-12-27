//! Pilote de `tools/visual-diff` (feature `capture`, jamais dans une version
//! distribuée) : l'outil envoie des commandes sur l'entrée standard, une ligne de JSON
//! chacune, et attend leur réponse sur la sortie standard.
//!
//! L'outil joue les mêmes commandes dans le jeu d'origine. Pour que les deux montrent le
//! même instant, le temps n'avance ici que par [`Command::Play`], d'un nombre exact de
//! ticks, et tout est arrêté le reste du temps. La souris et le clavier passent par les
//! messages de Bevy, comme s'ils venaient de la fenêtre.
//!
//! Le pilote n'est actif que si `SHAPEZ_CAPTURE` donne la taille de la fenêtre
//! (`1920x1080`).

use std::{
    io::{BufRead, Write},
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::Duration,
};

use bevy::{
    camera::NormalizedRenderTarget,
    ecs::message::MessageUpdateSystems,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
        mouse::{MouseButtonInput, MouseMotion},
    },
    picking::{
        PickingSystems,
        hover::{HoverMap, Hovered},
        pointer::{Location, PointerAction, PointerId, PointerInput},
    },
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    time::{TimeSystems, TimeUpdateStrategy},
    ui::{Checkable, InteractionDisabled, UiGlobalTransform},
    ui_widgets::{Button, Slider},
    window::{CursorMoved, PrimaryWindow, WindowEvent, WindowRef},
    winit::WinitSettings,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shapez_sim::TICKS_PER_SECOND;
use web_time::Instant;

use crate::{
    AppState,
    hud::tutorial::FreezeGifs,
    input::{
        camera::{MainCamera, Zoom, tile_to_world},
        keybindings::key_from_name,
        placement_ui::PlacementState,
    },
    persistence::settings::Settings,
    sim::{NextGame, Sim, max_steps_per_frame},
    state::MenuOverlay,
    ui_kit::Modal,
};

/// Début des lignes de réponse, pour les distinguer des journaux de Bevy.
const REPLY: &str = "@capture ";
/// Attente (réelle) après l'ouverture d'un écran : les images et les polices se
/// chargent en tâche de fond.
const LOAD_TIME: Duration = Duration::from_millis(1500);
/// Images affichées, temps arrêté, avant une capture : interface et textures de la
/// carte ont quelques images de retard sur l'état du jeu.
const FREEZE_FRAMES: u32 = 12;

/// Commande de l'outil. Les coordonnées sont en pixels depuis le coin en haut à gauche.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    /// Repart du menu principal, puis ouvre l'écran demandé.
    Open {
        screen: ScreenName,
        /// Sauvegarde à ouvrir pour `game`, native ou du jeu d'origine.
        save: Option<PathBuf>,
        camera: Option<View>,
    },
    /// Déplace le curseur.
    Move { x: f32, y: f32 },
    /// Appuie sur un bouton de la souris ou le relâche.
    Button { button: MouseSide, down: bool },
    /// Appuie sur une touche physique (`KeyW`, `Digit1`…) ou la relâche.
    Key { code: String, down: bool },
    /// Fait avancer le temps de `frames` images à 60 par seconde, donc d'autant de ticks.
    Play { frames: u32 },
    /// Change des réglages en cours de route, comme l'écran des options.
    Set {
        settings: serde_json::Map<String, serde_json::Value>,
    },
    /// Change la taille de la fenêtre.
    Resize { width: u32, height: u32 },
    /// Écrit une capture d'écran.
    Shot { path: PathBuf },
    /// Répond la liste des éléments d'interface qui réagissent au curseur.
    Inspect,
    /// Répond, pour chaque point, les éléments d'interface survolés.
    Probe { points: Vec<Vec2> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ScreenName {
    Menu,
    Settings,
    Keybindings,
    About,
    Changelog,
    Mods,
    Shapes,
    Game,
}

impl ScreenName {
    fn state(self) -> AppState {
        match self {
            Self::Menu => AppState::MainMenu,
            Self::Settings => AppState::Settings,
            Self::Keybindings => AppState::Keybindings,
            Self::About => AppState::About,
            Self::Changelog => AppState::Changelog,
            Self::Mods => AppState::Mods,
            Self::Shapes => AppState::ShapeGallery,
            Self::Game => AppState::InGame,
        }
    }
}

/// Point de vue : centre en tuiles, zoom au sens du JS.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    x: f32,
    y: f32,
    zoom: f32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum MouseSide {
    Left,
    Middle,
    Right,
}

impl From<MouseSide> for MouseButton {
    fn from(side: MouseSide) -> Self {
        match side {
            MouseSide::Left => Self::Left,
            MouseSide::Middle => Self::Middle,
            MouseSide::Right => Self::Right,
        }
    }
}

/// Élément d'interface qui réagit au curseur.
#[derive(Debug, Serialize)]
struct Element {
    /// Identifiant valable tant que l'écran ne change pas.
    id: u64,
    kind: &'static str,
    /// Textes qu'il contient.
    text: String,
    /// Première image qu'il contient.
    image: Option<String>,
    disabled: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// Ce que le curseur survole en un point.
#[derive(Debug, Clone, Serialize)]
struct Hit {
    /// Identifiants des éléments d'interface ([`Element::id`]).
    elements: Vec<u64>,
    /// En partie : un clic irait-il à la carte, pour y poser un bâtiment ?
    map: bool,
    /// En partie : un clic irait-il à la carte, pour la déplacer (rien en main) ?
    pan: bool,
}

/// Commandes reçues, dans l'ordre.
#[derive(Resource, Debug)]
struct CommandQueue(Mutex<mpsc::Receiver<Command>>);

/// Travail en cours ; [`Work::Idle`] attend la commande suivante.
#[derive(Resource, Debug, Clone)]
enum Work {
    Idle,
    /// Retour au menu principal avant d'ouvrir `target`.
    Resetting {
        target: Target,
        left: bool,
    },
    /// Écran demandé, pas encore affiché.
    Opening {
        target: Target,
    },
    /// Écran affiché, images et polices en cours de chargement.
    Loading {
        target: Target,
        since: Instant,
    },
    Playing {
        frames: u32,
    },
    /// Images à laisser passer, temps arrêté, puis capture.
    Freezing {
        frames: u32,
        path: PathBuf,
    },
    Capturing,
    /// Images à laisser passer avant la réponse vide.
    Waiting {
        frames: u32,
    },
}

#[derive(Debug, Clone)]
struct Target {
    screen: ScreenName,
    save: Option<PathBuf>,
    camera: Option<View>,
}

/// Position du curseur du scénario ; `None` tant qu'il n'est pas entré dans la fenêtre.
#[derive(Resource, Debug, Default)]
struct Cursor(Option<Vec2>);

/// Ajoute le pilote si `SHAPEZ_CAPTURE` est défini.
#[derive(Debug, Default)]
pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        let Ok(size) = std::env::var("SHAPEZ_CAPTURE") else {
            return;
        };
        let (width, height) = parse_size(&size)
            .unwrap_or_else(|| panic!("SHAPEZ_CAPTURE : taille attendue, comme 1920x1080"));
        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        for mut window in windows.iter_mut(app.world_mut()) {
            window.resolution.set_scale_factor_override(Some(1.0));
            window.resolution.set_physical_resolution(width, height);
        }
        app.insert_resource(CommandQueue(Mutex::new(read_commands())))
            .insert_resource(Work::Waiting { frames: 1 })
            .init_resource::<Cursor>()
            // L'outil fige aussi les GIF du jeu d'origine sur leur première vue.
            .insert_resource(FreezeGifs(true))
            // Le temps n'avance qu'avec `Play`.
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(0))
            // Sans gestionnaire de fenêtres (Xvfb), la fenêtre n'a pas le focus : Bevy
            // la ralentirait.
            .insert_resource(WinitSettings::continuous())
            .add_systems(
                First,
                (drive, hold_cursor)
                    .chain()
                    .after(MessageUpdateSystems)
                    .before(TimeSystems)
                    .before(PickingSystems::Input),
            );
    }
}

fn parse_size(size: &str) -> Option<(u32, u32)> {
    let (width, height) = size.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// Lit l'entrée standard dans un fil à part.
fn read_commands() -> mpsc::Receiver<Command> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(command) => {
                    if sender.send(command).is_err() {
                        return;
                    }
                }
                Err(e) => reply(&json!({ "error": format!("{e} : {line}") })),
            }
        }
        // Fin de l'entrée : l'émetteur disparaît, et le jeu se ferme.
    });
    receiver
}

fn reply(answer: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // L'outil a pu s'arrêter : le jeu se fermera à la commande suivante.
    let _ = writeln!(out, "{REPLY}{answer}").and_then(|()| out.flush());
}

fn done() -> Work {
    reply(&json!({}));
    Work::Idle
}

/// Fait avancer le travail en cours d'une image.
fn drive(world: &mut World) {
    world.insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    let mut work = world.resource::<Work>().clone();
    // Les commandes immédiates s'enchaînent dans la même image.
    while matches!(work, Work::Idle) {
        let received = {
            let commands = world.resource::<CommandQueue>();
            let commands = commands.0.lock().unwrap_or_else(|e| e.into_inner());
            commands.recv()
        };
        match received {
            Ok(command) => work = start(world, command),
            Err(_) => {
                world.write_message(AppExit::Success);
                break;
            }
        }
    }
    let next = advance(world, work);
    world.insert_resource(next);
}

fn start(world: &mut World, command: Command) -> Work {
    match command {
        Command::Open {
            screen,
            save,
            camera,
        } => {
            let target = Target {
                screen,
                save,
                camera,
            };
            Work::Resetting {
                target,
                left: false,
            }
        }
        Command::Move { x, y } => {
            move_cursor(world, Vec2::new(x, y));
            done()
        }
        Command::Button { button, down } => {
            let click = MouseButtonInput {
                button: button.into(),
                state: button_state(down),
                window: primary_window(world),
            };
            world.write_message(click);
            world.write_message(WindowEvent::from(click));
            done()
        }
        Command::Key { code, down } => {
            let Some(key_code) = key_code(&code) else {
                reply(&json!({ "error": format!("touche inconnue : {code}") }));
                return Work::Idle;
            };
            let logical_key = logical_key(&code);
            // Comme un vrai clavier, pour les champs de saisie.
            let text = match &logical_key {
                Key::Character(c) if down => Some(c.clone()),
                _ => None,
            };
            let typed = KeyboardInput {
                key_code,
                logical_key,
                state: button_state(down),
                text,
                repeat: false,
                window: primary_window(world),
            };
            world.write_message(typed.clone());
            world.write_message(WindowEvent::from(typed));
            done()
        }
        Command::Play { frames } => Work::Playing { frames },
        Command::Set { settings } => {
            match merged(world.resource::<Settings>(), settings) {
                Ok(settings) => *world.resource_mut::<Settings>() = settings,
                Err(e) => {
                    reply(&json!({ "error": e.to_string() }));
                    return Work::Idle;
                }
            }
            Work::Waiting { frames: 2 }
        }
        Command::Resize { width, height } => {
            let window = primary_window(world);
            if let Some(mut window) = world.get_mut::<Window>(window) {
                window.resolution.set_physical_resolution(width, height);
            }
            Work::Waiting {
                frames: FREEZE_FRAMES,
            }
        }
        Command::Shot { path } => Work::Freezing {
            frames: FREEZE_FRAMES,
            path,
        },
        Command::Inspect => {
            let elements = inspect(world);
            let state = format!("{:?}", world.resource::<State<AppState>>().get());
            let overlay = format!("{:?}", world.resource::<MenuOverlay>());
            reply(&json!({ "state": state, "overlay": overlay, "elements": elements }));
            Work::Idle
        }
        Command::Probe { points } => {
            let hits: Vec<Hit> = points.into_iter().map(|p| probe(world, p)).collect();
            reply(&json!({ "hits": hits }));
            Work::Idle
        }
    }
}

fn advance(world: &mut World, work: Work) -> Work {
    let state = *world.resource::<State<AppState>>().get();
    match work {
        Work::Idle | Work::Capturing => work,
        Work::Resetting {
            target,
            left: false,
        } => {
            // Le démarrage mène tout seul au menu principal. Les dialogues, qui bloquent
            // d'habitude le reste, ne partent pas avec l'écran.
            let dialogs: Vec<Entity> = world
                .query_filtered::<Entity, With<Modal>>()
                .iter(world)
                .collect();
            for dialog in dialogs {
                world.despawn(dialog);
            }
            set_state(world, AppState::Boot);
            Work::Resetting { target, left: true }
        }
        Work::Resetting { target, .. } => {
            if state != AppState::MainMenu {
                return Work::Resetting { target, left: true };
            }
            if target.screen == ScreenName::Game
                && let Err(e) = prepare_game(world, target.save.as_deref())
            {
                reply(&json!({ "error": e }));
                return Work::Idle;
            }
            if target.screen != ScreenName::Menu {
                set_state(world, target.screen.state());
            }
            Work::Opening { target }
        }
        Work::Opening { target } => {
            if state == target.screen.state() {
                Work::Loading {
                    target,
                    since: Instant::now(),
                }
            } else {
                Work::Opening { target }
            }
        }
        Work::Loading { target, since } => {
            if let Some(view) = target.camera {
                set_camera(world, view);
            }
            if since.elapsed() < LOAD_TIME {
                return Work::Loading { target, since };
            }
            if target.screen == ScreenName::Game {
                // Le rendu interpole entre deux ticks et montre donc le précédent : un
                // tick d'avance, et l'image n montre le tick n comme dans le JS.
                world.resource_mut::<Sim>().advance(1);
                // Les animations suivent le temps écoulé depuis le lancement : elles
                // repartent du début avec la partie.
                world.insert_resource(Time::<Real>::default());
            }
            done()
        }
        Work::Playing { frames: 0 } => done(),
        Work::Playing { frames } => {
            // Le début d'une longue attente passe à autant de ticks par image que la
            // simulation en accepte (au-delà, ils seraient perdus) ; la fin, image par
            // image, laisse l'affichage suivre.
            let fast = max_steps_per_frame(TICKS_PER_SECOND);
            let ticks = if frames >= 20 { fast } else { 1 };
            world.insert_resource(TimeUpdateStrategy::FixedTimesteps(ticks));
            Work::Playing {
                frames: frames - ticks,
            }
        }
        Work::Waiting { frames: 0 } => done(),
        Work::Waiting { frames } => Work::Waiting { frames: frames - 1 },
        Work::Freezing { frames: 0, path } => {
            let mut save = save_to_disk(path);
            world.spawn(Screenshot::primary_window()).observe(
                move |captured: On<ScreenshotCaptured>, mut work: ResMut<Work>| {
                    save(captured);
                    *work = done();
                },
            );
            Work::Capturing
        }
        Work::Freezing { frames, path } => Work::Freezing {
            frames: frames - 1,
            path,
        },
    }
}

fn set_state(world: &mut World, state: AppState) {
    world.resource_mut::<NextState<AppState>>().set(state);
}

fn set_camera(world: &mut World, view: View) {
    world.resource_mut::<Zoom>().0 = view.zoom;
    let center = tile_to_world(view.x, view.y);
    let mut cameras = world.query_filtered::<&mut Transform, With<MainCamera>>();
    for mut camera in cameras.iter_mut(world) {
        camera.translation = center.extend(camera.translation.z);
    }
}

/// Prépare la partie de la sauvegarde `save`, ou une nouvelle partie.
fn prepare_game(world: &mut World, save: Option<&std::path::Path>) -> Result<(), String> {
    let Some(path) = save else {
        world.insert_resource(NextGame::Default);
        return Ok(());
    };
    let bytes = std::fs::read(path).map_err(|e| format!("{} : {e}", path.display()))?;
    let save = shapez_save::legacy::import_file(&bytes).map_err(|e| e.to_string())?;
    let (_, sim) = shapez_save::decode(&save.bytes).map_err(|e| e.to_string())?;
    world.insert_resource(NextGame::Load {
        name: "capture".to_owned(),
        world: Box::new(sim),
    });
    Ok(())
}

/// `settings` avec les champs de `changes` remplacés.
fn merged(
    settings: &Settings,
    changes: serde_json::Map<String, serde_json::Value>,
) -> serde_json::Result<Settings> {
    let mut all = serde_json::to_value(settings)?;
    if let Some(all) = all.as_object_mut() {
        all.extend(changes);
    }
    serde_json::from_value(all)
}

/// Ce qui réagit au curseur : boutons, interrupteurs, curseurs, et zones qui changent au
/// survol.
type Interactive = Or<(With<Hovered>, With<Button>, With<Checkable>, With<Slider>)>;

/// Éléments d'interface affichés qui réagissent au curseur.
fn inspect(world: &mut World) -> Vec<Element> {
    let mut nodes = world.query_filtered::<(
        Entity,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
        Has<Button>,
        Has<Checkable>,
        Has<Slider>,
        Has<InteractionDisabled>,
    ), Interactive>();
    let mut elements: Vec<Element> = nodes
        .iter(world)
        .filter(|(_, node, _, visible, ..)| visible.get() && node.size().min_element() > 0.0)
        .map(
            |(entity, node, transform, _, button, checkable, slider, disabled)| {
                let (_, _, center) = transform.to_scale_angle_translation();
                let corner = center - node.size() / 2.0;
                Element {
                    id: entity.to_bits(),
                    kind: match (button, checkable, slider) {
                        (true, ..) => "button",
                        (_, true, _) => "toggle",
                        (.., true) => "slider",
                        _ => "hover",
                    },
                    text: String::new(),
                    image: None,
                    disabled,
                    x: corner.x,
                    y: corner.y,
                    width: node.size().x,
                    height: node.size().y,
                }
            },
        )
        .collect();
    for element in &mut elements {
        let mut texts = Vec::new();
        describe(
            world,
            Entity::from_bits(element.id),
            &mut texts,
            &mut element.image,
        );
        element.text = texts.join(" ");
    }
    elements
}

/// Relève les textes et la première image de `entity` et de ses descendants.
fn describe(world: &World, entity: Entity, texts: &mut Vec<String>, image: &mut Option<String>) {
    if let Some(text) = world.get::<Text>(entity) {
        texts.push(text.0.clone());
    }
    if image.is_none() {
        *image = world
            .get::<ImageNode>(entity)
            .and_then(|node| world.resource::<AssetServer>().get_path(node.image.id()))
            .map(|path| path.to_string());
    }
    if let Some(children) = world.get::<Children>(entity) {
        for &child in children {
            describe(world, child, texts, image);
        }
    }
}

fn primary_window(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("fenêtre principale")
}

/// Déplace le curseur comme le ferait la fenêtre : le message seul, et le même dans
/// [`WindowEvent`], que lit l'interface.
fn move_cursor(world: &mut World, position: Vec2) {
    let window = primary_window(world);
    let previous = world.resource_mut::<Cursor>().0.replace(position);
    let delta = previous.map(|p| position - p);
    if let Some(delta) = delta {
        world.write_message(MouseMotion { delta });
    }
    let moved = CursorMoved {
        window,
        position,
        delta,
    };
    world.write_message(moved.clone());
    world.write_message(WindowEvent::from(moved));
}

/// Place le curseur en `position` et répond ce qu'il survole. Le survol et ce qui en
/// dépend sont recalculés sans dessiner d'image : l'outil sonde des milliers de points.
fn probe(world: &mut World, position: Vec2) -> Hit {
    let window = primary_window(world);
    move_cursor(world, position);
    if let Some(target) = WindowRef::Primary.normalize(Some(window)) {
        world.write_message(PointerInput::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::Window(target),
                position,
            },
            PointerAction::Move { delta: Vec2::ZERO },
        ));
    }
    world.run_schedule(PreUpdate);
    world.run_schedule(Update);
    let hits: Vec<Entity> = world
        .resource::<HoverMap>()
        .get(&PointerId::Mouse)
        .map(|hits| hits.keys().copied().collect())
        .unwrap_or_default();
    let mut nodes = world.query_filtered::<(), With<Node>>();
    let mut interactive = world.query_filtered::<(), Interactive>();
    // Un élément réagit aussi quand le curseur est sur ce qu'il contient.
    let elements = hits
        .iter()
        .flat_map(|&hit| {
            std::iter::successors(Some(hit), |&e| world.get::<ChildOf>(e).map(ChildOf::parent))
        })
        .filter(|&e| interactive.get(world, e).is_ok())
        .map(Entity::to_bits)
        .collect();
    let map = *world.resource::<State<AppState>>().get() == AppState::InGame
        && !world.resource::<PlacementState>().over_ui;
    // Même règle que `left_drag` (`input/camera.rs`).
    let over_node = hits.iter().any(|&e| nodes.get(world, e).is_ok());
    Hit {
        elements,
        map,
        pan: map && !over_node,
    }
}

/// Le vrai curseur ne compte pas : seul celui de l'outil est dans la fenêtre.
fn hold_cursor(cursor: Res<Cursor>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    if window.cursor_position() != cursor.0 {
        window.set_cursor_position(cursor.0);
    }
}

fn button_state(down: bool) -> ButtonState {
    if down {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    }
}

fn key_code(code: &str) -> Option<KeyCode> {
    match code {
        "Escape" => Some(KeyCode::Escape),
        "Enter" => Some(KeyCode::Enter),
        _ => key_from_name(code),
    }
}

/// Touche logique d'un clavier QWERTY.
fn logical_key(code: &str) -> Key {
    let character = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"));
    match (character, code) {
        (Some(c), _) => Key::Character(c.to_lowercase().into()),
        (None, "ShiftLeft") => Key::Shift,
        (None, "ControlLeft") => Key::Control,
        (None, "AltLeft") => Key::Alt,
        (None, "Escape") => Key::Escape,
        (None, "Enter") => Key::Enter,
        _ => Key::Dead(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_match_the_format_written_by_the_tool() {
        let parse = |line: &str| serde_json::from_str::<Command>(line).unwrap();
        assert!(matches!(
            parse(
                r#"{"do":"open","screen":"game","save":"a.bin","camera":{"x":-5,"y":2,"zoom":1.5}}"#
            ),
            Command::Open {
                screen: ScreenName::Game,
                camera: Some(View { zoom: 1.5, .. }),
                ..
            }
        ));
        assert!(matches!(
            parse(r#"{"do":"open","screen":"menu"}"#),
            Command::Open {
                save: None,
                camera: None,
                ..
            }
        ));
        assert!(matches!(
            parse(r#"{"do":"button","button":"left","down":true}"#),
            Command::Button {
                button: MouseSide::Left,
                down: true
            }
        ));
        assert!(matches!(
            parse(r#"{"do":"probe","points":[[1,2],[3,4]]}"#),
            Command::Probe { points } if points[1] == Vec2::new(3.0, 4.0)
        ));
        assert!(serde_json::from_str::<Command>(r#"{"do":"play"}"#).is_err());
    }

    #[test]
    fn settings_change_one_field_at_a_time() {
        let changes = serde_json::from_str(r#"{"theme":"dark","uiScale":"huge"}"#).unwrap();
        let changed = merged(&Settings::default(), changes).unwrap();
        assert_eq!(changed.theme, crate::theme::ThemeId::Dark);
        assert_eq!(changed.offer_hints, Settings::default().offer_hints);
        let wrong = serde_json::from_str(r#"{"theme":"pink"}"#).unwrap();
        assert!(merged(&Settings::default(), wrong).is_err());
    }

    #[test]
    fn keys_follow_a_qwerty_layout() {
        assert_eq!(key_code("Digit4"), Some(KeyCode::Digit4));
        assert_eq!(key_code("Escape"), Some(KeyCode::Escape));
        assert_eq!(key_code("Nope"), None);
        assert_eq!(logical_key("KeyR"), Key::Character("r".into()));
        assert_eq!(logical_key("AltLeft"), Key::Alt);
    }

    #[test]
    fn window_size_is_width_by_height() {
        assert_eq!(parse_size("1280x720"), Some((1280, 720)));
        assert_eq!(parse_size("1280"), None);
    }
}
