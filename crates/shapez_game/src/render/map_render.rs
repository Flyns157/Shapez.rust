//! Rendu de la carte par chunk en vue normale : fond et ressources (port de
//! `systems/map_resources.js` et `map_chunk_view.js`) ; la vue d'ensemble au dézoom est
//! dans `overview.rs`. Réglages appliqués :
//! `displayChunkBorders`, `disableTileGrid`, `lowQualityMapResources`,
//! `mapResourcesScale` ; changer l'un d'eux ou le thème redessine les chunks.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use shapez_sim::map::{CHUNK_SIZE, ChunkPos, ChunkResources};

use crate::{
    AppState,
    input::camera::{MainCamera, TILE_SIZE, Zoom, world_to_tile},
    persistence::settings::Settings,
    render::screenshot::{Exporting, map_layers},
    render::shape_textures::ShapeTextures,
    sim::{Sim, SimEventsSet},
    theme::{Theme, ThemeId, active},
};

const CHUNK_WORLD_SIZE: f32 = CHUNK_SIZE as f32 * TILE_SIZE;
/// Diamètre d'un item posé sur la carte (`defaultItemDiameter`).
const ITEM_DIAMETER: f32 = 20.0;
/// Chunks gardés en plus autour de l'écran, pour éviter de les recréer sans cesse.
const MARGIN_CHUNKS: i32 = 1;
/// Diamètre des gisements en vue d'ensemble à la taille des ressources par défaut.
const PATCH_DIAMETER: f32 = ITEM_DIAMETER * 4.0;
/// `map.chunkBorders` du thème (`themes/*.json`), en RGBA.
pub(super) fn chunk_border_color(theme: ThemeId) -> [u8; 4] {
    match theme {
        // rgba(0, 30, 50, 0.03)
        ThemeId::Light => [0, 30, 50, 8],
        // rgba(127, 190, 255, 0.04)
        ThemeId::Dark => [127, 190, 255, 10],
        // Un peu plus présent : sur du noir, celui du thème sombre disparaît.
        ThemeId::Oled => [127, 190, 255, 20],
    }
}

/// Réglages qui changent l'aspect des chunks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ChunkStyle {
    /// Couleur des bordures de chunk, `None` si elles sont masquées.
    pub(super) borders: Option<[u8; 4]>,
    /// Seulement une icône par gisement en vue normale.
    low_quality: bool,
    /// Diamètre des gisements en vue d'ensemble, `None` s'ils sont masqués.
    pub(super) patch_diameter: Option<f32>,
    /// Poubelles à l'endroit en vue d'ensemble.
    pub(super) upright_trash: bool,
}

impl ChunkStyle {
    pub(super) fn of(settings: &Settings) -> Self {
        Self {
            borders: settings
                .display_chunk_borders
                .then(|| chunk_border_color(settings.theme)),
            low_quality: settings.low_quality_map_resources,
            patch_diameter: overview_patch_diameter(settings.map_resources_scale),
            upright_trash: settings.upright_trash,
        }
    }
}

/// Diamètre d'un gisement en vue d'ensemble pour le réglage `mapResourcesScale`
/// (entre 0 et 1) : proportionnel à `0.2 + 2 × taille` comme dans `map_chunk_aggregate.js`, avec
/// la taille d'avant le réglage pour la valeur par défaut (0,5). Sous 0,05, rien.
pub(crate) fn overview_patch_diameter(scale: f32) -> Option<f32> {
    (scale > 0.05).then(|| PATCH_DIAMETER * (0.2 + 2.0 * scale) / 1.2)
}

/// Diamètre d'une icône de gisement en basse qualité (`min(80, 40 / zoom)`).
pub(crate) fn low_quality_diameter(zoom: f32) -> f32 {
    (40.0 / zoom).min(80.0)
}

/// `src` posé sur `dst` (« source over »), en RGBA non prémultiplié.
pub(super) fn blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let (sa, da) = (f32::from(src[3]) / 255.0, f32::from(dst[3]) / 255.0);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mut out = [0; 4];
    for i in 0..3 {
        let c = (f32::from(src[i]) * sa + f32::from(dst[i]) * da * (1.0 - sa)) / out_a;
        out[i] = c.round() as u8;
    }
    out[3] = (out_a * 255.0).round() as u8;
    out
}

