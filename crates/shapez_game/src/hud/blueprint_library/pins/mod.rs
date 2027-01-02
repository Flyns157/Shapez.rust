//! Plans épinglés depuis la fenêtre de la collection, à prendre en main sans l'ouvrir. Le
//! réglage `blueprintAccess` choisit où ils s'affichent, sans barre de plus à l'écran :
//! à la place des bâtiments ou dans une grille de la barre (`bar.rs`), dans un tiroir à
//! droite (`drawer.rs`) ou dans une roue autour du curseur (`wheel.rs`).
//!
//! La même touche ([`Action::OpenPinnedBlueprints`]) ouvre les quatre. Ouverts, les plans se
//! prennent d'un clic ou avec les chiffres 1 à 9, qui ne choisissent alors plus de bâtiment ;
//! fermés, avec le pavé numérique. Prendre le plan déjà en main le repose. Un plan que la
//! partie n'a pas débloqué est pâle, et l'appui dit pourquoi.

mod bar;
mod drawer;
mod wheel;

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
    hud::notifications::{NotificationKind, Notify, game_keys, notification_bg},
    i18n::t,
    input::camera::Zoom,
    input::editing_ui::{EditingSet, Editor},
    input::keybindings::{Action, just_pressed, just_released},
    input::placement_ui::PlacementSet,
    persistence::settings::{BlueprintAccess, Settings},
    sim::Sim,
    ui_kit::{Palette, RADIUS, UiPalette, colors, font, game_input_allowed, text},
};

use super::{
    Game, Library, locked_kinds,
    thumbnail::{self, Thumbnail, content_rect},
};

pub use self::bar::{page as pins_page, toolbar_slot as pins_slot};

/// Chiffres du clavier principal, dans l'ordre des emplacements.
const DIGITS: [KeyCode; MAX_PINS as usize] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Les plans épinglés sont ouverts, quel que soit l'endroit où ils s'affichent.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PinsOpen(pub bool);

impl PinsOpen {
    /// Les plans prennent la place des bâtiments dans la barre.
    pub fn replaces_toolbar(self, settings: &Settings) -> bool {
        self.0 && settings.pins_access() == BlueprintAccess::Pages
    }
}

/// Conteneur refait par [`refresh`], pour l'une des présentations.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct PinsHolder(BlueprintAccess);

/// Bouton qui ouvre ou ferme les plans épinglés.
#[derive(Component, Debug)]
struct PinsToggle;

/// Bouton d'un plan épinglé.
#[derive(Component, Debug)]
struct PinButton(u64);

/// Aperçu d'un plan épinglé, avec les bâtiments du plan, sans doublon.
#[derive(Component, Debug)]
struct PinIcon(Vec<(BuildingKind, Variant)>);

/// Étiquette du nom, visible au survol de sa case.
#[derive(Component, Debug)]
struct PinName;

pub(super) fn build(app: &mut App) {
    wheel::build(app);
    drawer::build(app);
    app.init_resource::<PinsOpen>()
        .add_observer(on_activate)
        .add_systems(OnExit(AppState::InGame), |mut open: ResMut<PinsOpen>| {
            open.0 = false;
        })
        .add_systems(
            Update,
            (
                close_when_blocked.run_if(not(game_input_allowed)),
                use_keys.run_if(game_input_allowed),
            )
                // Échap ferme les plans avant d'ouvrir le menu, et les chiffres pris ici ne
                // choisissent pas un bâtiment.
                .before(game_keys)
                .before(EditingSet)
                .before(PlacementSet)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            (
                refresh.before(thumbnail::fill),
                paint.after(thumbnail::fill),
            )
                .run_if(in_state(AppState::InGame)),
        );
}

/// Refait les conteneurs quand la collection ou les réglages (thème, langue) changent.
fn refresh(
    mut commands: Commands,
    holders: Query<(Entity, Ref<PinsHolder>)>,
    library: Res<Library>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    ui: UiPalette,
) {
    for (holder, kind) in &holders {
        if !(kind.is_added() || library.is_changed() || settings.is_changed()) {
            continue;
        }
        commands.entity(holder).despawn_children();
        if settings.pins_access() != kind.0 {
            continue;
        }
        let fill = Fill {
            palette: ui.get(),
            settings: &settings,
            library: &library,
            holder,
        };
        match kind.0 {
            BlueprintAccess::Pages => bar::fill_page(&mut commands, &assets, fill),
            BlueprintAccess::Menu => bar::fill_grid(&mut commands, fill),
            BlueprintAccess::Drawer => drawer::fill(&mut commands, fill),
            BlueprintAccess::Off | BlueprintAccess::Wheel => {}
        }
    }
}

