//! Fenêtre de fin de niveau (port de `hud/parts/unlock_notification.js` et
//! `unlock_notification.scss`).
//!
//! Un niveau de l'histoire terminé ouvre une fenêtre plein écran : « NIVEAU 01 »,
//! « TERMINÉ » en vert, description de la récompense (les `<strong>` en blanc), images
//! des bâtiments débloqués (`ui/building_tutorials/<id>.png`) et bouton « NIVEAU
//! SUIVANT ». La partie est en pause tant qu'elle est ouverte ([`PausesGame`]) et ses
//! entrées sont coupées ([`Modal`]). Le son de déblocage vient de `audio.rs`. Les
//! niveaux du mode libre ne font qu'une notification (`hud/notifications.rs`).

use bevy::{prelude::*, ui_widgets::Activate};
use shapez_sim::{
    hub_goals::{LevelCompleted, Reward},
    placement::SimEvent,
};

use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::shop::OpenPanel,
    i18n::{self, t, tf},
    links::open_link,
    persistence::settings::Settings,
    sim::{Sim, SimEventMsg, SimEventsSet},
    state::{MenuOverlay, PausesGame, Screen},
    ui_kit::{
        ButtonStyle, DialogButtons, DialogKey, DialogSpec, InGameDialog, Modal, RADIUS, UiPalette,
        colors, dialog_button, font, spawn_dialog, styled_button, upper,
    },
};

/// Délai avant que « NIVEAU SUIVANT » soit cliquable quand les astuces sont actives.
const BUTTON_DELAY_SECONDS: f32 = 1.5;

/// Durée des animations d'arrivée du titre et du contenu (`0.5s ease-in-out`).
const ARRIVAL_SECONDS: f32 = 0.5;

/// Texte secondaire (`#aaacaf`).
const DESC_COLOR: Color = Color::srgb_u8(0xaa, 0xac, 0xaf);

#[derive(Debug, Default)]
pub struct UnlockNotificationPlugin;

impl Plugin for UnlockNotificationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                show_for_level.after(SimEventsSet),
                animate_window,
                unlock_button,
            )
                .chain()
                .run_if(in_state(AppState::InGame)),
        )
        .add_observer(on_next_level)
        .add_observer(on_hint_button);
    }
}

/// Fenêtre de fin de niveau ouverte, pour le niveau `level`.
#[derive(Component, Debug)]
pub struct UnlockWindow {
    pub level: u32,
    /// Secondes réelles depuis l'ouverture.
    age: f32,
}

/// Bouton « NIVEAU SUIVANT ».
#[derive(Component, Debug)]
pub struct NextLevelButton {
    /// Cliquable (`.unlocked`).
    pub unlocked: bool,
}

/// Voile sombre du bouton verrouillé, qui se retire vers la droite en 1,5 s.
#[derive(Component, Debug)]
struct ButtonShade;

/// Arrivée animée : le titre tombe du haut, le contenu glisse depuis la gauche.
#[derive(Component, Debug, Clone, Copy)]
enum Arrival {
    /// `translateY` de -50vh (ou -60vh pour le sous-titre).
    Drop(f32),
    /// `translateX` depuis -100vw.
    Slide,
}

