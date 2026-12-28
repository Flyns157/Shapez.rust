//! Outils du mode créatif, absents du jeu d'origine et masqués en survie :
//!
//! - la barre du temps, en haut au centre : pas à pas en avant et en arrière et pause
//!   (repris de l'idée du mod « Pause ») ;
//! - les boutons - et + dessinés sur le hub à la place de la récompense, qui changent le
//!   niveau de la partie ;
//! - les boutons « Remplir » et « Vider » du stockage sur lequel on a cliqué (idée du mod
//!   « Fill Storages »).
//!
//! Les boutons des améliorations sont dans [`crate::hud::shop`].

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_core::TilePos;
use shapez_sim::{
    building::{Building, BuildingKind, Layer},
    placement::SimCommand,
};

use crate::{
    AppState,
    hud::click_through::ClickThrough,
    hud::hud_scale::{HudScale, ScaledNode},
    hud::notifications::LONG_STEP,
    hud::signal_edit::SignalEdit,
    i18n::{decimal, t},
    input::camera::{CameraSet, CameraView, MainCamera, TILE_SIZE, Zoom, tile_to_world},
    input::editing_ui::Editor,
    persistence::settings::Settings,
    sim::{GameSpeed, Rewind, Sim, StepTicks, keeps_history},
    theme::ThemedPanel,
    ui_kit::{ButtonStyle, HoverFade, RADIUS, colors, font, styled_button, text},
};

/// Stockage dont les boutons sont affichés, désigné par sa tuile d'origine.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SelectedStorage(Option<TilePos>);

impl SelectedStorage {
    /// Clic sur la carte : ouvre les boutons du stockage visé, ou les referme (second clic
    /// sur le même stockage, ou clic ailleurs). Renvoie vrai si le clic a servi.
    pub fn click(&mut self, building: Option<&Building>) -> bool {
        let clicked = building
            .filter(|b| b.kind == BuildingKind::Storage)
            .map(|b| b.origin);
        self.0 = clicked.filter(|_| clicked != self.0);
        clicked.is_some()
    }
}

/// Action d'un bouton du mode créatif.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// Avance ou recule de quelques ticks.
    Step(i32),
    Pause,
    /// Ajoute (ou retire) des niveaux.
    Level(i32),
    FillStorage,
    ClearStorage,
}

/// Barre du temps.
#[derive(Component, Debug)]
struct TimeBar;

/// Morceau de l'icône pause / reprendre, affiché en pause ou pendant le jeu.
#[derive(Component, Debug)]
struct PauseIcon {
    shown_when_paused: bool,
}

/// Bouton posé sur le hub : centre en tuiles depuis le coin du hub, dimensions qui
/// suivent le zoom.
#[derive(Component, Debug)]
struct HubButton {
    center: Vec2,
}

/// Boutons du stockage choisi.
#[derive(Component, Debug)]
struct StoragePanel;

/// Côté d'un bouton du hub, en unités monde.
const HUB_BUTTON: f32 = 24.0;
/// Hauteur des boutons de la barre du temps.
const BAR_BUTTON: f32 = 22.0;
/// Largeur réservée au panneau du stockage, dans laquelle ses boutons sont centrés.
const PANEL_WIDTH: f32 = 260.0;
/// Hauteur réservée au panneau du stockage.
const PANEL_HEIGHT: f32 = 34.0;

#[derive(Debug, Default)]
pub struct CreativePlugin;

impl Plugin for CreativePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SelectedStorage>()
            .add_systems(
                OnEnter(AppState::InGame),
                (spawn_tools, |mut selected: ResMut<SelectedStorage>| {
                    selected.0 = None;
                })
                    .after(crate::sim::SimLifecycle::Start),
            )
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    update_time_bar,
                    (place_hub_buttons, place_storage_panel).after(CameraSet),
                )
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Texte d'une vitesse donnée en dixièmes : « x0,1 », « x2 ».
pub fn speed_text(tenths: u32) -> String {
    let digits = usize::from(!tenths.is_multiple_of(GameSpeed::NORMAL));
    let value = f64::from(tenths) / f64::from(GameSpeed::NORMAL);
    format!("x{}", decimal(value, digits))
}

