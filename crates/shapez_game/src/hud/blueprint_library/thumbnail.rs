//! Aperçus des plans : une image par plan, composée une fois à partir des sprites des
//! bâtiments. Des centaines de nœuds d'interface par carte coûteraient bien plus cher.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::TextureFormatPixelInfo,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use shapez_core::Item;
use shapez_save::blueprints::SavedBlueprint;
use shapez_sim::building::{Building, BuildingKind, Layer, dimensions};

use crate::{
    hud::shop::OpenPanel,
    render::{buildings_view::sprite_path, silhouettes},
    theme::LIGHT,
};

use super::Library;

/// Hauteur affichée, en pixels CSS.
pub(super) const THUMBNAIL_HEIGHT: f32 = 78.0;
/// Taille de l'image, le double de l'affichage à l'échelle 1.
const WIDTH: u32 = 352;
const HEIGHT: u32 = 160;
/// Une tuile ne dépasse pas cette taille : un bâtiment seul n'emplit pas l'aperçu.
const MAX_TILE: f32 = 56.0;
/// En dessous, les sprites seraient illisibles : chaque bâtiment devient un rectangle de la
/// couleur qu'il a dans la vue carte.
const MIN_SPRITE_TILE: f32 = 4.0;
/// Échantillons par pixel et par axe, au plus, pour réduire un sprite.
const MAX_SAMPLES: u32 = 6;

/// Nœud de l'aperçu d'un plan.
#[derive(Component, Debug)]
pub(super) struct Thumbnail {
    pub(super) id: u64,
    /// Partie de l'image à montrer ; toute l'image par défaut.
    pub(super) rect: Option<Rect>,
}

/// Aperçus déjà composés. Un identifiant désigne toujours le même plan.
#[derive(Resource, Debug, Default)]
pub(super) struct Thumbnails {
    images: HashMap<u64, Handle<Image>>,
    /// Sprites demandés, gardés tant que la fenêtre est ouverte ou qu'un aperçu attend.
    sprites: HashMap<String, Handle<Image>>,
}

/// Donne leur image aux aperçus, un seul composé par image du jeu pour rester fluide.
pub(super) fn fill(
    mut commands: Commands,
    nodes: Query<(Entity, &Thumbnail), Without<ImageNode>>,
    library: Res<Library>,
    open: Res<OpenPanel>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut thumbnails: ResMut<Thumbnails>,
) {
    if nodes.is_empty() && *open != OpenPanel::Blueprints {
        if !thumbnails.sprites.is_empty() {
            thumbnails.sprites.clear();
        }
        return;
    }
    let mut composed = false;
    for (node, &Thumbnail { id, rect }) in &nodes {
        let show = |image: Handle<Image>| ImageNode {
            rect,
            ..ImageNode::new(image)
        };
        if let Some(image) = thumbnails.images.get(&id) {
            commands.entity(node).try_insert(show(image.clone()));
            continue;
        }
        let Some(entry) = library.0.get(id).filter(|_| !composed) else {
            continue;
        };
        let paths = sprite_paths(&entry.blueprint);
        let mut ready = true;
        for path in paths {
            let handle = thumbnails
                .sprites
                .entry(path)
                .or_insert_with_key(|path| assets.load(path.clone()));
            ready &= images.contains(&*handle)
                || assets
                    .get_load_state(&*handle)
                    .is_some_and(|state| state.is_failed());
        }
        if !ready {
            continue;
        }
        let image = compose(&entry.blueprint, |path| {
            images.get(thumbnails.sprites.get(path)?)
        });
        let handle = images.add(image);
        commands.entity(node).try_insert(show(handle.clone()));
        thumbnails.images.insert(id, handle);
        composed = true;
    }
}

/// Sprite d'un bâtiment, avec le levier dans son état.
fn path_of(building: &Building) -> String {
    if building.kind == BuildingKind::Lever && building.config == Some(Item::Bool(true)) {
        "sprites/wires/lever_on.png".to_owned()
    } else {
        sprite_path(building.kind, building.variant, building.rotation_variant)
    }
}