/// Bouton d'un dialogue d'astuce ouvert après la fenêtre.
#[derive(Component, Debug, Clone, Copy)]
enum HintButton {
    ShowUpgrades,
    ShowKeybindings,
    /// Vidéo du niveau, à cette adresse.
    WatchVideo(&'static str),
    /// Ferme seulement le dialogue.
    Close,
}

/// Fichiers `ui/building_tutorials/` des bâtiments débloqués par une récompense
/// (`enumHubGoalRewardsToContentUnlocked`).
pub fn reward_images(reward: Reward) -> &'static [&'static str] {
    match reward {
        Reward::CutterAndTrash => &["cutter"],
        Reward::Rotater => &["rotater"],
        Reward::Painter => &["painter"],
        Reward::Mixer => &["mixer"],
        Reward::Stacker => &["stacker"],
        Reward::Balancer => &["balancer"],
        Reward::Tunnel => &["underground_belt"],
        Reward::RotaterCcw => &["rotater-ccw"],
        Reward::Rotater180 => &["rotater-rotate180"],
        Reward::MinerChainable => &["miner-chainable"],
        Reward::UndergroundBeltTier2 => &["underground_belt-tier2"],
        Reward::Splitter => &["balancer-splitter"],
        Reward::Merger => &["balancer-merger"],
        Reward::CutterQuad => &["cutter-quad"],
        Reward::PainterDouble => &["painter-double"],
        Reward::Storage => &["storage"],
        Reward::BeltReader => &["reader"],
        Reward::Display => &["display"],
        Reward::ConstantSignal => &["constant_signal"],
        Reward::LogicGates => &["logic_gate"],
        Reward::Filter => &["filter"],
        Reward::WiresPainterAndLevers => &["painter-quad"],
        Reward::VirtualProcessing
        | Reward::Freeplay
        | Reward::Blueprints
        | Reward::None
        | Reward::NoRewardFreeplay => &[],
    }
}

/// Identifiant JS de la récompense (`enumHubGoalRewards`).
fn reward_id(reward: Reward) -> &'static str {
    match reward {
        Reward::CutterAndTrash => "reward_cutter_and_trash",
        Reward::Rotater => "reward_rotater",
        Reward::Painter => "reward_painter",
        Reward::Mixer => "reward_mixer",
        Reward::Stacker => "reward_stacker",
        Reward::Balancer => "reward_balancer",
        Reward::Tunnel => "reward_tunnel",
        Reward::RotaterCcw => "reward_rotater_ccw",
        Reward::Rotater180 => "reward_rotater_180",
        Reward::MinerChainable => "reward_miner_chainable",
        Reward::UndergroundBeltTier2 => "reward_underground_belt_tier_2",
        Reward::BeltReader => "reward_belt_reader",
        Reward::Splitter => "reward_splitter",
        Reward::CutterQuad => "reward_cutter_quad",
        Reward::PainterDouble => "reward_painter_double",
        Reward::Storage => "reward_storage",
        Reward::Merger => "reward_merger",
        Reward::WiresPainterAndLevers => "reward_wires_painter_and_levers",
        Reward::Display => "reward_display",
        Reward::ConstantSignal => "reward_constant_signal",
        Reward::LogicGates => "reward_logic_gates",
        Reward::VirtualProcessing => "reward_virtual_processing",
        Reward::Filter => "reward_filter",
        Reward::Blueprints => "reward_blueprints",
        Reward::Freeplay => "reward_freeplay",
        Reward::None => "no_reward",
        Reward::NoRewardFreeplay => "no_reward_freeplay",
    }
}

/// Titre « Niveau 01 » : le numéro sur deux chiffres, comme `padStart(2, "0")`.
pub fn level_title(level: u32) -> String {
    tf(
        "ingame.levelCompleteNotification.levelTitle",
        &[("level", &format!("{level:02}"))],
    )
}

