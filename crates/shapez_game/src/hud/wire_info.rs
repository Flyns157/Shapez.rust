//! Réseau survolé sur la couche wires, port de `hud/parts/wire_info.js` : les câbles et
//! tunnels de chaque réseau relié au câble, au tunnel ou au pin sous le curseur sont
//! repeints de la couleur `map.wires.highlightColor`, et la valeur du réseau s'affiche
//! à côté du curseur (`network_empty.png` sans valeur, `network_conflict.png` en cas de
//! conflit).

use bevy::prelude::*;
use shapez_core::{Item, TilePos};
use shapez_sim::{
    building::{Building, Layer},
    placement::BuildingId,
};

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    input::camera::{TILE_SIZE, Zoom, tile_to_world, world_to_tile},
    input::placement_ui::{PlacementSet, PlacementState},
    persistence::settings::Settings,
    render::buildings_view::WIRES_Z,
    render::shape_textures::ShapeTextures,
    render::silhouettes::{self, OVERLAY_RES},
    sim::Sim,
    theme::active,
};

/// Une cellule repeinte d'un câble ou d'un tunnel du réseau survolé.
#[derive(Component, Debug)]
struct HighlightCell;

/// Valeur du réseau survolé, à côté du curseur.
#[derive(Component, Debug)]
struct ValueBubble;

/// Côté de la valeur, en pixels d'écran.
const BUBBLE_SIZE: f32 = 60.0;
/// Au-dessus des câbles, des marqueurs de pins et du fantôme de placement.
const HIGHLIGHT_Z: f32 = WIRES_Z + 4.0;
const BUBBLE_Z: f32 = 60.0;

#[derive(Debug, Default)]
pub struct WireInfoPlugin;

impl Plugin for WireInfoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update_wire_info
                .after(PlacementSet)
                .run_if(in_state(AppState::InGame)),
        );
    }
}

/// Ce que montre le survol.
#[derive(Debug, Clone, PartialEq)]
enum Bubble {
    Empty,
    Conflict,
    Value(Item),
}

/// Le curseur touche-t-il le motif du bâtiment (`getIsEntityIntersectedWithMatrix`) ?
/// `tile` : position du curseur en tuiles fractionnaires.
fn touches_pattern(building: &Building, tile: Vec2) -> bool {
    let Some(matrix) = silhouettes::matrix(building, building.rotation) else {
        return true;
    };
    let res = OVERLAY_RES as f32;
    let x = (tile.x.rem_euclid(1.0) * res).floor().min(res - 1.0) as usize;
    let y = (tile.y.rem_euclid(1.0) * res).floor().min(res - 1.0) as usize;
    matrix[x + y * OVERLAY_RES] != 0
}

/// Cellules (centre, côté) d'une tuile repeinte : le motif 3 × 3, ou la tuile pleine.
fn cells(building: &Building, tile: TilePos, out: &mut Vec<(Vec2, f32)>) {
    let cell = TILE_SIZE / OVERLAY_RES as f32;
    match silhouettes::matrix(building, building.rotation) {
        Some(matrix) => {
            for (k, &on) in matrix.iter().enumerate() {
                if on == 0 {
                    continue;
                }
                let x = tile.x as f32 + ((k % OVERLAY_RES) as f32 + 0.5) / OVERLAY_RES as f32;
                let y = tile.y as f32 + ((k / OVERLAY_RES) as f32 + 0.5) / OVERLAY_RES as f32;
                out.push((tile_to_world(x, y), cell));
            }
        }
        None => out.push((
            tile_to_world(tile.x as f32 + 0.5, tile.y as f32 + 0.5),
            TILE_SIZE,
        )),
    }
}

/// Sprite d'une cellule repeinte, réutilisé d'une image à l'autre.
type HighlightSprite = (
    &'static mut Sprite,
    &'static mut Transform,
    &'static mut Visibility,
);

