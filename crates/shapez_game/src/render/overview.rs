//! Vue d'ensemble (vue carte) : au dézoom, la carte est peinte par régions de plusieurs
//! chunks, une image et une entité par région (l'idée de `map_chunk_aggregate.js`).
//!
//! Une image par chunk demanderait des milliers de textures au grand dézoom, et le suivi
//! de leur usage par wgpu dominerait alors le temps d'image. Le détail baisse aussi avec
//! le zoom ([`DETAILS`]) : le nombre de régions à l'écran reste borné.
//!
//! Les régions manquantes ou périmées sont peintes en parallèle, de la plus proche du
//! centre à la plus éloignée, pendant [`FRAME_BUDGET`] au plus par image. En attendant,
//! le niveau de détail précédent reste visible dessous.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    time::Duration,
};

use bevy::{image::ImageSampler, prelude::*, tasks::ComputeTaskPool};
use shapez_core::TilePos;
use shapez_sim::{
    building::{Building, Layer},
    map::{CHUNK_SIZE, ChunkPos, ChunkResources, Map, MapResource, Patch},
    placement::{Buildings, SimEvent},
};
use web_time::Instant;

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    input::camera::{CameraSet, MainCamera, TILE_SIZE, Zoom},
    persistence::settings::Settings,
    render::buildings_view::shown_rotation,
    render::map_render::{ChunkStyle, blend_over, rgba_image, visible_range},
    render::shape_textures::ShapeTextures,
    render::silhouettes::{self, OVERLAY_RES},
    sim::{Sim, SimEventMsg, SimEventsSet},
    theme::{Theme, ThemeId, active},
};

/// `map.wires.overlayColor` des thèmes : `rgba(97, 161, 152, 0.75)`.
const WIRES_OVERVIEW_TINT: [u8; 4] = [97, 161, 152, 191];
/// Côté d'un chunk peint en entier, en pixels.
const CHUNK_PIXELS: usize = CHUNK_SIZE as usize * OVERLAY_RES;
/// Temps passé à peindre des régions, par image : le jeu reste fluide pendant que la
/// carte se remplit. Au moins une région est peinte à chaque image.
const FRAME_BUDGET: Duration = Duration::from_millis(4);
/// Textures gardées au plus, en octets ; les régions à l'écran ne sont jamais libérées.
const CACHE_BYTES: usize = 96 << 20;
/// Profondeurs : fond uni, détail précédent, détail courant (les gisements sont à +1),
/// sous les chunks de la vue normale, que l'export F3 affiche par-dessus.
const BACKDROP_Z: f32 = -0.8;
const BEHIND_Z: f32 = -0.4;
const FRONT_Z: f32 = -0.1;
/// Écart de profondeur entre deux formes de gisement : celles d'une même forme se
/// suivent alors, et se dessinent ensemble.
const PATCH_Z_STEP: f32 = 1.0 / 4096.0;

/// Niveau de détail de la vue d'ensemble.
#[derive(Debug, Clone, Copy)]
struct Detail {
    /// Zoom le plus faible où il sert.
    min_zoom: f32,
    /// Côté d'une région, en chunks.
    side: i32,
    /// Pixels de la vue complète réunis en un seul, sur chaque axe (diviseur de
    /// [`CHUNK_PIXELS`]).
    shrink: usize,
    /// Icônes des gisements de formes ; plus loin, elles feraient moins de trois pixels.
    patches: bool,
}

/// Du plus fin au plus grossier. Un pixel de région ne dépasse jamais trois pixels
/// d'écran, et moins de deux dès que le détail est réduit.
const DETAILS: [Detail; 4] = [
    // 3 × 3 pixels par tuile, comme le jeu d'origine, sur toute sa plage de zoom.
    Detail {
        min_zoom: 0.05,
        side: 8,
        shrink: 1,
        patches: true,
    },
    // Un pixel par tuile.
    Detail {
        min_zoom: 0.03,
        side: 16,
        shrink: OVERLAY_RES,
        patches: true,
    },
    Detail {
        min_zoom: 0.015,
        side: 16,
        shrink: OVERLAY_RES,
        patches: false,
    },
    // Un pixel pour 4 × 4 tuiles.
    Detail {
        min_zoom: 0.0,
        side: 16,
        shrink: 4 * OVERLAY_RES,
        patches: false,
    },
];

impl Detail {
    /// Indice dans [`DETAILS`] du niveau à montrer à ce zoom.
    fn at(zoom: f32) -> usize {
        let last = DETAILS.len() - 1;
        DETAILS
            .iter()
            .position(|d| zoom >= d.min_zoom)
            .unwrap_or(last)
    }

    /// Côté de l'image d'une région, en pixels.
    fn pixels(self) -> usize {
        self.side as usize * CHUNK_PIXELS / self.shrink
    }

    /// Côté d'une région, en unités monde.
    fn world_size(self) -> f32 {
        (self.side * CHUNK_SIZE) as f32 * TILE_SIZE
    }
}

/// Ce que montre une série de régions : un niveau de détail et une couche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Series {
    detail: usize,
    layer: Layer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RegionKey {
    series: Series,
    x: i32,
    y: i32,
}

