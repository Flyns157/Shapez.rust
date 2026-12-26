//! Lecture en boucle des images GIF du tutoriel, que Bevy n'anime pas. Les vues sont
//! décodées une à une dans une seule texture : les garder toutes prendrait jusqu'à
//! 160 Mo pour une seule animation.

use std::{
    io::{Cursor, Error, ErrorKind},
    sync::Arc,
};

use bevy::{
    asset::{AssetLoader, LoadContext, RenderAssetUsages, io::Reader},
    platform::cell::SyncCell,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod, Frame};

/// Durée minimale d'une vue, contre une durée nulle dans le fichier.
const MIN_DELAY: f32 = 0.02;
/// Retard au-delà duquel l'animation reprend au présent au lieu de tout rattraper.
const MAX_LAG: f32 = 0.25;

/// Fichier GIF, encore compressé.
#[derive(Asset, TypePath, Debug, Clone)]
pub struct GifFile(Arc<[u8]>);

#[derive(Debug, Default, TypePath)]
struct GifFileLoader;

impl AssetLoader for GifFileLoader {
    type Asset = GifFile;
    type Settings = ();
    type Error = Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        (): &(),
        _: &mut LoadContext<'_>,
    ) -> Result<GifFile, Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(GifFile(bytes.into()))
    }

    fn extensions(&self) -> &[&str] {
        &["gif"]
    }
}

/// Arrête les animations sur leur première vue (captures de `tools/visual-diff`).
#[derive(Resource, Debug, Default)]
pub struct FreezeGifs(pub bool);

pub(super) fn build(app: &mut App) {
    app.init_asset::<GifFile>()
        .init_asset_loader::<GifFileLoader>()
        .init_resource::<FreezeGifs>()
        .add_systems(Update, play.run_if(any_with_component::<GifPlayer>));
}

/// Joue un GIF dans l'[`ImageNode`] de la même entité, recadré au carré.
#[derive(Component, Debug)]
#[require(ImageNode)]
pub struct GifPlayer {
    file: Handle<GifFile>,
    playback: Playback,
}

impl GifPlayer {
    pub fn new(file: Handle<GifFile>) -> Self {
        Self {
            file,
            playback: Playback::Loading,
        }
    }
}

#[derive(Debug)]
enum Playback {
    /// Fichier en cours de lecture.
    Loading,
    Playing {
        animation: Box<Animation>,
        image: Handle<Image>,
        /// Temps restant avant la vue suivante, en secondes.
        remaining: f32,
    },
    /// Fichier illisible, ou absent.
    Failed,
}

fn play(
    time: Res<Time<Real>>,
    freeze: Res<FreezeGifs>,
    assets: Res<AssetServer>,
    files: Res<Assets<GifFile>>,
    mut images: ResMut<Assets<Image>>,
    mut players: Query<(&mut GifPlayer, &mut ImageNode)>,
) {
    for (mut player, mut node) in &mut players {
        let player = &mut *player;
        match &mut player.playback {
            Playback::Failed => {}
            Playback::Loading => {
                if let Some(file) = files.get(&player.file) {
                    player.playback = match Animation::start(file.0.clone()) {
                        Ok((animation, delay)) => {
                            let image = images.add(animation.image());
                            node.image = image.clone();
                            node.rect = Some(cover_square(animation.size.as_vec2()));
                            Playback::Playing {
                                animation: Box::new(animation),
                                image,
                                remaining: delay,
                            }
                        }
                        Err(e) => {
                            warn!("animation du tutoriel illisible : {e}");
                            Playback::Failed
                        }
                    };
                } else if assets.load_state(&player.file).is_failed() {
                    player.playback = Playback::Failed;
                }
            }
            Playback::Playing {
                animation,
                image,
                remaining,
            } => {
                if freeze.0 {
                    continue;
                }
                *remaining = (*remaining - time.delta_secs()).max(-MAX_LAG);
                if *remaining > 0.0 {
                    continue;
                }
                let mut advanced = Ok(());
                while advanced.is_ok() && *remaining <= 0.0 {
                    advanced = animation.advance().map(|delay| *remaining += delay);
                }
                if let Err(e) = advanced {
                    warn!("animation du tutoriel interrompue : {e}");
                    player.playback = Playback::Failed;
                } else if let Some(mut texture) = images.get_mut(&*image)
                    && let Some(data) = &mut texture.data
                {
                    data.copy_from_slice(&animation.canvas);
                }
            }
        }
    }
}

/// Plus grand carré centré (`background: center / cover` dans une case carrée).
fn cover_square(size: Vec2) -> Rect {
    Rect::from_center_size(size / 2.0, Vec2::splat(size.min_element()))
}

/// Décodeur et vue courante.
struct Animation {
    bytes: Arc<[u8]>,
    /// Un décodeur ne se partage pas entre fils, ce que Bevy demande d'un composant.
    decoder: SyncCell<Decoder<Cursor<Arc<[u8]>>>>,
    size: UVec2,
    /// Pixels RGBA de la vue courante.
    canvas: Vec<u8>,
    /// Zone à effacer avant la vue suivante (`DisposalMethod::Background`).
    clear: Option<URect>,
}

impl std::fmt::Debug for Animation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("Animation");
        debug.field("size", &self.size).finish_non_exhaustive()
    }
}

fn invalid(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::InvalidData, error.to_string())
}

