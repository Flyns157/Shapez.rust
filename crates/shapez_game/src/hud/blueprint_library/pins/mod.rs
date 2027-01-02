//! Barre des plans épinglés (réglage `blueprintHotbar`), au-dessus de la barre des
//! bâtiments : l'aperçu de chaque plan avec sa touche, et son nom au survol. Un clic ou la
//! touche prend le plan en main ; un second appui le repose. Un plan que la partie n'a pas
//! débloqué est pâle, et l'appui dit pourquoi. On épingle depuis la fenêtre de la collection.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_save::blueprints::library::{Entry, MAX_PINS};
use shapez_sim::building::{BuildingKind, Variant};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    hud::notifications::{NotificationKind, Notify, notification_bg},
    input::camera::Zoom,
    input::editing_ui::{EditingSet, Editor},
    input::keybindings::{Action, just_pressed, key, key_label},
    persistence::settings::Settings,
    sim::Sim,
    ui_kit::{Palette, RADIUS, UiPalette, colors, font, game_input_allowed, text},
};

use super::{
    Game, Library, locked_kinds,
    thumbnail::{Thumbnail, content_rect},
};

/// Côté d'une case et de l'aperçu qu'elle contient, en pixels CSS.
const SLOT: f32 = 36.0;
const ICON: f32 = 26.0;

/// Rangée de la barre, vide tant qu'aucun plan n'est épinglé.
#[derive(Component, Debug)]
pub struct HotbarRow;

/// Case d'un plan épinglé.
#[derive(Component, Debug)]
pub(super) struct PinSlot {
    id: u64,
    /// Bâtiments du plan, sans doublon.
    kinds: Vec<(BuildingKind, Variant)>,
}

/// Étiquette du nom, visible au survol de sa case.
#[derive(Component, Debug)]
pub(super) struct PinName;

pub(super) fn build(app: &mut App) {
    app.add_observer(on_activate).add_systems(
        Update,
        use_keys
            .before(EditingSet)
            .run_if(in_state(AppState::InGame).and_then(game_input_allowed)),
    );
}

/// Rangée à placer dans la barre des bâtiments.
pub fn row() -> impl Bundle {
    (
        HotbarRow,
        Node {
            display: Display::None,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.column_gap = s.px(3.0);
            n.margin = UiRect::bottom(s.px(2.0));
        }),
    )
}

/// Touche d'un emplacement, telle qu'affichée.
pub(super) fn pin_key(pin: u8) -> String {
    key_label(key(Action::BlueprintPin(pin)))
}

/// Refait les cases quand la collection ou les réglages (thème, langue, touches) changent.
pub(super) fn refresh(
    mut commands: Commands,
    rows: Query<(Entity, Ref<HotbarRow>)>,
    library: Res<Library>,
    settings: Res<Settings>,
    ui: UiPalette,
) {
    for (row, added) in &rows {
        if !(added.is_added() || library.is_changed() || settings.is_changed()) {
            continue;
        }
        commands.entity(row).despawn_children();
        if !settings.shows_blueprint_hotbar() {
            continue;
        }
        for pin in 0..MAX_PINS {
            if let Some(entry) = library.0.pinned(pin) {
                spawn_slot(&mut commands, ui.get(), &settings, entry, pin, row);
            }
        }
    }
}