impl RegionKey {
    /// Région de la série qui contient un chunk.
    fn of_chunk(series: Series, chunk: ChunkPos) -> Self {
        let side = DETAILS[series.detail].side;
        Self {
            series,
            x: chunk.x.div_euclid(side),
            y: chunk.y.div_euclid(side),
        }
    }

    fn detail(self) -> Detail {
        DETAILS[self.series.detail]
    }

    /// Chunks de la région, avec leur position dedans.
    fn chunks(self) -> impl Iterator<Item = ((usize, usize), ChunkPos)> {
        let side = self.detail().side;
        (0..side).flat_map(move |y| {
            (0..side).map(move |x| {
                let pos = ChunkPos::new(self.x * side + x, self.y * side + y);
                ((x as usize, y as usize), pos)
            })
        })
    }

    /// Centre de la région dans le monde.
    fn center(self) -> Vec2 {
        Vec2::new(self.x as f32 + 0.5, -(self.y as f32 + 0.5)) * self.detail().world_size()
    }
}

#[derive(Debug)]
struct Region {
    entity: Entity,
    image: Handle<Image>,
    /// Un bâtiment y a changé depuis qu'elle a été peinte.
    dirty: bool,
    /// Dernière image du jeu où elle était à l'écran ([`Regions::frame`]).
    last_seen: u64,
}

/// Régions peintes, à l'écran ou gardées pour plus tard.
#[derive(Resource, Debug, Default)]
struct Regions {
    cached: HashMap<RegionKey, Region>,
    /// Série affichée, et la précédente, visible dessous tant que la première a des trous.
    front: Option<Series>,
    behind: Option<Series>,
    /// Thème et réglages avec lesquels les régions sont peintes.
    look: Option<(ThemeId, ChunkStyle)>,
    /// Rang de chaque forme de gisement, pour sa profondeur.
    ranks: HashMap<MapResource, u16>,
    frame: u64,
}

impl Regions {
    /// Oublie toutes les régions et supprime leurs entités.
    fn clear(&mut self, commands: &mut Commands) {
        for region in self.cached.values() {
            commands.entity(region.entity).despawn();
        }
        *self = Self::default();
    }

    /// Marque périmées les régions, de toutes les séries, qui contiennent ce chunk.
    fn mark_dirty(&mut self, chunk: ChunkPos) {
        for detail in 0..DETAILS.len() {
            for layer in [Layer::Regular, Layer::Wires] {
                let key = RegionKey::of_chunk(Series { detail, layer }, chunk);
                if let Some(region) = self.cached.get_mut(&key) {
                    region.dirty = true;
                }
            }
        }
    }

    /// Libère les régions vues il y a le plus longtemps au-delà de `limit` octets, sauf
    /// celles vues à l'image en cours.
    fn evict(&mut self, commands: &mut Commands, limit: usize) {
        let bytes = |key: &RegionKey| key.detail().pixels().pow(2) * 4;
        let mut total: usize = self.cached.keys().map(bytes).sum();
        if total <= limit {
            return;
        }
        let mut hidden: Vec<_> = self
            .cached
            .iter()
            .filter(|(_, region)| region.last_seen != self.frame)
            .map(|(key, region)| (Reverse(region.last_seen), *key))
            .collect();
        hidden.sort_unstable_by_key(|(seen, _)| *seen);
        while total > limit
            && let Some((_, key)) = hidden.pop()
        {
            if let Some(region) = self.cached.remove(&key) {
                commands.entity(region.entity).despawn();
                total -= bytes(&key);
            }
        }
    }
}

/// Entité d'une région.
#[derive(Component, Debug)]
struct RegionView(RegionKey);

/// Fond uni sous les régions pas encore peintes.
#[derive(Component, Debug)]
struct Backdrop;

#[derive(Debug, Default)]
pub struct OverviewPlugin;

