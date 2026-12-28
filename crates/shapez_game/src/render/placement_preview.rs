//! Repères autour du fantôme de placement, port de `hud/parts/building_placer.js`
//! (`drawRegularPlacement`, `drawMatchingAcceptorsAndEjectors`, `drawLayerPeek`) et de
//! `hud/parts/layer_preview.js` :
//!
//! - le cadre arrondi de la tuile visée, vert si la pose est possible, rouge sinon ;
//! - une flèche par entrée et par sortie du bâtiment, pâle si rien n'est en face,
//!   franche s'il est relié à son voisin, remplacée par une croix rouge si un
//!   bâtiment en face ne s'y branche pas ;
//! - pendant la pose d'un tunnel, un trait vert entre le fantôme et le tunnel auquel
//!   il se relierait ;
//! - pour les bâtiments reliés aux câbles (lecteur, filtre, afficheur), un aperçu
//!   circulaire de la couche wires autour du curseur.

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use shapez_core::{Direction, TilePos};
use shapez_sim::{
    building::{Building, BuildingKind, Layer, Variant},
    placement::Buildings,
};

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    input::camera::{TILE_SIZE, Zoom, tile_to_world},
    input::placement_ui::{GHOST_Z, PlacementSet, PlacementState},
    persistence::settings::Settings,
    render::silhouettes::{self, OVERLAY_RES},
    sim::Sim,
    theme::active,
};

/// État d'une entrée ou d'une sortie du fantôme face à la tuile voisine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotMark {
    /// Rien en face : flèche pâle.
    Free,
    /// Le voisin s'y branche : flèche franche.
    Connected,
    /// Un voisin est en face sans s'y brancher : croix rouge.
    Blocked,
}

/// Une flèche à dessiner : centrée sur la tuile `tile`, pointant vers `toward` et
/// reculée de `back` unités monde (`drawRotatedSprite` avec `offsetY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotArrow {
    pub tile: TilePos,
    pub toward: Direction,
    pub back: i32,
    pub mark: SlotMark,
}

/// `offsetShift` du JS.
const OFFSET_SHIFT: i32 = 10;
/// Côté des flèches, en unités monde.
const ARROW_SIZE: f32 = 13.0;

/// Images des flèches : slot libre ou relié, puis slot bloqué.
pub const SLOT_ARROW_IMAGES: [&str; 2] = [
    "sprites/misc/slot_good_arrow.png",
    "sprites/misc/slot_bad_arrow.png",
];

fn mark(connected: bool, blocked: bool) -> SlotMark {
    if blocked {
        SlotMark::Blocked
    } else if connected {
        SlotMark::Connected
    } else {
        SlotMark::Free
    }
}

/// Flèches des entrées puis des sorties du fantôme (`drawMatchingAcceptorsAndEjectors`).
///
/// Comme le JS, tous les bâtiments de la tuile voisine comptent, quelle que soit leur
/// couche : un câble en face d'une entrée la bloque.
pub fn slot_arrows(buildings: &Buildings, ghost: &Building) -> Vec<SlotArrow> {
    let slots = ghost.world_slots();
    let mut arrows = Vec::with_capacity(slots.acceptors.len() + slots.ejectors.len());
    for acceptor in &slots.acceptors {
        let source = acceptor.pos.step(acceptor.from);
        let (mut connected, mut blocked) = (false, false);
        for id in buildings.contents_at(source) {
            let Some(other) = buildings.get(id) else {
                continue;
            };
            // `anySlotEjectsToLocalTile` (les convoyeurs ont un slot de sortie ici).
            if other
                .world_slots()
                .ejectors
                .iter()
                .any(|e| e.pos.step(e.to) == acceptor.pos)
            {
                connected = true;
            } else {
                blocked = true;
            }
        }
        arrows.push(SlotArrow {
            tile: acceptor.pos,
            toward: acceptor.from.inverted(),
            back: OFFSET_SHIFT + ARROW_SIZE as i32,
            mark: mark(connected, blocked),
        });
    }
    let chainable = ghost.kind == BuildingKind::Miner && ghost.variant == Variant::Chainable;
    for ejector in &slots.ejectors {
        let target = ejector.pos.step(ejector.to);
        let (mut connected, mut blocked) = (false, false);
        for id in buildings.contents_at(target) {
            let Some(other) = buildings.get(id) else {
                continue;
            };
            // `findMatchingSlot` : une entrée sur cette tuile, du côté d'où l'item arrive.
            let accepts = other
                .world_slots()
                .acceptors
                .iter()
                .any(|a| a.pos == target && a.from == ejector.to.inverted());
            let chained = chainable
                && other.kind == BuildingKind::Miner
                && other.variant == Variant::Chainable;
            if accepts || chained {
                connected = true;
            } else {
                blocked = true;
            }
        }
        arrows.push(SlotArrow {
            tile: target,
            toward: ejector.to,
            back: OFFSET_SHIFT,
            mark: mark(connected, blocked),
        });
    }
    arrows
}

