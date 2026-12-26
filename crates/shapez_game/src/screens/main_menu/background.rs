//! Fond du menu : la vidéo et l'accord de la vignette avec elle.
//!
//! La vidéo (`.fullscreenBackgroundVideo`) : une usine floutée qui tourne en boucle.
//!
//! Bevy ne lit pas les vidéos. `branding/menu_background.sh` a donc rangé les vues de
//! `res/bg_render.webm`, déjà floutées et réduites, dans une seule image JPEG.

use std::time::Duration;

use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    ui::widget::NodeImageMode,
};

use crate::{AppState, hud::tutorial::FreezeGifs, render::vignette::CoverImage};

/// Vues de la vidéo, côte à côte.
const SHEET: &[u8] = include_bytes!("../../../media/menu-background.jpg");
/// Taille d'une vue dans [`SHEET`].
const FRAME: UVec2 = UVec2::new(152, 96);
const COLUMNS: u32 = 12;
const FRAMES: u32 = 137;
/// Vues par seconde : 30, ralenties comme l'original (`playbackRate = 0.9`).
const FPS: f32 = 30.0 * 0.9;
/// Proportions de la vidéo d'origine (1508 × 940).
const ASPECT: f32 = 1508.0 / 940.0;
/// Opacité de la vidéo sur le fond du menu.
const OPACITY: f32 = 0.4;

pub(super) fn build(app: &mut App) {
    app.init_resource::<BlendedSheet>().add_systems(
        Update,
        (play, blend_like_browser).run_if(in_state(AppState::MainMenu)),
    );
}

/// [`SHEET`] mélangée à la couleur de fond indiquée, gardée d'un menu à l'autre.
#[derive(Resource, Debug, Default)]
struct BlendedSheet(Option<(Color, Handle<Image>)>);

/// Vidéo affichée, commencée à cet instant.
#[derive(Component, Debug)]
struct Playing(Duration);

/// Ce qu'il faut pour afficher la vidéo.
#[derive(SystemParam)]
pub(super) struct BackgroundVideo<'w> {
    sheet: ResMut<'w, BlendedSheet>,
    images: ResMut<'w, Assets<Image>>,
    time: Res<'w, Time<Real>>,
}

impl BackgroundVideo<'_> {
    /// Affiche la vidéo depuis le début, sur le fond `background`.
    pub(super) fn spawn(&mut self, commands: &mut Commands, root: Entity, background: Color) {
        let Some(sheet) = self.sheet_on(background) else {
            return;
        };
        commands.spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                overflow: Overflow::clip(),
                ..default()
            },
            ChildOf(root),
            children![(
                Playing(self.time.elapsed()),
                ImageNode::new(sheet)
                    .with_rect(frame_rect(0))
                    .with_mode(NodeImageMode::Stretch),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                CoverImage(ASPECT),
            )],
        ));
    }

    fn sheet_on(&mut self, background: Color) -> Option<Handle<Image>> {
        if let Some((color, handle)) = &self.sheet.0
            && *color == background
        {
            return Some(handle.clone());
        }
        let mut image = decode_sheet()
            .inspect_err(|e| error!("vidéo de fond du menu illisible : {e}"))
            .ok()?;
        blend(image.data.as_mut()?, background);
        let handle = self.images.add(image);
        self.sheet.0 = Some((background, handle.clone()));
        Some(handle)
    }
}