/// Découpe un texte traduit en morceaux `(texte, en gras)` selon ses `<strong>`.
pub fn strong_runs(key: &str) -> Vec<(String, bool)> {
    const OPEN: char = '\u{1}';
    const CLOSE: char = '\u{2}';
    let rendered = tf(
        key,
        &[
            ("strong", &OPEN.to_string()),
            ("/strong", &CLOSE.to_string()),
        ],
    );
    let mut runs = Vec::new();
    let mut strong = false;
    let mut current = String::new();
    for c in rendered.chars() {
        if c == OPEN || c == CLOSE {
            if !current.is_empty() {
                runs.push((std::mem::take(&mut current), strong));
            }
            strong = c == OPEN;
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        runs.push((current, strong));
    }
    runs
}

/// Ouvre la fenêtre pour chaque niveau de l'histoire terminé (`showForLevel`).
fn show_for_level(
    mut commands: Commands,
    mut events: MessageReader<SimEventMsg>,
    windows: Query<Entity, With<UnlockWindow>>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
) {
    let Some(done) = events
        .read()
        .filter_map(|SimEventMsg(event)| match *event {
            // Les niveaux du mode libre ne font qu'une notification.
            SimEvent::LevelCompleted(done) if done.reward != Reward::NoRewardFreeplay => Some(done),
            _ => None,
        })
        .last()
    else {
        return;
    };
    for window in &windows {
        commands.entity(window).despawn();
    }
    spawn_window(&mut commands, &assets, done, settings.offer_hints);
}

/// Construit la fenêtre (`#ingame_HUD_UnlockNotification`).
pub fn spawn_window(
    commands: &mut Commands,
    assets: &AssetServer,
    done: LevelCompleted,
    offer_hints: bool,
) -> Entity {
    let root = commands
        .spawn((
            UnlockWindow {
                level: done.level,
                age: 0.0,
            },
            PausesGame,
            Modal::new(false),
            DespawnOnExit(AppState::InGame),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            // `rgba(#333538, 0.98)` sous le motif des dialogues.
            BackgroundColor(Color::srgba_u8(0x33, 0x35, 0x38, 250)),
            // Au-dessus du HUD, sous les dialogues ouverts ensuite.
            GlobalZIndex(900),
        ))
        .id();
    commands.spawn((
        ChildOf(root),
        ImageNode {
            image: assets.load("ui/dialog_bg_pattern.png"),
            image_mode: NodeImageMode::Tiled {
                tile_x: true,
                tile_y: true,
                // 64 px affichés sur 10 px (`top left / D(10px) repeat`).
                stretch_value: 10.0 / 64.0,
            },
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        Pickable::IGNORE,
    ));
    let dialog = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(30.0))),
        ))
        .id();
    spawn_titles(commands, done.level, dialog);
    spawn_reward(commands, assets, done.reward, dialog);
    spawn_next_button(commands, offer_hints, dialog);

    root
}

/// Profil `ease-in-out` entre deux images clés.
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Déplacement à la fraction `f` de l'arrivée, pour un départ à `from` : rebond à
/// `-from / 10` à 50 %, `from / 25` à 75 %, puis 0 (images clés du CSS).
pub fn arrival_offset(from: f32, f: f32) -> f32 {
    let keys = [
        (0.0, from),
        (0.5, -from / 10.0),
        (0.75, from / 25.0),
        (1.0, 0.0),
    ];
    let f = f.clamp(0.0, 1.0);
    for pair in keys.windows(2) {
        let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
        if f <= t1 {
            return v0 + (v1 - v0) * ease((f - t0) / (t1 - t0));
        }
    }
    0.0
}

fn animate_window(
    time: Res<Time<Real>>,
    mut windows: Query<&mut UnlockWindow>,
    mut arrivals: Query<(&Arrival, &mut UiTransform)>,
) {
    let mut youngest = f32::INFINITY;
    for mut window in &mut windows {
        window.age += time.delta_secs();
        youngest = youngest.min(window.age);
    }
    if !youngest.is_finite() || youngest > ARRIVAL_SECONDS + 0.1 {
        return;
    }
    let f = youngest / ARRIVAL_SECONDS;
    for (arrival, mut transform) in &mut arrivals {
        transform.translation = match *arrival {
            Arrival::Drop(from) => Val2::new(Val::ZERO, Val::Vh(arrival_offset(from, f))),
            Arrival::Slide => Val2::new(Val::Vw(arrival_offset(-100.0, f)), Val::ZERO),
        };
    }
}

