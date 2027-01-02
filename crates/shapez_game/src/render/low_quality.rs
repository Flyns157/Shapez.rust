//! Réglage « Textures basse qualité » (`lowQualityTextures`).
//!
//! Le JS (`GameCore.draw`) choisit l'atlas des sprites de la carte selon le zoom :
//! échelle 0,75 de `res_raw` de près, 0,5 puis 0,25 en s'éloignant ; avec le réglage,
//! toujours 0,25. Le portage charge les PNG de `res_raw` en pleine taille : avec le
//! réglage, les sprites de la carte (bâtiments, plans, convoyeurs, câbles, couleurs) sont
//! donc dessinés avec une copie réduite au quart. Les formes ne sont pas concernées : le
//! JS les dessine à part, à une résolution qui ne dépend que du zoom.
//!
//! Les images chargées ne changent jamais : l'interface, les aperçus de plans et le
//! masque de la couche des câbles partagent les mêmes, et doivent rester nets. Seul le
//! matériau que Bevy crée pour chaque `Sprite` pointe vers la copie. C'est aussi ce qui
//! rend le réglage immédiat : Bevy ne refait pas un matériau quand son image change, il
//! garde l'ancienne texture à l'écran.

use std::collections::HashMap;

use bevy::{
    asset::{AssetEvent, AssetEventSystems},
    prelude::*,
    render::render_resource::{Extent3d, TextureFormat},
    sprite_render::SpriteMeshMaterial,
};

use crate::persistence::settings::Settings;

/// Facteur de réduction : atlas 0,25 au lieu des images pleine taille.
const FACTOR: u32 = 4;

/// Dossiers des sprites dessinés sur la carte, ceux des atlas du JS.
const MAP_SPRITE_DIRS: [&str; 5] = [
    "sprites/buildings",
    "sprites/blueprints",
    "sprites/belt",
    "sprites/wires",
    "sprites/colors",
];

/// Copies réduites des sprites de la carte, vides quand le réglage est coupé.
#[derive(Resource, Debug, Default)]
struct LowQualityCopies {
    active: bool,
    /// Copie de chaque image d'origine.
    copies: HashMap<AssetId<Image>, Handle<Image>>,
    /// Image d'origine de chaque copie.
    originals: HashMap<AssetId<Image>, AssetId<Image>>,
    /// Le réglage ou les copies ont changé : tous les matériaux sont à revoir.
    stale: bool,
}

impl LowQualityCopies {
    fn insert(&mut self, original: AssetId<Image>, copy: Handle<Image>) {
        self.originals.insert(copy.id(), original);
        if let Some(old) = self.copies.insert(original, copy) {
            self.originals.remove(&old.id());
        }
        self.stale = true;
    }

    fn remove(&mut self, original: AssetId<Image>) {
        if let Some(copy) = self.copies.remove(&original) {
            self.originals.remove(&copy.id());
        }
    }
}

#[derive(Debug, Default)]
pub struct LowQualityPlugin;

impl Plugin for LowQualityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LowQualityCopies>().add_systems(
            PostUpdate,
            (
                // Avant les événements : les copies partent au rendu dans la même image
                // que les matériaux qui les utilisent.
                update_copies.before(AssetEventSystems),
                // Après : les matériaux créés dans cette image sont connus.
                update_materials.after(AssetEventSystems),
            )
                .chain(),
        );
    }
}

fn is_map_sprite(assets: &AssetServer, id: AssetId<Image>) -> bool {
    assets.get_path(id).is_some_and(|path| {
        MAP_SPRITE_DIRS
            .iter()
            .any(|dir| path.path().starts_with(dir))
    })
}

/// Suit le réglage et les chargements : une copie par sprite de la carte chargé.
fn update_copies(
    settings: Res<Settings>,
    mut events: MessageReader<AssetEvent<Image>>,
    mut low: ResMut<LowQualityCopies>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut changed: Vec<AssetId<Image>> = Vec::new();
    if low.active != settings.low_quality_textures {
        low.active = settings.low_quality_textures;
        low.stale = true;
        events.clear();
        if low.active {
            changed.extend(images.ids());
        }
    }
    for event in events.read() {
        match *event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } if low.active => {
                changed.push(id);
            }
            AssetEvent::Removed { id } => low.remove(id),
            _ => {}
        }
    }
    for id in changed {
        if is_map_sprite(&assets, id)
            && let Some(copy) = images.get(id).and_then(reduced)
        {
            let copy = images.add(copy);
            low.insert(id, copy);
        }
    }
}

/// Fait pointer les matériaux des sprites vers les copies réduites, ou vers les images
/// d'origine quand le réglage est coupé.
fn update_materials(
    mut events: MessageReader<AssetEvent<SpriteMeshMaterial>>,
    mut low: ResMut<LowQualityCopies>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<SpriteMeshMaterial>>,
) {
    if low.stale {
        low.stale = false;
        events.clear();
        let wanted: Vec<_> = materials
            .iter()
            .filter_map(|(id, m)| Some((id, wanted_image(&low, &mut images, m)?)))
            .collect();
        for (id, image) in wanted {
            if let Some(mut material) = materials.get_mut(id) {
                show(&mut material, image, &images);
            }
        }
        if !low.active {
            // Les matériaux ne s'en servent plus.
            low.copies.clear();
            low.originals.clear();
        }
        return;
    }
    for event in events.read() {
        let AssetEvent::Added { id } = *event else {
            continue;
        };
        // Sans nouvel événement : le rendu n'a pas encore lu ce matériau.
        if low.active
            && let Some(material) = materials.get_mut_untracked(id)
            && let Some(image) = wanted_image(&low, &mut images, material)
        {
            show(material, image, &images);
        }
    }
}