fn spawn_slot(
    commands: &mut Commands,
    palette: &Palette,
    settings: &Settings,
    entry: &Entry,
    pin: u8,
    row: Entity,
) {
    let mut kinds: Vec<(BuildingKind, Variant)> = Vec::new();
    for building in entry.blueprint.buildings() {
        let p = building.placement();
        if !kinds.contains(&(p.kind, p.variant)) {
            kinds.push((p.kind, p.variant));
        }
    }
    let rect = content_rect(&entry.blueprint);
    // L'aperçu garde ses proportions dans la case.
    let icon = rect.size() * (ICON / rect.size().max_element());
    let slot = commands
        .spawn((
            PinSlot {
                id: entry.id,
                kinds,
            },
            Button,
            ActivateOnPress,
            Hovered::default(),
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(SLOT);
                n.height = s.px(SLOT);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(Color::NONE),
            ChildOf(row),
        ))
        .id();
    commands.spawn((
        Thumbnail {
            id: entry.id,
            rect: Some(rect),
        },
        Node::default(),
        ScaledNode::new(move |n, s| {
            n.width = s.px(icon.x);
            n.height = s.px(icon.y);
        }),
        ChildOf(slot),
    ));
    commands.spawn((
        text(pin_key(pin), font::SMALL * 0.75, palette.text),
        TextLayout::no_wrap(),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.right = s.px(2.5);
            n.bottom = s.px(0.5);
        }),
        ChildOf(slot),
    ));
    commands.spawn((
        PinName,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            left: percent(50),
            bottom: percent(100),
            ..default()
        },
        // Centrée au-dessus de la case, quelle que soit la longueur du nom.
        UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(6.0), s.px(2.0));
            n.margin = UiRect::bottom(s.px(3.0));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(notification_bg(settings.theme)),
        children![(
            text(entry.name.clone(), font::SMALL, Color::WHITE),
            TextLayout::no_wrap(),
        )],
        ChildOf(slot),
    ));
}

