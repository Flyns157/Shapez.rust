//! Étiquettes des balises sur la carte en vue d'ensemble et boussole du hub.

use bevy::{picking::hover::Hovered, prelude::*};

use shapez_sim::building::Layer;

use crate::{
    hud::hud_scale::HudScale,
    input::camera::{MainCamera, TILE_SIZE, Zoom, tile_to_world},
    persistence::settings::Settings,
    render::screenshot::Exporting,
    render::shape_textures::ShapeTextures,
    sim::Sim,
};

use super::{
    HubCompass, MapLabel, MapLabels, Shown, list::Part, list::label_entries, list::waypoint_icon,
};

/// Étiquettes des balises sur la carte (`drawOverlays`), en vue d'ensemble : cadre
/// blanc à 70 % arrondi de 15 px de haut, texte noir gras de 12 px (ou la forme), icône
/// de la couche à gauche ; opacité 0.7, pleine au survol. Les étiquettes suivent la
/// caméra à chaque image.
pub(super) fn update_map_labels(
    mut commands: Commands,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    exporting: Option<Res<Exporting>>,
    scale: Res<HudScale>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    root: Single<(Entity, &mut Node, &mut Shown), With<MapLabels>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut labels: Query<
        (
            &MapLabel,
            &Hovered,
            &mut Node,
            &mut BackgroundColor,
            &Children,
        ),
        Without<MapLabels>,
    >,
    mut parts: Query<(Option<&mut TextColor>, Option<&mut ImageNode>)>,
) {
    let (root, mut root_node, mut shown) = root.into_inner();
    let overview = zoom.is_overview() && exporting.is_none();
    let display = if overview {
        Display::Flex
    } else {
        Display::None
    };
    if root_node.display != display {
        root_node.display = display;
    }
    if !overview {
        return;
    }
    let s = scale.0;
    let model: Vec<String> = sim
        .marks
        .waypoints
        .iter()
        .map(|w| format!("{}:{:?}", w.label, w.layer))
        .chain(std::iter::once(format!("{s}:{}", settings.waypoint_shapes)))
        .collect();
    if shown.0 != model {
        shown.0 = model;
        let entries = label_entries(&sim, settings.waypoint_shapes, &mut textures, &mut images);
        commands.entity(root).despawn_children().with_children(|p| {
            for (index, parts, layer) in entries {
                p.spawn((
                    MapLabel(index),
                    Hovered::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        align_items: AlignItems::Center,
                        height: Val::Px(15.0 * s),
                        // 7 px de marge, l'icône, puis 6 px jusqu'au texte.
                        padding: UiRect::new(
                            Val::Px(13.0 * s),
                            Val::Px(2.0 * s),
                            Val::ZERO,
                            Val::ZERO,
                        ),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(Color::WHITE.with_alpha(0.7 * 0.7)),
                ))
                .with_children(|l| spawn_label_parts(l, &assets, layer, parts, s));
            }
        });
        return;
    }
    let (camera, global) = *camera;
    for (&MapLabel(index), hovered, mut node, mut background, children) in &mut labels {
        let (x, y) = match index {
            Some(i) => match sim.marks.waypoints.get(i) {
                Some(w) => (w.x, w.y),
                None => continue,
            },
            None => (0.0, 0.0),
        };
        let at = tile_to_world(x, y).extend(0.0);
        let Ok(screen) = camera.world_to_viewport(global, at) else {
            node.display = Display::None;
            continue;
        };
        let (left, top) = (Val::Px(screen.x - 7.0 * s), Val::Px(screen.y - 12.0 * s));
        if node.left != left || node.top != top || node.display != Display::Flex {
            node.left = left;
            node.top = top;
            node.display = Display::Flex;
        }
        let alpha = if hovered.get() { 1.0 } else { 0.7 };
        let wanted = BackgroundColor(Color::WHITE.with_alpha(0.7 * alpha));
        if *background != wanted {
            *background = wanted;
        }
        for &child in children {
            if let Ok((text, image)) = parts.get_mut(child) {
                if let Some(mut text) = text {
                    text.0 = Color::BLACK.with_alpha(alpha);
                }
                if let Some(mut image) = image {
                    image.color = Color::WHITE.with_alpha(alpha);
                }
            }
        }
    }
}

/// Boussole du hub (`rerenderWaypointsCompass`) : au-delà de 10 tuiles à l'écran, une
/// flèche tournée vers le hub remplace l'icône du repère.
pub(super) fn update_compass(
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

/// Contenu d'une étiquette : icône de la couche, puis formes et textes du nom.
fn spawn_label_parts(
    l: &mut ChildSpawnerCommands,
    assets: &AssetServer,
    layer: Layer,
    parts: Vec<Part>,
    s: f32,
) {
    let only_shape = matches!(parts.as_slice(), [Part::Shape(_)]);
    l.spawn((
        ImageNode::new(assets.load(waypoint_icon("sprites/misc", layer))),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(7.0 * s - 4.5 * s),
            top: Val::Px(7.5 * s - 4.5 * s),
            width: Val::Px(9.0 * s),
            height: Val::Px(9.0 * s),
            ..default()
        },
        Pickable::IGNORE,
    ));
    for part in parts {
        match part {
            Part::Shape(shape) => {
                // Forme seule : `textWidth = 40`, la forme de 14 px et
                // du vide.
                let margin = if only_shape {
                    (40.0 - 14.0 * s).max(0.0)
                } else {
                    0.0
                };
                l.spawn((
                    ImageNode::new(shape),
                    Node {
                        width: Val::Px(14.0 * s),
                        height: Val::Px(14.0 * s),
                        margin: UiRect::right(Val::Px(margin)),
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
            }
            Part::Text(text) => {
                l.spawn((
                    Text::new(text),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(12.0 * s),
                        weight: FontWeight::BOLD,
                        ..default()
                    },
                    TextColor(Color::BLACK),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            }
        }
    }
}