/// Retire le voile du bouton puis le rend cliquable.
fn unlock_button(
    windows: Query<&UnlockWindow>,
    mut buttons: Query<(&mut NextLevelButton, &ChildOf)>,
    mut shades: Query<(Entity, &mut Node), With<ButtonShade>>,
    mut commands: Commands,
) {
    let Some(age) = windows.iter().map(|w| w.age).reduce(f32::min) else {
        return;
    };
    let f = (age / BUTTON_DELAY_SECONDS).clamp(0.0, 1.0);
    for (entity, mut node) in &mut shades {
        if f >= 1.0 {
            commands.entity(entity).despawn();
        } else {
            node.left = percent(100.0 * f);
        }
    }
    if f >= 1.0 {
        for (mut button, _) in &mut buttons {
            if !button.unlocked {
                button.unlocked = true;
            }
        }
    }
}

/// « NIVEAU SUIVANT » ferme la fenêtre (`requestClose`), puis propose les astuces des
/// niveaux 3 (améliorations) et 5 (contrôles), ou la vidéo du niveau. Le mode créatif, sans
/// tutoriel, ne propose rien.
fn on_next_level(
    activate: On<Activate>,
    buttons: Query<(&NextLevelButton, &ChildOf)>,
    parents: Query<&ChildOf>,
    windows: Query<&UnlockWindow>,
    settings: Res<Settings>,
    // Absent hors partie.
    sim: Option<Res<Sim>>,
    ui: UiPalette,
    mut commands: Commands,
) {
    let Ok((button, _)) = buttons.get(activate.event_target()) else {
        return;
    };
    if !button.unlocked {
        return;
    }
    let Some((root, window)) = parents
        .iter_ancestors(activate.event_target())
        .find_map(|e| windows.get(e).ok().map(|w| (e, w)))
    else {
        return;
    };
    let next_level = window.level + 1;
    commands.entity(root).despawn();
    if sim.is_some_and(|sim| sim.mode().is_creative()) {
        return;
    }
    if settings.offer_hints {
        spawn_hint(&mut commands, ui.get(), next_level);
    }
    if let Some(url) = tutorial_video(next_level) {
        spawn_video_offer(&mut commands, ui.get(), url);
    }
}

/// Bouton d'un dialogue d'astuce : action, style, clé du libellé, touche.
type HintSpec = (HintButton, ButtonStyle, &'static str, Option<KeyCode>);

/// Dialogues d'introduction après la fenêtre (`upgradesIntroduction`,
/// `keybindingsIntroduction`), selon le niveau qui commence.
fn spawn_hint(commands: &mut Commands, palette: &crate::ui_kit::Palette, level: u32) {
    let (id, buttons): (&str, &[HintSpec]) = match level {
        3 => (
            "upgradesIntroduction",
            &[(
                HintButton::ShowUpgrades,
                ButtonStyle::Green,
                "dialogs.buttons.showUpgrades",
                Some(KeyCode::Enter),
            )],
        ),
        5 => (
            "keybindingsIntroduction",
            &[
                (
                    HintButton::ShowKeybindings,
                    ButtonStyle::Dark,
                    "dialogs.buttons.showKeybindings",
                    None,
                ),
                (
                    HintButton::Close,
                    ButtonStyle::Green,
                    "dialogs.buttons.ok",
                    Some(KeyCode::Enter),
                ),
            ],
        ),
        _ => return,
    };
    spawn_hint_dialog(commands, palette, id, buttons);
}

/// Vidéos d'aide sur les câbles et les machines à tout faire (`levelTutorialVideos`).
fn tutorial_video(level: u32) -> Option<&'static str> {
    match level {
        21 => Some("https://www.youtube.com/watch?v=0nUfRLMCcgo"),
        25 => Some("https://www.youtube.com/watch?v=7OCV1g40Iew"),
        26 => Some("https://www.youtube.com/watch?v=gfm6dS1dCoY"),
        _ => None,
    }
}