/// Crée les outils à l'entrée dans une partie créative.
fn spawn_tools(mut commands: Commands, sim: Option<Res<Sim>>, assets: Res<AssetServer>) {
    if !sim.is_some_and(|sim| sim.mode().is_creative()) {
        return;
    }
    spawn_time_bar(&mut commands, &assets);
    for (label, step, x) in [("-", -1, 1.55), ("+", 1, 2.45)] {
        commands
            .spawn((
                DespawnOnExit(AppState::InGame),
                HubButton {
                    center: Vec2::new(x, 3.1),
                },
                Tool::Level(step),
                Button,
                ActivateOnPress,
                Hovered::default(),
                HoverFade::default(),
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                // Sous le reste du HUD, comme ce qui est dessiné sur la carte.
                GlobalZIndex(-1),
                BackgroundColor(if step > 0 { colors::GREEN } else { colors::RED }),
            ))
            .with_child((
                Text::new(label),
                TextFont {
                    weight: FontWeight::BOLD,
                    ..default()
                },
                TextColor(Color::WHITE),
                Pickable::IGNORE,
            ));
    }
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            StoragePanel,
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(PANEL_WIDTH);
                n.height = s.px(PANEL_HEIGHT);
                n.column_gap = s.px(5.0);
            }),
        ))
        .with_children(|panel| {
            for (tool, style, label) in [
                (
                    Tool::ClearStorage,
                    ButtonStyle::Red,
                    "port.creative.clearStorage",
                ),
                (
                    Tool::FillStorage,
                    ButtonStyle::Green,
                    "port.creative.fillStorage",
                ),
            ] {
                panel.spawn((tool, styled_button(style, t(label), font::PLAIN)));
            }
        });
}

/// Fond, taille et réactions communs aux boutons de la barre du temps.
fn bar_button(tool: Tool) -> impl Bundle {
    (
        tool,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.height = s.px(BAR_BUTTON);
            n.min_width = s.px(BAR_BUTTON + 6.0);
            n.padding = UiRect::horizontal(s.px(5.0));
            n.column_gap = s.px(3.0);
            n.border_radius = BorderRadius::all(s.px(0.6 * RADIUS));
        }),
        BackgroundColor(colors::THEME),
    )
}

fn spawn_time_bar(commands: &mut Commands, assets: &AssetServer) {
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.top = s.px(10.0)),
        ))
        .with_children(|root| {
            root.spawn((
                TimeBar,
                Node {
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::all(s.px(5.0));
                    n.column_gap = s.px(3.0);
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                ThemedPanel,
            ))
            .with_children(|bar| {
                for ticks in [-LONG_STEP, -1] {
                    spawn_step(bar, ticks);
                }
                bar.spawn(bar_button(Tool::Pause)).with_children(|icon| {
                    for _ in 0..2 {
                        icon.spawn((
                            PauseIcon {
                                shown_when_paused: false,
                            },
                            Node::default(),
                            ScaledNode::new(|n, s| {
                                n.width = s.px(3.0);
                                n.height = s.px(10.0);
                            }),
                            BackgroundColor(Color::WHITE),
                        ));
                    }
                    icon.spawn((
                        PauseIcon {
                            shown_when_paused: true,
                        },
                        ImageNode::new(assets.load("ui/icons/play.png")),
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.width = s.px(10.0);
                            n.height = s.px(10.0);
                        }),
                    ));
                });
                for ticks in [1, LONG_STEP] {
                    spawn_step(bar, ticks);
                }
            });
        });
}

/// Bouton de pas à pas : « -1 », « +10 »…
fn spawn_step(parent: &mut ChildSpawnerCommands, ticks: i32) {
    parent.spawn(bar_button(Tool::Step(ticks))).with_child(text(
        format!("{ticks:+}"),
        font::PLAIN,
        Color::WHITE,
    ));
}