/// De quoi remplir un conteneur.
#[derive(Debug, Clone, Copy)]
struct Fill<'a> {
    palette: &'a Palette,
    settings: &'a Settings,
    library: &'a Library,
    holder: Entity,
}

/// Bâtiments d'un plan, sans doublon.
fn kinds_of(entry: &Entry) -> Vec<(BuildingKind, Variant)> {
    let mut kinds = Vec::new();
    for building in entry.blueprint.buildings() {
        let p = building.placement();
        if !kinds.contains(&(p.kind, p.variant)) {
            kinds.push((p.kind, p.variant));
        }
    }
    kinds
}

/// Aperçu qui tient dans un carré de `side` pixels CSS en gardant ses proportions.
fn icon(entry: &Entry, side: f32) -> impl Bundle {
    let rect = content_rect(&entry.blueprint);
    let size = rect.size() * (side / rect.size().max_element());
    (
        PinIcon(kinds_of(entry)),
        Thumbnail {
            id: entry.id,
            rect: Some(rect),
        },
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(move |n, s| {
            n.width = s.px(size.x);
            n.height = s.px(size.y);
        }),
    )
}

/// Chiffre d'un emplacement, de 1 à 9.
pub(super) fn pin_number(pin: u8) -> String {
    (pin + 1).to_string()
}

/// Case carrée de l'emplacement `pin`, avec son chiffre ; en pointillé clair si elle est vide.
fn spawn_tile(commands: &mut Commands, fill: Fill, pin: u8, side: f32) {
    let palette = fill.palette;
    let mut tile = commands.spawn((
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(move |n, s| {
            n.width = s.px(side);
            n.height = s.px(side);
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(Color::NONE),
        ChildOf(fill.holder),
    ));
    let entry = fill.library.0.pinned(pin);
    if let Some(entry) = entry {
        tile.insert((
            PinButton(entry.id),
            Button,
            ActivateOnPress,
            Hovered::default(),
        ))
        .with_child(icon(entry, side * 0.72));
    } else {
        tile.with_child((
            Node {
                border: UiRect::all(px(1)),
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.width = s.px(side * 0.55);
                n.height = s.px(side * 0.55);
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BorderColor::all(palette.text_dim.with_alpha(0.4)),
        ));
    }
    tile.with_child((
        text(pin_number(pin), font::SMALL * 0.75, palette.text),
        TextLayout::no_wrap(),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.right = s.px(2.5);
            n.bottom = s.px(0.5);
        }),
    ));
    if let Some(entry) = entry {
        tile.with_child(name_label(entry, fill.settings));
    }
}

/// Nom du plan, centré au-dessus de la case quelle que soit sa longueur.
fn name_label(entry: &Entry, settings: &Settings) -> impl Bundle {
    (
        PinName,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            left: percent(50),
            bottom: percent(100),
            ..default()
        },
        UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(6.0), s.px(2.0));
            n.margin = UiRect::bottom(s.px(3.0));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(notification_bg(settings.theme)),
        // Au-dessus des cases voisines.
        ZIndex(1),
        children![(
            text(entry.name.clone(), font::SMALL, Color::WHITE),
            TextLayout::no_wrap(),
        )],
    )
}

