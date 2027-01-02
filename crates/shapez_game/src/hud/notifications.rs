//! HUD de jeu : notifications (port de `hud/parts/notifications.js`), touches générales
//! (vitesse, pause, retour au menu). La fenêtre de fin de niveau est dans
//! `unlock_notification.rs`.

use bevy::{input_focus::InputFocus, prelude::*, text::EditableText};

use shapez_sim::{hub_goals::Reward, placement::SimEvent, upgrades::UpgradeKind};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::shop::{OpenPanel, tier_label},
    i18n::{t, tf, upgrade_name},
    input::keybindings::{Action, just_pressed},
    input::placement_ui::PlacementState,
    persistence::saves::LastSave,
    persistence::settings::{Settings, TierNumerals},
    sim::{GameSpeed, Sim, SimEventMsg, SimEventsSet, StepTicks},
    state::MenuOverlay,
    theme::ThemeId,
};

/// Durée de vie d'une notification, en secondes (`notificationDuration`).
pub const NOTIFICATION_SECONDS: f32 = 3.0;

#[derive(Debug, Default)]
pub struct NotificationsPlugin;

impl Plugin for NotificationsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Notify>()
            .init_resource::<AvailableUpgrades>()
            .add_systems(OnEnter(AppState::InGame), spawn_hud)
            .add_systems(
                Update,
                (
                    (
                        notify_sim_events.after(SimEventsSet),
                        notify_autosave,
                        notify_new_upgrades,
                        show_notifications,
                    )
                        .chain(),
                    animate_notifications,
                    game_keys
                        .before(crate::input::camera::CameraSet)
                        .before(crate::hud::shop::PanelKeys),
                )
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Type d'une notification (`enumNotificationType`) : choisit son icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    Saved,
    Upgrade,
    Success,
    Error,
}

impl NotificationKind {
    /// `ui/icons/notification_<type>.png`.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Saved => "ui/icons/notification_saved.png",
            Self::Upgrade => "ui/icons/notification_upgrade.png",
            Self::Success => "ui/icons/notification_success.png",
            Self::Error => "ui/icons/notification_error.png",
        }
    }
}

/// Message court ajouté à la pile des notifications (`hud.signals.notification`).
#[derive(Message, Debug, Clone)]
pub struct Notify(pub String, pub NotificationKind);

/// Pile des notifications, en bas à droite (`#ingame_HUD_Notifications`).
#[derive(Component, Debug)]
struct NotificationStack;

/// Une notification affichée, avec son âge en secondes réelles.
#[derive(Component, Debug, Default)]
pub struct Notification {
    age: f32,
}

/// Nombre d'améliorations achetables à la dernière image, pour annoncer les nouvelles
/// (badge du bouton des améliorations, `HUDGameMenu.update`).
#[derive(Resource, Debug, Default)]
struct AvailableUpgrades(Option<usize>);

fn spawn_hud(mut commands: Commands, mut available: ResMut<AvailableUpgrades>) {
    available.0 = None;
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        NotificationStack,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.bottom = s.px(60.0);
            n.right = s.px(10.0);
        }),
        // Au-dessus du HUD, sous les dialogues.
        GlobalZIndex(500),
        Pickable::IGNORE,
    ));
}

/// Fond d'une notification : `rgba(#333438, 0.8)`, `rgba(#55595d, 0.8)` en sombre.
/// Bevy mélange les couleurs en linéaire et non en sRGB comme le navigateur : une
/// opacité de 0,93 redonne sur la carte le gris obtenu par le CSS avec 0,8.
pub(crate) fn notification_bg(theme: ThemeId) -> Color {
    const ALPHA: u8 = 237;
    match theme {
        ThemeId::Light => Color::srgba_u8(0x33, 0x34, 0x38, ALPHA),
        ThemeId::Dark => Color::srgba_u8(0x55, 0x59, 0x5d, ALPHA),
        ThemeId::Oled => Color::srgba_u8(0x1a, 0x1b, 0x20, ALPHA),
    }
}

/// Ajoute une notification en bas de la pile (`internalShowNotification`) : 150 px de
/// large, texte blanc de 10 px, icône de 15 px à 8 px du bord gauche.
fn show_notifications(
    mut commands: Commands,
    mut notes: MessageReader<Notify>,
    stack: Single<Entity, With<NotificationStack>>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
) {
    for Notify(message, kind) in notes.read() {
        commands.spawn((
            Notification::default(),
            ChildOf(*stack),
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(150.0);
                n.margin = UiRect::top(s.px(3.0));
                n.padding = UiRect::new(s.px(35.0), s.px(10.0), s.px(7.0), s.px(7.0));
                n.border_radius = BorderRadius::all(s.px(crate::ui_kit::RADIUS));
            }),
            BackgroundColor(notification_bg(settings.theme)),
            UiTransform::default(),
            Pickable::IGNORE,
            children![
                (
                    ImageNode::new(assets.load(kind.icon())),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.left = s.px(8.0);
                        n.width = s.px(15.0);
                        n.height = s.px(15.0);
                    }),
                    Pickable::IGNORE,
                ),
                (
                    Text::new(message.clone()),
                    TextColor(Color::WHITE),
                    TextFont::default(),
                    ScaledFont(crate::ui_kit::font::SMALL),
                    Pickable::IGNORE,
                ),
            ],
        ));
    }
}

