//! Barre des bâtiments en bas au centre (`HUDBuildingsToolbar` et `HUDWiresToolbar`,
//! style de `buildings_toolbar.scss`) : une rangée principale et, au-dessus, une rangée
//! secondaire plus petite qui n'apparaît qu'une fois l'un de ses bâtiments débloqué.
//! Un bâtiment verrouillé montre un cadenas pâle ; un clic sélectionne le bâtiment.
//! Seules les cases débloquées captent la souris, comme dans le JS : ailleurs (côtés de
//! la barre, fond des rangées, cadenas), elle agit sur la carte.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_sim::{
    building::{BuildingKind, Layer},
    unlocks::is_unlocked,
};

use crate::{
    AppState,
    hud::blueprint_library::{LibraryIcon, PinsOpen, pins_page, pins_slot},
    hud::click_through::ClickThrough,
    hud::hud_scale::{HudScale, ScaledNode},
    hud::tutorial::{CurrentStep, TutorialSet, TutorialStep},
    hud::unlock_notification::ease,
    hud::wires_ui::ActiveLayer,
    input::camera::Zoom,
    input::placement_ui::{PlacementSet, PlacementState, REGULAR_TOOLBAR, WIRES_TOOLBAR},
    persistence::settings::Settings,
    sim::Sim,
    theme::ThemeId,
};

/// Bâtiments de la rangée secondaire, sur les deux couches.
const SECONDARY: [BuildingKind; 6] = [
    BuildingKind::Storage,
    BuildingKind::Reader,
    BuildingKind::Lever,
    BuildingKind::Filter,
    BuildingKind::Display,
    BuildingKind::ItemProducer,
];

/// Tailles en pixels : case principale, case secondaire, case verrouillée (plus
/// étroite), icône verrouillée de la rangée secondaire.
const SLOT: f32 = 40.0;
const SECONDARY_SLOT: f32 = 30.0;
const LOCKED_WIDTH: f32 = 25.0;
const SECONDARY_LOCK: f32 = 13.0;

/// Vert de la case à prendre pendant le tutoriel, pour le fond et le halo.
const TUTORIAL_GREEN: Color = Color::srgba(74.0 / 255.0, 237.0 / 255.0, 134.0 / 255.0, 0.5);
/// Côté de la flèche du tutoriel.
const TUTORIAL_ARROW: f32 = 25.0;

#[derive(Component, Debug)]
struct ToolbarRow {
    layer: Layer,
    secondary: bool,
}

#[derive(Component, Debug)]
struct ToolbarSlot {
    kind: BuildingKind,
    secondary: bool,
}

#[derive(Component, Debug)]
struct ToolbarIcon {
    kind: BuildingKind,
    secondary: bool,
}

/// Flèche au-dessus de la case à prendre pendant le tutoriel.
#[derive(Component, Debug)]
struct TutorialArrow(BuildingKind);

#[derive(Debug, Default)]
pub struct ToolbarUiPlugin;

impl Plugin for ToolbarUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_toolbar)
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    (track_hover, update_toolbar).chain().before(PlacementSet),
                    show_tutorial_slot.after(update_toolbar).after(TutorialSet),
                )
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn row_kinds(layer: Layer, secondary: bool) -> Vec<BuildingKind> {
    let all: &[BuildingKind] = match layer {
        Layer::Regular => &REGULAR_TOOLBAR,
        Layer::Wires => &WIRES_TOOLBAR,
    };
    all.iter()
        .copied()
        .filter(|k| SECONDARY.contains(k) == secondary)
        .collect()
}

