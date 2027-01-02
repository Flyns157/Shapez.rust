//! Rendu des items sur les convoyeurs et en sortie de bâtiment.
//!
//! Seuls les items à l'écran sont demandés à la simulation, et aucun en vue d'ensemble
//! (le JS ne les dessine pas non plus à ce zoom) : le coût suit l'écran, pas l'usine.
//! Pendant l'export de la base (F3), c'est toute la zone exportée ; l'image ne montre pas
//! les items des convoyeurs, que le JS dessine à part (`drawBeltItems`).
//!
//! Avec le réglage « convoyeurs simplifiés » (`simplifiedBelts`), seuls les items du
//! chemin de convoyeur survolé sont dessinés, et aucun en sortie de bâtiment ni sur la
//! couche des câbles (`BeltPath.checkIsPotatoMode`, `ItemEjectorSystem.drawChunk`).
//!
//! Un réservoir de sprites est réutilisé d'une image à l'autre : on n'en crée que
//! lorsque le nombre d'items visibles augmente.
//!
//! La simulation avance par ticks de 1/60 s, mais l'écran peut afficher plus d'images :
//! chaque item est dessiné entre sa position au tick précédent et au dernier tick,
//! selon [`DisplayTick`]. Le rendu a donc au plus un pas de retard, et les items
//! glissent à 144 Hz au lieu d'avancer par à-coups. La simulation n'en sait rien.

use bevy::{camera::visibility::RenderLayers, platform::collections::HashMap, prelude::*};
use shapez_core::{Item, TilePos};
use shapez_sim::{
    building::Layer,
    factory::{ItemKey, VisibleItem},
    map::{CHUNK_SIZE, MapResource},
};

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    input::camera::{CameraSet, MainCamera, TILE_SIZE, Zoom, tile_to_world, world_to_tile},
    input::placement_ui::PlacementState,
    persistence::settings::Settings,
    render::buildings_view::ITEM_Z,
    render::screenshot::{Exporting, map_layers},
    render::shape_textures::{COLOR_ITEM_SCALE, ShapeTextures},
    sim::{DisplayTick, DisplayTickSet, Sim},
    theme::active,
};

/// `globalConfig.defaultItemDiameter` (20 px pour une tuile de 32).
const ITEM_DIAMETER: f32 = TILE_SIZE * 20.0 / 32.0;

/// Cache de l'extracteur : entre les items (6) et les bâtiments (7).
const MINER_COVER_Z: f32 = ITEM_Z + 0.5;
/// Les items s'étagent de [`ITEM_Z`] à `ITEM_Z + ITEM_SPAN`, sous le cache de
/// l'extracteur.
const ITEM_SPAN: f32 = 0.4;

/// Profondeur du `rank`-ième des `count` items affichés.
///
/// Sur un convoyeur bloqué, les items se chevauchent (diamètre 20 pour un écart de 16).
/// À profondeur égale, Bevy les départageait au hasard, différemment d'une image à
/// l'autre, et les items clignotaient l'un sur l'autre. Les items arrivent dans l'ordre
/// des chemins, de l'amont vers l'aval : comme `BeltPath.draw` du JS, qui les dessine
/// dans cet ordre, chacun passe devant celui qui le précède sur le convoyeur. Les
/// profondeurs restent distinctes en `f32` jusqu'à environ 800 000 items à l'écran.
fn item_depth(rank: usize, count: usize) -> f32 {
    ITEM_Z + ITEM_SPAN * rank as f32 / count.max(1) as f32
}

#[derive(Component, Debug)]
struct ItemSprite;

#[derive(Resource, Debug, Default)]
struct ItemPool(Vec<Entity>);

/// Plus grand déplacement interpolé, en tuiles : au-delà, l'item a changé de place
/// (chemin modifié, convoyeur retiré) et s'affiche directement à sa position.
const MAX_INTERPOLATED_MOVE: f32 = 1.0;