/// Opacité et échelle d'une notification à la fraction `f` de sa vie : pleine jusqu'à
/// 87 %, grossit à ×1,05 vers 95 % puis rétrécit à ×0,5 en disparaissant.
pub fn notification_look(f: f32) -> (f32, f32) {
    let f = f.clamp(0.0, 1.0);
    if f <= 0.87 {
        return (1.0, 1.0);
    }
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let opacity = 1.0 - ease((f - 0.87) / 0.13);
    let scale = if f <= 0.95 {
        1.0 + 0.05 * ease((f - 0.87) / 0.08)
    } else {
        1.05 - 0.55 * ease((f - 0.95) / 0.05)
    };
    (opacity, scale)
}

fn animate_notifications(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    mut toasts: Query<(
        Entity,
        &mut Notification,
        &mut BackgroundColor,
        &mut UiTransform,
        &Children,
    )>,
    mut texts: Query<&mut TextColor>,
    mut icons: Query<&mut ImageNode>,
) {
    let bg = notification_bg(settings.theme);
    for (entity, mut toast, mut background, mut transform, children) in &mut toasts {
        toast.age += time.delta_secs();
        if toast.age >= NOTIFICATION_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        let (opacity, scale) = notification_look(toast.age / NOTIFICATION_SECONDS);
        background.0 = bg.with_alpha(bg.alpha() * opacity);
        // `transform-origin: 100% 50%` : le bord droit reste en place.
        *transform = UiTransform {
            translation: Val2::percent(50.0 * (1.0 - scale), 0.0),
            scale: Vec2::splat(scale),
            ..default()
        };
        for &child in children {
            if let Ok(mut color) = texts.get_mut(child) {
                color.0.set_alpha(opacity);
            }
            if let Ok(mut image) = icons.get_mut(child) {
                image.color.set_alpha(opacity);
            }
        }
    }
}

/// Notifications des événements de la partie : niveau du mode libre terminé (les
/// niveaux de l'histoire ouvrent la fenêtre de fin de niveau), amélioration achetée.
fn notify_sim_events(
    settings: Res<Settings>,
    mut events: MessageReader<SimEventMsg>,
    mut notes: MessageWriter<Notify>,
) {
    for SimEventMsg(event) in events.read() {
        if let Some(note) = notification_for(event, settings.upgrade_tier_numerals) {
            notes.write(note);
        }
    }
}

/// Notification d'un événement de la simulation, s'il en a une. `numerals` : chiffres du
/// palier d'une amélioration achetée.
pub fn notification_for(event: &SimEvent, numerals: TierNumerals) -> Option<Notify> {
    match *event {
        SimEvent::LevelCompleted(done) if done.reward == Reward::NoRewardFreeplay => Some(Notify(
            tf(
                "ingame.notifications.freeplayLevelComplete",
                &[("level", &done.level.to_string())],
            ),
            NotificationKind::Success,
        )),
        SimEvent::UpgradePurchased { kind, level } => Some(Notify(
            tf(
                "port.notify.upgradeBought",
                &[
                    ("name", &upgrade_name(kind)),
                    ("tier", &tier_label(level, numerals)),
                ],
            ),
            NotificationKind::Upgrade,
        )),
        _ => None,
    }
}

/// Une sauvegarde réussie, automatique ou demandée, s'annonce aussi (`signals.gameSaved`).
fn notify_autosave(last: Res<LastSave>, mut notes: MessageWriter<Notify>) {
    if last.is_changed() && matches!(last.0, Some(Ok(_))) {
        notes.write(Notify(
            t("ingame.notifications.gameSaved"),
            NotificationKind::Saved,
        ));
    }
}