/// Taille d'une tuile dans l'aperçu, en pixels.
fn tile_size(blueprint: &SavedBlueprint) -> f32 {
    let (w, h) = blueprint.size();
    (WIDTH as f32 / w as f32)
        .min(HEIGHT as f32 / h as f32)
        .min(MAX_TILE)
}

/// Partie de l'aperçu que le plan occupe, sans les marges transparentes.
pub(super) fn content_rect(blueprint: &SavedBlueprint) -> Rect {
    let (w, h) = blueprint.size();
    let canvas = Vec2::new(WIDTH as f32, HEIGHT as f32);
    let size = (Vec2::new(w as f32, h as f32) * tile_size(blueprint)).max(Vec2::ONE);
    Rect::from_center_size(canvas / 2.0, size)
}

/// Sprites nécessaires, sans doublon ; aucun pour un très grand plan.
fn sprite_paths(blueprint: &SavedBlueprint) -> Vec<String> {
    if tile_size(blueprint) < MIN_SPRITE_TILE {
        return Vec::new();
    }
    let mut paths: Vec<String> = blueprint
        .buildings()
        .iter()
        .map(|b| path_of(&b.placement().building()))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// Dessine le plan, centré sur fond transparent. Un sprite absent devient un rectangle.
fn compose<'a>(blueprint: &SavedBlueprint, sprite: impl Fn(&str) -> Option<&'a Image>) -> Image {
    let tile = tile_size(blueprint);
    let (w, h) = blueprint.size();
    let offset = Vec2::new(
        (WIDTH as f32 - w as f32 * tile) / 2.0,
        (HEIGHT as f32 - h as f32 * tile) / 2.0,
    );
    let mut canvas = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    // Les câbles passent au-dessus des bâtiments, comme sur la carte.
    for layer in [Layer::Regular, Layer::Wires] {
        for saved in blueprint.buildings() {
            let building = saved.placement().building();
            if building.kind.layer() != layer {
                continue;
            }
            let image = (tile >= MIN_SPRITE_TILE)
                .then(|| sprite(&path_of(&building)))
                .flatten()
                .and_then(Pixels::of_image);
            draw(&mut canvas, &building, tile, offset, image);
        }
    }
    Image::new(
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        canvas,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Pixels RVBA d'une image chargée.
#[derive(Clone, Copy)]
struct Pixels<'a> {
    data: &'a [u8],
    size: UVec2,
}

impl<'a> Pixels<'a> {
    /// `None` si les pixels ne sont plus en mémoire, ou pas en RVBA sur 8 bits.
    fn of_image(image: &'a Image) -> Option<Self> {
        let format = image.texture_descriptor.format;
        let data = image.data.as_deref()?;
        let size = image.size();
        (matches!(
            format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        ) && format.pixel_size().ok() == Some(4)
            && data.len() >= (size.x * size.y * 4) as usize)
            .then_some(Self { data, size })
    }

    fn at(&self, x: u32, y: u32) -> [f32; 4] {
        let i = ((y * self.size.x + x) * 4) as usize;
        let [r, g, b, a] = [0, 1, 2, 3].map(|c| f32::from(self.data[i + c]));
        [r, g, b, a / 255.0]
    }
}

/// Dessine un bâtiment sur `canvas`, réduit par moyenne et tourné selon son orientation.
fn draw(canvas: &mut [u8], building: &Building, tile: f32, offset: Vec2, sprite: Option<Pixels>) {
    let (min, (bw, bh)) = building.bounds();
    let start = offset + Vec2::new(min.x as f32, min.y as f32) * tile;
    let size = Vec2::new(bw as f32, bh as f32) * tile;
    let end = start + size;
    let center = start + size / 2.0;
    let (w, h) = dimensions(building.kind, building.variant);
    let upright = Vec2::new(w as f32, h as f32) * tile;
    let turn = Rot2::degrees(-f32::from(building.rotation.degrees()));
    let [r, g, b] = silhouettes::color(building, &LIGHT).map(f32::from);
    let samples = sprite.map_or(1, |s| {
        ((s.size.x as f32 / upright.x).ceil() as u32).clamp(1, MAX_SAMPLES)
    });
    // Au moins un pixel, même pour un plan immense.
    let last = |start: f32, end: f32, limit: u32| {
        (end.round() as u32).clamp(start.round() as u32 + 1, limit.max(1))
    };
    let first = |start: f32, limit: u32| (start.round() as u32).min(limit - 1);
    for y in first(start.y, HEIGHT)..last(start.y.min(HEIGHT as f32 - 1.0), end.y, HEIGHT) {
        for x in first(start.x, WIDTH)..last(start.x.min(WIDTH as f32 - 1.0), end.x, WIDTH) {
            let color = match sprite {
                None => [r, g, b, 1.0],
                Some(sprite) => {
                    // Moyenne pondérée par l'opacité, sur les points du pixel.
                    let mut sum = [0.0f32; 4];
                    for i in 0..samples * samples {
                        let sub = Vec2::new((i % samples) as f32, (i / samples) as f32);
                        let point = Vec2::new(x as f32, y as f32) + (sub + 0.5) / samples as f32;
                        let uv = (turn * (point - center)) / upright + 0.5;
                        if uv.cmplt(Vec2::ZERO).any() || uv.cmpge(Vec2::ONE).any() {
                            continue;
                        }
                        let at = (uv * sprite.size.as_vec2()).as_uvec2();
                        let [r, g, b, a] = sprite.at(at.x, at.y);
                        sum[0] += r * a;
                        sum[1] += g * a;
                        sum[2] += b * a;
                        sum[3] += a;
                    }
                    let alpha = sum[3].max(f32::EPSILON);
                    [
                        sum[0] / alpha,
                        sum[1] / alpha,
                        sum[2] / alpha,
                        sum[3] / (samples * samples) as f32,
                    ]
                }
            };
            blend(canvas, x, y, color);
        }
    }
}

/// Pose une couleur (opacité de 0 à 1) sur un pixel.
fn blend(canvas: &mut [u8], x: u32, y: u32, [r, g, b, a]: [f32; 4]) {
    let i = ((y * WIDTH + x) * 4) as usize;
    let below = f32::from(canvas[i + 3]) / 255.0 * (1.0 - a);
    let alpha = a + below;
    if alpha <= 0.0 {
        return;
    }
    for (c, value) in [r, g, b].into_iter().enumerate() {
        let old = f32::from(canvas[i + c]);
        canvas[i + c] = ((value * a + old * below) / alpha).round() as u8;
    }
    canvas[i + 3] = (alpha * 255.0).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * WIDTH + x) * 4) as usize;
        image.data.as_ref().unwrap()[i..i + 4].try_into().unwrap()
    }

    fn plan(json: &str) -> SavedBlueprint {
        serde_json::from_str(json).unwrap()
    }

    /// Sprite rouge en haut, bleu en bas.
    fn two_colors() -> Image {
        let data = (0..16)
            .flat_map(|i| {
                if i < 8 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            })
            .collect();
        Image::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn sprites_are_centered_and_turned_clockwise() {
        let sprite = two_colors();
        let (cx, cy) = (WIDTH / 2, HEIGHT / 2);
        let image = compose(&plan("[[20,0,0,0,0,null]]"), |_| Some(&sprite));
        assert_eq!(pixel(&image, cx, cy - 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, cx, cy + 10), [0, 0, 255, 255]);
        assert_eq!(pixel(&image, 0, 0), [0; 4]);
        // Un quart de tour : le haut passe à droite.
        let image = compose(&plan("[[20,0,0,90,90,null]]"), |_| Some(&sprite));
        assert_eq!(pixel(&image, cx + 10, cy), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, cx - 10, cy), [0, 0, 255, 255]);
    }

    #[test]
    fn huge_blueprints_become_rectangles() {
        let far = plan("[[20,0,0,0,0,null],[20,100000,90000,0,0,null]]");
        assert!(sprite_paths(&far).is_empty());
        let image = compose(&far, |_| None);
        let data = image.data.unwrap();
        assert_eq!(data.chunks(4).filter(|p| p[3] > 0).count(), 2);
    }

    #[test]
    fn missing_sprites_are_replaced() {
        let one = plan("[[1,0,0,0,0,null]]");
        assert_eq!(sprite_paths(&one).len(), 1);
        let image = compose(&one, |_| None);
        assert_eq!(pixel(&image, WIDTH / 2, HEIGHT / 2)[3], 255);
    }
}
