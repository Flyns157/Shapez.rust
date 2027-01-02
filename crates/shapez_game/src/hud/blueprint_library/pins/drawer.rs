//! Tiroir des plans épinglés au bord droit : une languette, puis la liste des plans quand on
//! la survole ou avec la touche. Il se place sous la liste des balises et sous le panneau du
//! bâtiment en main, qui occupent le même bord, et défile s'il manque de place.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::UiGlobalTransform,
    ui_widgets::{ActivateOnPress, Button, ScrollArea},
};
use shapez_save::blueprints::library::{Entry, MAX_PINS};

use crate::{
    AppState,
    hud::{
        blueprint_library::LibraryIcon, building_info::BuildingInfoPanel, hud_scale::HudScale,
        hud_scale::ScaledNode, marks_ui::WaypointsPanel, variant_picker::VariantPicker,
    },
    i18n::t,
    input::camera::Zoom,
    persistence::settings::{BlueprintAccess, Settings},
    ui_kit::{DarkThemeInvert, RADIUS, UiPalette, font, list_scrollbar, text},
};

use super::{Fill, PinButton, PinsHolder, PinsOpen, icon, pin_number, show};

/// Haut du tiroir quand rien n'est au-dessus : sous les boutons du coin.
const TOP: f32 = 45.0;
/// Écart avec ce qui est au-dessus, et avec le bas de l'écran.
const GAP: f32 = 8.0;
const ROW_HEIGHT: f32 = 27.0;
const WIDTH: f32 = 155.0;
/// Marge autour de la liste, et à sa droite quand la barre de défilement (4 px) y est.
const PADDING: f32 = 4.0;
const SCROLLBAR_PADDING: f32 = 9.0;
/// Part de la hauteur de l'écran que le haut du tiroir ne dépasse pas.
const LOWEST_TOP: f32 = 0.75;

/// Racine du tiroir, languette comprise.
#[derive(Component, Debug)]
struct Drawer;

/// Languette, seule visible quand le tiroir est fermé.
#[derive(Component, Debug)]
struct Tab;

/// Liste des plans, avec sa barre de défilement.
#[derive(Component, Debug)]
struct DrawerList {
    scrollbar: Entity,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(OnEnter(AppState::InGame), spawn)
        .add_systems(
            Update,
            (place, show_scrollbar, super::bar::show_toolbar_slot)
                .run_if(in_state(AppState::InGame)),
        );
}

fn spawn(mut commands: Commands, library: Option<Res<LibraryIcon>>) {
    let tab_icon = library.map(|icon| icon.0.clone()).unwrap_or_default();
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        Drawer,
        Hovered::default(),
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            right: px(0),
            ..default()
        },
        children![
            (
                Tab,
                Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(23.0);
                    n.height = s.px(28.0);
                    n.border_radius = BorderRadius::left(s.px(RADIUS));
                }),
                BackgroundColor(Color::NONE),
                children![(
                    ImageNode::new(tab_icon).with_color(Color::WHITE.with_alpha(0.7)),
                    DarkThemeInvert,
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.width = s.px(15.0);
                        n.height = s.px(15.0);
                    }),
                )],
            ),
            (
                PinsHolder(BlueprintAccess::Drawer),
                Node {
                    display: Display::None,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(WIDTH);
                    n.border_radius = BorderRadius::left(s.px(RADIUS));
                }),
                BackgroundColor(Color::NONE),
            ),
        ],
    ));
}

/// Liste des plans, avec leur nom et leur chiffre.
pub(super) fn fill(commands: &mut Commands, fill: Fill) {
    let palette = fill.palette;
    commands
        .entity(fill.holder)
        .insert(BackgroundColor(palette.dialog_bg.with_alpha(0.95)));
    let list = commands
        .spawn((
            ScrollArea,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                width: percent(100),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(PADDING))),
            ChildOf(fill.holder),
        ))
        .id();
    let scrollbar = commands
        .spawn((list_scrollbar(list, palette), ChildOf(fill.holder)))
        // Sans rail : il ressemblait à un vide entre le tiroir et le bord de l'écran.
        .insert(BackgroundColor(Color::NONE))
        .id();
    commands.entity(list).insert(DrawerList { scrollbar });
    let mut empty = true;
    for pin in 0..MAX_PINS {
        if let Some(entry) = fill.library.0.pinned(pin) {
            spawn_row(commands, fill, entry, pin, list);
            empty = false;
        }
    }
    if empty {
        commands.spawn((
            text(t("port.blueprintLibrary.noPins"), font::SMALL, palette.text),
            ChildOf(list),
        ));
    }
}