/// « Une nouvelle amélioration est disponible ! » quand le nombre d'améliorations
/// achetables augmente, avec le son du badge.
fn notify_new_upgrades(
    sim: Option<Res<Sim>>,
    settings: Res<Settings>,
    mut available: ResMut<AvailableUpgrades>,
    mut notes: MessageWriter<Notify>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    let Some(sim) = sim else {
        return;
    };
    // Bouton du shop masqué (`offerHints` avant le niveau 3) : pas de notification. Le
    // compte repart de zéro, et celles déjà disponibles s'annoncent à son apparition,
    // comme `lastRenderAmount` dans `game_menu.js`.
    if !crate::hud::hud_ui::menu_buttons_unlocked(&settings, &sim) {
        if available.0 != Some(0) {
            available.0 = Some(0);
        }
        return;
    }
    let count = UpgradeKind::ALL
        .into_iter()
        .filter(|&kind| sim.hub.can_unlock_upgrade(kind, &sim.registry))
        .count();
    if available.0.is_some_and(|before| count > before) {
        notes.write(Notify(
            t("ingame.notifications.newUpgrade"),
            NotificationKind::Upgrade,
        ));
        sfx.write(PlaySfx(Sfx::BadgeNotification));
    }
    if available.0 != Some(count) {
        available.0 = Some(count);
    }
}

/// Ticks d'un grand pas, au clavier comme sur la barre du mode créatif.
pub const LONG_STEP: i32 = 10;

/// Touches du pas à pas, en ticks.
const STEP_KEYS: [(Action, i32); 4] = [
    (Action::StepTickBack, -1),
    (Action::StepTickForward, 1),
    (Action::StepTenTicksBack, -LONG_STEP),
    (Action::StepTenTicksForward, LONG_STEP),
];

/// Touches qui choisissent une vitesse, dans l'ordre de [`GameSpeed::CHOICES`].
const SPEED_KEYS: [Action; GameSpeed::CHOICES.len()] = [
    Action::SpeedTenth,
    Action::SpeedHalf,
    Action::SpeedNormal,
    Action::SpeedDouble,
    Action::SpeedQuadruple,
];