impl Plugin for OverviewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Regions>()
            .add_systems(OnEnter(AppState::InGame), spawn_backdrop)
            .add_systems(
                OnExit(AppState::InGame),
                |mut commands: Commands, mut regions: ResMut<Regions>| {
                    regions.clear(&mut commands);
                },
            )
            .add_systems(
                Update,
                (mark_changed_regions, sync_regions, update_views)
                    .chain()
                    .after(CameraSet)
                    .after(SimEventsSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Couleur opaque telle qu'on la voit sur une couche : sous le voile sur celle des câbles.
fn veiled([r, g, b]: [u8; 3], layer: Layer) -> [u8; 4] {
    match layer {
        Layer::Regular => [r, g, b, 0xff],
        Layer::Wires => blend_over([r, g, b, 0xff], WIRES_OVERVIEW_TINT),
    }
}

/// Vue d'ensemble d'un chunk (`generateOverlayBuffer`), 3 × 3 pixels par tuile : fond
/// `chunkOverview.empty`, ou `filled` s'il contient un bâtiment, ressources opaques,
/// puis silhouettes des bâtiments de la couche normale. Sur la couche wires, un voile
/// `map.wires.overlayColor` recouvre le tout et les silhouettes de cette couche s'y
/// ajoutent.
pub(super) fn chunk_pixels(
    chunk: &ChunkResources,
    pos: ChunkPos,
    buildings: &Buildings,
    theme: &Theme,
    style: ChunkStyle,
    layer: Layer,
) -> Vec<u8> {
    let n = CHUNK_SIZE as usize * OVERLAY_RES;
    // Tout ce qui est sous le voile est opaque : voiler chaque couleur avant de peindre
    // donne la même image que voiler chaque pixel ensuite.
    let veil = |color| veiled(color, layer);
    let filled = [Layer::Regular, Layer::Wires]
        .into_iter()
        .any(|layer| buildings.in_chunk(pos, layer).next().is_some());
    let base = if filled {
        theme.overview_filled
    } else {
        theme.overview_empty
    };
    let mut data = veil(base).repeat(n * n);
    if let Some(color) = style.borders {
        let [r, g, b] = base;
        let [r, g, b, _] = blend_over([r, g, b, 0xff], color);
        let border = veil([r, g, b]);
        for k in 0..n {
            data[k * 4..k * 4 + 4].copy_from_slice(&border);
            data[k * n * 4..k * n * 4 + 4].copy_from_slice(&border);
        }
    }
    let mut paint = |(x, y): (usize, usize), color: [u8; 4], matrix: Option<[u8; 9]>| {
        for (k, on) in matrix.unwrap_or([1; 9]).into_iter().enumerate() {
            if on != 0 {
                let (px, py) = (k % OVERLAY_RES, k / OVERLAY_RES);
                let i = ((y * OVERLAY_RES + py) * n + x * OVERLAY_RES + px) * 4;
                data[i..i + 4].copy_from_slice(&color);
            }
        }
    };
    if !chunk.is_empty() {
        for x in 0..CHUNK_SIZE {
            for y in 0..CHUNK_SIZE {
                if let Some(resource) = chunk.get(x, y) {
                    let color = veil(theme.resource_color(resource));
                    paint((x as usize, y as usize), color, None);
                }
            }
        }
    }
    // La ressource « transparaît » sous le motif d'un bâtiment.
    for (tile, building) in buildings.in_chunk(pos, Layer::Regular) {
        let color = veil(silhouettes::color(building, theme));
        let rotation = shown_rotation(building, style.upright_trash);
        paint(tile, color, silhouettes::matrix(building, rotation));
    }
    if layer == Layer::Wires {
        for (tile, building) in buildings.in_chunk(pos, Layer::Wires) {
            let [r, g, b] = silhouettes::color(building, theme);
            let matrix = silhouettes::matrix(building, building.rotation);
            paint(tile, [r, g, b, 0xff], matrix);
        }
    }
    data
}

/// Réunit chaque carré de `factor` pixels de côté en leur moyenne. `pixels` est une image
/// carrée opaque de `n` pixels de côté.
fn shrunk(pixels: &[u8], n: usize, factor: usize) -> Vec<u8> {
    let size = n / factor;
    let count = (factor * factor) as u32;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 4];
            for row in 0..factor {
                let start = ((y * factor + row) * n + x * factor) * 4;
                for pixel in pixels[start..start + factor * 4].chunks_exact(4) {
                    for (total, &value) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(value);
                    }
                }
            }
            out.extend(sum.map(|total| ((total + count / 2) / count) as u8));
        }
    }
    out
}

/// Peint une région ; renvoie son image et les gisements de formes à y poser.
fn paint_region(
    key: RegionKey,
    map: &Map,
    buildings: &Buildings,
    theme: &Theme,
    style: ChunkStyle,
) -> (Vec<u8>, Vec<(ChunkPos, Patch)>) {
    let detail = key.detail();
    let layer = key.series.layer;
    let n = CHUNK_PIXELS / detail.shrink;
    let width = detail.pixels();
    let mut data = veiled(theme.overview_empty, layer).repeat(width * width);
    let mut patches = Vec::new();
    for ((cx, cy), pos) in key.chunks() {
        let chunk = map.peek(pos);
        // La plupart des chunks sont vides : le fond suffit.
        let built = || [Layer::Regular, Layer::Wires].map(|l| buildings.in_chunk(pos, l).next());
        if chunk.is_empty() && style.borders.is_none() && built().iter().all(Option::is_none) {
            continue;
        }
        let mut pixels = chunk_pixels(&chunk, pos, buildings, theme, style, layer);
        if detail.shrink > 1 {
            pixels = shrunk(&pixels, CHUNK_PIXELS, detail.shrink);
        }
        for (y, row) in pixels.chunks_exact(n * 4).enumerate() {
            let start = ((cy * n + y) * width + cx * n) * 4;
            data[start..start + n * 4].copy_from_slice(row);
        }
        // Les gisements ne se voient que sur la couche normale.
        if detail.patches && layer == Layer::Regular {
            let shapes = chunk.patches().iter();
            let shapes = shapes.filter(|p| matches!(p.resource, MapResource::Shape(_)));
            patches.extend(shapes.map(|patch| (pos, *patch)));
        }
    }
    (data, patches)
}

/// Image d'une région peinte.
fn region_image(key: RegionKey, data: Vec<u8>) -> Image {
    let mut image = rgba_image(key.detail().pixels(), data);
    if key.detail().shrink > 1 {
        // Les pixels sont proches de ceux de l'écran : lissés, ils ne scintillent pas.
        image.sampler = ImageSampler::linear();
    }
    image
}