/// Image que `material` devrait montrer, si ce n'est pas celle qu'il a.
fn wanted_image(
    low: &LowQualityCopies,
    images: &mut Assets<Image>,
    material: &SpriteMeshMaterial,
) -> Option<Handle<Image>> {
    let shown = material.image.id();
    if low.active {
        low.copies.get(&shown).cloned()
    } else {
        images.get_strong_handle(*low.originals.get(&shown)?)
    }
}

/// Remplace l'image du matériau. Sa découpe (`rect`), en pixels, suit la nouvelle taille :
/// les sous-couches de convoyeur n'en montrent qu'une moitié.
fn show(material: &mut SpriteMeshMaterial, image: Handle<Image>, images: &Assets<Image>) {
    if let Some(rect) = &mut material.rect
        && let Some(old) = images.get(&material.image)
        && let Some(new) = images.get(&image)
    {
        let scale = new.size_f32() / old.size_f32();
        *rect = Rect::from_corners(rect.min * scale, rect.max * scale);
    }
    material.image = image;
}

/// Copie de `image` réduite par [`FACTOR`] ; `None` si son format ne s'y prête pas.
fn reduced(image: &Image) -> Option<Image> {
    if image.texture_descriptor.mip_level_count != 1
        || !matches!(
            image.texture_descriptor.format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
    {
        return None;
    }
    let size = image.size();
    let (data, width, height) = downscale_rgba(image.data.as_ref()?, size.x, size.y, FACTOR);
    let mut copy = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        image.texture_descriptor.dimension,
        data,
        image.texture_descriptor.format,
        image.asset_usage,
    );
    copy.sampler = image.sampler.clone();
    Some(copy)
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
    use bevy::{asset::RenderAssetUsages, render::render_resource::TextureDimension};

    use super::*;

    const SIDE: u32 = 192;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<SpriteMeshMaterial>()
            .init_resource::<Settings>()
            .add_plugins(LowQualityPlugin);
        app
    }

    /// Image « chargée » depuis `path`, sans lire le disque.
    fn load(app: &mut App, path: &'static str) -> Handle<Image> {
        let handle: Handle<Image> = app.world().resource::<AssetServer>().load(path);
        let size = Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        };
        let image = Image::new_fill(
            size,
            TextureDimension::D2,
            &[10, 20, 30, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(handle.id(), image)
            .expect("poignée valide");
        handle
    }

    /// Matériau que Bevy crée pour un sprite.
    fn material(
        app: &mut App,
        image: &Handle<Image>,
        rect: Option<Rect>,
    ) -> Handle<SpriteMeshMaterial> {
        let sprite = Sprite {
            image: image.clone(),
            rect,
            ..default()
        };
        app.world_mut()
            .resource_mut::<Assets<SpriteMeshMaterial>>()
            .add(SpriteMeshMaterial::from_sprite(sprite))
    }

    fn set(app: &mut App, low_quality: bool) {
        app.world_mut()
            .resource_mut::<Settings>()
            .low_quality_textures = low_quality;
        app.update();
    }

    /// Côté de l'image montrée par un matériau, et sa découpe.
    fn shown(app: &App, material: &Handle<SpriteMeshMaterial>) -> (u32, Option<Rect>) {
        let materials = app.world().resource::<Assets<SpriteMeshMaterial>>();
        let material = materials.get(material).expect("matériau vivant");
        let images = app.world().resource::<Assets<Image>>();
        let image = images.get(&material.image).expect("image vivante");
        (image.width(), material.rect)
    }

    #[test]
    fn toggling_switches_sprites_already_on_screen_and_their_rect() {
        let mut app = app();
        let belt = load(&mut app, "sprites/belt/built/forward_0.png");
        let bottom = Rect::new(0.0, 96.0, 192.0, 192.0);
        let whole = material(&mut app, &belt, None);
        let half = material(&mut app, &belt, Some(bottom));
        app.update();

        for _ in 0..2 {
            set(&mut app, true);
            let small = Rect::new(0.0, 24.0, 48.0, 48.0);
            assert_eq!(shown(&app, &whole), (SIDE / FACTOR, None));
            assert_eq!(shown(&app, &half), (SIDE / FACTOR, Some(small)));

            set(&mut app, false);
            assert_eq!(shown(&app, &whole), (SIDE, None));
            assert_eq!(shown(&app, &half), (SIDE, Some(bottom)));
        }
    }

    #[test]
    fn sprites_created_or_loaded_later_are_low_quality_too() {
        let mut app = app();
        let cutter = load(&mut app, "sprites/buildings/cutter.png");
        set(&mut app, true);
        // Nouveau sprite d'une image connue : réduit dès sa première image.
        let first = material(&mut app, &cutter, None);
        app.update();
        assert_eq!(shown(&app, &first).0, SIDE / FACTOR);

        // Image chargée en cours de route.
        let ghost = load(&mut app, "sprites/blueprints/cutter.png");
        let second = material(&mut app, &ghost, None);
        app.update();
        app.update();
        assert_eq!(shown(&app, &second).0, SIDE / FACTOR);
    }

    #[test]
    fn shared_images_and_other_sprites_stay_sharp() {
        let mut app = app();
        // L'interface montre les couleurs par la même image que la carte.
        let red = load(&mut app, "sprites/colors/red.png");
        let arrow = load(&mut app, "sprites/misc/hub_direction_indicator.png");
        let other = material(&mut app, &arrow, None);
        set(&mut app, true);
        app.update();

        assert_eq!(shown(&app, &other).0, SIDE);
        let images = app.world().resource::<Assets<Image>>();
        assert_eq!(images.get(&red).expect("image vivante").width(), SIDE);
    }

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