fn update_wire_info(
    mut commands: Commands,
    layer: Res<ActiveLayer>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    mut shown_networks: Local<Option<(Vec<BuildingId>, Color)>>,
    mut highlight: Query<HighlightSprite, (With<HighlightCell>, Without<ValueBubble>)>,
    mut bubble: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<ValueBubble>>,
) {
    // Réseaux survolés : leurs câbles et tunnels, et la valeur s'il n'y en a qu'un.
    let mut members: Vec<BuildingId> = Vec::new();
    let mut value: Option<Bubble> = None;
    let cursor = state.cursor_world.filter(|_| layer.0 == Layer::Wires);
    if let Some(cursor) = cursor {
        let tile_f = world_to_tile(cursor);
        let tile = TilePos::new(tile_f.x.floor() as i32, tile_f.y.floor() as i32);
        let hovered = sim
            .buildings
            .building_at_layer(tile, Layer::Wires)
            .filter(|(_, b)| zoom.is_overview() || touches_pattern(b, tile_f));
        if let Some((id, building)) = hovered {
            let networks = sim
                .wiring
                .entity_networks(id, building, tile)
                .unwrap_or_default();
            for network in &networks {
                members.extend(network.wires.iter().chain(&network.tunnels));
            }
            if let [network] = networks.as_slice() {
                value = Some(if network.conflict {
                    Bubble::Conflict
                } else {
                    network.value.map_or(Bubble::Empty, Bubble::Value)
                });
            }
        }
    }

    // Câbles repeints, recalculés seulement quand le réseau survolé change.
    let highlight_color = active(&settings).wires_highlight;
    let color = highlight_color.with_alpha(highlight_color.alpha() * 0.5);
    let key = (members, color);
    if shown_networks.as_ref() != Some(&key) {
        let mut rects = Vec::new();
        for &id in &key.0 {
            if let Some(building) = sim.buildings.get(id) {
                cells(building, building.origin, &mut rects);
            }
        }
        let mut pool = highlight.iter_mut();
        for (center, side) in rects {
            let transform = Transform::from_translation(center.extend(HIGHLIGHT_Z));
            match pool.next() {
                Some((mut s, mut t, mut v)) => {
                    s.color = color;
                    s.custom_size = Some(Vec2::splat(side));
                    *t = transform;
                    *v = Visibility::Inherited;
                }
                None => {
                    commands.spawn((
                        HighlightCell,
                        DespawnOnExit(AppState::InGame),
                        Sprite::from_color(color, Vec2::splat(side)),
                        transform,
                    ));
                }
            }
        }
        for (_, _, mut v) in pool {
            *v = Visibility::Hidden;
        }
        *shown_networks = Some(key);
    }

    // Valeur à côté du curseur, en pixels d'écran (1 unité monde = `zoom` pixels).
    let (Some(cursor), Some(value)) = (cursor, value) else {
        for (_, _, mut v) in &mut bubble {
            *v = Visibility::Hidden;
        }
        return;
    };
    let px = 1.0 / zoom.0;
    let (image, offset) = match value {
        // `draw(mouse.x + 15, mouse.y - 10, 60, 60)` : coin haut-gauche.
        Bubble::Empty => (
            assets.load("sprites/wires/network_empty.png"),
            Vec2::new(15.0, -10.0) + BUBBLE_SIZE / 2.0,
        ),
        Bubble::Conflict => (
            assets.load("sprites/wires/network_conflict.png"),
            Vec2::new(15.0, -10.0) + BUBBLE_SIZE / 2.0,
        ),
        // `drawItemCenteredClipped(mouse.x + 40, mouse.y + 10, 60)` : centre.
        Bubble::Value(item) => (
            match item {
                Item::Bool(b) => assets.load(if b {
                    "sprites/wires/boolean_true.png"
                } else {
                    "sprites/wires/boolean_false.png"
                }),
                Item::Color(c) => assets.load(format!("sprites/colors/{}.png", c.js_name())),
                Item::Shape(id) => textures.get_or_render(*sim.registry.get(id), &mut images),
            },
            Vec2::new(40.0, 10.0),
        ),
    };
    let center = cursor + Vec2::new(offset.x, -offset.y) * px;
    let sprite = Sprite {
        image,
        custom_size: Some(Vec2::splat(BUBBLE_SIZE * px)),
        ..default()
    };
    let transform = Transform::from_translation(center.extend(BUBBLE_Z));
    match bubble.single_mut() {
        Ok((mut s, mut t, mut v)) => {
            if s.image != sprite.image || s.custom_size != sprite.custom_size {
                *s = sprite;
            }
            *t = transform;
            *v = Visibility::Inherited;
        }
        Err(_) => {
            commands.spawn((
                ValueBubble,
                DespawnOnExit(AppState::InGame),
                sprite,
                transform,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::Rotation;
    use shapez_sim::{building::BuildingKind, placement::Placement};

    use super::*;

    #[test]
    fn a_straight_wire_is_only_touched_on_its_middle_column() {
        let wire = Placement::new(BuildingKind::Wire, TilePos::new(2, 3), Rotation::R0).building();
        assert!(touches_pattern(&wire, Vec2::new(2.5, 3.1)));
        assert!(!touches_pattern(&wire, Vec2::new(2.1, 3.5)));
        assert!(!touches_pattern(&wire, Vec2::new(2.9, 3.5)));
        // Tourné d'un quart : la ligne du milieu.
        let wire =
            Placement::new(BuildingKind::Wire, TilePos::new(-1, 0), Rotation::R90).building();
        assert!(touches_pattern(&wire, Vec2::new(-0.9, 0.5)));
        assert!(!touches_pattern(&wire, Vec2::new(-0.5, 0.1)));
    }

    #[test]
    fn highlighted_wires_keep_their_pattern() {
        let wire = Placement::new(BuildingKind::Wire, TilePos::new(0, 0), Rotation::R0).building();
        let mut rects = Vec::new();
        cells(&wire, wire.origin, &mut rects);
        assert_eq!(rects.len(), 3);
        assert!(
            rects
                .iter()
                .all(|(c, s)| c.x == TILE_SIZE / 2.0 && *s == TILE_SIZE / 3.0)
        );
    }
}