fn spawn_row(commands: &mut Commands, fill: Fill, entry: &Entry, pin: u8, list: Entity) {
    let palette = fill.palette;
    commands
        .spawn((
            PinButton(entry.id),
            Button,
            ActivateOnPress,
            Hovered::default(),
            Node {
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.height = s.px(ROW_HEIGHT);
                n.column_gap = s.px(5.0);
                n.padding = UiRect::horizontal(s.px(4.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(Color::NONE),
            ChildOf(list),
        ))
        .with_children(|row| {
            row.spawn((
                Node {
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                ScaledNode::new(|n, s| n.width = s.px(23.0)),
            ))
            .with_child(icon(entry, 21.0));
            // Un nom long est coupé, pas son chiffre.
            row.spawn(Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_child((
                text(entry.name.clone(), font::SMALL, palette.text),
                TextLayout::no_wrap(),
            ));
            row.spawn((
                text(pin_number(pin), font::SMALL * 0.9, palette.text),
                TextLayout::no_wrap(),
            ));
        });
}

/// Éléments du même bord, au-dessus du tiroir.
type Above = Or<(
    With<WaypointsPanel>,
    With<BuildingInfoPanel>,
    With<VariantPicker>,
)>;

/// Haut du tiroir, en pixels : sous `bottom`, le plus bas de ce qui est au-dessus.
fn drawer_top(bottom: f32, scale: f32, screen: f32) -> f32 {
    (bottom + GAP * scale)
        .max(TOP * scale)
        .min(LOWEST_TOP * screen)
}

/// Place le tiroir, et l'ouvre au survol.
fn place(
    settings: Res<Settings>,
    zoom: Res<Zoom>,
    open: Res<PinsOpen>,
    scale: Res<HudScale>,
    ui: UiPalette,
    window: Single<&Window>,
    above: Query<(&ComputedNode, &UiGlobalTransform), Above>,
    drawer: Single<(&Hovered, &mut Node), With<Drawer>>,
    tab: Single<(&mut Node, &mut BackgroundColor), (With<Tab>, Without<Drawer>)>,
    mut lists: Query<(&PinsHolder, &mut Node), (Without<Drawer>, Without<Tab>)>,
) {
    let (hovered, mut node) = drawer.into_inner();
    show(
        &mut node,
        settings.pins_access() == BlueprintAccess::Drawer && !zoom.is_overview(),
    );
    let bottom = above
        .iter()
        .map(|(node, at)| (at.translation.y + node.size().y / 2.0) * node.inverse_scale_factor())
        .fold(0.0, f32::max);
    let top = drawer_top(bottom, scale.0, window.height());
    if node.top != px(top) {
        node.top = px(top);
    }
    let shown = open.0 || hovered.get();
    let (mut tab, mut background) = tab.into_inner();
    show(&mut tab, !shown);
    background.set_if_neq(BackgroundColor(ui.get().dialog_bg.with_alpha(0.95)));
    let max_height = px(window.height() - top - GAP * scale.0);
    for (holder, mut list) in &mut lists {
        if holder.0 == BlueprintAccess::Drawer {
            show(&mut list, shown);
            if list.max_height != max_height {
                list.max_height = max_height;
            }
        }
    }
}

/// Montre la barre de défilement, à l'écart des plans, seulement s'ils ne tiennent pas tous :
/// sinon son curseur longerait tout le bord de l'écran.
fn show_scrollbar(
    scale: Res<HudScale>,
    mut lists: Query<(&DrawerList, &ComputedNode, &mut Node)>,
    mut scrollbars: Query<&mut Node, Without<DrawerList>>,
) {
    for (list, computed, mut node) in &mut lists {
        // Un demi-pixel d'arrondi n'est pas un débordement.
        let scrolls = computed.content_size().y > computed.size().y + 0.5;
        if let Ok(mut scrollbar) = scrollbars.get_mut(list.scrollbar) {
            show(&mut scrollbar, scrolls);
        }
        let right = scale.px(if scrolls { SCROLLBAR_PADDING } else { PADDING });
        if node.padding.right != right {
            node.padding.right = right;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La liste des balises s'arrête à la moitié de l'écran : le tiroir reste dessous.
    #[test]
    fn the_drawer_stays_below_the_waypoint_list() {
        let (scale, screen) = (1.71, 900.0);
        assert!((drawer_top(0.0, scale, screen) - TOP * scale).abs() < 1e-3);
        for bottom in [110.0, 300.0, TOP * scale + 0.5 * screen] {
            let top = drawer_top(bottom, scale, screen);
            assert!(top > bottom);
            assert!(screen - top > 4.0 * ROW_HEIGHT * scale);
        }
    }

    #[test]
    fn the_scrollbar_shows_only_when_the_list_overflows() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<HudScale>()
            .add_systems(Update, show_scrollbar);
        let scrollbar = app.world_mut().spawn(Node::default()).id();
        let list = app
            .world_mut()
            .spawn((DrawerList { scrollbar }, Node::default()))
            .id();
        for (content, display) in [(100.0, Display::None), (150.0, Display::Flex)] {
            app.world_mut().entity_mut(list).insert(ComputedNode {
                size: Vec2::splat(100.0),
                content_size: Vec2::new(100.0, content),
                ..default()
            });
            app.update();
            let node = |id| app.world().get::<Node>(id).unwrap();
            assert_eq!(node(scrollbar).display, display);
            let scrolls = display == Display::Flex;
            assert_eq!(node(list).padding.right != px(PADDING), scrolls);
        }
    }
}