/// Chunks qu'un bâtiment occupe.
fn chunks_of(building: &Building) -> impl Iterator<Item = ChunkPos> {
    let (min, (w, h)) = building.bounds();
    let first = ChunkPos::of_tile(min);
    let last = ChunkPos::of_tile(TilePos::new(min.x + w - 1, min.y + h - 1));
    (first.x..=last.x).flat_map(move |x| (first.y..=last.y).map(move |y| ChunkPos::new(x, y)))
}

/// Marque périmées les régions dont un bâtiment a changé. Elles ne sont repeintes qu'une
/// fois à l'écran, quel que soit le nombre de changements.
fn mark_changed_regions(mut events: MessageReader<SimEventMsg>, mut regions: ResMut<Regions>) {
    let mut chunks = HashSet::new();
    for SimEventMsg(event) in events.read() {
        if let SimEvent::BuildingPlaced { building, .. }
        | SimEvent::BuildingChanged { building, .. }
        | SimEvent::BuildingRemoved { building, .. } = event
        {
            chunks.extend(chunks_of(building));
        }
    }
    for chunk in chunks {
        regions.mark_dirty(chunk);
    }
}

/// Peint les régions qui manquent à l'écran, dans la limite de [`FRAME_BUDGET`].
fn sync_regions(
    mut commands: Commands,
    mut regions: ResMut<Regions>,
    sim: Res<Sim>,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<ShapeTextures>,
    zoom: Res<Zoom>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    settings: Res<Settings>,
    layer: Res<ActiveLayer>,
) {
    let regions = &mut *regions;
    let style = ChunkStyle::of(&settings);
    let look = Some((settings.theme, style));
    if regions.look != look {
        regions.clear(&mut commands);
        regions.look = look;
    }
    if !zoom.is_overview() {
        regions.front = None;
        regions.behind = None;
        return;
    }
    regions.frame += 1;
    let series = Series {
        detail: Detail::at(zoom.0),
        layer: layer.0,
    };
    if regions.front != Some(series) {
        regions.behind = regions.front;
        regions.front = Some(series);
    }

    let center = camera.translation.truncate();
    let half = Vec2::new(window.width(), window.height()) / (2.0 * zoom.0);
    let (min, max) = visible_range(center, half);
    let on_screen = |series: Series| {
        let (first, last) = (
            RegionKey::of_chunk(series, min),
            RegionKey::of_chunk(series, max),
        );
        (first.x..=last.x)
            .flat_map(move |x| (first.y..=last.y).map(move |y| RegionKey { series, x, y }))
    };
    for key in on_screen(series).chain(regions.behind.into_iter().flat_map(on_screen)) {
        if let Some(region) = regions.cached.get_mut(&key) {
            region.last_seen = regions.frame;
        }
    }

    // Les trous d'abord, puis les régions périmées, du centre vers les bords.
    let mut work: Vec<_> = on_screen(series)
        .filter_map(|key| {
            let painted = match regions.cached.get(&key) {
                Some(region) if !region.dirty => return None,
                region => region.is_some(),
            };
            Some((painted, key.center().distance_squared(center), key))
        })
        .collect();
    work.sort_unstable_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(a.0.cmp(&b.0)));
    let mut holes = work.iter().filter(|(painted, ..)| !painted).count();

    let theme = active(&settings);
    let pool = ComputeTaskPool::get();
    let start = Instant::now();
    for batch in work.chunks(pool.thread_num().max(1)) {
        let painted = pool.scope(|scope| {
            for &(_, _, key) in batch {
                let sim = &sim;
                scope.spawn(async move {
                    let (data, patches) = paint_region(key, &sim.map, &sim.buildings, theme, style);
                    (key, data, patches)
                });
            }
        });
        for (key, data, patches) in painted {
            let image = region_image(key, data);
            if let Some(region) = regions.cached.get_mut(&key) {
                // Les gisements ne changent pas : seule l'image est à remplacer.
                let _ = images.insert(&region.image, image);
                region.dirty = false;
                continue;
            }
            holes -= 1;
            let image = images.add(image);
            let entity = spawn_region(
                &mut commands,
                key,
                image.clone(),
                &patches,
                style,
                &mut regions.ranks,
                &mut textures,
                &mut images,
            );
            let region = Region {
                entity,
                image,
                dirty: false,
                last_seen: regions.frame,
            };
            regions.cached.insert(key, region);
        }
        if start.elapsed() >= FRAME_BUDGET {
            break;
        }
    }
    if holes == 0 {
        regions.behind = None;
    }
    regions.evict(&mut commands, CACHE_BYTES);
}