/// Icône de pause, et boutons de recul : masqués quand le retour en arrière est désactivé
/// dans les paramètres, grisés quand il n'y a plus rien à remonter.
fn update_time_bar(
    mut commands: Commands,
    sim: Res<Sim>,
    speed: Res<GameSpeed>,
    rewind: Res<Rewind>,
    settings: Res<Settings>,
    mut buttons: Query<(
        Entity,
        &Tool,
        &Hovered,
        &mut BackgroundColor,
        &mut Node,
        Has<InteractionDisabled>,
    )>,
    mut icons: Query<(&PauseIcon, &mut Node), Without<Tool>>,
) {
    let can_rewind = keeps_history(&sim, Some(&settings));
    let past = if can_rewind {
        rewind.available(&sim)
    } else {
        0
    };
    for (entity, tool, hovered, mut background, mut node, disabled) in &mut buttons {
        if matches!(*tool, Tool::Step(ticks) if ticks < 0) {
            show(&mut node, can_rewind);
        }
        let (color, enabled) = match *tool {
            Tool::Step(ticks) => (colors::THEME, ticks > 0 || past > 0),
            Tool::Pause if speed.paused => (colors::BLUE, true),
            Tool::Pause => (colors::THEME, true),
            Tool::Level(_) | Tool::FillStorage | Tool::ClearStorage => continue,
        };
        let alpha = match (enabled, hovered.get()) {
            (false, _) => 0.35,
            (true, true) => 0.8,
            (true, false) => 1.0,
        };
        background.set_if_neq(BackgroundColor(color.with_alpha(alpha)));
        if enabled == disabled {
            let mut button = commands.entity(entity);
            if enabled {
                button.remove::<InteractionDisabled>();
            } else {
                button.insert(InteractionDisabled);
            }
        }
    }
    for (icon, mut node) in &mut icons {
        show(&mut node, icon.shown_when_paused == speed.paused);
    }
}

