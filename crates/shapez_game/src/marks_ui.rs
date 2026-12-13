//! Repères en haut à droite (M par défaut pour en poser un, clic pour y aller, Maj+clic
//! pour le retirer) et formes épinglées à gauche (objectif courant, formes de plan,
//! formes choisies dans le shop) : `hud/parts/waypoints.js`, `hud/parts/pinned_shapes.js`
//! et leurs feuilles de style.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_core::{ShapeDef, ShapeId};
use shapez_sim::{
    editing::{BLUEPRINT_SHAPE, blueprints_unlocked},
    marks::Waypoint,
    upgrades::UpgradeKind,
};

use crate::{
    AppState,
    camera::{MainCamera, TILE_SIZE, Zoom, tile_to_world, world_to_tile},
    hud_scale::{ScaledFont, ScaledNode},
    hud_ui::HUD_TEXT,
    i18n::{format_big_number as big_number, t},
    keybindings::{Action, just_pressed},
    settings::Settings,
    shape_textures::ShapeTextures,
    sim::Sim,
    theme::ThemeId,
};

#[derive(Debug, Default)]
pub struct MarksUiPlugin;

impl Plugin for MarksUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_panels)
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    add_waypoint,
                    update_waypoints,
                    update_pinned,
                    update_compass,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

#[derive(Component, Debug)]
struct WaypointsPanel;

#[derive(Component, Debug)]
struct PinnedPanel;

#[derive(Component, Debug, Default, PartialEq)]
struct Shown(Vec<String>);

/// `None` : le hub.
#[derive(Component, Debug, Clone, Copy)]
struct WaypointButton(Option<usize>);

/// Bouton de retrait d'une forme épinglée.
#[derive(Component, Debug, Clone, Copy)]
struct UnpinButton(ShapeId);

/// Icône du hub : flèche vers le hub quand il est loin, sinon le repère.
#[derive(Component, Debug)]
struct HubCompass;

/// Couleur des textes : `#333438`, ou blanc en thème sombre (`DarkThemeInvert`).
fn hud_text(settings: &Settings) -> Color {
    if settings.theme == ThemeId::Dark {
        Color::srgb(0.93, 0.93, 0.93)
    } else {
        HUD_TEXT
    }
}

fn spawn_panels(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        WaypointsPanel,
        Shown::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.top = s.px(45.0);
            n.right = s.px(10.0);
            n.padding = UiRect::new(px(0), s.px(5.0), s.px(5.0), s.px(5.0));
        }),
    ));
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        PinnedPanel,
        Shown::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.top = s.px(150.0);
            n.left = s.px(9.0);
        }),
    ));
}

fn add_waypoint(
    keys: Res<ButtonInput<KeyCode>>,
    zoom: Res<Zoom>,
    camera: Single<&Transform, With<MainCamera>>,
    mut sim: ResMut<Sim>,
) {
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if ctrl || !just_pressed(&keys, Action::CreateMarker) {
        return;
    }
    let center = world_to_tile(camera.translation.truncate());
    let label = sim.marks.fresh_label();
    sim.marks.waypoints.push(Waypoint {
        label,
        x: center.x,
        y: center.y,
        zoom: zoom.0,
    });
}

fn on_activate(
    activate: On<Activate>,
    waypoints: Query<&WaypointButton>,
    unpin: Query<&UnpinButton>,
    keys: Res<ButtonInput<KeyCode>>,
    sim: Option<ResMut<Sim>>,
    mut zoom: ResMut<Zoom>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
) {
    let Some(mut sim) = sim else {
        return;
    };
    let target = activate.event_target();
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if let Ok(&WaypointButton(index)) = waypoints.get(target) {
        match index {
            Some(i) if shift => {
                if i < sim.marks.waypoints.len() {
                    sim.marks.waypoints.remove(i);
                }
            }
            Some(i) => {
                if let Some(w) = sim.marks.waypoints.get(i) {
                    for mut t in &mut camera {
                        t.translation = tile_to_world(w.x, w.y).extend(t.translation.z);
                    }
                    zoom.0 = w.zoom;
                }
            }
            None => {
                for mut t in &mut camera {
                    t.translation = tile_to_world(0.0, 0.0).extend(t.translation.z);
                }
            }
        }
    } else if let Ok(&UnpinButton(shape)) = unpin.get(target) {
        sim.marks.toggle_pin(shape);
    }
}