/// Bâtiments dont la pose montre la couche wires autour du curseur
/// (`getShowWiresLayerPreview`).
fn shows_wires_preview(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Reader
            | BuildingKind::Filter
            | BuildingKind::Display
            | BuildingKind::ItemProducer
    )
}

/// Flèche ou croix d'un slot du fantôme.
#[derive(Component, Debug)]
struct SlotArrowSprite;

/// Trait entre le tunnel en main et celui auquel il se relierait.
#[derive(Component, Debug)]
struct TunnelLinkLine;

/// Aperçu de la couche wires (`HUDLayerPreview`).
#[derive(Component, Debug)]
struct LayerPeek;

/// Image de l'aperçu et ce qu'elle montre, pour ne la recalculer qu'au besoin.
#[derive(Resource, Debug, Default)]
struct PeekImage {
    handle: Handle<Image>,
    key: Option<PeekKey>,
}

/// Ce dont dépend l'image de l'aperçu : le carré visé et la couleur de ses cellules.
#[derive(Debug, Clone, PartialEq)]
struct PeekKey {
    cursor: Vec2,
    size: f32,
    cells: Vec<[u8; 4]>,
}

/// Pixels par cellule du motif d'une tuile (3 × 3 cellules par tuile).
const PEEK_PIXELS_PER_CELL: usize = 3;

#[derive(Debug, Default)]
pub struct PlacementPreviewPlugin;

