//! Réglage « Textures basse qualité » (`lowQualityTextures`).
//!
//! Le JS (`GameCore.draw`) choisit l'atlas des sprites de la carte selon le zoom :
//! échelle 0,75 de `res_raw` de près, 0,5 puis 0,25 en s'éloignant ; avec le réglage,
//! toujours 0,25. Le portage charge les PNG de `res_raw` en pleine taille : avec le
//! réglage, les sprites de la carte (bâtiments, convoyeurs, câbles, couleurs) sont donc
//! réduits au quart dès leur chargement. Les formes ne sont pas concernées : le JS les
//! dessine à part, à une résolution qui ne dépend que du zoom. Les sprites gardent leur
//! taille à l'écran (`custom_size`), seule leur finesse change.
//!
//! Le réglage s'applique en direct : l'activer réduit les sprites déjà chargés, le
//! désactiver les recharge depuis le disque.

use std::collections::HashMap;

use bevy::{
    asset::AssetEvent,
    prelude::*,
    render::render_resource::{Extent3d, TextureFormat},
};

use crate::persistence::settings::Settings;

/// Facteur de réduction : atlas 0,25 au lieu des images pleine taille.
const FACTOR: u32 = 4;

/// Dossiers des sprites dessinés sur la carte, ceux des atlas du JS.
const MAP_SPRITE_DIRS: [&str; 4] = [
    "sprites/buildings",
    "sprites/belt",
    "sprites/wires",
    "sprites/colors",
];

/// Sprites réduits, avec leur taille après réduction : un événement sur une image de
/// cette taille vient de la réduction elle-même et ne la relance pas.
#[derive(Resource, Debug, Default)]
struct Reduced {
    active: bool,
    sizes: HashMap<AssetId<Image>, UVec2>,
}

#[derive(Debug, Default)]
pub struct LowQualityPlugin;

impl Plugin for LowQualityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reduced>()
            .add_systems(PostUpdate, (toggle, reduce_loaded).chain());
    }
}

fn is_map_sprite(assets: &AssetServer, id: AssetId<Image>) -> bool {
    assets.get_path(id).is_some_and(|path| {
        MAP_SPRITE_DIRS
            .iter()
            .any(|dir| path.path().starts_with(dir))
    })
}

/// Suit le réglage : réduit tout ce qui est déjà chargé, ou recharge les originaux.
fn toggle(
    settings: Res<Settings>,
    mut reduced: ResMut<Reduced>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    if reduced.active == settings.low_quality_textures {
        return;
    }
    reduced.active = settings.low_quality_textures;
    if reduced.active {
        let ids: Vec<_> = images
            .ids()
            .filter(|&id| is_map_sprite(&assets, id))
            .collect();
        for id in ids {
            reduce(&mut reduced, &mut images, id);
        }
    } else {
        for (id, _) in reduced.sizes.drain() {
            if let Some(path) = assets.get_path(id) {
                assets.reload(path.into_owned());
            }
        }
    }
}

/// Réduit chaque sprite de la carte qui vient d'être chargé (ou rechargé).
fn reduce_loaded(
    mut events: MessageReader<AssetEvent<Image>>,
    mut reduced: ResMut<Reduced>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in events.read() {
        if !reduced.active {
            continue;
        }
        let (AssetEvent::Added { id }
        | AssetEvent::Modified { id }
        | AssetEvent::LoadedWithDependencies { id }) = *event
        else {
            continue;
        };
        if is_map_sprite(&assets, id) {
            reduce(&mut reduced, &mut images, id);
        }
    }
}

fn reduce(reduced: &mut Reduced, images: &mut Assets<Image>, id: AssetId<Image>) {
    let Some(image) = images.get(id) else {
        return;
    };
    let size = image.size();
    if reduced.sizes.get(&id) == Some(&size)
        || image.texture_descriptor.mip_level_count != 1
        || !matches!(
            image.texture_descriptor.format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
        || image.data.is_none()
    {
        return;
    }
    let Some(mut image) = images.get_mut(id) else {
        return;
    };
    let Some(data) = image.data.take() else {
        return;
    };
    let (small, w, h) = downscale_rgba(&data, size.x, size.y, FACTOR);
    image.data = Some(small);
    image.texture_descriptor.size = Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    reduced.sizes.insert(id, UVec2::new(w, h));
}

/// Réduit une image RGBA d'un facteur entier, en moyennant chaque bloc en alpha
/// prémultiplié (les bords transparents ne noircissent pas les contours). Les blocs
/// du bord droit et du bas sont partiels si la taille n'est pas un multiple du facteur.
fn downscale_rgba(data: &[u8], width: u32, height: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for by in 0..h {
        for bx in 0..w {
            let mut acc = [0u32; 4];
            let mut count = 0;
            for y in by * factor..((by + 1) * factor).min(height) {
                for x in bx * factor..((bx + 1) * factor).min(width) {
                    let i = ((y * width + x) * 4) as usize;
                    let a = u32::from(data[i + 3]);
                    for c in 0..3 {
                        acc[c] += u32::from(data[i + c]) * a;
                    }
                    acc[3] += a;
                    count += 1;
                }
            }
            let alpha = acc[3];
            for value in &acc[..3] {
                out.push(value.checked_div(alpha).map_or(0, |v| v.min(255) as u8));
            }
            out.push((alpha / count) as u8);
        }
    }
    (out, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downscale_averages_blocks_without_darkening_edges() {
        // 8 × 4 : moitié gauche rouge opaque, moitié droite transparente noire.
        let mut data = Vec::new();
        for _ in 0..4 {
            for x in 0..8 {
                data.extend_from_slice(if x < 4 { &[255, 0, 0, 255] } else { &[0; 4] });
            }
        }
        let (out, w, h) = downscale_rgba(&data, 8, 4, 4);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [255, 0, 0, 255, 0, 0, 0, 0]);

        // Bloc à moitié couvert : couleur intacte, alpha moitié.
        let (out, ..) = downscale_rgba(&data[..], 8, 4, 8);
        assert_eq!(out, [255, 0, 0, 127]);
    }

    #[test]
    fn downscale_handles_sizes_not_multiple_of_the_factor() {
        let data = [10u8, 20, 30, 255].repeat(5 * 3);
        let (out, w, h) = downscale_rgba(&data, 5, 3, 4);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [10, 20, 30, 255].repeat(2));
    }
}