/// Propose la vidéo du niveau qui commence, même sans astuces, comme dans le JS
/// (`hud/parts/tutorial_video_offer.js`).
fn spawn_video_offer(commands: &mut Commands, palette: &crate::ui_kit::Palette, url: &'static str) {
    // Les vidéos sont en anglais.
    let id = if i18n::current_language().is_none_or(|l| l.id == "en") {
        "tutorialVideoAvailable"
    } else {
        "tutorialVideoAvailableForeignLanguage"
    };
    let buttons = [
        (
            HintButton::Close,
            ButtonStyle::Red,
            "dialogs.buttons.cancel",
            Some(KeyCode::Escape),
        ),
        (
            HintButton::WatchVideo(url),
            ButtonStyle::Green,
            "dialogs.buttons.ok",
            Some(KeyCode::Enter),
        ),
    ];
    spawn_hint_dialog(commands, palette, id, &buttons);
}

/// Ouvre le dialogue `dialogs.<id>` avec ces boutons.
fn spawn_hint_dialog(
    commands: &mut Commands,
    palette: &crate::ui_kit::Palette,
    id: &str,
    buttons: &[HintSpec],
) {
    let parts = spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t(&format!("dialogs.{id}.title")))
            .text(t(&format!("dialogs.{id}.desc")))
            .width(420.0),
    );
    commands.entity(parts.root).insert(InGameDialog);
    for &(hint, style, label, key) in buttons {
        commands.spawn((
            ChildOf(parts.buttons),
            dialog_button(style, t(label), key),
            hint,
        ));
    }
}

fn on_hint_button(
    activate: On<Activate>,
    hints: Query<&HintButton>,
    parents: Query<&ChildOf>,
    rows: Query<&DialogButtons>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
    mut panel: ResMut<OpenPanel>,
    mut commands: Commands,
) {
    let Ok(&hint) = hints.get(activate.event_target()) else {
        return;
    };
    if let Some(row) = parents
        .iter_ancestors(activate.event_target())
        .find_map(|e| rows.get(e).ok())
    {
        commands.entity(row.dialog).try_despawn();
    }
    match hint {
        HintButton::ShowUpgrades => *panel = OpenPanel::Shop,
        HintButton::ShowKeybindings => {
            Screen::Keybindings.open(*state.get(), &mut next, &mut overlay);
        }
        HintButton::WatchVideo(url) => open_link(url),
        HintButton::Close => {}
    }
}

/// Titre du niveau et « TERMINÉ », qui tombent du haut.
fn spawn_titles(commands: &mut Commands, level: u32, dialog: Entity) {
    // Titre et sous-titre : `SuperHeading` en capitales, 40 px ; « TERMINÉ » en vert.
    commands.spawn((
        ChildOf(dialog),
        Arrival::Drop(-50.0),
        UiTransform::from_translation(Val2::new(Val::ZERO, Val::Vh(-50.0))),
        Text::new(upper(level_title(level))),
        TextColor(Color::WHITE),
        TextFont::default(),
        ScaledFont(40.0),
    ));
    commands.spawn((
        ChildOf(dialog),
        Arrival::Drop(-60.0),
        UiTransform::from_translation(Val2::new(Val::ZERO, Val::Vh(-60.0))),
        Text::new(upper(t("ingame.levelCompleteNotification.completed"))),
        TextColor(colors::GREEN),
        TextFont::default(),
        ScaledFont(font::PLAIN),
        ScaledNode::new(|n, s| n.margin = UiRect::new(Val::ZERO, Val::ZERO, s.px(5.0), s.px(20.0))),
    ));
}

