//! Textures des formes, rastérisées à la demande par `shapez_render_shapes`.
//!
//! Version simple du `ShapeAtlasPlugin` du plan (§6.3) : une image par forme, en cache.
//! L'atlas dynamique avec LRU arrivera avec le rendu des items (M4).

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use shapez_core::{Color as ShapeColor, ShapeDef};
use shapez_render_shapes::{ShapeTheme, render_color_rgba, render_rgba};
use shapez_sim::map::MapResource;

/// Taille de rastérisation, en pixels.
pub const SHAPE_TEXTURE_SIZE: u32 = 128;

/// Un item couleur est dessiné à 60 % du diamètre d'une forme
/// (`ColorItem.drawItemCenteredClipped` : `realDiameter = diameter * 0.6`).
pub const COLOR_ITEM_SCALE: f32 = 0.6;

#[derive(Resource, Debug, Default)]
pub struct ShapeTextures {
    shapes: HashMap<ShapeDef, Handle<Image>>,
    colors: HashMap<ShapeColor, Handle<Image>>,
}

impl ShapeTextures {
    /// Renvoie l'image de la forme, en la rastérisant au premier appel.
    pub fn get_or_render(&mut self, def: ShapeDef, images: &mut Assets<Image>) -> Handle<Image> {
        self.shapes
            .entry(def)
            .or_insert_with(|| images.add(shape_image(&def, SHAPE_TEXTURE_SIZE, &ShapeTheme::DARK)))
            .clone()
    }

    /// Image d'un item couleur.
    pub fn get_or_render_color(
        &mut self,
        color: ShapeColor,
        images: &mut Assets<Image>,
    ) -> Handle<Image> {
        self.colors
            .entry(color)
            .or_insert_with(|| {
                images.add(rgba_image(
                    render_color_rgba(color, SHAPE_TEXTURE_SIZE, &ShapeTheme::DARK),
                    SHAPE_TEXTURE_SIZE,
                ))
            })
            .clone()
    }

    /// Échelle d'une ressource ou d'un item par rapport au diamètre d'une forme.
    pub fn scale(resource: MapResource) -> f32 {
        match resource {
            MapResource::Shape(_) => 1.0,
            MapResource::Color(_) => COLOR_ITEM_SCALE,
        }
    }

    /// Image d'une ressource de la carte.
    pub fn resource(&mut self, resource: MapResource, images: &mut Assets<Image>) -> Handle<Image> {
        match resource {
            MapResource::Shape(def) => self.get_or_render(def, images),
            MapResource::Color(color) => self.get_or_render_color(color, images),
        }
    }
}

/// Image d'une forme hors du cache de [`ShapeTextures`] : elle est libérée avec sa
/// dernière poignée. Pour les grandes images et les listes de milliers de formes.
pub fn shape_image(def: &ShapeDef, size: u32, theme: &ShapeTheme) -> Image {
    rgba_image(render_rgba(def, size, theme), size)
}

/// Image d'une forme, avec sa chaîne de mipmaps. Une forme rastérisée à 128 pixels et
/// affichée à 20 (un item au zoom 1) perdrait sinon ses contours fins : sans mipmaps,
/// l'échantillonnage saute des pixels et les traits entre quartiers disparaissent.
fn rgba_image(data: Vec<u8>, size: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    if let Some(base) = image.data.take() {
        let (chain, levels) = mip_chain(base, size);
        image.data = Some(chain);
        image.texture_descriptor.mip_level_count = levels;
    }
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// Niveaux successifs (taille divisée par deux jusqu'à 1 pixel), moyennés en alpha
/// prémultiplié pour que les bords transparents ne noircissent pas les contours.
/// Renvoie les données de tous les niveaux, à la suite, et leur nombre.
fn mip_chain(base: Vec<u8>, size: u32) -> (Vec<u8>, u32) {
    let mut chain = base.clone();
    let mut level = base;
    let mut n = size as usize;
    let mut levels = 1;
    while n > 1 {
        let half = n / 2;
        let mut next = Vec::with_capacity(half * half * 4);
        for y in 0..half {
            for x in 0..half {
                let mut acc = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let i = ((2 * y + dy) * n + 2 * x + dx) * 4;
                    let a = u32::from(level[i + 3]);
                    for c in 0..3 {
                        acc[c] += u32::from(level[i + c]) * a;
                    }
                    acc[3] += a;
                }
                let alpha = acc[3];
                for value in &acc[..3] {
                    next.push(value.checked_div(alpha).map_or(0, |v| v.min(255) as u8));
                }
                next.push((alpha / 4) as u8);
            }
        }
        chain.extend_from_slice(&next);
        level = next;
        n = half;
        levels += 1;
    }
    (chain, levels)
}

#[derive(Debug, Default)]
pub struct ShapeTexturesPlugin;

impl Plugin for ShapeTexturesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShapeTextures>()
            .add_systems(Startup, load_color_sprites);
    }
}

/// Les couleurs sont des sprites du jeu d'origine (`sprites/colors/<couleur>.png`),
/// pas des formes rastérisées : on les charge une fois, et
/// [`ShapeTextures::get_or_render_color`] ne dessine un disque que si ce cache est vide.
fn load_color_sprites(assets: Res<AssetServer>, mut textures: ResMut<ShapeTextures>) {
    for color in ShapeColor::ALL {
        textures.colors.insert(
            color,
            assets.load(format!("sprites/colors/{}.png", color.js_name())),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_chain_halves_down_to_one_pixel() {
        // 4 × 4 : moitié gauche rouge opaque, moitié droite transparente.
        let mut base = Vec::new();
        for _ in 0..4 {
            for x in 0..4 {
                base.extend_from_slice(if x < 2 {
                    &[255, 0, 0, 255]
                } else {
                    &[0, 0, 0, 0]
                });
            }
        }
        let (chain, levels) = mip_chain(base, 4);
        assert_eq!(levels, 3);
        assert_eq!(chain.len(), (16 + 4 + 1) * 4);
        // Dernier niveau : rouge pur (pas assombri par le transparent), alpha moitié.
        assert_eq!(&chain[chain.len() - 4..], &[255, 0, 0, 127]);
    }
}