/// Positions des items affichés aux deux derniers ticks vus, pour interpoler.
#[derive(Resource, Debug, Default)]
struct ItemFrames {
    tick: u64,
    current: HashMap<ItemKey, (Vec2, Item)>,
    previous_tick: u64,
    previous: HashMap<ItemKey, (Vec2, Item)>,
}

impl ItemFrames {
    /// Retient les items du tick `tick` ; un nouveau tick fait des items retenus
    /// ceux du tick précédent.
    fn record(&mut self, tick: u64, items: &[VisibleItem]) {
        if tick != self.tick {
            std::mem::swap(&mut self.previous, &mut self.current);
            self.previous_tick = self.tick;
            self.tick = tick;
        }
        self.current.clear();
        self.current
            .extend(items.iter().map(|v| (v.key, (Vec2::new(v.x, v.y), v.item))));
    }

    /// Part du chemin entre le tick précédent et le dernier à afficher, de 0 à 1.
    fn blend(&self, display: f64) -> f32 {
        if self.previous_tick >= self.tick {
            return 1.0;
        }
        let span = (self.tick - self.previous_tick) as f64;
        ((display - self.previous_tick as f64) / span).clamp(0.0, 1.0) as f32
    }

    /// Position de `item` à montrer, en tuiles.
    fn position(&self, item: &VisibleItem, blend: f32) -> Vec2 {
        let now = Vec2::new(item.x, item.y);
        let Some(&(before, kind)) = self.previous.get(&item.key) else {
            return now;
        };
        let moved = now - before;
        let forward = match item.key {
            // Un slot qui reprend un nouvel item le fait repartir du bâtiment.
            ItemKey::Ejector { to, .. } => {
                let (dx, dy) = to.offset();
                moved.dot(Vec2::new(dx as f32, dy as f32)) >= 0.0
            }
            ItemKey::Belt(..) => true,
        };
        if kind != item.item || !forward || moved.length() > MAX_INTERPOLATED_MOVE {
            return now;
        }
        before.lerp(now, blend)
    }
}

#[derive(Debug, Default)]
pub struct ItemsViewPlugin;