/// Peint la bordure d'un chunk (`fillRect(0, 0, w, 1)` puis `fillRect(0, 1, 1, h)`) :
/// première ligne et première colonne d'une image carrée de `n` pixels.
pub(super) fn paint_border(data: &mut [u8], n: usize, color: [u8; 4]) {
    let row = (0..n).map(|x| (x, 0));
    let column = (1..n).map(|y| (0, y));
    for (x, y) in row.chain(column) {
        let k = (y * n + x) * 4;
        let px = blend_over([data[k], data[k + 1], data[k + 2], data[k + 3]], color);
        data[k..k + 4].copy_from_slice(&px);
    }
}

#[derive(Resource, Debug, Default)]
struct VisibleChunks(HashMap<ChunkPos, Entity>);

/// Icône d'une ressource sur une tuile (vue normale).
#[derive(Component, Debug)]
struct ResourceIcon;

/// Icône d'un gisement en vue normale avec `lowQualityMapResources` ; sa taille suit
/// le zoom.
#[derive(Component, Debug)]
struct LowQualityIcon;

#[derive(Debug, Default)]
pub struct MapRenderPlugin;

impl Plugin for MapRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VisibleChunks>()
            .add_systems(OnEnter(AppState::InGame), spawn_grid)
            .add_systems(OnExit(AppState::InGame), despawn_all_chunks)
            .add_systems(
                Update,
                (sync_visible_chunks, size_low_quality_icons, update_grid)
                    .chain()
                    .after(crate::input::camera::CameraSet)
                    .after(SimEventsSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Image 16 × 16 (un pixel par tuile) : ressources à 50 % d'opacité, puis la bordure
/// du chunk si elle est demandée (une tuile de large, comme le tampon du JS).
fn chunk_image(chunk: &ChunkResources, theme: &Theme, style: ChunkStyle) -> Image {
    let n = CHUNK_SIZE as usize;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..CHUNK_SIZE {
        for x in 0..CHUNK_SIZE {
            let px = match chunk.get(x, y) {
                Some(r) => {
                    let [r, g, b] = theme.resource_color(r);
                    [r, g, b, 0x80]
                }
                None => [0, 0, 0, 0],
            };
            data.extend_from_slice(&px);
        }
    }
    if let Some(color) = style.borders {
        paint_border(&mut data, n, color);
    }
    rgba_image(n, data)
}

pub(super) fn rgba_image(n: usize, data: Vec<u8>) -> Image {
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

/// Chunks qui recouvrent l'écran (plus une marge).
pub(crate) fn visible_range(camera_pos: Vec2, half_extent: Vec2) -> (ChunkPos, ChunkPos) {
    let min = world_to_tile(camera_pos + Vec2::new(-half_extent.x, half_extent.y));
    let max = world_to_tile(camera_pos + Vec2::new(half_extent.x, -half_extent.y));
    let to_chunk = |t: f32| (t / CHUNK_SIZE as f32).floor() as i32;
    (
        ChunkPos::new(
            to_chunk(min.x) - MARGIN_CHUNKS,
            to_chunk(min.y) - MARGIN_CHUNKS,
        ),
        ChunkPos::new(
            to_chunk(max.x) + MARGIN_CHUNKS,
            to_chunk(max.y) + MARGIN_CHUNKS,
        ),
    )
}

fn sync_visible_chunks(
    mut commands: Commands,
    mut visible: ResMut<VisibleChunks>,
    mut sim: ResMut<Sim>,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<ShapeTextures>,
    zoom: Res<Zoom>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    settings: Res<Settings>,
    exporting: Option<Res<Exporting>>,
    mut drawn: Local<Option<(ThemeId, ChunkStyle)>>,
) {
    let half = Vec2::new(window.width(), window.height()) / (2.0 * zoom.0);
    let (min, max) = visible_range(camera.translation.truncate(), half);
    let theme = active(&settings);
    let style = ChunkStyle::of(&settings);
    // Un réglage qui change leur aspect (thème, bordures, ressources) redessine tous les
    // chunks ; les autres non, car un curseur des options change à chaque cran.
    let look = Some((settings.theme, style));
    let retheme = *drawn != look;
    *drawn = look;
    // En vue carte, l'écran montre les régions d'`overview.rs`.
    let on_screen = !zoom.is_overview();
    // Pendant un export, toute la base reste chargée.
    let export = exporting.map(|e| e.area);
    let wanted = |pos: &ChunkPos| {
        (on_screen && (min.x..=max.x).contains(&pos.x) && (min.y..=max.y).contains(&pos.y))
            || export.is_some_and(|area| area.contains(*pos))
    };

    visible.0.retain(|pos, entity| {
        let keep = !retheme && wanted(pos);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });

    let screen = (min.x..=max.x)
        .filter(|_| on_screen)
        .flat_map(|cx| (min.y..=max.y).map(move |cy| ChunkPos::new(cx, cy)));
    let exported = export.into_iter().flat_map(|area| {
        (area.min.x..area.max.x)
            .flat_map(move |cx| (area.min.y..area.max.y).map(move |cy| ChunkPos::new(cx, cy)))
    });
    for pos in screen.chain(exported) {
        if visible.0.contains_key(&pos) {
            continue;
        }
        let chunk = sim.map.chunk(pos).clone();
        let background = images.add(chunk_image(&chunk, theme, style));
        let origin = pos.origin();
        let center = Vec2::new(
            (origin.x as f32 + CHUNK_SIZE as f32 / 2.0) * TILE_SIZE,
            -(origin.y as f32 + CHUNK_SIZE as f32 / 2.0) * TILE_SIZE,
        );

        let mut entity = commands.spawn((
            Sprite {
                image: background,
                custom_size: Some(Vec2::splat(CHUNK_WORLD_SIZE)),
                ..default()
            },
            Transform::from_translation(center.extend(0.0)),
            map_layers(),
        ));
        if !chunk.is_empty() {
            entity.with_children(|parent| {
                spawn_resource_icons(parent, &chunk, &mut textures, &mut images, style, zoom.0);
            });
        }
        visible.0.insert(pos, entity.id());
    }
}

fn spawn_resource_icons(
    parent: &mut ChildSpawnerCommands,
    chunk: &ChunkResources,
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
    style: ChunkStyle,
    zoom: f32,
) {
    let half = CHUNK_SIZE as f32 / 2.0;
    // Position locale au chunk (centre du chunk = origine).
    let local = |x: f32, y: f32| Vec3::new((x - half) * TILE_SIZE, -(y - half) * TILE_SIZE, 1.0);
    if style.low_quality {
        // Basse qualité : une icône par gisement, formes et couleurs.
        for patch in chunk.patches() {
            parent.spawn((
                ResourceIcon,
                LowQualityIcon,
                Sprite {
                    image: textures.resource(patch.resource, images),
                    custom_size: Some(Vec2::splat(low_quality_diameter(zoom))),
                    color: Color::WHITE.with_alpha(0.5),
                    ..default()
                },
                Transform::from_translation(local(patch.center.0 as f32, patch.center.1 as f32)),
                map_layers(),
            ));
        }
    }
    for x in 0..CHUNK_SIZE {
        if style.low_quality {
            break;
        }
        for y in 0..CHUNK_SIZE {
            let Some(resource) = chunk.get(x, y) else {
                continue;
            };
            parent.spawn((
                ResourceIcon,
                Sprite {
                    image: textures.resource(resource, images),
                    custom_size: Some(Vec2::splat(ITEM_DIAMETER * ShapeTextures::scale(resource))),
                    color: Color::WHITE.with_alpha(0.5),
                    ..default()
                },
                Transform::from_translation(local(x as f32 + 0.5, y as f32 + 0.5)),
                map_layers(),
            ));
        }
    }
}

/// Les icônes de gisement en basse qualité gardent une taille lisible au dézoom, celui de
/// l'image pendant un export.
fn size_low_quality_icons(
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
    mut icons: Query<&mut Sprite, With<LowQualityIcon>>,
) {
    let zoom = exporting.map_or(zoom.0, |export| export.area.zoom());
    let wanted = Some(Vec2::splat(low_quality_diameter(zoom)));
    for mut sprite in &mut icons {
        if sprite.custom_size != wanted {
            sprite.custom_size = wanted;
        }
    }
}

/// Côtés de la grille, en tuiles : de quoi couvrir un écran 8K au zoom le plus faible
/// de la vue normale (0,9). Pair, pour que les bords tombent entre deux tuiles.
const GRID_TILES: f32 = 512.0;
/// Sous les chunks (fond à 0, ressources à 1) : la grille est le fond de la carte,
/// comme le motif `cachedBackgroundCanvases` du JS dessiné avant les ressources.
const GRID_Z: f32 = -1.0;

/// Grille des tuiles (`THEME.map.gridRegular`).
#[derive(Component, Debug)]
struct TileGrid;

/// Motif d'une tuile de `map_view.js` (`internalInitializeCachedBackgroundCanvases`) :
/// un trait de `gridLineWidth` (0,5) sur chaque bord, donc un trait d'une unité entre
/// deux tuiles. Une texture de 32 pixels porte le demi-trait dans un pixel à 50 %
/// d'opacité ; la couleur vient du matériau.
fn grid_image() -> Image {
    let n = TILE_SIZE as usize;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let edge = x == 0 || y == 0 || x == n - 1 || y == n - 1;
            data.extend_from_slice(&[0xff, 0xff, 0xff, if edge { 0x80 } else { 0 }]);
        }
    }
    let mut image = rgba_image(n, data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

fn spawn_grid(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut images: ResMut<Assets<Image>>,
    settings: Res<Settings>,
) {
    let size = GRID_TILES * TILE_SIZE;
    commands.spawn((
        TileGrid,
        DespawnOnExit(AppState::InGame),
        Mesh2d(meshes.add(Rectangle::new(size, size))),
        MeshMaterial2d(materials.add(ColorMaterial {
            color: active(&settings).grid,
            texture: Some(images.add(grid_image())),
            uv_transform: Affine2::from_scale(Vec2::splat(GRID_TILES)),
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, GRID_Z),
    ));
}

/// Suit la caméra par pas d'une tuile, prend la couleur du thème, et disparaît en vue
/// d'ensemble et avec le réglage `disableTileGrid`. Elle n'est pas sur la couche de
/// l'export : dans l'image du JS, réduite quatre fois, le motif disparaît.
fn update_grid(
    zoom: Res<Zoom>,
    camera: Single<&Transform, (With<MainCamera>, Without<TileGrid>)>,
    settings: Res<Settings>,
    mut grid: Query<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial2d<ColorMaterial>,
        ),
        With<TileGrid>,
    >,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let Ok((mut transform, mut visibility, material)) = grid.single_mut() else {
        return;
    };
    let shown = if zoom.is_overview() || settings.disable_tile_grid {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    visibility.set_if_neq(shown);
    let center = camera.translation.truncate();
    let snapped = (center / TILE_SIZE).round() * TILE_SIZE;
    if transform.translation.truncate() != snapped {
        transform.translation = snapped.extend(GRID_Z);
    }
    let color = active(&settings).grid;
    if materials.get(&material.0).is_some_and(|m| m.color != color)
        && let Some(mut m) = materials.get_mut(&material.0)
    {
        m.color = color;
    }
}

fn despawn_all_chunks(mut commands: Commands, mut visible: ResMut<VisibleChunks>) {
    for (_, entity) in visible.0.drain() {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use shapez_sim::building::Layer;

    use super::*;
    use crate::render::{overview::chunk_pixels, silhouettes::OVERLAY_RES};

    #[test]
    fn visible_range_covers_screen() {
        // Écran de 1280 × 720 centré sur l'origine, zoom 1 : x de -20 à 20 tuiles.
        let (min, max) = visible_range(Vec2::ZERO, Vec2::new(640.0, 360.0));
        assert_eq!((min.x, max.x), (-2 - MARGIN_CHUNKS, 1 + MARGIN_CHUNKS));
        assert_eq!((min.y, max.y), (-1 - MARGIN_CHUNKS, MARGIN_CHUNKS));
    }

    fn pixel(image: &Image, x: usize, y: usize) -> [u8; 4] {
        let n = image.width() as usize;
        let data = image.data.as_ref().unwrap();
        let k = (y * n + x) * 4;
        [data[k], data[k + 1], data[k + 2], data[k + 3]]
    }

    #[test]
    fn chunk_borders_follow_the_setting() {
        let mut world = shapez_sim::SimWorld::new_game(7);
        // Loin du hub : pas de bâtiment, le fond est `chunkOverview.empty`.
        let pos = ChunkPos::new(3, -4);
        let chunk = world.map.chunk(pos).clone();
        let theme = ThemeId::Light.colors();
        let overview = |style: ChunkStyle| {
            let layer = Layer::Regular;
            let pixels = chunk_pixels(&chunk, pos, &world.buildings, theme, style, layer);
            rgba_image(CHUNK_SIZE as usize * OVERLAY_RES, pixels)
        };
        let mut settings = Settings::default();
        let style = ChunkStyle::of(&settings);
        assert_eq!(style.borders, None);
        let plain = chunk_image(&chunk, theme, style);
        let plain_over = overview(style);

        settings.display_chunk_borders = true;
        let style = ChunkStyle::of(&settings);
        let border = chunk_border_color(ThemeId::Light);
        assert_eq!(style.borders, Some(border));
        let bordered = chunk_image(&chunk, theme, style);
        let bordered_over = overview(style);
        // Dans la vue d'ensemble, ressources et bâtiments recouvrent la bordure.
        let [r, g, b] = theme.overview_empty;
        let empty = [r, g, b, 0xff];
        for (image, base, under) in [
            (&bordered, &plain, false),
            (&bordered_over, &plain_over, true),
        ] {
            let n = image.width() as usize;
            for y in 0..n {
                for x in 0..n {
                    let covered = under && pixel(base, x, y) != empty;
                    let expected = if (x == 0 || y == 0) && !covered {
                        blend_over(pixel(base, x, y), border)
                    } else {
                        pixel(base, x, y)
                    };
                    assert_eq!(pixel(image, x, y), expected, "({x}, {y})");
                }
            }
        }
        // En sombre, la couleur du thème sombre.
        settings.theme = ThemeId::Dark;
        assert_eq!(
            ChunkStyle::of(&settings).borders,
            Some(chunk_border_color(ThemeId::Dark))
        );
    }

    #[test]
    fn blend_over_mixes_by_alpha() {
        assert_eq!(blend_over([0, 0, 0, 0], [10, 20, 30, 40]), [10, 20, 30, 40]);
        assert_eq!(blend_over([200, 0, 0, 255], [0, 0, 0, 0]), [200, 0, 0, 255]);
        assert_eq!(blend_over([0, 0, 0, 255], [255, 255, 255, 255]), [255; 4]);
        assert_eq!(
            blend_over([0, 0, 0, 255], [255, 255, 255, 128]),
            [128, 128, 128, 255]
        );
    }

    #[test]
    fn resource_sizes_follow_the_settings() {
        // Taille par défaut : celle d'avant le réglage.
        assert_eq!(overview_patch_diameter(0.5), Some(PATCH_DIAMETER));
        assert!(overview_patch_diameter(1.0).unwrap() > PATCH_DIAMETER);
        assert!(overview_patch_diameter(0.1).unwrap() < PATCH_DIAMETER);
        assert_eq!(overview_patch_diameter(0.0), None);
        assert_eq!(low_quality_diameter(1.0), 40.0);
        assert_eq!(low_quality_diameter(0.25), 80.0);
        assert_eq!(low_quality_diameter(2.0), 20.0);

        let mut settings = Settings::default();
        assert!(!ChunkStyle::of(&settings).low_quality);
        settings.low_quality_map_resources = true;
        assert!(ChunkStyle::of(&settings).low_quality);
    }
}