/// Affiche `node`, ou le retire de la mise en page.
fn show(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// Affiche `node` à cette position de l'écran, ou le masque.
fn place(node: &mut Mut<Node>, at: Option<Vec2>) {
    let (display, left, top) = match at {
        Some(at) => (Display::Flex, px(at.x), px(at.y)),
        None => (Display::None, node.left, node.top),
    };
    if (node.display, node.left, node.top) != (display, left, top) {
        node.display = display;
        node.left = left;
        node.top = top;
    }
}

/// Garde les boutons du niveau sur le hub, à la taille du zoom.
fn place_hub_buttons(
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    mut buttons: Query<(&HubButton, &mut Node, &Children)>,
    mut fonts: Query<&mut TextFont>,
) {
    let hub = sim
        .buildings
        .iter()
        .find(|(_, b)| b.kind == BuildingKind::Hub)
        .map(|(_, b)| b.origin);
    let view = CameraView::new(&window, &camera, *zoom);
    let side = HUB_BUTTON * zoom.0;
    for (button, mut node, children) in &mut buttons {
        let at = hub.filter(|_| !zoom.is_overview()).map(|hub| {
            let center = tile_to_world(
                hub.x as f32 + button.center.x,
                hub.y as f32 + button.center.y,
            );
            view.world_to_screen(center) - side / 2.0
        });
        place(&mut node, at);
        if node.width != px(side) {
            node.width = px(side);
            node.height = px(side);
            node.border_radius = BorderRadius::all(px(side * 0.2));
            for &child in children {
                if let Ok(mut font) = fonts.get_mut(child) {
                    font.font_size = bevy::text::FontSize::Px(side * 0.8);
                }
            }
        }
    }
}

/// Garde les boutons du stockage choisi juste au-dessus de lui.
fn place_storage_panel(
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    scale: Res<HudScale>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    mut selected: ResMut<SelectedStorage>,
    mut panels: Query<&mut Node, With<StoragePanel>>,
) {
    let storage = selected
        .0
        .and_then(|tile| sim.buildings.building_at_layer(tile, Layer::Regular))
        .filter(|(_, b)| b.kind == BuildingKind::Storage)
        .map(|(_, b)| b.bounds());
    if storage.is_none() && selected.0.is_some() {
        // Supprimé entre-temps.
        selected.0 = None;
    }
    let view = CameraView::new(&window, &camera, *zoom);
    let at = storage
        .filter(|_| !zoom.is_overview())
        .map(|(min, (w, _))| {
            let top = tile_to_world(min.x as f32 + w as f32 / 2.0, min.y as f32);
            let offset = Vec2::new(
                PANEL_WIDTH * scale.0 / 2.0,
                PANEL_HEIGHT * scale.0 + 0.1 * TILE_SIZE * zoom.0,
            );
            view.world_to_screen(top) - offset
        });
    for mut node in &mut panels {
        place(&mut node, at);
    }
}

fn on_activate(
    activate: On<Activate>,
    tools: Query<&Tool>,
    sim: Option<ResMut<Sim>>,
    mut speed: ResMut<GameSpeed>,
    mut steps: MessageWriter<StepTicks>,
    selected: Res<SelectedStorage>,
    mut signal_edit: ResMut<SignalEdit>,
    mut editor: ResMut<Editor>,
) {
    let (Ok(&tool), Some(mut sim)) = (tools.get(activate.event_target()), sim) else {
        return;
    };
    match tool {
        Tool::Step(ticks) => {
            steps.write(StepTicks(ticks));
        }
        Tool::Pause => speed.paused = !speed.paused,
        Tool::Level(step) => {
            let level = sim.hub.level.saturating_add_signed(step).max(1);
            editor.record(sim.apply_all([SimCommand::SetLevel(level)]));
        }
        Tool::FillStorage => {
            let Some(tile) = selected.0 else { return };
            let is_empty = sim
                .buildings
                .at(tile)
                .and_then(|id| sim.factory.storage(id))
                .is_some_and(|storage| storage.item.is_none());
            if is_empty {
                // C'est au joueur de dire de quoi le remplir.
                signal_edit.open_storage(tile);
            } else {
                editor.record(sim.apply_all([SimCommand::FillStorage { tile, item: None }]));
            }
        }
        Tool::ClearStorage => {
            if let Some(tile) = selected.0 {
                editor.record(sim.apply_all([SimCommand::ClearStorage { tile }]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::Rotation;
    use shapez_sim::placement::Placement;

    use super::*;

    #[test]
    fn speeds_are_short() {
        let texts = GameSpeed::CHOICES.map(speed_text);
        assert_eq!(texts.map(|t| t.len()), [4, 4, 2, 2, 2]);
    }

    /// Sans retour en arrière, seuls les boutons de recul disparaissent, et ils reviennent
    /// dès que l'option est réactivée.
    #[test]
    fn rewind_buttons_follow_the_setting() {
        use shapez_sim::{SimWorld, mode::GameOptions};
        let mut app = App::new();
        app.insert_resource(Sim(SimWorld::new_game_with(GameOptions::creative(1))))
            .init_resource::<GameSpeed>()
            .init_resource::<Rewind>()
            .init_resource::<Settings>()
            .add_systems(Update, update_time_bar);
        let tools = [
            Tool::Step(-LONG_STEP),
            Tool::Step(-1),
            Tool::Pause,
            Tool::Step(1),
            Tool::Step(LONG_STEP),
        ];
        let buttons = tools.map(|tool| app.world_mut().spawn(bar_button(tool)).id());
        let shown = |app: &mut App, tick_rewind| {
            app.world_mut().resource_mut::<Settings>().tick_rewind = tick_rewind;
            app.update();
            buttons.map(|b| app.world().get::<Node>(b).unwrap().display != Display::None)
        };
        assert_eq!(shown(&mut app, true), [true; 5]);
        // Rien à remonter : affiché, mais grisé.
        assert!(app.world().get::<InteractionDisabled>(buttons[1]).is_some());
        assert_eq!(shown(&mut app, false), [false, false, true, true, true]);
        assert_eq!(shown(&mut app, true), [true; 5]);
    }

    #[test]
    fn clicks_open_and_close_the_storage_buttons() {
        let building = |kind, x| Placement::new(kind, TilePos::new(x, 0), Rotation::R0).building();
        let (a, b) = (
            building(BuildingKind::Storage, 0),
            building(BuildingKind::Storage, 5),
        );
        let mut selected = SelectedStorage::default();
        assert!(selected.click(Some(&a)));
        assert_eq!(selected.0, Some(a.origin));
        assert!(selected.click(Some(&b)));
        assert_eq!(selected.0, Some(b.origin));
        assert!(selected.click(Some(&b)), "le clic a servi à refermer");
        assert_eq!(selected.0, None);
        selected.click(Some(&a));
        assert!(!selected.click(Some(&building(BuildingKind::Belt, 9))));
        assert_eq!(selected.0, None);
    }
}