/// Crée l'entité d'une région, avec ses icônes de gisements.
fn spawn_region(
    commands: &mut Commands,
    key: RegionKey,
    image: Handle<Image>,
    patches: &[(ChunkPos, Patch)],
    style: ChunkStyle,
    ranks: &mut HashMap<MapResource, u16>,
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
) -> Entity {
    let center = key.center();
    let mut entity = commands.spawn((
        RegionView(key),
        Sprite {
            image,
            custom_size: Some(Vec2::splat(key.detail().world_size())),
            ..default()
        },
        Transform::from_translation(center.extend(FRONT_Z)),
        Visibility::Inherited,
    ));
    if let Some(diameter) = style.patch_diameter {
        entity.with_children(|parent| {
            for (chunk, patch) in patches {
                let next = ranks.len() as u16;
                let rank = *ranks.entry(patch.resource).or_insert(next);
                let origin = chunk.origin();
                let at = Vec2::new(
                    origin.x as f32 + patch.center.0 as f32,
                    -(origin.y as f32 + patch.center.1 as f32),
                ) * TILE_SIZE;
                parent.spawn((
                    Sprite {
                        image: textures.resource(patch.resource, images),
                        custom_size: Some(Vec2::splat(diameter)),
                        ..default()
                    },
                    Transform::from_translation(
                        (at - center).extend(1.0 + f32::from(rank) * PATCH_Z_STEP),
                    ),
                ));
            }
        });
    }
    entity.id()
}

fn spawn_backdrop(mut commands: Commands) {
    commands.spawn((
        Backdrop,
        DespawnOnExit(AppState::InGame),
        Sprite::default(),
        Transform::from_xyz(0.0, 0.0, BACKDROP_Z),
        Visibility::Hidden,
    ));
}