/// Description de la récompense et images des bâtiments débloqués, qui glissent de
/// la gauche.
fn spawn_reward(commands: &mut Commands, assets: &AssetServer, reward: Reward, dialog: Entity) {
    // Contenu : description de la récompense et images.
    let contents = commands
        .spawn((
            ChildOf(dialog),
            Arrival::Slide,
            UiTransform::from_translation(Val2::new(Val::Vw(-100.0), Val::ZERO)),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(400.0);
                n.row_gap = s.px(10.0);
            }),
        ))
        .id();
    let desc = commands
        .spawn((
            ChildOf(contents),
            Text::default(),
            TextColor(DESC_COLOR),
            TextFont::default(),
            ScaledFont(font::PLAIN),
            Node {
                align_self: AlignSelf::Stretch,
                ..default()
            },
            ScaledNode::new(|n, s| n.margin = UiRect::bottom(s.px(15.0))),
        ))
        .id();
    let key = format!("storyRewards.{}.desc", reward_id(reward));
    for (run, strong) in strong_runs(&key) {
        commands.spawn((
            ChildOf(desc),
            TextSpan::new(run),
            TextColor(if strong { Color::WHITE } else { DESC_COLOR }),
            TextFont::default(),
            ScaledFont(font::PLAIN),
        ));
    }
    let images = commands
        .spawn((
            ChildOf(contents),
            Node::default(),
            ScaledNode::new(|n, s| n.column_gap = s.px(10.0)),
        ))
        .id();
    for name in reward_images(reward) {
        commands.spawn((
            ChildOf(images),
            ImageNode::new(assets.load(format!("ui/building_tutorials/{name}.png"))),
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(200.0);
                n.height = s.px(200.0);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BoxShadow::new(
                Color::srgba(0.0, 0.0, 0.0, 0.15),
                px(2),
                px(3),
                px(0),
                px(0),
            ),
        ));
    }
}