fn open(bytes: Arc<[u8]>) -> Result<Decoder<Cursor<Arc<[u8]>>>, Error> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.read_info(Cursor::new(bytes)).map_err(invalid)
}

impl Animation {
    /// Première vue, et sa durée en secondes.
    fn start(bytes: Arc<[u8]>) -> Result<(Self, f32), Error> {
        let decoder = open(bytes.clone())?;
        let size = UVec2::new(decoder.width().into(), decoder.height().into());
        let mut animation = Self {
            bytes,
            decoder: SyncCell::new(decoder),
            size,
            canvas: vec![0; 4 * size.element_product() as usize],
            clear: None,
        };
        let delay = animation
            .next_frame()?
            .ok_or_else(|| invalid("aucune vue"))?;
        Ok((animation, delay))
    }

    /// Passe à la vue suivante, ou à la première après la dernière ; renvoie sa durée.
    fn advance(&mut self) -> Result<f32, Error> {
        if let Some(delay) = self.next_frame()? {
            return Ok(delay);
        }
        self.decoder = SyncCell::new(open(self.bytes.clone())?);
        self.canvas.fill(0);
        self.clear = None;
        self.next_frame()?.ok_or_else(|| invalid("aucune vue"))
    }

    fn next_frame(&mut self) -> Result<Option<f32>, Error> {
        if let Some(area) = self.clear.take() {
            for y in area.min.y..area.max.y {
                let start = 4 * (y * self.size.x + area.min.x) as usize;
                self.canvas[start..start + 4 * area.width() as usize].fill(0);
            }
        }
        let Some(frame) = self.decoder.get().read_next_frame().map_err(invalid)? else {
            return Ok(None);
        };
        self.clear = draw(frame, self.size, &mut self.canvas);
        Ok(Some((f32::from(frame.delay) / 100.0).max(MIN_DELAY)))
    }

    fn image(&self) -> Image {
        Image::new(
            Extent3d {
                width: self.size.x,
                height: self.size.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.canvas.clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }
}

/// Dessine une vue, qui ne couvre souvent que la partie modifiée, sur la précédente.
/// Renvoie la zone à effacer avant la suivante.
fn draw(frame: &Frame<'_>, size: UVec2, canvas: &mut [u8]) -> Option<URect> {
    let origin = UVec2::new(frame.left.into(), frame.top.into());
    let end = (origin + UVec2::new(frame.width.into(), frame.height.into())).min(size);
    let area = URect::from_corners(origin.min(size), end);
    for y in area.min.y..area.max.y {
        for x in area.min.x..area.max.x {
            let from = 4 * ((y - origin.y) * u32::from(frame.width) + x - origin.x) as usize;
            let pixel = &frame.buffer[from..from + 4];
            // Un pixel transparent laisse voir la vue précédente.
            if pixel[3] > 0 {
                let to = 4 * (y * size.x + x) as usize;
                canvas[to..to + 4].copy_from_slice(pixel);
            }
        }
    }
    (frame.dispose == DisposalMethod::Background).then_some(area)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    /// GIF de 2 × 1 : tout rouge pendant 0,1 s, puis bleu à droite pendant 0,3 s.
    fn two_frames() -> Arc<[u8]> {
        let mut bytes = Vec::new();
        let mut encoder = gif::Encoder::new(&mut bytes, 2, 1, &[]).unwrap();
        let mut first = Frame::from_rgba(2, 1, &mut [RED, RED].concat());
        first.delay = 10;
        encoder.write_frame(&first).unwrap();
        let mut second = Frame::from_rgba(1, 1, &mut BLUE.to_vec());
        (second.left, second.delay) = (1, 30);
        encoder.write_frame(&second).unwrap();
        drop(encoder);
        bytes.into()
    }

    #[test]
    fn frames_are_drawn_over_the_previous_one_and_loop() {
        let (mut animation, delay) = Animation::start(two_frames()).unwrap();
        assert_eq!(animation.canvas, [RED, RED].concat());
        assert!((delay - 0.1).abs() < 1e-6);
        assert!((animation.advance().unwrap() - 0.3).abs() < 1e-6);
        assert_eq!(animation.canvas, [RED, BLUE].concat());
        animation.advance().unwrap();
        assert_eq!(animation.canvas, [RED, RED].concat());
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(Animation::start(Arc::from(&b"GIF89a"[..])).is_err());
    }

    #[test]
    fn a_wide_image_is_cropped_on_both_sides() {
        let rect = cover_square(Vec2::new(400.0, 353.0));
        assert_eq!(rect, Rect::new(23.5, 0.0, 376.5, 353.0));
    }

    #[test]
    #[ignore = "nécessite cargo xtask import-assets"]
    fn every_step_has_a_readable_animation() {
        use super::super::steps::TutorialStep as S;
        for step in [
            S::Extractor,
            S::Conveyor,
            S::Expand,
            S::PlaceCutter,
            S::PlaceTrash,
            S::MoreCutters,
            S::Rectangles,
            S::PlaceQuadPainter,
            S::SwitchToWires,
            S::PlaceButton,
            S::PressButton,
        ] {
            let path = crate::asset_dir().join(super::super::animation_path(step));
            let bytes = std::fs::read(&path).unwrap();
            let (mut animation, _) = Animation::start(bytes.into()).unwrap();
            for _ in 0..10 {
                animation.advance().unwrap();
            }
        }
    }
}