/// Montre les régions de la série affichée, celles de la précédente dessous tant qu'il
/// reste des trous, et le fond uni ; masque tout en vue normale.
fn update_views(
    regions: Res<Regions>,
    zoom: Res<Zoom>,
    window: Single<&Window>,
    camera: Single<&Transform, (With<MainCamera>, Without<RegionView>, Without<Backdrop>)>,
    settings: Res<Settings>,
    layer: Res<ActiveLayer>,
    mut views: Query<(&RegionView, &mut Transform, &mut Visibility), Without<Backdrop>>,
    backdrop: Single<(&mut Sprite, &mut Transform, &mut Visibility), With<Backdrop>>,
) {
    let shown = |yes: bool| {
        if yes {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    for (view, mut transform, mut visibility) in &mut views {
        let series = Some(view.0.series);
        let front = series == regions.front;
        visibility.set_if_neq(shown(front || series == regions.behind));
        let z = if front { FRONT_Z } else { BEHIND_Z };
        if transform.translation.z != z {
            transform.translation.z = z;
        }
    }
    let (mut sprite, mut transform, mut visibility) = backdrop.into_inner();
    visibility.set_if_neq(shown(zoom.is_overview()));
    if !zoom.is_overview() {
        return;
    }
    let [r, g, b, _] = veiled(active(&settings).overview_empty, layer.0);
    let look = Sprite {
        color: Color::srgb_u8(r, g, b),
        // Un peu plus que l'écran.
        custom_size: Some(Vec2::new(window.width(), window.height()) * 1.1 / zoom.0),
        ..default()
    };
    if sprite.color != look.color || sprite.custom_size != look.custom_size {
        *sprite = look;
    }
    let at = camera.translation.truncate().extend(BACKDROP_Z);
    if transform.translation != at {
        transform.translation = at;
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;
    use shapez_core::Rotation;
    use shapez_sim::{
        SimWorld,
        building::BuildingKind,
        placement::{Placement, SimCommand},
    };

    use super::*;
    use crate::render::map_render::paint_border;

    const REGULAR: Series = Series {
        detail: 0,
        layer: Layer::Regular,
    };

    /// Chunk peint, sous forme d'image.
    fn overview_image(
        chunk: &ChunkResources,
        pos: ChunkPos,
        buildings: &Buildings,
        theme: &Theme,
        style: ChunkStyle,
        layer: Layer,
    ) -> Image {
        let pixels = chunk_pixels(chunk, pos, buildings, theme, style, layer);
        rgba_image(CHUNK_PIXELS, pixels)
    }

    fn pixel(image: &Image, x: usize, y: usize) -> [u8; 4] {
        let n = image.width() as usize;
        let data = image.data.as_ref().unwrap();
        let k = (y * n + x) * 4;
        [data[k], data[k + 1], data[k + 2], data[k + 3]]
    }

    /// La vue carte suit le réglage : une poubelle tournée y prend le motif d'une droite.
    #[test]
    fn overview_shows_the_trash_upright_with_the_setting() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::BuildingKind,
            placement::{Placement, SimCommand},
        };
        let pos = ChunkPos::new(3, -4);
        let overview = |rotation: Rotation, upright_trash: bool| {
            let mut world = shapez_sim::SimWorld::new_game(7);
            let trash = Placement::new(BuildingKind::Trash, pos.origin(), rotation);
            world
                .apply(SimCommand::Place(trash))
                .expect("poubelle posée");
            let chunk = world.map.chunk(pos).clone();
            let style = ChunkStyle::of(&Settings {
                upright_trash,
                ..Settings::default()
            });
            let theme = ThemeId::Light.colors();
            overview_image(&chunk, pos, &world.buildings, theme, style, Layer::Regular).data
        };
        let upright = overview(Rotation::R0, false);
        assert_ne!(overview(Rotation::R90, false), upright);
        assert_eq!(overview(Rotation::R90, true), upright);
    }

    #[test]
    fn wires_overview_is_tinted_and_shows_wires() {
        use shapez_core::Rotation;
        use shapez_sim::{
            building::{BuildingKind, Variant},
            placement::{Placement, SimCommand},
        };
        let mut world = shapez_sim::SimWorld::new_game(7);
        let pos = ChunkPos::new(3, -4);
        let origin = pos.origin();
        let wire =
            Placement::new(BuildingKind::Wire, origin, Rotation::R0).with_variant(Variant::Default);
        world.apply(SimCommand::Place(wire)).expect("câble posé");
        let chunk = world.map.chunk(pos).clone();
        let theme = ThemeId::Light.colors();
        let style = ChunkStyle::of(&Settings::default());
        let regular = overview_image(&chunk, pos, &world.buildings, theme, style, Layer::Regular);
        let wires = overview_image(&chunk, pos, &world.buildings, theme, style, Layer::Wires);
        // Sur la couche normale, le câble ne se voit pas ; sur la couche wires, sa
        // silhouette (barre verticale) se pose sur le voile.
        let [r, g, b] = theme.overview_filled;
        assert_eq!(pixel(&regular, 1, 1), [r, g, b, 0xff]);
        let [r, g, b] = silhouettes::color(
            world
                .buildings
                .building_at_layer(origin, Layer::Wires)
                .unwrap()
                .1,
            theme,
        );
        assert_eq!(pixel(&wires, 1, 1), [r, g, b, 0xff]);
        // Ailleurs, le fond est voilé.
        let tinted = blend_over(pixel(&regular, 20, 20), WIRES_OVERVIEW_TINT);
        assert_eq!(pixel(&wires, 20, 20), tinted);
        assert_eq!(
            pixel(&wires, 0, 1),
            blend_over(pixel(&regular, 0, 1), WIRES_OVERVIEW_TINT)
        );
    }

    /// Version d'origine, tuile par tuile et pixel par pixel : la référence.
    fn reference_overview(
        chunk: &ChunkResources,
        pos: ChunkPos,
        buildings: &Buildings,
        theme: &Theme,
        style: ChunkStyle,
        layer: Layer,
    ) -> Image {
        let n = CHUNK_SIZE as usize * OVERLAY_RES;
        let origin = pos.origin();
        let tile = |x: i32, y: i32| TilePos::new(origin.x + x, origin.y + y);
        let tiles = || (0..CHUNK_SIZE).flat_map(|y| (0..CHUNK_SIZE).map(move |x| (x, y)));
        let filled = tiles().any(|(x, y)| buildings.contents_at(tile(x, y)).next().is_some());
        let [r, g, b] = if filled {
            theme.overview_filled
        } else {
            theme.overview_empty
        };
        let mut data: Vec<u8> = [r, g, b, 0xff].repeat(n * n);
        if let Some(color) = style.borders {
            paint_border(&mut data, n, color);
        }
        let mut paint = |px: usize, py: usize, [r, g, b]: [u8; 3]| {
            let i = (py * n + px) * 4;
            data[i..i + 4].copy_from_slice(&[r, g, b, 0xff]);
        };
        for (x, y) in tiles() {
            let (px, py) = (x as usize * OVERLAY_RES, y as usize * OVERLAY_RES);
            let fill = |color: [u8; 3], paint: &mut dyn FnMut(usize, usize, [u8; 3])| {
                for dy in 0..OVERLAY_RES {
                    for dx in 0..OVERLAY_RES {
                        paint(px + dx, py + dy, color);
                    }
                }
            };
            let resource = chunk.get(x, y).map(|r| theme.resource_color(r));
            match buildings.building_at_layer(tile(x, y), Layer::Regular) {
                Some((_, building)) => {
                    let color = silhouettes::color(building, theme);
                    match silhouettes::matrix(
                        building,
                        shown_rotation(building, style.upright_trash),
                    ) {
                        Some(matrix) => {
                            // La ressource « transparaît » sous le motif.
                            if let Some(resource) = resource {
                                fill(resource, &mut paint);
                            }
                            for (k, &on) in matrix.iter().enumerate() {
                                if on != 0 {
                                    paint(px + k % OVERLAY_RES, py + k / OVERLAY_RES, color);
                                }
                            }
                        }
                        None => fill(color, &mut paint),
                    }
                }
                None => {
                    if let Some(resource) = resource {
                        fill(resource, &mut paint);
                    }
                }
            }
        }
        if layer == Layer::Wires {
            for k in (0..data.len()).step_by(4) {
                let px = [data[k], data[k + 1], data[k + 2], data[k + 3]];
                data[k..k + 4].copy_from_slice(&blend_over(px, WIRES_OVERVIEW_TINT));
            }
            for (x, y) in tiles() {
                let Some((_, building)) = buildings.building_at_layer(tile(x, y), Layer::Wires)
                else {
                    continue;
                };
                let [r, g, b] = silhouettes::color(building, theme);
                let (px, py) = (x as usize * OVERLAY_RES, y as usize * OVERLAY_RES);
                let matrix = silhouettes::matrix(building, building.rotation).unwrap_or([1; 9]);
                for (k, &on) in matrix.iter().enumerate() {
                    if on != 0 {
                        let i = ((py + k / OVERLAY_RES) * n + px + k % OVERLAY_RES) * 4;
                        data[i..i + 4].copy_from_slice(&[r, g, b, 0xff]);
                    }
                }
            }
        }
        rgba_image(n, data)
    }

    #[test]
    fn overview_matches_the_tile_by_tile_reference() {
        let mut world = shapez_sim::SimWorld::new_game(7);
        shapez_sim::stress::add_factory(&mut world, TilePos::new(8, 0), 300);
        shapez_sim::stress::add_circuits(&mut world, TilePos::new(-60, -20), 12);
        for (theme, borders) in [(ThemeId::Light, false), (ThemeId::Dark, true)] {
            let settings = Settings {
                theme,
                display_chunk_borders: borders,
                ..Settings::default()
            };
            let style = ChunkStyle::of(&settings);
            for (cx, cy) in (-5..5).flat_map(|x| (-4..4).map(move |y| (x, y))) {
                let pos = ChunkPos::new(cx, cy);
                let chunk = world.map.chunk(pos).clone();
                for layer in [Layer::Regular, Layer::Wires] {
                    let draw = |f: fn(_, _, _, _, _, _) -> Image| {
                        f(&chunk, pos, &world.buildings, theme.colors(), style, layer).data
                    };
                    assert!(
                        draw(overview_image) == draw(reference_overview),
                        "{pos:?} {layer:?}"
                    );
                }
            }
        }
    }

    /// Une région est l'assemblage exact de ses chunks, bordures comprises.
    #[test]
    fn a_region_is_made_of_its_chunks() {
        let mut world = SimWorld::new_game(7);
        shapez_sim::stress::add_factory(&mut world, TilePos::new(8, 0), 300);
        let theme = ThemeId::Light.colors();
        for (layer, borders) in [(Layer::Regular, false), (Layer::Wires, true)] {
            let style = ChunkStyle::of(&Settings {
                display_chunk_borders: borders,
                ..Settings::default()
            });
            let key = RegionKey::of_chunk(Series { detail: 0, layer }, ChunkPos::new(0, -1));
            let (data, _) = paint_region(key, &world.map, &world.buildings, theme, style);
            let region = rgba_image(key.detail().pixels(), data);
            for ((cx, cy), pos) in key.chunks() {
                let chunk = world.map.peek(pos);
                let expected = overview_image(&chunk, pos, &world.buildings, theme, style, layer);
                for (x, y) in [(0, 0), (1, 0), (0, 9), (22, 22), (23, 25), (47, 47)] {
                    let at = (cx * CHUNK_PIXELS + x, cy * CHUNK_PIXELS + y);
                    assert_eq!(
                        pixel(&region, at.0, at.1),
                        pixel(&expected, x, y),
                        "{pos:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn shrinking_averages_the_pixels() {
        let gray = |v: u8| [v, v, v, 0xff];
        let pixels = [gray(0), gray(10), gray(50), gray(50)].repeat(2).concat();
        // Deux lignes identiques suffisent : on n'en lit que la première paire.
        let mut image = pixels.clone();
        image.extend(pixels);
        assert_eq!(shrunk(&image, 4, 2)[..8], [gray(5), gray(50)].concat()[..]);
    }

    /// Le nombre de régions et leur mémoire restent bornés, du seuil par défaut à 1 %.
    #[test]
    fn regions_on_screen_stay_few_at_every_zoom() {
        let mut zoom = 0.9;
        while zoom >= 0.01 {
            let detail = DETAILS[Detail::at(zoom)];
            let screen = Vec2::new(2560.0, 1440.0) / zoom / detail.world_size();
            let count = (screen.x.ceil() + 1.0) * (screen.y.ceil() + 1.0);
            let bytes = count as usize * detail.pixels().pow(2) * 4;
            assert!(count <= 700.0, "{count} régions à {zoom}");
            assert!(bytes <= CACHE_BYTES, "{bytes} octets à {zoom}");
            // Jamais plus grossier que deux pixels d'écran quand le détail est réduit.
            let texel = detail.world_size() / detail.pixels() as f32 * zoom;
            assert!(detail.shrink == 1 || texel < 2.0, "{texel} à {zoom}");
            zoom *= 0.97;
        }
    }

    /// Partie en vue carte, sans interface.
    fn overview_app(zoom: f32) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .insert_state(AppState::InGame)
            .init_asset::<Image>()
            .init_resource::<ShapeTextures>()
            .init_resource::<Settings>()
            .init_resource::<ActiveLayer>()
            .init_resource::<Zoom>()
            .add_message::<SimEventMsg>()
            .insert_resource(Sim(SimWorld::new_game(7)))
            .add_plugins(OverviewPlugin);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn((MainCamera, Transform::default()));
        app.world_mut().resource_mut::<Zoom>().0 = zoom;
        app
    }

    /// Images du jeu, assez pour tout peindre.
    fn settle(app: &mut App) {
        for _ in 0..200 {
            app.update();
        }
        let regions = app.world().resource::<Regions>();
        assert!(regions.behind.is_none(), "la carte n'est pas remplie");
    }

    /// Séries des régions visibles.
    fn visible(app: &mut App) -> HashSet<Series> {
        let world = app.world_mut();
        let mut views = world.query::<(&RegionView, &Visibility)>();
        let shown = views.iter(world).filter(|(_, v)| **v != Visibility::Hidden);
        shown.map(|(view, _)| view.0.series).collect()
    }

    #[test]
    fn regions_exist_only_from_the_overview_on() {
        let mut app = overview_app(1.0);
        app.update();
        assert!(app.world().resource::<Regions>().cached.is_empty());
        app.world_mut().resource_mut::<Zoom>().0 = 0.1;
        settle(&mut app);
        assert_eq!(visible(&mut app), HashSet::from([REGULAR]));
        // De retour en vue normale, elles sont masquées mais gardées.
        app.world_mut().resource_mut::<Zoom>().0 = 1.0;
        app.update();
        assert!(visible(&mut app).is_empty());
        assert!(!app.world().resource::<Regions>().cached.is_empty());
    }

    /// Changer de couche ou de détail montre la nouvelle série seule une fois complète.
    #[test]
    fn layers_and_details_replace_each_other() {
        let mut app = overview_app(0.1);
        settle(&mut app);
        app.world_mut().resource_mut::<ActiveLayer>().0 = Layer::Wires;
        settle(&mut app);
        let wires = Series {
            detail: 0,
            layer: Layer::Wires,
        };
        assert_eq!(visible(&mut app), HashSet::from([wires]));
        app.world_mut().resource_mut::<Zoom>().0 = 0.01;
        settle(&mut app);
        let far = Series {
            detail: DETAILS.len() - 1,
            layer: Layer::Wires,
        };
        assert_eq!(visible(&mut app), HashSet::from([far]));
    }

    /// Un bâtiment à cheval sur deux régions les fait repeindre, et elles seules.
    #[test]
    fn a_building_repaints_the_regions_it_covers() {
        let mut app = overview_app(0.1);
        settle(&mut app);
        // Un stockage de 2 × 2 sur la limite entre les chunks 7 et 8.
        let edge = 8 * CHUNK_SIZE - 1;
        let storage = Placement::new(BuildingKind::Storage, TilePos::new(edge, 3), Rotation::R0);
        let event = {
            let mut sim = app.world_mut().resource_mut::<Sim>();
            sim.drain_events();
            sim.apply(SimCommand::Place(storage)).expect("place libre");
            sim.drain_events().next().expect("événement")
        };
        app.world_mut().write_message(SimEventMsg(event));
        app.world_mut()
            .run_system_cached(mark_changed_regions)
            .expect("système exécuté");
        let dirty = |app: &App| {
            let regions = app.world().resource::<Regions>();
            let dirty = regions.cached.iter().filter(|(_, r)| r.dirty);
            dirty.map(|(k, _)| (k.x, k.y)).collect::<HashSet<_>>()
        };
        assert_eq!(dirty(&app), HashSet::from([(0, 0), (1, 0)]));
        settle(&mut app);
        assert!(dirty(&app).is_empty());
    }

    /// Le cache libère d'abord ce qui n'a pas été vu depuis longtemps, jamais l'écran.
    #[test]
    fn eviction_keeps_what_is_on_screen() {
        let mut app = overview_app(0.1);
        settle(&mut app);
        let world = app.world_mut();
        world.resource_scope(|world, mut regions: Mut<Regions>| {
            let on_screen = regions.cached.len();
            let entity = world.spawn_empty().id();
            for x in 1000..1010 {
                let key = RegionKey {
                    series: REGULAR,
                    x,
                    y: 0,
                };
                let region = Region {
                    entity,
                    image: Handle::default(),
                    dirty: false,
                    last_seen: x as u64 - 1000,
                };
                regions.cached.insert(key, region);
            }
            regions.frame = regions.frame.max(1000);
            let frame = regions.frame;
            for (key, region) in &mut regions.cached {
                if key.x < 1000 {
                    region.last_seen = frame;
                }
            }
            let mut queue = bevy::ecs::world::CommandQueue::default();
            let region_bytes = DETAILS[0].pixels().pow(2) * 4;
            let mut commands = Commands::new(&mut queue, world);
            regions.evict(&mut commands, (on_screen + 3) * region_bytes);
            let mut kept: Vec<_> = regions.cached.keys().map(|k| k.x).collect();
            kept.retain(|x| *x >= 1000);
            kept.sort_unstable();
            assert_eq!(kept, [1007, 1008, 1009]);
            let mut commands = Commands::new(&mut queue, world);
            regions.evict(&mut commands, 0);
            assert_eq!(regions.cached.len(), on_screen);
        });
    }

    /// Un changement de thème repeint tout ; un réglage sans rapport, rien.
    #[test]
    fn only_a_new_look_repaints_the_map() {
        let mut app = overview_app(0.1);
        settle(&mut app);
        let images = |app: &App| {
            let regions = app.world().resource::<Regions>();
            let ids = regions.cached.values().map(|r| r.image.id());
            ids.collect::<HashSet<_>>()
        };
        let before = images(&app);
        app.world_mut().resource_mut::<Settings>().offer_hints = false;
        settle(&mut app);
        assert_eq!(images(&app), before);
        app.world_mut().resource_mut::<Settings>().theme = ThemeId::Dark;
        settle(&mut app);
        assert!(images(&app).is_disjoint(&before));
    }
}