/// Bouton « NIVEAU SUIVANT ».
fn spawn_next_button(commands: &mut Commands, offer_hints: bool, dialog: Entity) {
    // « NIVEAU SUIVANT » : verrouillé 1,5 s quand les astuces sont actives, avec un
    // voile qui se retire de gauche à droite.
    let button = commands
        .spawn((
            ChildOf(dialog),
            styled_button(
                ButtonStyle::Blue,
                t("ingame.levelCompleteNotification.buttonNextLevel"),
                font::BUTTON,
            ),
            NextLevelButton {
                unlocked: !offer_hints,
            },
            DialogKey(KeyCode::Enter),
        ))
        .insert((
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(10.0), s.px(3.0));
                n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
                n.margin = UiRect::top(s.px(30.0));
            }),
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    if offer_hints {
        commands.spawn((
            ChildOf(button),
            ButtonShade,
            Node {
                position_type: PositionType::Absolute,
                left: percent(0),
                right: percent(0),
                top: percent(0),
                bottom: percent(0),
                ..default()
            },
            BackgroundColor(Color::srgba_u8(0, 10, 20, 204)),
            Pickable::IGNORE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_story_reward_has_its_js_id_and_images_exist_in_the_js() {
        assert_eq!(reward_id(Reward::CutterAndTrash), "reward_cutter_and_trash");
        assert_eq!(reward_images(Reward::CutterAndTrash), &["cutter"]);
        assert_eq!(
            reward_images(Reward::WiresPainterAndLevers),
            &["painter-quad"]
        );
        assert!(reward_images(Reward::Blueprints).is_empty());
    }

    fn app_in_game(offer_hints: bool) -> App {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            UnlockNotificationPlugin,
        ))
        .init_asset::<Image>()
        .add_message::<SimEventMsg>()
        .insert_resource(Settings {
            offer_hints,
            ..default()
        })
        .init_resource::<MenuOverlay>()
        .init_resource::<OpenPanel>()
        .insert_state(AppState::InGame);
        app.update();
        app
    }

    fn complete(app: &mut App, level: u32, reward: Reward) {
        app.world_mut()
            .write_message(SimEventMsg(SimEvent::LevelCompleted(LevelCompleted {
                level,
                reward,
            })));
        app.update();
    }

    fn pauses_game(app: &mut App) -> bool {
        !app.world_mut()
            .run_system_cached(crate::state::no_overlay)
            .unwrap()
    }

    #[test]
    fn completing_a_story_level_opens_the_window_and_pauses_the_game() {
        let mut app = app_in_game(false);
        assert!(!pauses_game(&mut app));
        complete(&mut app, 1, Reward::CutterAndTrash);
        let mut windows = app.world_mut().query::<&UnlockWindow>();
        let levels: Vec<u32> = windows.iter(app.world()).map(|w| w.level).collect();
        assert_eq!(levels, [1]);
        assert!(pauses_game(&mut app));

        // « Niveau suivant » ferme la fenêtre et relance la partie.
        let button = app
            .world_mut()
            .query_filtered::<Entity, With<NextLevelButton>>()
            .single(app.world())
            .unwrap();
        app.world_mut().trigger(Activate { entity: button });
        app.update();
        assert_eq!(windows.iter(app.world()).count(), 0);
        assert!(!pauses_game(&mut app));
    }

    #[test]
    fn the_button_waits_before_closing_when_hints_are_on() {
        let mut app = app_in_game(true);
        complete(&mut app, 4, Reward::Balancer);
        let button = app
            .world_mut()
            .query_filtered::<Entity, With<NextLevelButton>>()
            .single(app.world())
            .unwrap();
        app.world_mut().trigger(Activate { entity: button });
        app.update();
        let mut windows = app.world_mut().query::<&UnlockWindow>();
        assert_eq!(windows.iter(app.world()).count(), 1);
    }

    #[test]
    fn the_wires_level_offers_its_video_even_without_hints() {
        let mut app = app_in_game(false);
        complete(&mut app, 20, Reward::WiresPainterAndLevers);
        let button = app
            .world_mut()
            .query_filtered::<Entity, With<NextLevelButton>>()
            .single(app.world())
            .unwrap();
        app.world_mut().trigger(Activate { entity: button });
        app.update();
        let mut offers = app.world_mut().query::<&HintButton>();
        assert!(
            offers.iter(app.world()).any(
                |b| matches!(b, HintButton::WatchVideo(url) if Some(*url) == tutorial_video(21))
            )
        );
    }

    #[test]
    fn creative_games_offer_neither_hint_nor_video() {
        use shapez_sim::{SimWorld, mode::GameOptions};
        let mut app = app_in_game(false);
        app.insert_resource(Sim(SimWorld::new_game_with(GameOptions::creative(1))));
        complete(&mut app, 20, Reward::WiresPainterAndLevers);
        let button = app
            .world_mut()
            .query_filtered::<Entity, With<NextLevelButton>>()
            .single(app.world())
            .unwrap();
        app.world_mut().trigger(Activate { entity: button });
        app.update();
        let mut offers = app.world_mut().query::<&HintButton>();
        assert_eq!(offers.iter(app.world()).count(), 0);
    }

    #[test]
    fn freeplay_levels_do_not_open_the_window() {
        let mut app = app_in_game(false);
        complete(&mut app, 30, Reward::NoRewardFreeplay);
        let mut windows = app.world_mut().query::<&UnlockWindow>();
        assert_eq!(windows.iter(app.world()).count(), 0);
        assert!(!pauses_game(&mut app));
    }

    #[test]
    fn strong_text_is_split_into_runs() {
        // Sans traductions chargées, `tf` rend la clé telle quelle.
        let runs = strong_runs("storyRewards.reward_cutter_and_trash.desc");
        assert_eq!(runs.len(), 1);
        assert!(!runs[0].1);
    }

    #[test]
    fn arrival_starts_offscreen_bounces_and_lands() {
        assert_eq!(arrival_offset(-50.0, 0.0), -50.0);
        assert!((arrival_offset(-50.0, 0.5) - 5.0).abs() < 1e-4);
        assert!((arrival_offset(-50.0, 0.75) + 2.0).abs() < 1e-4);
        assert_eq!(arrival_offset(-50.0, 1.0), 0.0);
    }
}