pub(super) fn game_keys(
    keys: Res<ButtonInput<KeyCode>>,
    placement: Res<PlacementState>,
    panel: Res<OpenPanel>,
    editor: Res<crate::input::editing_ui::Editor>,
    sim: Option<Res<Sim>>,
    mut speed: ResMut<GameSpeed>,
    mut steps: MessageWriter<StepTicks>,
    mut overlay: ResMut<MenuOverlay>,
    focus: Option<Res<InputFocus>>,
    fields: Query<(), With<EditableText>>,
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
    let typing = focus
        .and_then(|focus| focus.get())
        .is_some_and(|entity| fields.contains(entity));
    if typing {
        // Les lettres vont au champ de texte.
    } else if just_pressed(&keys, Action::TogglePause) {
        speed.paused = !speed.paused;
    } else if sim.is_some_and(|sim| sim.mode().is_creative()) {
        // Le contrôle du temps appartient au mode créatif.
        if just_pressed(&keys, Action::CycleGameSpeed) {
            speed.cycle();
        }
        for (action, tenths) in SPEED_KEYS.into_iter().zip(GameSpeed::CHOICES) {
            if just_pressed(&keys, action) {
                speed.set(tenths);
            }
        }
        for (action, ticks) in STEP_KEYS {
            if just_pressed(&keys, action) {
                steps.write(StepTicks(ticks));
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_stay_then_grow_and_fade() {
        assert_eq!(notification_look(0.0), (1.0, 1.0));
        assert_eq!(notification_look(0.87), (1.0, 1.0));
        let (opacity, scale) = notification_look(0.95);
        assert!(opacity < 1.0 && (scale - 1.05).abs() < 1e-4);
        let (opacity, scale) = notification_look(1.0);
        assert!(opacity.abs() < 1e-4 && (scale - 0.5).abs() < 1e-4);
    }

    #[test]
    fn upgrades_and_freeplay_levels_have_their_toast() {
        crate::i18n::tests::use_test_translations();
        let bought = |numerals| {
            let event = SimEvent::UpgradePurchased {
                kind: UpgradeKind::ALL[0],
                level: 1,
            };
            notification_for(&event, numerals).unwrap()
        };
        for numerals in [TierNumerals::Roman, TierNumerals::Arabic] {
            let Notify(text, kind) = bought(numerals);
            assert_eq!(kind, NotificationKind::Upgrade);
            assert!(text.contains(&tier_label(1, numerals)), "{text}");
        }
        let freeplay = notification_for(
            &SimEvent::LevelCompleted(shapez_sim::hub_goals::LevelCompleted {
                level: 30,
                reward: Reward::NoRewardFreeplay,
            }),
            TierNumerals::Roman,
        );
        assert_eq!(freeplay.map(|n| n.1), Some(NotificationKind::Success));
        // Les niveaux de l'histoire ouvrent la fenêtre de fin de niveau, sans toast.
        let story = notification_for(
            &SimEvent::LevelCompleted(shapez_sim::hub_goals::LevelCompleted {
                level: 1,
                reward: Reward::CutterAndTrash,
            }),
            TierNumerals::Roman,
        );
        assert!(story.is_none());
    }

    fn toasts(app: &mut App) -> Vec<String> {
        let mut texts = app
            .world_mut()
            .query_filtered::<(&Text, &ChildOf), Without<Notification>>();
        let mut toasts = app
            .world_mut()
            .query_filtered::<Entity, With<Notification>>();
        let ids: Vec<Entity> = toasts.iter(app.world()).collect();
        texts
            .iter(app.world())
            .filter(|(_, parent)| ids.contains(&parent.parent()))
            .map(|(text, _)| text.0.clone())
            .collect()
    }

    #[test]
    fn saves_stack_toasts_that_expire() {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
        ))
        .init_asset::<Image>()
        .add_message::<Notify>()
        .init_resource::<AvailableUpgrades>()
        .init_resource::<LastSave>()
        .init_resource::<Settings>()
        .insert_state(AppState::InGame)
        .add_systems(OnEnter(AppState::InGame), spawn_hud)
        .add_systems(Update, (notify_autosave, show_notifications).chain());
        app.update();
        assert!(toasts(&mut app).is_empty());

        // Sauvegarde automatique, puis sauvegarde par le bouton : deux toasts empilés.
        app.world_mut().resource_mut::<LastSave>().0 = Some(Ok("partie".into()));
        app.world_mut().write_message(Notify(
            t("ingame.notifications.gameSaved"),
            NotificationKind::Saved,
        ));
        app.update();
        assert_eq!(toasts(&mut app).len(), 2);

        // Elles disparaissent après `NOTIFICATION_SECONDS`.
        let mut old = app.world_mut().query::<&mut Notification>();
        for mut toast in old.iter_mut(app.world_mut()) {
            toast.age = NOTIFICATION_SECONDS;
        }
        app.add_systems(Update, animate_notifications);
        app.update();
        app.update();
        assert!(toasts(&mut app).is_empty());
    }

    /// Chaque action du temps a sa touche ; aucune ne répond en survie, sauf la pause.
    #[test]
    fn time_keys_belong_to_creative_mode() {
        use shapez_sim::{SimWorld, mode::GameOptions};
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PlacementState>()
            .init_resource::<OpenPanel>()
            .init_resource::<crate::input::editing_ui::Editor>()
            .init_resource::<GameSpeed>()
            .init_resource::<MenuOverlay>()
            .add_message::<StepTicks>()
            .add_systems(Update, game_keys);
        app.update();
        let press = |app: &mut App, action: Action| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(action.default_key());
            app.update();
            let steps: Vec<i32> = app
                .world_mut()
                .resource_mut::<Messages<StepTicks>>()
                .drain()
                .map(|s| s.0)
                .collect();
            (app.world().resource::<GameSpeed>().tenths, steps)
        };

        app.insert_resource(Sim(SimWorld::new_game_with(GameOptions::creative(1))));
        for (action, tenths) in SPEED_KEYS.into_iter().zip(GameSpeed::CHOICES) {
            assert_eq!(press(&mut app, action), (tenths, vec![]), "{action:?}");
        }
        for (action, ticks) in STEP_KEYS {
            assert_eq!(press(&mut app, action).1, [ticks], "{action:?}");
        }

        app.insert_resource(Sim(SimWorld::new_game(1)))
            .insert_resource(GameSpeed::default());
        for action in SPEED_KEYS {
            assert_eq!(press(&mut app, action), (GameSpeed::NORMAL, vec![]));
        }
        for (action, _) in STEP_KEYS {
            assert_eq!(press(&mut app, action), (GameSpeed::NORMAL, vec![]));
        }
        press(&mut app, Action::TogglePause);
        assert!(app.world().resource::<GameSpeed>().paused);
    }
    /// Écrire un nom avec un K dans un dialogue ne met pas la partie en pause.
    #[test]
    fn keys_typed_in_a_text_field_do_not_drive_the_game() {
        use bevy::input_focus::FocusCause;
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PlacementState>()
            .init_resource::<OpenPanel>()
            .init_resource::<crate::input::editing_ui::Editor>()
            .init_resource::<GameSpeed>()
            .init_resource::<MenuOverlay>()
            .init_resource::<InputFocus>()
            .add_message::<StepTicks>()
            .add_systems(Update, game_keys);
        app.update();
        let field = app.world_mut().spawn(EditableText::new("")).id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(field, FocusCause::Pressed);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(Action::TogglePause.default_key());
        app.update();
        assert!(!app.world().resource::<GameSpeed>().paused);

        app.world_mut().resource_mut::<InputFocus>().clear();
        app.update();
        assert!(app.world().resource::<GameSpeed>().paused);
    }
}