impl Plugin for PlacementPreviewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PeekImage>()
            .add_systems(OnExit(AppState::InGame), |mut peek: ResMut<PeekImage>| {
                peek.key = None;
            })
            .add_systems(
                Update,
                (
                    draw_target_frame,
                    update_slot_arrows,
                    update_tunnel_link,
                    update_layer_peek,
                )
                    .after(PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Bâtiment visé par la pose normale (ni planificateur ni vue d'ensemble).
fn regular_placement(
    state: &PlacementState,
    sim: &Sim,
    keys: &ButtonInput<KeyCode>,
    zoom: Zoom,
) -> Option<(Building, bool)> {
    if zoom.is_overview() || state.direction_lock_active(keys) {
        return None;
    }
    let p = state.placement_at(sim, state.cursor_tile?)?;
    state.cursor_world?;
    Some((p.building(), sim.buildings.can_place(&p).is_ok()))
}

/// Cadre de la tuile visée : rentré de 3 unités, coins arrondis de 4.
fn draw_target_frame(
    mut gizmos: Gizmos,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
) {
    let Some((building, ok)) = regular_placement(&state, &sim, &keys, *zoom) else {
        return;
    };
    let (min, (w, h)) = building.bounds();
    let center = tile_to_world(min.x as f32 + w as f32 / 2.0, min.y as f32 + h as f32 / 2.0);
    let size = Vec2::new(w as f32, h as f32) * TILE_SIZE - Vec2::splat(6.0);
    let color = if ok {
        Color::srgba_u8(56, 235, 111, 128)
    } else {
        Color::srgba_u8(255, 0, 0, 51)
    };
    gizmos
        .rounded_rect_2d(Isometry2d::from_translation(center), size, color)
        .corner_radius(4.0);
}

/// Flèches des slots, seulement si la pose est possible.
fn update_slot_arrows(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    assets: Res<AssetServer>,
    mut sprites: Query<
        (Entity, &mut Sprite, &mut Transform, &mut Visibility),
        With<SlotArrowSprite>,
    >,
) {
    let arrows = match regular_placement(&state, &sim, &keys, *zoom) {
        Some((building, true)) => slot_arrows(&sim.buildings, &building),
        _ => Vec::new(),
    };
    let mut pool = sprites.iter_mut();
    for arrow in &arrows {
        let [good, bad] = SLOT_ARROW_IMAGES;
        let image = assets.load(if arrow.mark == SlotMark::Blocked {
            bad
        } else {
            good
        });
        let alpha = if arrow.mark == SlotMark::Free {
            0.3
        } else {
            1.0
        };
        let (dx, dy) = arrow.toward.offset();
        let forward = Vec2::new(dx as f32, -(dy as f32));
        let center = tile_to_world(arrow.tile.x as f32 + 0.5, arrow.tile.y as f32 + 0.5)
            - forward * arrow.back as f32;
        let sprite = Sprite {
            image,
            color: Color::WHITE.with_alpha(alpha),
            custom_size: Some(Vec2::splat(ARROW_SIZE)),
            ..default()
        };
        let transform = Transform::from_translation(center.extend(GHOST_Z + 1.0)).with_rotation(
            Quat::from_rotation_z(-(f32::from(arrow.toward.to_rotation().degrees())).to_radians()),
        );
        match pool.next() {
            Some((_, mut s, mut t, mut v)) => {
                if s.image != sprite.image || s.color != sprite.color {
                    *s = sprite;
                }
                *t = transform;
                *v = Visibility::Inherited;
            }
            None => {
                commands.spawn((
                    SlotArrowSprite,
                    DespawnOnExit(AppState::InGame),
                    sprite,
                    transform,
                ));
            }
        }
    }
    for (_, _, _, mut v) in pool {
        *v = Visibility::Hidden;
    }
}

/// Segment du trait de liaison, en unités monde (y vers le bas comme dans le JS) :
/// du centre de `from` à celui de `to`, raccourci de 30 % de tuile à chaque bout
/// (`drawRegularPlacement`, boucle sur `connectedEntities`).
pub fn tunnel_link_segment(from: TilePos, to: TilePos) -> (Vec2, Vec2) {
    let center = |t: TilePos| Vec2::new(t.x as f32 + 0.5, t.y as f32 + 0.5) * TILE_SIZE;
    let (start, end) = (center(from), center(to));
    let offset = (end - start).normalize_or_zero() * TILE_SIZE * 0.3;
    (start + offset, end - offset)
}

/// Épaisseur du trait (`lineWidth = 10`), en unités monde.
const TUNNEL_LINK_WIDTH: f32 = 10.0;

/// Trait vert (`#7f7` à 60 %) vers le tunnel relié. Le JS le trace avant le
/// fantôme, que la pose soit possible ou non.
fn update_tunnel_link(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    mut shown: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<TunnelLinkLine>>,
) {
    let link = state
        .cursor_tile
        .filter(|_| {
            state.cursor_world.is_some()
                && !zoom.is_overview()
                && !state.direction_lock_active(&keys)
        })
        .and_then(|tile| Some((tile, state.tunnel_link_at(&sim, tile)?)));
    let Some((from, to)) = link else {
        for (_, _, mut v) in &mut shown {
            *v = Visibility::Hidden;
        }
        return;
    };
    let (start, end) = tunnel_link_segment(from, to);
    // Passage en coordonnées Bevy (y vers le haut).
    let (start, end) = (Vec2::new(start.x, -start.y), Vec2::new(end.x, -end.y));
    let delta = end - start;
    let sprite = Sprite {
        color: Color::srgba_u8(0x77, 0xff, 0x77, 153),
        custom_size: Some(Vec2::new(delta.length(), TUNNEL_LINK_WIDTH)),
        ..default()
    };
    let transform = Transform::from_translation(((start + end) / 2.0).extend(GHOST_Z - 1.0))
        .with_rotation(Quat::from_rotation_z(delta.y.atan2(delta.x)));
    match shown.single_mut() {
        Ok((mut s, mut t, mut v)) => {
            *s = sprite;
            *t = transform;
            *v = Visibility::Inherited;
        }
        Err(_) => {
            commands.spawn((
                TunnelLinkLine,
                DespawnOnExit(AppState::InGame),
                sprite,
                transform,
            ));
        }
    }
}

/// `HUDLayerPreview.renderPreview` : sur la couche normale, un carré de
/// `min(1024, 80 % du plus petit côté de la fenêtre)` pixels centré sur le curseur
/// montre la couche wires (fond `previewColor`, silhouettes des câbles et des
/// bâtiments), estompé par le masque radial `wires_preview.png`, à 30 % d'opacité.
fn update_layer_peek(
    mut commands: Commands,
    state: Res<PlacementState>,
    layer: Res<ActiveLayer>,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    window: Single<&Window>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut peek: ResMut<PeekImage>,
    mut mask: Local<Option<Handle<Image>>>,
    mut shown: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<LayerPeek>>,
) {
    let mask = mask.get_or_insert_with(|| assets.load("sprites/wires/wires_preview.png"));
    let wanted = state
        .selected
        .filter(|&k| shows_wires_preview(k) && layer.0 == Layer::Regular && !zoom.is_overview())
        .and(state.cursor_world);
    let Some(cursor) = wanted else {
        for (_, _, mut v) in &mut shown {
            *v = Visibility::Hidden;
        }
        return;
    };
    let Some(mask) = images.get(mask.id()).cloned() else {
        return;
    };
    let pixels = (window.width().min(window.height()) * 0.8)
        .min(1024.0)
        .round();
    // `scale * previewSize` : côté en unités monde.
    let size = pixels / zoom.0;
    // Coin haut-gauche du carré, en tuiles, et tuiles couvertes.
    let corner = Vec2::new(cursor.x - size / 2.0, -cursor.y - size / 2.0) / TILE_SIZE;
    let start = TilePos::new(corner.x.floor() as i32, corner.y.floor() as i32);
    let tiles = (size / TILE_SIZE).ceil() as i32 + 1;
    let key = PeekKey {
        cursor,
        size,
        cells: peek_cells(&sim.buildings, active(&settings), start, tiles),
    };
    if peek.key.as_ref() != Some(&key) {
        let image = peek_image(&key.cells, &mask, start, tiles, corner, size);
        if peek.handle == Handle::default() {
            peek.handle = images.add(image);
        } else if let Some(mut target) = images.get_mut(peek.handle.id()) {
            *target = image;
        }
        peek.key = Some(key);
    }
    let side = tiles as f32 * TILE_SIZE;
    let center = tile_to_world(
        start.x as f32 + tiles as f32 / 2.0,
        start.y as f32 + tiles as f32 / 2.0,
    );
    let sprite = Sprite {
        image: peek.handle.clone(),
        color: Color::WHITE.with_alpha(0.3),
        custom_size: Some(Vec2::splat(side)),
        ..default()
    };
    let transform = Transform::from_translation(center.extend(GHOST_Z + 2.0));
    match shown.single_mut() {
        Ok((mut s, mut t, mut v)) => {
            if s.custom_size != sprite.custom_size || s.image != sprite.image {
                *s = sprite;
            }
            *t = transform;
            *v = Visibility::Inherited;
        }
        Err(_) => {
            commands.spawn((
                LayerPeek,
                DespawnOnExit(AppState::InGame),
                sprite,
                transform,
            ));
        }
    }
}

/// Couleur de chaque cellule (motif 3 × 3 par tuile) des tuiles
/// `start .. start + tiles` : fond `previewColor`, ou silhouette d'un bâtiment de la
/// couche wires (`drawSingleWiresOverviewTile`), ligne par ligne.
fn peek_cells(
    buildings: &Buildings,
    theme: &crate::theme::Theme,
    start: TilePos,
    tiles: i32,
) -> Vec<[u8; 4]> {
    let background = theme.wires_preview.to_srgba();
    let background = [
        (background.red * 255.0).round() as u8,
        (background.green * 255.0).round() as u8,
        (background.blue * 255.0).round() as u8,
        (background.alpha * 255.0).round() as u8,
    ];
    let cells_side = tiles as usize * OVERLAY_RES;
    let mut cells = vec![background; cells_side * cells_side];
    for ty in 0..tiles {
        for tx in 0..tiles {
            let tile = TilePos::new(start.x + tx, start.y + ty);
            let Some((_, building)) = buildings.building_at_layer(tile, Layer::Wires) else {
                continue;
            };
            let [r, g, b] = silhouettes::color(building, theme);
            let matrix = silhouettes::matrix(building, building.rotation);
            for k in 0..OVERLAY_RES * OVERLAY_RES {
                if matrix.is_some_and(|m| m[k] == 0) {
                    continue;
                }
                let cx = tx as usize * OVERLAY_RES + k % OVERLAY_RES;
                let cy = ty as usize * OVERLAY_RES + k / OVERLAY_RES;
                cells[cy * cells_side + cx] = [r, g, b, 255];
            }
        }
    }
    cells
}

/// Image de l'aperçu, calée sur les tuiles `start .. start + tiles` : chaque cellule
/// fait [`PEEK_PIXELS_PER_CELL`] pixels de côté. Le masque couvre le carré de côté
/// `size` (unités monde) dont le coin est `corner` (tuiles).
fn peek_image(
    cells: &[[u8; 4]],
    mask: &Image,
    start: TilePos,
    tiles: i32,
    corner: Vec2,
    size: f32,
) -> Image {
    let per_tile = OVERLAY_RES * PEEK_PIXELS_PER_CELL;
    let n = tiles as usize * per_tile;
    let cells_side = tiles as usize * OVERLAY_RES;
    let mut data = vec![0u8; n * n * 4];
    let pixel_tiles = 1.0 / per_tile as f32;
    for py in 0..n {
        // Position dans le masque (0..1) du centre du pixel.
        let my = ((start.y as f32 + (py as f32 + 0.5) * pixel_tiles - corner.y) * TILE_SIZE) / size;
        for px in 0..n {
            let mx =
                ((start.x as f32 + (px as f32 + 0.5) * pixel_tiles - corner.x) * TILE_SIZE) / size;
            let alpha = mask_alpha(mask, mx, my);
            if alpha <= 0.0 {
                continue;
            }
            let [r, g, b, a] =
                cells[(py / PEEK_PIXELS_PER_CELL) * cells_side + px / PEEK_PIXELS_PER_CELL];
            let i = (py * n + px) * 4;
            data[i..i + 4].copy_from_slice(&[r, g, b, (a as f32 * alpha).round() as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// Opacité du masque en `(x, y)` (0..1 sur chaque axe, hors du carré : 0), lissée
/// entre ses pixels comme un `drawImage` mis à l'échelle.
fn mask_alpha(mask: &Image, x: f32, y: f32) -> f32 {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return 0.0;
    }
    let (w, h) = (mask.width() as f32, mask.height() as f32);
    let fx = (x * w - 0.5).clamp(0.0, w - 1.0);
    let fy = (y * h - 0.5).clamp(0.0, h - 1.0);
    let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w as u32 - 1), (y0 + 1).min(h as u32 - 1));
    let a = |x: u32, y: u32| mask.get_color_at(x, y).map_or(0.0, |c| c.alpha());
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let top = a(x0, y0) * (1.0 - tx) + a(x1, y0) * tx;
    let bottom = a(x0, y1) * (1.0 - tx) + a(x1, y1) * tx;
    top * (1.0 - ty) + bottom * ty
}

#[cfg(test)]
mod tests {
    use shapez_core::Rotation;
    use shapez_sim::placement::Placement;

    use super::*;

    fn put(buildings: &mut Buildings, p: Placement) {
        buildings.place(p, &mut Vec::new()).expect("pose possible");
    }

    fn ghost(kind: BuildingKind, x: i32, y: i32, rotation: Rotation) -> Building {
        Placement::new(kind, TilePos::new(x, y), rotation).building()
    }

    #[test]
    fn belt_arrows_are_free_on_an_empty_map() {
        let buildings = Buildings::default();
        let arrows = slot_arrows(&buildings, &ghost(BuildingKind::Belt, 0, 0, Rotation::R0));
        assert_eq!(
            arrows,
            vec![
                SlotArrow {
                    tile: TilePos::new(0, 0),
                    toward: Direction::Top,
                    back: 23,
                    mark: SlotMark::Free,
                },
                SlotArrow {
                    tile: TilePos::new(0, -1),
                    toward: Direction::Top,
                    back: 10,
                    mark: SlotMark::Free,
                },
            ]
        );
    }

    #[test]
    fn a_feeding_belt_connects_and_a_wall_blocks() {
        let mut buildings = Buildings::default();
        // Un convoyeur sous le fantôme monte vers lui.
        put(
            &mut buildings,
            Placement::new(BuildingKind::Belt, TilePos::new(0, 1), Rotation::R0),
        );
        // Au-dessus, une poubelle accepte de tous les côtés : reliée.
        put(
            &mut buildings,
            Placement::new(BuildingKind::Trash, TilePos::new(0, -1), Rotation::R0),
        );
        let arrows = slot_arrows(&buildings, &ghost(BuildingKind::Belt, 0, 0, Rotation::R0));
        assert_eq!(arrows[0].mark, SlotMark::Connected);
        assert_eq!(arrows[1].mark, SlotMark::Connected);

        // Un convoyeur qui descend vers le fantôme ne l'alimente pas : bloqué.
        let mut buildings = Buildings::default();
        put(
            &mut buildings,
            Placement::new(BuildingKind::Belt, TilePos::new(0, 1), Rotation::R90),
        );
        let arrows = slot_arrows(&buildings, &ghost(BuildingKind::Belt, 0, 0, Rotation::R0));
        assert_eq!(arrows[0].mark, SlotMark::Blocked);
    }

    #[test]
    fn tunnel_link_stops_short_of_both_tunnels() {
        let (start, end) = tunnel_link_segment(TilePos::new(0, 3), TilePos::new(0, 0));
        let t = TILE_SIZE;
        assert_eq!(start, Vec2::new(0.5 * t, 3.2 * t));
        assert_eq!(end, Vec2::new(0.5 * t, 0.8 * t));
    }

    #[test]
    fn chainable_miners_connect_to_each_other() {
        let mut buildings = Buildings::default();
        put(
            &mut buildings,
            Placement::new(BuildingKind::Miner, TilePos::new(0, -1), Rotation::R0)
                .with_variant(Variant::Chainable),
        );
        let mut miner = ghost(BuildingKind::Miner, 0, 0, Rotation::R0);
        miner.variant = Variant::Chainable;
        assert_eq!(slot_arrows(&buildings, &miner)[0].mark, SlotMark::Connected);
        miner.variant = Variant::Default;
        assert_eq!(slot_arrows(&buildings, &miner)[0].mark, SlotMark::Blocked);
    }
}
