//! HUD de jeu : notifications de niveau et d'amélioration, touches
//! générales (vitesse, pause, retour au menu).

use bevy::prelude::*;

use shapez_sim::{
    building::{BuildingKind, Layer, Variant},
    hub_goals::Reward,
    placement::SimEvent,
};

use crate::{
    AppState,
    hud_scale::{ScaledFont, ScaledNode},
    i18n::{building_name, reward_name, tf, upgrade_name},
    keybindings::tk_with,
    placement_ui::{PlacementState, toolbar_key},
    shop::{OpenPanel, roman},
    sim::{GameSpeed, SimEventMsg, SimEventsSet},
    state::MenuOverlay,
};

/// Durée d'affichage d'un message de fin de niveau, en secondes.
const NOTIFICATION_SECONDS: f32 = 6.0;

#[derive(Debug, Default)]
pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Notify>()
            .add_systems(OnEnter(AppState::InGame), spawn_hud)
            .add_systems(
                Update,
                (
                    notify_levels.after(SimEventsSet),
                    game_keys
                        .before(crate::camera::CameraSet)
                        .before(crate::shop::PanelKeys),
                )
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Message court affiché dans la pile des notifications (`ingame_HUD_Notifications`).
#[derive(Message, Debug, Clone)]
pub struct Notify(pub String);

#[derive(Component, Debug)]
struct NotificationText;

#[derive(Component, Debug)]
struct NotificationTimer(Timer);

/// Notification en bas à droite : fond `rgba(#333438, 0.8)`, texte blanc de 10 px,
/// 150 px de large (`notifications.scss`).
fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        NotificationText,
        NotificationTimer(Timer::from_seconds(0.0, TimerMode::Once)),
        Text::new(""),
        TextColor(Color::WHITE),
        TextFont::default(),
        ScaledFont(10.0),
        BackgroundColor(Color::srgba_u8(0x33, 0x34, 0x38, 204)),
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.bottom = s.px(60.0);
            n.right = s.px(10.0);
            n.width = s.px(150.0);
            n.padding = UiRect::axes(s.px(10.0), s.px(7.0));
            n.border_radius = BorderRadius::all(s.px(6.0));
        }),
    ));
}

/// Bâtiments débloqués par une récompense, avec leur touche, pour la notification.
fn unlocked_buildings(reward: Reward) -> Vec<String> {
    let kinds: &[BuildingKind] = match reward {
        Reward::CutterAndTrash => &[BuildingKind::Cutter, BuildingKind::Trash],
        Reward::Rotater => &[BuildingKind::Rotater],
        Reward::Painter => &[BuildingKind::Painter],
        Reward::Mixer => &[BuildingKind::Mixer],
        Reward::Stacker => &[BuildingKind::Stacker],
        Reward::Balancer => &[BuildingKind::Balancer],
        Reward::Tunnel => &[BuildingKind::UndergroundBelt],
        Reward::Storage => &[BuildingKind::Storage],
        Reward::WiresPainterAndLevers => &[
            BuildingKind::Wire,
            BuildingKind::WireTunnel,
            BuildingKind::Lever,
        ],
        Reward::ConstantSignal => &[BuildingKind::ConstantSignal],
        Reward::LogicGates => &[BuildingKind::LogicGate, BuildingKind::Transistor],
        _ => &[],
    };
    kinds
        .iter()
        .filter_map(|&kind| {
            let key = toolbar_key(kind)?;
            let template = if kind.layer() == Layer::Wires {
                "port.notify.buildingKeyWires"
            } else {
                "port.notify.buildingKey"
            };
            let name = building_name(kind, Variant::Default);
            Some(tk_with(template, &[("name", &name), ("key", &key)]))
        })
        .collect()
}

fn notify_levels(
    time: Res<Time>,
    mut events: MessageReader<SimEventMsg>,
    mut notes: MessageReader<Notify>,
    mut text: Single<(&mut Text, &mut NotificationTimer, &mut Node), With<NotificationText>>,
) {
    let (text, timer, node) = &mut *text;
    for Notify(message) in notes.read() {
        text.0.clone_from(message);
        timer.0 = Timer::from_seconds(NOTIFICATION_SECONDS, TimerMode::Once);
    }
    for SimEventMsg(event) in events.read() {
        let message = match *event {
            SimEvent::LevelCompleted(done) if done.reward == Reward::NoRewardFreeplay => tf(
                "ingame.notifications.freeplayLevelComplete",
                &[("level", &done.level.to_string())],
            ),
            SimEvent::LevelCompleted(done) => {
                let mut m = format!(
                    "{} {}",
                    tf(
                        "ingame.notifications.freeplayLevelComplete",
                        &[("level", &done.level.to_string())],
                    ),
                    tf(
                        "ingame.levelCompleteNotification.unlockText",
                        &[("reward", &reward_name(done.reward))],
                    )
                );
                let buildings = unlocked_buildings(done.reward);
                if !buildings.is_empty() {
                    m.push('\n');
                    m.push_str(&tf(
                        "port.notify.newBuildings",
                        &[("list", &buildings.join(", "))],
                    ));
                }
                m
            }
            SimEvent::UpgradePurchased { kind, level } => tf(
                "port.notify.upgradeBought",
                &[
                    ("name", &upgrade_name(kind)),
                    ("tier", &tf("ingame.shop.tier", &[("x", &roman(level + 1))])),
                ],
            ),
            _ => continue,
        };
        text.0 = message;
        timer.0 = Timer::from_seconds(NOTIFICATION_SECONDS, TimerMode::Once);
    }
    if timer.0.tick(time.delta()).just_finished() {
        text.0.clear();
    }
    let display = if text.0.is_empty() {
        Display::None
    } else {
        Display::Flex
    };
    if node.display != display {
        node.display = display;
    }
}

fn game_keys(
    keys: Res<ButtonInput<KeyCode>>,
    placement: Res<PlacementState>,
    panel: Res<OpenPanel>,
    editor: Res<crate::editing_ui::Editor>,
    mut speed: ResMut<GameSpeed>,
    mut overlay: ResMut<MenuOverlay>,
) {
    // Échap ouvre et ferme le menu pause. Un overlay qui vient de changer (retour des
    // paramètres) a déjà consommé la touche.
    if overlay.is_changed() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && *overlay == MenuOverlay::Pause {
        *overlay = MenuOverlay::None;
        return;
    }
    if overlay.is_open() {
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        speed.0 = if speed.0 == 0 { 1 } else { 0 };
    } else if keys.just_pressed(KeyCode::Tab) {
        // x1 -> x2 -> x4 -> x1
        speed.0 = match speed.0 {
            1 => 2,
            2 => 4,
            _ => 1,
        };
    }
    // Echap ferme d'abord le panneau ouvert, puis désélectionne le bâtiment en cours ;
    // sinon menu pause.
    if keys.just_pressed(KeyCode::Escape)
        && placement.selected.is_none()
        && !panel.is_open()
        && !editor.is_busy()
    {
        *overlay = MenuOverlay::Pause;
    }
}