fn decode_sheet() -> Result<Image, bevy::image::TextureError> {
    Image::from_buffer(
        SHEET,
        ImageType::Extension("jpg"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Pose les pixels RVBA sur `background` avec l'opacité [`OPACITY`]. Le mélange se fait
/// ici, en sRGB comme dans un navigateur : celui de Bevy, linéaire, serait plus clair.
fn blend(pixels: &mut [u8], background: Color) {
    let background = background.to_srgba().to_u8_array_no_alpha();
    for pixel in pixels.chunks_exact_mut(4) {
        for (value, under) in pixel.iter_mut().zip(background) {
            let mixed = f32::from(*value) * OPACITY + f32::from(under) * (1.0 - OPACITY);
            *value = mixed.round() as u8;
        }
    }
}

/// Vue à afficher `elapsed` après le début de la vidéo.
fn frame_at(elapsed: Duration) -> u32 {
    (elapsed.as_secs_f32() * FPS) as u32 % FRAMES
}

/// Place d'une vue dans [`SHEET`], sans le demi-pixel de bord que le lissage mêlerait à
/// la vue voisine.
fn frame_rect(frame: u32) -> Rect {
    let corner = UVec2::new(frame % COLUMNS, frame / COLUMNS) * FRAME;
    Rect::from_corners(corner.as_vec2(), (corner + FRAME).as_vec2()).inflate(-0.5)
}

fn play(
    time: Res<Time<Real>>,
    freeze: Option<Res<FreezeGifs>>,
    mut videos: Query<(&Playing, &mut ImageNode)>,
) {
    // Les captures de comparaison montrent la première vue, comme pour les GIF.
    if freeze.is_some_and(|f| f.0) {
        return;
    }
    for (Playing(start), mut image) in &mut videos {
        let rect = Some(frame_rect(frame_at(time.elapsed().saturating_sub(*start))));
        if image.rect != rect {
            image.rect = rect;
        }
    }
}

/// Image translucide posée sur un fond à peu près de cette couleur, à mélanger comme un
/// navigateur : en sRGB, et non en linéaire comme Bevy, qui l'éclaircirait.
#[derive(Component, Debug)]
pub(super) struct BrowserBlend(pub(super) Color);

/// Remplace l'image, une fois chargée, par une copie aux pixels corrigés.
fn blend_like_browser(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<(Entity, &BrowserBlend, &mut ImageNode)>,
) {
    for (entity, BrowserBlend(background), mut node) in &mut nodes {
        let Some(mut image) = images.get(&node.image).cloned() else {
            continue;
        };
        if let Some(pixels) = image.data.as_mut() {
            let background = background.to_srgba().to_u8_array_no_alpha();
            for pixel in pixels.chunks_exact_mut(4) {
                let over = [pixel[0], pixel[1], pixel[2], pixel[3]];
                pixel.copy_from_slice(&linear_blend(over, background));
            }
        }
        node.image = images.add(image);
        commands.entity(entity).remove::<BrowserBlend>();
    }
}

/// Pixel qui, mélangé en linéaire à `under`, donne le même résultat que `over` en sRGB.
fn linear_blend(over: [u8; 4], under: [u8; 3]) -> [u8; 4] {
    let alpha = f32::from(over[3]) / 255.0;
    // Lumière du fond, puis du mélange voulu, pour chaque couleur.
    let light: [(f32, f32); 3] = std::array::from_fn(|i| {
        let (over, under) = (f32::from(over[i]) / 255.0, f32::from(under[i]) / 255.0);
        let mixed = over * alpha + under * (1.0 - alpha);
        (Srgba::gamma_function(under), Srgba::gamma_function(mixed))
    });
    // La plus petite opacité qui permet d'atteindre les trois couleurs.
    let alpha = light
        .iter()
        .map(|&(under, mixed)| {
            if mixed <= under {
                (under - mixed) / under.max(f32::EPSILON)
            } else {
                (mixed - under) / (1.0 - under)
            }
        })
        .fold(0.0, f32::max);
    if alpha == 0.0 {
        return [over[0], over[1], over[2], 0];
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = light.map(|(under, mixed)| {
        byte(Srgba::gamma_function_inverse(
            ((mixed - under * (1.0 - alpha)) / alpha).clamp(0.0, 1.0),
        ))
    });
    [r, g, b, byte(alpha)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_loops_at_the_original_speed() {
        assert_eq!(frame_at(Duration::ZERO), 0);
        assert_eq!(frame_at(Duration::from_secs(1)), 27);
        // 4,57 s de vidéo durent 5,07 s à 90 % de la vitesse.
        assert_eq!(frame_at(Duration::from_millis(5050)), FRAMES - 1);
        assert_eq!(frame_at(Duration::from_millis(5080)), 0);
    }

    #[test]
    fn every_frame_is_in_the_sheet() {
        let sheet = decode_sheet().unwrap();
        let size = sheet.size();
        assert_eq!(size.x, COLUMNS * FRAME.x);
        let data = sheet.data.as_ref().unwrap();
        for frame in 0..FRAMES {
            let rect = frame_rect(frame);
            assert!(rect.max.x < size.x as f32 && rect.max.y < size.y as f32);
            // La fin de l'image, sans vue, est noire.
            let center = rect.center().as_uvec2();
            assert!(data[((center.y * size.x + center.x) * 4) as usize] > 40);
        }
        assert_eq!(frame_rect(COLUMNS + 1).min, Vec2::new(152.5, 96.5));
    }

    #[test]
    fn blend_matches_css_opacity() {
        let mut pixels = [255, 0, 100, 255];
        blend(&mut pixels, Color::srgb_u8(0xbb, 0xc2, 0xcf));
        assert_eq!(pixels, [214, 116, 164, 255]);
    }

    #[test]
    fn linear_blend_matches_the_srgb_mix() {
        assert_eq!(linear_blend([9, 9, 9, 0], [200; 3])[3], 0);
        assert_eq!(linear_blend([0, 0, 0, 255], [200; 3]), [0, 0, 0, 255]);
        let under = [0xbb, 0xc2, 0xcf];
        for over in [[20, 40, 60, 90], [47, 52, 61, 200], [255, 230, 240, 60]] {
            let pixel = linear_blend(over, under);
            let alpha = f32::from(pixel[3]) / 255.0;
            let light = |v: u8| Srgba::gamma_function(f32::from(v) / 255.0);
            for i in 0..3 {
                let got = light(pixel[i]) * alpha + light(under[i]) * (1.0 - alpha);
                let got = Srgba::gamma_function_inverse(got) * 255.0;
                let a = f32::from(over[3]) / 255.0;
                let wanted = f32::from(over[i]) * a + f32::from(under[i]) * (1.0 - a);
                assert!((got - wanted).abs() < 1.5, "{got} au lieu de {wanted}");
            }
        }
    }
}