impl Plugin for ItemsViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ItemPool>()
            .init_resource::<ItemFrames>()
            .add_systems(OnExit(AppState::InGame), clear_pool)
            .add_systems(
                Update,
                draw_items
                    .after(DisplayTickSet)
                    .after(CameraSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn draw_items(
    mut commands: Commands,
    sim: Res<Sim>,
    mut pool: ResMut<ItemPool>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: Query<
        (
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
            &mut RenderLayers,
        ),
        With<ItemSprite>,
    >,
    zoom: Res<Zoom>,
    window: Single<&Window>,
    camera: Single<&Transform, (With<MainCamera>, Without<ItemSprite>)>,
    exporting: Option<Res<Exporting>>,
    settings: Res<Settings>,
    layer: Res<ActiveLayer>,
    placement: Res<PlacementState>,
    mut frames: ResMut<ItemFrames>,
    display: Res<DisplayTick>,
) {
    let export = exporting.is_some();
    let rect = if let Some(export) = exporting {
        let area = &export.area;
        let min = TilePos::new(area.min.x * CHUNK_SIZE, area.min.y * CHUNK_SIZE);
        let max = TilePos::new(area.max.x * CHUNK_SIZE - 1, area.max.y * CHUNK_SIZE - 1);
        Some((min, max))
    } else if zoom.is_overview() {
        None
    } else {
        Some(screen_tiles(camera.translation.truncate(), &window, zoom.0))
    };
    let items = rect.map_or_else(Vec::new, |(min, max)| {
        if !settings.simplified_belts {
            return sim.factory.visible_items_in(&sim.buildings, min, max);
        }
        // Convoyeur sous le curseur, sur la couche normale seulement.
        let hovered = placement
            .cursor_tile
            .filter(|_| layer.0 == Layer::Regular)
            .and_then(|tile| sim.buildings.at(tile));
        hovered.map_or_else(Vec::new, |belt| {
            sim.factory.path_items_in(&sim.buildings, belt, min, max)
        })
    });
    // (image, taille, teinte, position, couches) de chaque sprite à montrer.
    let mut shown: Vec<(Handle<Image>, f32, Color, Vec3, RenderLayers)> = Vec::new();
    let mut item_image = |item: Item| -> Option<(Handle<Image>, f32)> {
        match item {
            Item::Shape(id) => Some((
                textures.get_or_render(*sim.registry.get(id), &mut images),
                ITEM_DIAMETER,
            )),
            Item::Color(c) => Some((
                textures.get_or_render_color(c, &mut images),
                ITEM_DIAMETER * COLOR_ITEM_SCALE,
            )),
            Item::Bool(_) => None,
        }
    };
    frames.record(sim.tick_count(), &items);
    // L'export montre l'état exact du dernier tick.
    let blend = if export { 1.0 } else { frames.blend(display.0) };
    for (rank, visible) in items.iter().enumerate() {
        if let Some((image, size)) = item_image(visible.item) {
            let at = frames.position(visible, blend);
            let at = tile_to_world(at.x, at.y).extend(item_depth(rank, items.len()));
            let layers = match visible.key {
                ItemKey::Belt(..) => RenderLayers::default(),
                ItemKey::Ejector { .. } => map_layers(),
            };
            shown.push((image, size, Color::WHITE, at, layers));
        }
    }
    // `MinerSystem.drawChunk` : par-dessus l'item qui sort, un carré de la couleur du
    // gisement (3 px de marge) et l'item extrait cachent l'animation à l'intérieur de
    // l'extracteur ; seule la partie qui dépasse du bâtiment reste visible.
    if let Some((min, max)) = rect {
        let theme = active(&settings);
        for (id, item) in sim.factory.mined_items() {
            let Some(b) = sim.buildings.get(id) else {
                continue;
            };
            let o = b.origin;
            if o.x < min.x || o.y < min.y || o.x > max.x || o.y > max.y {
                continue;
            }
            let Some((image, size)) = item_image(item) else {
                continue;
            };
            let [r, g, bl] = match item {
                Item::Color(c) => theme.resource_color(MapResource::Color(c)),
                _ => theme.resources[0],
            };
            let center = tile_to_world(o.x as f32 + 0.5, o.y as f32 + 0.5);
            shown.push((
                Handle::default(),
                TILE_SIZE - 6.0,
                Color::srgb_u8(r, g, bl),
                center.extend(MINER_COVER_Z),
                map_layers(),
            ));
            shown.push((
                image,
                size,
                Color::WHITE,
                center.extend(MINER_COVER_Z + 0.01),
                map_layers(),
            ));
        }
    }
    for (i, (image, diameter, color, translation, layers)) in shown.iter().cloned().enumerate() {
        let size = Some(Vec2::splat(diameter));
        if let Some(&entity) = pool.0.get(i)
            && let Ok((mut sprite, mut transform, mut visibility, mut shown_on)) =
                sprites.get_mut(entity)
        {
            if sprite.image != image {
                sprite.image = image;
            }
            if sprite.custom_size != size {
                sprite.custom_size = size;
            }
            if sprite.color != color {
                sprite.color = color;
            }
            shown_on.set_if_neq(layers);
            transform.translation = translation;
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            let entity = commands
                .spawn((
                    ItemSprite,
                    Sprite {
                        image,
                        custom_size: size,
                        color,
                        ..default()
                    },
                    Transform::from_translation(translation),
                    Visibility::Inherited,
                    layers,
                ))
                .id();
            if i < pool.0.len() {
                pool.0[i] = entity;
            } else {
                pool.0.push(entity);
            }
        }
    }
    for &entity in pool.0.iter().skip(shown.len()) {
        if let Ok((_, _, mut visibility, _)) = sprites.get_mut(entity) {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Tuiles à l'écran, plus une de marge : un item dépasse un peu de son convoyeur.
fn screen_tiles(center: Vec2, window: &Window, zoom: f32) -> (TilePos, TilePos) {
    let half = Vec2::new(window.width(), window.height()) / (2.0 * zoom);
    let a = world_to_tile(center - half);
    let b = world_to_tile(center + half);
    let (lo, hi) = (a.min(b), a.max(b));
    (
        TilePos::new(lo.x.floor() as i32 - 1, lo.y.floor() as i32 - 1),
        TilePos::new(hi.x.ceil() as i32 + 1, hi.y.ceil() as i32 + 1),
    )
}

fn clear_pool(mut commands: Commands, mut pool: ResMut<ItemPool>, mut frames: ResMut<ItemFrames>) {
    *frames = ItemFrames::default();
    for entity in pool.0.drain(..) {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapez_core::{Color, Direction};

    const RED: Item = Item::Color(Color::Red);

    fn belt_item(x: f32, ordinal: u64) -> VisibleItem {
        let path = shapez_sim::belt_path::BeltPathId::default();
        VisibleItem {
            x,
            y: 0.5,
            item: RED,
            key: ItemKey::Belt(path, ordinal),
        }
    }

    #[test]
    fn each_item_draws_over_the_one_before_it() {
        for count in [1, 2, 37, 10_000, 500_000] {
            let depths: Vec<f32> = (0..count).map(|rank| item_depth(rank, count)).collect();
            // Jamais deux items à la même profondeur, sinon Bevy les départage au hasard.
            assert!(depths.windows(2).all(|d| d[0] < d[1]), "{count} items");
            // Au-dessus des convoyeurs, sous le cache de l'extracteur et les bâtiments.
            assert!(depths[0] >= ITEM_Z && depths[count - 1] < MINER_COVER_Z);
            assert!(depths[0] > crate::render::buildings_view::BELT_Z + 0.8);
        }
    }

    #[test]
    fn items_slide_between_the_last_two_ticks() {
        let mut frames = ItemFrames::default();
        frames.record(10, &[belt_item(1.0, 7)]);
        frames.record(11, &[belt_item(1.1, 7), belt_item(0.2, 8)]);
        let blend = frames.blend(10.5);
        assert!((blend - 0.5).abs() < 1e-6);
        let moving = frames.position(&belt_item(1.1, 7), blend);
        assert!((moving.x - 1.05).abs() < 1e-5);
        // Un item apparu à ce tick s'affiche à sa place.
        assert_eq!(frames.position(&belt_item(0.2, 8), blend).x, 0.2);
        // Plusieurs images au même tick gardent l'état précédent.
        frames.record(11, &[belt_item(1.1, 7)]);
        assert!((frames.position(&belt_item(1.1, 7), frames.blend(11.0)).x - 1.1).abs() < 1e-6);
    }

    #[test]
    fn jumps_and_new_ejected_items_are_not_interpolated() {
        let mut frames = ItemFrames::default();
        frames.record(1, &[belt_item(0.0, 3)]);
        frames.record(2, &[belt_item(5.0, 3)]);
        assert_eq!(frames.position(&belt_item(5.0, 3), 0.5).x, 5.0);

        let building = shapez_sim::placement::BuildingId::default();
        let ejected = |x: f32| VisibleItem {
            x,
            y: 0.5,
            item: RED,
            key: ItemKey::Ejector {
                building,
                slot: 0,
                to: Direction::Right,
            },
        };
        frames.record(3, &[ejected(0.9)]);
        frames.record(4, &[ejected(0.55)]);
        assert_eq!(frames.position(&ejected(0.55), 0.5).x, 0.55);
        frames.record(5, &[ejected(0.6)]);
        assert!((frames.position(&ejected(0.6), 0.5).x - 0.575).abs() < 1e-6);
    }
}