/// Quantité demandée pour une forme par le prochain palier d'une amélioration.
fn upgrade_need(sim: &Sim, shape: ShapeId) -> Option<u64> {
    let key = sim.registry.get(shape).short_key();
    UpgradeKind::ALL.into_iter().find_map(|kind| {
        sim.hub
            .next_tier(kind)?
            .required
            .iter()
            .find(|(k, _)| *k == key)
            .map(|&(_, amount)| amount)
    })
}

fn label(text: impl Into<String>, size: f32, color: Color, bold: bool) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            ..default()
        },
        ScaledFont(size),
        TextColor(color),
        TextLayout::no_wrap(),
    )
}

/// Liste des repères : `.waypoint` (texte gras de 10 px, opacité 0.7, icône de 8 px à
/// gauche) ; le hub en premier, avec sa boussole de 12 px.
fn update_waypoints(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    panel: Single<(Entity, &mut Shown), With<WaypointsPanel>>,
) {
    let color = hud_text(&settings).with_alpha(0.7);
    let mut model: Vec<String> = sim
        .marks
        .waypoints
        .iter()
        .map(|w| w.label.clone())
        .collect();
    model.push(format!("{color:?}"));
    let (entity, mut shown) = panel.into_inner();
    if shown.0 == model {
        return;
    }
    shown.0 = model;
    let icon: Handle<Image> = assets.load("sprites/misc/waypoint.png");
    let mut entries = vec![(None, t("ingame.waypoints.hub"))];
    entries.extend(
        sim.marks
            .waypoints
            .iter()
            .enumerate()
            .map(|(i, w)| (Some(i), w.label.clone())),
    );
    commands
        .entity(entity)
        .despawn_children()
        .with_children(|p| {
            for (index, text) in entries {
                let hub = index.is_none();
                p.spawn((
                    WaypointButton(index),
                    Button,
                    ActivateOnPress,
                    Hovered::default(),
                    Node {
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ScaledNode::new(move |n, s| {
                        n.margin = UiRect::bottom(s.px(1.0));
                        n.column_gap = s.px(if hub { 1.0 } else { 3.0 });
                    }),
                ))
                .with_children(|row| {
                    let side = if hub { 12.0 } else { 8.0 };
                    let mut image = row.spawn((
                        ImageNode::new(icon.clone()).with_color(Color::WHITE.with_alpha(0.7)),
                        Node::default(),
                        ScaledNode::new(move |n, s| {
                            n.width = s.px(side);
                            n.height = s.px(side);
                        }),
                    ));
                    if hub {
                        image.insert(HubCompass);
                    }
                    row.spawn(label(text, 10.0, color, true));
                });
            }
        });
}

/// Boussole du hub (`rerenderWaypointsCompass`) : au-delà de 10 tuiles à l'écran, une
/// flèche tournée vers le hub remplace l'icône du repère.
fn update_compass(
    zoom: Res<Zoom>,
    assets: Res<AssetServer>,
    camera: Single<&Transform, With<MainCamera>>,
    mut compass: Query<(&mut ImageNode, &mut UiTransform), With<HubCompass>>,
) {
    let center = camera.translation.truncate();
    let far = center.length() > 10.0 * TILE_SIZE / zoom.0;
    for (mut image, mut transform) in &mut compass {
        let (path, wanted) = if far {
            // Direction du hub à l'écran (y vers le bas) : `-centre`, y inversé. Dans le
            // repère de `UiTransform` (sens horaire à l'écran), le sprite tel qu'affiché
            // pointe à -45° : on le tourne de `direction + 45°` (mesuré en captures).
            let direction = center.y.atan2(-center.x);
            let angle = direction + 45f32.to_radians();
            (
                "sprites/misc/hub_direction_indicator.png",
                UiTransform {
                    rotation: Rot2::radians(angle),
                    // La flèche occupe 30 px du tampon de 48 px, le repère 70 %.
                    scale: Vec2::splat(30.0 / 48.0 / 0.7),
                    ..default()
                },
            )
        } else {
            ("sprites/misc/waypoint.png", UiTransform::default())
        };
        let handle = assets.load(path);
        if image.image != handle {
            image.image = handle;
        }
        if *transform != wanted {
            *transform = wanted;
        }
    }
}

/// Formes épinglées : forme de 25 px, quantité en gras (10 px) et objectif « /N » en
/// 7 px ; repère d'objectif ou bouton de retrait de 8 px à gauche.
fn update_pinned(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    panel: Single<(Entity, &mut Shown), With<PinnedPanel>>,
) {
    #[derive(PartialEq)]
    enum Kind {
        Goal,
        Blueprint,
        Pinned,
    }
    // (forme, quantité, objectif, genre).
    let goal = sim.hub.goal();
    let mut rows: Vec<(ShapeId, u64, Option<String>, Kind)> = vec![(
        goal.shape,
        sim.hub.goal_delivered(),
        Some(format!(
            "/{}{}",
            format_big_number(goal.required),
            if goal.throughput_only { " /s" } else { "" }
        )),
        Kind::Goal,
    )];
    if blueprints_unlocked(&sim)
        && let Some(id) = sim
            .registry
            .find(&ShapeDef::from_short_key(BLUEPRINT_SHAPE).expect("forme de plan valide"))
    {
        rows.push((id, sim.hub.stored(id), None, Kind::Blueprint));
    }
    for &shape in &sim.marks.pinned {
        let need = upgrade_need(&sim, shape).map(|n| format!("/{}", format_big_number(n)));
        rows.push((shape, sim.hub.stored(shape), need, Kind::Pinned));
    }
    let color = hud_text(&settings);
    let mut model: Vec<String> = rows
        .iter()
        .map(|(s, a, g, _)| format!("{s:?}:{a}:{g:?}"))
        .collect();
    model.push(format!("{color:?}"));
    let (entity, mut shown) = panel.into_inner();
    if shown.0 == model {
        return;
    }
    shown.0 = model;

    let goal_marker: Handle<Image> = assets.load("ui/icons/current_goal_marker.png");
    let blueprint_marker: Handle<Image> = assets.load("ui/icons/blueprint_marker.png");
    let unpin: Handle<Image> = assets.load("ui/icons/unpin_shape.png");
    commands
        .entity(entity)
        .despawn_children()
        .with_children(|p| {
            for (id, amount, need, kind) in rows {
                let handle = textures.get_or_render(*sim.registry.get(id), &mut images);
                // `.completed` : objectif atteint, ligne à demi transparente.
                let completed =
                    kind == Kind::Pinned && upgrade_need(&sim, id).is_some_and(|n| amount >= n);
                let alpha = if completed { 0.5 } else { 1.0 };
                p.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.margin = UiRect::bottom(s.px(4.0));
                    }),
                ))
                .with_children(|row| {
                    // Marqueur de 8 px, 7 px à gauche de la ligne.
                    let marker = match kind {
                        Kind::Goal => Some((goal_marker.clone(), 4.0, None)),
                        Kind::Blueprint => Some((blueprint_marker.clone(), 4.0, None)),
                        Kind::Pinned => Some((unpin.clone(), 3.0, Some(UnpinButton(id)))),
                    };
                    if let Some((image, top, button)) = marker {
                        let mut m = row.spawn((
                            ImageNode::new(image).with_color(Color::WHITE.with_alpha(0.7 * alpha)),
                            Node {
                                position_type: PositionType::Absolute,
                                ..default()
                            },
                            ScaledNode::new(move |n, s| {
                                n.width = s.px(8.0);
                                n.height = s.px(8.0);
                                n.left = s.px(-7.0);
                                n.top = s.px(top);
                            }),
                        ));
                        if let Some(button) = button {
                            m.insert((button, Button, ActivateOnPress, Hovered::default()));
                        }
                    }
                    row.spawn((
                        ImageNode::new(handle).with_color(Color::WHITE.with_alpha(alpha)),
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.width = s.px(25.0);
                            n.height = s.px(25.0);
                        }),
                    ));
                    row.spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        ScaledNode::new(|n, s| n.margin = UiRect::left(s.px(5.0))),
                    ))
                    .with_children(|col| {
                        col.spawn(label(
                            format_big_number(amount),
                            10.0,
                            color.with_alpha(alpha),
                            true,
                        ));
                        if let Some(need) = need {
                            col.spawn(label(need, 7.0, color.with_alpha(0.9 * alpha), false));
                        }
                    });
                });
            }
        });
}

/// [`i18n::format_big_number`] pour les quantités du hub (`u64`).
fn format_big_number(n: u64) -> String {
    big_number(u32::try_from(n).unwrap_or(u32::MAX))
}