fn spawn_toolbar(
    mut commands: Commands,
    assets: Res<AssetServer>,
    library_icon: Option<Res<LibraryIcon>>,
) {
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            // Couvre toute la largeur de l'écran pour centrer les rangées.
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.bottom = s.px(10.0);
                n.row_gap = s.px(4.0);
            }),
        ))
        .with_children(|root| {
            root.spawn(pins_page());
            for layer in [Layer::Regular, Layer::Wires] {
                for secondary in [true, false] {
                    root.spawn((
                        ToolbarRow { layer, secondary },
                        Node {
                            flex_direction: FlexDirection::Row,
                            ..default()
                        },
                        ScaledNode::new(|n, s| {
                            n.column_gap = s.px(2.0);
                            n.padding = UiRect::all(s.px(2.0));
                            n.border_radius = BorderRadius::all(s.px(6.0));
                        }),
                        BackgroundColor(Color::NONE),
                    ))
                    .with_children(|row| {
                        for kind in row_kinds(layer, secondary) {
                            row.spawn((
                                ToolbarSlot { kind, secondary },
                                Button,
                                ActivateOnPress,
                                Hovered::default(),
                                slot_pickable(false),
                                Node {
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(Color::NONE),
                            ))
                            .with_child((
                                ToolbarIcon { kind, secondary },
                                ImageNode::new(assets.load(icon_path(kind))),
                                Node {
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                            ))
                            .with_child((
                                TutorialArrow(kind),
                                ImageNode::new(assets.load("ui/icons/tutorial_arrow.png")),
                                Node {
                                    position_type: PositionType::Absolute,
                                    display: Display::None,
                                    bottom: percent(100),
                                    ..default()
                                },
                                ScaledNode::new(|n, s| {
                                    n.width = s.px(TUTORIAL_ARROW);
                                    n.height = s.px(TUTORIAL_ARROW);
                                }),
                            ));
                        }
                        if !secondary {
                            row.spawn(pins_slot(library_icon.as_deref()));
                        }
                    });
                }
            }
        });
}

fn icon_path(kind: BuildingKind) -> String {
    format!("ui/building_icons/{}.png", kind.js_id())
}

/// Une case verrouillée laisse passer la souris : dans le JS, seul `.unlocked .icon` a
/// `pointer-events: all`.
fn slot_pickable(unlocked: bool) -> Pickable {
    if unlocked {
        Pickable::default()
    } else {
        Pickable::IGNORE
    }
}

/// Un clic sur une case débloquée sélectionne son bâtiment (ou le désélectionne).
fn on_activate(
    activate: On<Activate>,
    slots: Query<&ToolbarSlot>,
    sim: Option<Res<Sim>>,
    settings: Res<Settings>,
    mut state: ResMut<PlacementState>,
) {
    let (Ok(slot), Some(sim)) = (slots.get(activate.event_target()), sim) else {
        return;
    };
    if !is_unlocked(slot.kind, &sim) {
        return;
    }
    let kind = (state.selected != Some(slot.kind)).then_some(slot.kind);
    state.select(kind, settings.rotation_by_building);
}

/// Les clics sur la barre et les boutons du HUD (tout ce qui suit le survol) ne posent
/// ni ne suppriment rien sur la carte.
fn track_hover(slots: Query<&Hovered>, mut state: ResMut<PlacementState>) {
    let over = slots.iter().any(Hovered::get);
    if state.over_ui != over {
        state.over_ui = over;
    }
}

fn update_toolbar(
    sim: Res<Sim>,
    state: Res<PlacementState>,
    layer: Res<ActiveLayer>,
    zoom: Res<Zoom>,
    pins: Res<PinsOpen>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    scale: Res<HudScale>,
    mut rows: Query<(&ToolbarRow, &mut Node, &mut BackgroundColor), Without<ToolbarSlot>>,
    mut slots: Query<
        (
            &ToolbarSlot,
            &Hovered,
            &mut Pickable,
            &mut Node,
            &mut BackgroundColor,
        ),
        Without<ToolbarRow>,
    >,
    mut icons: Query<
        (&ToolbarIcon, &mut ImageNode, &mut Node),
        (Without<ToolbarRow>, Without<ToolbarSlot>),
    >,
) {
    let dark = settings.theme.is_dark();
    // `rgba($ingameHudBg, 0.07)`, ou le fond sombre assombri en thème sombre.
    let row_color = if settings.theme == ThemeId::Oled {
        crate::ui_kit::OLED.hud_bg
    } else if dark {
        Color::srgba_u8(0x1f, 0x20, 0x24, 242)
    } else {
        Color::srgba_u8(0x33, 0x34, 0x3b, 16)
    };
    for (row, mut node, mut background) in &mut rows {
        let any_unlocked = row_kinds(row.layer, row.secondary)
            .iter()
            .any(|k| is_unlocked(*k, &sim));
        let shown = row.layer == layer.0
            && !zoom.is_overview()
            && any_unlocked
            // Les plans épinglés prennent la place des bâtiments.
            && !pins.replaces_toolbar(&settings);
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        background.set_if_neq(BackgroundColor(row_color));
    }
    for (slot, hovered, mut pickable, mut node, mut background) in &mut slots {
        let unlocked = is_unlocked(slot.kind, &sim);
        pickable.set_if_neq(slot_pickable(unlocked));
        // Hors du mode créatif, son bâtiment n'a pas même un cadenas.
        let display = if unlocked || !slot.kind.is_creative_only() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let size = if slot.secondary { SECONDARY_SLOT } else { SLOT };
        let width = scale.px(if unlocked { size } else { LOCKED_WIDTH });
        if node.width != width {
            node.width = width;
        }
        let height = scale.px(size);
        if node.height != height {
            node.height = height;
            node.border_radius = BorderRadius::all(scale.px(5.4));
        }
        let color = if !unlocked {
            Color::NONE
        } else if state.selected == Some(slot.kind) {
            // `rgba(lighten($colorBlueBright, 9), 0.4)`.
            Color::srgba_u8(0x71, 0xaf, 0xe6, 102)
        } else if hovered.get() {
            if dark {
                Color::srgba(1.0, 1.0, 1.0, 0.07)
            } else {
                Color::srgba_u8(30, 40, 90, 26)
            }
        } else {
            Color::NONE
        };
        background.set_if_neq(BackgroundColor(color));
    }
    for (icon, mut image, mut node) in &mut icons {
        let unlocked = is_unlocked(icon.kind, &sim);
        let path = if unlocked {
            icon_path(icon.kind)
        } else {
            "ui/locked_building.png".to_string()
        };
        let handle = assets.load(path);
        if image.image != handle {
            image.image = handle;
        }
        // `background: center / 70%` (45 % en rangée secondaire, cadenas de 13 px),
        // et `opacity: 0.15` pour une case verrouillée. Le pourcentage se rapporte à
        // la largeur de la case : une case verrouillée ne fait que 25 px de large, son
        // cadenas fait donc 70 % de 25 px et non de 40 px (sinon il déborde et se tasse).
        let side = match (icon.secondary, unlocked) {
            (false, true) => scale.px(SLOT * 0.7),
            (false, false) => scale.px(LOCKED_WIDTH * 0.7),
            (true, true) => scale.px(SECONDARY_SLOT * 0.45),
            (true, false) => scale.px(SECONDARY_LOCK),
        };
        if node.width != side {
            node.width = side;
            node.height = side;
        }
        let tint = Color::WHITE.with_alpha(if unlocked { 1.0 } else { 0.15 });
        if image.color != tint {
            image.color = tint;
        }
    }
}

/// Case à mettre en évidence : le bâtiment de l'étape, tant qu'il n'est pas en main.
fn tutorial_slot(
    step: Option<TutorialStep>,
    selected: Option<BuildingKind>,
) -> Option<BuildingKind> {
    let kind = step.and_then(TutorialStep::highlighted_building);
    kind.filter(|_| kind != selected)
}

/// Halo vert et flèche qui bouge sur la case à prendre pendant le tutoriel
/// (`html[data-tutorial-step=…]` de `buildings_toolbar.scss`).
fn show_tutorial_slot(
    mut commands: Commands,
    step: Res<CurrentStep>,
    state: Res<PlacementState>,
    time: Res<Time<Real>>,
    scale: Res<HudScale>,
    mut slots: Query<(Entity, &ToolbarSlot, &mut BackgroundColor, Has<BoxShadow>)>,
    mut arrows: Query<(&TutorialArrow, &mut Node, &mut UiTransform)>,
) {
    let wanted = tutorial_slot(step.0, state.selected);
    for (entity, slot, mut background, glowing) in &mut slots {
        if Some(slot.kind) == wanted {
            background.set_if_neq(BackgroundColor(TUTORIAL_GREEN));
            if !glowing || scale.is_changed() {
                // `0 0 10px 5px` : le flou de Bevy est l'écart type, soit la moitié de
                // celui du CSS.
                let (spread, blur) = (scale.px(5.0), scale.px(5.0));
                let glow = BoxShadow::new(TUTORIAL_GREEN, px(0), px(0), spread, blur);
                commands.entity(entity).insert(glow);
            }
        } else if glowing {
            commands.entity(entity).remove::<BoxShadow>();
        }
    }
    // Descend de 20 % puis remonte, chaque seconde (`1s ease-in-out infinite`).
    let phase = time.elapsed_secs().fract();
    let drop = 20.0 * ease(1.0 - (2.0 * phase - 1.0).abs());
    for (arrow, mut node, mut transform) in &mut arrows {
        let shown = Some(arrow.0) == wanted;
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        if shown {
            transform.translation = Val2::new(Val::ZERO, percent(drop));
        }
    }
}

#[cfg(test)]
mod tests {
    use shapez_sim::hub_goals::Reward;

    use super::*;
    use crate::hud::click_through::ClickThroughPlugin;

    /// Éléments de la barre qui captent la souris, sans ceux des plans épinglés, cachés
    /// par défaut.
    fn catching(app: &mut App) -> Vec<Option<BuildingKind>> {
        app.world_mut()
            .query_filtered::<
                (Option<&ToolbarSlot>, Option<&Pickable>),
                (With<Node>, Or<(With<ToolbarSlot>, Without<Hovered>)>),
            >()
            .iter(app.world())
            .filter(|(_, pickable)| *pickable != Some(&Pickable::IGNORE))
            .map(|(slot, _)| slot.map(|s| s.kind))
            .collect()
    }

    #[test]
    fn the_tutorial_points_at_the_building_until_it_is_in_hand() {
        let step = Some(TutorialStep::Extractor);
        assert_eq!(tutorial_slot(step, None), Some(BuildingKind::Miner));
        assert_eq!(
            tutorial_slot(step, Some(BuildingKind::Belt)),
            Some(BuildingKind::Miner)
        );
        assert_eq!(tutorial_slot(step, Some(BuildingKind::Miner)), None);
        assert_eq!(tutorial_slot(Some(TutorialStep::Expand), None), None);
        assert_eq!(tutorial_slot(None, None), None);
    }

    #[test]
    fn only_unlocked_slots_catch_the_mouse() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), ClickThroughPlugin))
            .init_asset::<Image>()
            .init_resource::<Sim>()
            .init_resource::<PlacementState>()
            .init_resource::<ActiveLayer>()
            .init_resource::<Zoom>()
            .init_resource::<PinsOpen>()
            .init_resource::<Settings>()
            .init_resource::<HudScale>()
            .add_systems(Startup, spawn_toolbar)
            .add_systems(Update, update_toolbar);
        app.update();
        let mut kinds = catching(&mut app);
        kinds.sort_by_key(|k| *k != Some(BuildingKind::Belt));
        assert_eq!(kinds, [Some(BuildingKind::Belt), Some(BuildingKind::Miner)]);

        // Un bâtiment débloqué en cours de partie devient cliquable.
        app.world_mut()
            .resource_mut::<Sim>()
            .hub
            .grant_reward(Reward::Balancer);
        app.update();
        assert!(catching(&mut app).contains(&Some(BuildingKind::Balancer)));
    }
}