fn show(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// Fond d'un bouton : bleu si `active`, teinté au survol.
fn button_color(active: bool, hovered: bool) -> Color {
    if active {
        colors::BLUE.with_alpha(0.8)
    } else if hovered {
        colors::BLUE.with_alpha(0.35)
    } else {
        Color::NONE
    }
}

/// Affiche les conteneurs de la barre et colore les boutons : bleu pour le plan en main, pâle
/// pour un plan verrouillé.
fn paint(
    sim: Option<Res<Sim>>,
    editor: Res<Editor>,
    zoom: Option<Res<Zoom>>,
    settings: Res<Settings>,
    open: Res<PinsOpen>,
    mut holders: Query<(&PinsHolder, &mut Node), Without<PinName>>,
    mut toggles: Query<(&Hovered, &mut BackgroundColor), (With<PinsToggle>, Without<PinButton>)>,
    mut buttons: Query<(&PinButton, &Hovered, &mut BackgroundColor, &Children)>,
    mut icons: Query<(&PinIcon, &mut ImageNode)>,
    mut names: Query<&mut Node, With<PinName>>,
) {
    let access = settings.pins_access();
    // Comme la barre des bâtiments, absents de la vue carte.
    let overview = zoom.is_some_and(|zoom| zoom.is_overview());
    for (holder, mut node) in &mut holders {
        // Le tiroir s'ouvre aussi au survol (`drawer.rs`).
        if holder.0 != BlueprintAccess::Drawer {
            show(&mut node, holder.0 == access && open.0 && !overview);
        }
    }
    for (hovered, mut background) in &mut toggles {
        let active = open.0 && access == BlueprintAccess::Menu;
        background.set_if_neq(BackgroundColor(button_color(active, hovered.get())));
    }
    let held = editor.held_library_id();
    for (button, hovered, mut background, children) in &mut buttons {
        let color = button_color(held == Some(button.0), hovered.get());
        background.set_if_neq(BackgroundColor(color));
        for &child in children {
            if let Ok(mut name) = names.get_mut(child) {
                show(&mut name, hovered.get());
            }
        }
    }
    let Some(sim) = sim else {
        return;
    };
    for (icon, mut image) in &mut icons {
        let locked = locked_kinds(icon.0.iter().copied(), &sim).is_some();
        let tint = Color::WHITE.with_alpha(if locked { 0.25 } else { 1.0 });
        if image.color != tint {
            image.color = tint;
        }
    }
}

/// Prend le plan en main, ou le repose s'il y est déjà. La page de la barre reste ouverte ;
/// les autres présentations se ferment.
fn choose(
    entry: &Entry,
    access: BlueprintAccess,
    open: &mut PinsOpen,
    game: &mut Game,
    commands: &mut Commands,
) {
    if game.editor.held_library_id() == Some(entry.id) {
        game.editor.release_blueprint();
    } else if let Err(reason) = game.hold(entry) {
        commands.write_message(Notify(reason.message(), NotificationKind::Error));
    }
    if access != BlueprintAccess::Pages {
        open.0 = false;
    }
}

/// Ouvre ou ferme. Sur la page des plans, aucun bâtiment n'est en main, comme quand on change
/// de calque : en reprendre un ramène la page des bâtiments.
fn toggle(open: &mut PinsOpen, access: BlueprintAccess, game: &mut Game) {
    open.0 = !open.0;
    if open.0 && access == BlueprintAccess::Pages {
        game.placement.selected = None;
    }
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&PinButton>,
    toggles: Query<(), With<PinsToggle>>,
    library: Res<Library>,
    settings: Res<Settings>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut open: ResMut<PinsOpen>,
    mut game: Game,
    mut commands: Commands,
) {
    let target = activate.event_target();
    let access = settings.pins_access();
    if toggles.contains(target) {
        toggle(&mut open, access, &mut game);
    } else if let Ok(&PinButton(id)) = buttons.get(target)
        && let Some(entry) = library.0.get(id)
    {
        choose(entry, access, &mut open, &mut game, &mut commands);
    } else {
        return;
    }
    // Le clic qui prend un plan ne le pose pas sous le bouton.
    mouse.clear_just_pressed(MouseButton::Left);
}

/// Un dialogue ou le menu pause referme ce qui couvre la carte.
fn close_when_blocked(settings: Res<Settings>, mut open: ResMut<PinsOpen>) {
    if open.0 && settings.pins_access() != BlueprintAccess::Pages {
        open.0 = false;
    }
}

fn use_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    settings: Res<Settings>,
    library: Res<Library>,
    wheel: Res<wheel::Wheel>,
    zoom: Option<Res<Zoom>>,
    hovers: Query<&Hovered>,
    mut open: ResMut<PinsOpen>,
    mut game: Game,
    mut commands: Commands,
) {
    let access = settings.pins_access();
    let overview = zoom.is_some_and(|zoom| zoom.is_overview());
    if access == BlueprintAccess::Off || overview {
        open.set_if_neq(PinsOpen(false));
    }
    if access == BlueprintAccess::Off {
        return;
    }
    if open.0 && access == BlueprintAccess::Pages && game.placement.selected.is_some() {
        open.0 = false;
    }
    let mut pin = None;
    if !overview && just_pressed(&keys, Action::OpenPinnedBlueprints) {
        let any = (0..MAX_PINS).any(|pin| library.0.pinned(pin).is_some());
        if access == BlueprintAccess::Wheel && !any {
            let message = t("port.blueprintLibrary.noPins");
            commands.write_message(Notify(message, NotificationKind::Error));
        } else {
            toggle(&mut open, access, &mut game);
        }
    } else if open.0 && access == BlueprintAccess::Wheel {
        // Relâcher la touche, ou cliquer, prend le plan visé.
        let click = mouse.just_pressed(MouseButton::Left);
        if click || just_released(&keys, Action::OpenPinnedBlueprints) {
            mouse.clear_just_pressed(MouseButton::Left);
            pin = wheel.aimed_pin();
            open.0 = false;
        }
    }
    if open.0 {
        let closes = matches!(access, BlueprintAccess::Menu | BlueprintAccess::Drawer);
        // Un plan en main garde Échap pour lui.
        if closes && game.editor.blueprint.is_none() && keys.clear_just_pressed(KeyCode::Escape) {
            open.0 = false;
            return;
        }
        // Un clic sur la carte referme, et garde son effet.
        if closes && mouse.just_pressed(MouseButton::Left) && !hovers.iter().any(Hovered::get) {
            open.0 = false;
        }
        for (i, digit) in (0..).zip(DIGITS) {
            if open.0 && keys.clear_just_pressed(digit) {
                pin = Some(i);
            }
        }
    }
    let direct = (0..MAX_PINS).find(|&pin| just_pressed(&keys, Action::BlueprintPin(pin)));
    if let Some(entry) = pin.or(direct).and_then(|pin| library.0.pinned(pin)) {
        choose(entry, access, &mut open, &mut game, &mut commands);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;
    use shapez_core::{Rotation, TilePos};
    use shapez_save::blueprints::{SavedBlueprint, library::BlueprintLibrary};
    use shapez_sim::{SimWorld, editing::Blueprint, hub_goals::Reward, placement::Placement};

    use super::*;
    use crate::{hud::hud_scale::HudScale, input::placement_ui::PlacementState};

    /// Présentations qui ont des boutons.
    const WITH_BUTTONS: [BlueprintAccess; 3] = [
        BlueprintAccess::Pages,
        BlueprintAccess::Drawer,
        BlueprintAccess::Menu,
    ];

    /// Partie où les plans sont débloqués, avec un plan d'un convoyeur épinglé.
    fn app(access: BlueprintAccess) -> App {
        crate::i18n::tests::use_test_translations();
        let belt = Placement::new(BuildingKind::Belt, TilePos::new(0, 0), Rotation::R0);
        let plan = Blueprint::from_placements(vec![belt]).unwrap();
        let plan = SavedBlueprint::of_blueprint(&plan, &SimWorld::new(0).registry).unwrap();
        let mut library = BlueprintLibrary::default();
        let id = library.add("Tapis".into(), vec![], plan).unwrap();
        library.pin(id).unwrap();

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(Library(library))
            .insert_resource(Settings {
                blueprint_library: true,
                blueprint_access: access,
                ..default()
            })
            .init_resource::<Sim>()
            .init_resource::<Editor>()
            .init_resource::<PlacementState>()
            .init_resource::<Zoom>()
            .init_resource::<HudScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<Notify>()
            .insert_state(AppState::InGame);
        build(&mut app);
        app.world_mut().spawn(bar::page());
        app.world_mut().spawn(bar::toolbar_slot(None));
        let mut sim = app.world_mut().resource_mut::<Sim>();
        sim.hub.grant_reward(Reward::Blueprints);
        app.update();
        app.update();
        app
    }

    /// Touche enfoncée puis relâchée ; rend le plan alors en main.
    fn press(app: &mut App, key: KeyCode) -> Option<u64> {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        app.world().resource::<Editor>().held_library_id()
    }

    fn is_open(app: &App) -> bool {
        app.world().resource::<PinsOpen>().0
    }

    fn button(app: &mut App) -> Option<Entity> {
        let mut buttons = app.world_mut().query_filtered::<Entity, With<PinButton>>();
        buttons.iter(app.world()).next()
    }

    fn open_key() -> KeyCode {
        Action::OpenPinnedBlueprints.default_key()
    }

    #[test]
    fn the_keypad_takes_a_blueprint_then_puts_it_down() {
        let keypad = Action::BlueprintPin(0).default_key();
        for &access in crate::persistence::settings::EnumChoice::ALL {
            let mut app = app(access);
            let taken = press(&mut app, keypad);
            assert_eq!(taken.is_some(), access != BlueprintAccess::Off);
            assert_eq!(press(&mut app, keypad), None);
            assert!(app.world().resource::<Editor>().blueprint.is_none());
        }
    }

    /// Ouverts, les plans prennent les chiffres ; fermés, ils les laissent aux bâtiments.
    #[test]
    fn digits_take_a_blueprint_only_when_open() {
        for access in WITH_BUTTONS {
            let mut app = app(access);
            assert_eq!(press(&mut app, KeyCode::Digit1), None);
            press(&mut app, open_key());
            assert!(is_open(&app));
            assert!(press(&mut app, KeyCode::Digit1).is_some());
            // Seule la page, qui ne cache rien de la carte, reste ouverte.
            assert_eq!(is_open(&app), access == BlueprintAccess::Pages);
        }
    }

    #[test]
    fn a_click_takes_the_blueprint() {
        for access in WITH_BUTTONS {
            let mut app = app(access);
            let entity = button(&mut app).unwrap();
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            app.world_mut().trigger(Activate { entity });
            let mouse = app.world().resource::<ButtonInput<MouseButton>>();
            assert!(!mouse.just_pressed(MouseButton::Left));
            app.update();
            assert!(app.world().resource::<Editor>().held_library_id().is_some());
        }
    }

    #[test]
    fn a_locked_blueprint_is_refused_with_a_message() {
        let mut app = app(BlueprintAccess::Menu);
        app.insert_resource(Sim::default());
        assert_eq!(press(&mut app, KeyCode::Numpad1), None);
        assert_eq!(app.world().resource::<Messages<Notify>>().len(), 1);
    }

    /// La page et un bâtiment en main s'excluent, dans les deux sens.
    #[test]
    fn a_building_in_hand_brings_the_buildings_back() {
        let mut app = app(BlueprintAccess::Pages);
        app.world_mut().resource_mut::<PlacementState>().selected = Some(BuildingKind::Belt);
        press(&mut app, open_key());
        assert!(is_open(&app));
        assert_eq!(app.world().resource::<PlacementState>().selected, None);
        app.world_mut().resource_mut::<PlacementState>().selected = Some(BuildingKind::Belt);
        app.update();
        assert!(!is_open(&app));
    }

    #[test]
    fn escape_closes_the_grid_and_the_drawer() {
        for access in [BlueprintAccess::Menu, BlueprintAccess::Drawer] {
            let mut app = app(access);
            press(&mut app, open_key());
            press(&mut app, KeyCode::Escape);
            assert!(!is_open(&app));
        }
    }

    #[test]
    fn releasing_the_key_takes_the_aimed_blueprint() {
        for aims in [true, false] {
            let mut app = app(BlueprintAccess::Wheel);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(open_key());
            app.update();
            assert!(is_open(&app));
            if aims {
                app.insert_resource(wheel::Wheel::aiming_at(0));
            }
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.release(open_key());
            app.update();
            assert!(!is_open(&app));
            let held = app.world().resource::<Editor>().held_library_id();
            assert_eq!(held.is_some(), aims);
        }
    }

    #[test]
    fn only_the_chosen_interface_has_buttons() {
        let mut app = app(BlueprintAccess::Off);
        assert_eq!(button(&mut app), None);
        press(&mut app, open_key());
        assert!(!is_open(&app));
        for access in WITH_BUTTONS {
            app.world_mut().resource_mut::<Settings>().blueprint_access = access;
            app.update();
            app.update();
            let mut buttons = app.world_mut().query::<&PinButton>();
            assert_eq!(buttons.iter(app.world()).count(), 1);
        }
        // Sans la collection, il n'y a pas de plans.
        app.world_mut().resource_mut::<Settings>().blueprint_library = false;
        app.update();
        app.update();
        assert_eq!(button(&mut app), None);
    }

    #[test]
    fn unpinning_removes_the_button() {
        let mut app = app(BlueprintAccess::Menu);
        assert!(button(&mut app).is_some());
        let mut library = app.world_mut().resource_mut::<Library>();
        library.0.unpin(1).unwrap();
        app.update();
        app.update();
        assert_eq!(button(&mut app), None);
    }
}