fn show(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// Affiche la rangée et colore ses cases : bleue en main, pâle si le plan est verrouillé.
pub(super) fn paint(
    sim: Option<Res<Sim>>,
    editor: Res<Editor>,
    zoom: Option<Res<Zoom>>,
    ui: UiPalette,
    mut rows: Query<(&mut Node, Has<Children>), With<HotbarRow>>,
    mut slots: Query<(&PinSlot, &Hovered, &mut BackgroundColor, &Children)>,
    mut icons: Query<&mut ImageNode, With<Thumbnail>>,
    mut names: Query<&mut Node, (With<PinName>, Without<HotbarRow>)>,
) {
    let overview = zoom.is_some_and(|zoom| zoom.is_overview());
    for (mut node, filled) in &mut rows {
        // Comme la barre des bâtiments, absente de la vue carte.
        show(&mut node, filled && !overview);
    }
    let Some(sim) = sim else {
        return;
    };
    let held = editor.held_library_id();
    for (slot, hovered, mut background, children) in &mut slots {
        let locked = locked_kinds(slot.kinds.iter().copied(), &sim).is_some();
        let color = if held == Some(slot.id) {
            colors::BLUE.with_alpha(0.8)
        } else if hovered.get() {
            colors::BLUE.with_alpha(0.35)
        } else {
            ui.get().hud_bg.with_alpha(0.4)
        };
        background.set_if_neq(BackgroundColor(color));
        let tint = Color::WHITE.with_alpha(if locked { 0.25 } else { 1.0 });
        for &child in children {
            if let Ok(mut image) = icons.get_mut(child)
                && image.color != tint
            {
                image.color = tint;
            }
            if let Ok(mut name) = names.get_mut(child) {
                show(&mut name, hovered.get());
            }
        }
    }
}

/// Prend le plan en main, ou le repose s'il y est déjà.
fn toggle(entry: &Entry, game: &mut Game, notify: &mut Commands) {
    if game.editor.held_library_id() == Some(entry.id) {
        game.editor.release_blueprint();
    } else if let Err(reason) = game.hold(entry) {
        notify.write_message(Notify(reason.message(), NotificationKind::Error));
    }
}

fn on_activate(
    activate: On<Activate>,
    slots: Query<&PinSlot>,
    library: Res<Library>,
    mut game: Game,
    mut commands: Commands,
) {
    if let Ok(slot) = slots.get(activate.event_target())
        && let Some(entry) = library.0.get(slot.id)
    {
        toggle(entry, &mut game, &mut commands);
    }
}

fn use_keys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    library: Res<Library>,
    mut game: Game,
    mut commands: Commands,
) {
    if !settings.shows_blueprint_hotbar() {
        return;
    }
    let pressed = (0..MAX_PINS).find(|&pin| just_pressed(&keys, Action::BlueprintPin(pin)));
    if let Some(entry) = pressed.and_then(|pin| library.0.pinned(pin)) {
        toggle(entry, &mut game, &mut commands);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;
    use shapez_core::{Rotation, TilePos};
    use shapez_save::blueprints::{SavedBlueprint, library::BlueprintLibrary};
    use shapez_sim::{SimWorld, editing::Blueprint, hub_goals::Reward, placement::Placement};

    use super::*;
    use crate::input::placement_ui::PlacementState;

    /// Partie avec un plan d'un convoyeur épinglé, et la barre affichée ou non.
    fn app(hotbar: bool) -> App {
        crate::i18n::tests::use_test_translations();
        let belt = Placement::new(BuildingKind::Belt, TilePos::new(0, 0), Rotation::R0);
        let plan = Blueprint::from_placements(vec![belt]).unwrap();
        let plan = SavedBlueprint::of_blueprint(&plan, &SimWorld::new(0).registry).unwrap();
        let mut library = BlueprintLibrary::default();
        let id = library.add("Tapis".into(), vec![], plan).unwrap();
        library.pin(id).unwrap();

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(Library(library))
            .insert_resource(Settings {
                blueprint_library: true,
                blueprint_hotbar: hotbar,
                ..default()
            })
            .init_resource::<Sim>()
            .init_resource::<Editor>()
            .init_resource::<PlacementState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<Notify>()
            .insert_state(AppState::InGame)
            .add_systems(Update, (refresh, paint).chain());
        build(&mut app);
        app.world_mut().spawn(row());
        app.update();
        app.update();
        app
    }

    fn press(app: &mut App) -> Option<u64> {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(Action::BlueprintPin(0).default_key());
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world().resource::<Editor>().held_library_id()
    }

    fn unlock(app: &mut App) {
        let mut sim = app.world_mut().resource_mut::<Sim>();
        sim.hub.grant_reward(Reward::Blueprints);
    }

    fn slot(app: &mut App) -> Option<Entity> {
        let mut slots = app.world_mut().query_filtered::<Entity, With<PinSlot>>();
        slots.iter(app.world()).next()
    }

    #[test]
    fn a_key_takes_the_pinned_blueprint_then_puts_it_down() {
        let mut app = app(true);
        unlock(&mut app);
        assert!(press(&mut app).is_some());
        assert_eq!(press(&mut app), None);
        assert!(app.world().resource::<Editor>().blueprint.is_none());
    }

    #[test]
    fn a_click_takes_the_blueprint_instead_of_the_building_in_hand() {
        let mut app = app(true);
        unlock(&mut app);
        app.world_mut().resource_mut::<PlacementState>().selected = Some(BuildingKind::Belt);
        let entity = slot(&mut app).unwrap();
        app.world_mut().trigger(Activate { entity });
        app.update();
        assert!(app.world().resource::<Editor>().held_library_id().is_some());
        assert_eq!(app.world().resource::<PlacementState>().selected, None);
    }

    #[test]
    fn a_locked_blueprint_is_refused_with_a_message() {
        let mut app = app(true);
        assert_eq!(press(&mut app), None);
        assert_eq!(app.world().resource::<Messages<Notify>>().len(), 1);
    }

    #[test]
    fn the_setting_hides_the_bar_and_frees_its_keys() {
        let mut app = app(false);
        unlock(&mut app);
        assert_eq!(slot(&mut app), None);
        assert_eq!(press(&mut app), None);
        app.world_mut().resource_mut::<Settings>().blueprint_hotbar = true;
        app.update();
        app.update();
        assert!(slot(&mut app).is_some());
        // Sans la collection, la barre n'a pas de plans.
        app.world_mut().resource_mut::<Settings>().blueprint_library = false;
        app.update();
        app.update();
        assert_eq!(slot(&mut app), None);
    }

    #[test]
    fn unpinning_removes_the_slot() {
        let mut app = app(true);
        assert!(slot(&mut app).is_some());
        app.world_mut()
            .resource_mut::<Library>()
            .0
            .unpin(1)
            .unwrap();
        app.update();
        app.update();
        assert_eq!(slot(&mut app), None);
        let mut rows = app.world_mut().query_filtered::<&Node, With<HotbarRow>>();
        assert_eq!(rows.single(app.world()).unwrap().display, Display::None);
    }
}
