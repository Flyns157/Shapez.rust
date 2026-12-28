//! Export de toute la base en image (port de `hud/parts/screenshot_exporter.js`, touche
//! F3 par défaut) : après l'avertissement du JS, l'image est enregistrée en PNG dans le
//! dossier des captures et copiée dans le presse-papiers (pas sur le web, où elle est
//! seulement téléchargée).
//!
//! Le JS dessine `map.drawBackground` puis `map.drawForeground` : ressources, convoyeurs,
//! bâtiments et ce qu'ils affichent, mais ni les items des convoyeurs, ni la couche des
//! câbles, ni l'interface ; la grille, trop fine à cette échelle, n'y apparaît pas. Ici,
//! une seconde caméra ne voit que les entités qui portent [`map_layers`].
//!
//! Deux défauts de l'original ne sont pas repris : le hub manque à son image
//! (`HubSystem.draw` n'est pas appelé), ainsi que les bâtiments à l'écran quand on exporte
//! hors de la vue d'ensemble (`drawnUids` les croit déjà dessinés).
//!
//! La base est rendue morceau par morceau, [`SUPERSAMPLING`] fois plus grande, puis
//! réduite : la taille de l'image ne dépend pas de celle des textures de la carte
//! graphique, et la réduction est lissée comme celle du canvas. Le temps du jeu s'arrête
//! pendant le rendu, pour que les morceaux montrent le même instant.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;

use bevy::{
    camera::{ImageRenderTarget, RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    ui_widgets::Activate,
};
use shapez_core::TilePos;
use shapez_sim::map::{CHUNK_SIZE, ChunkPos};

use crate::{
    AppState,
    i18n::{t, tf},
    input::camera::TILE_SIZE,
    input::editing_ui::Editor,
    input::keybindings::{Action, just_pressed},
    persistence::settings::Settings,
    sim::Sim,
    state::PausesGame,
    theme::active,
    ui_kit::{
        ButtonStyle, DialogButtons, DialogSpec, InGameDialog, UiPalette, game_input_allowed,
        spawn_confirm_dialog,
    },
};

/// Taille d'un chunk dans l'image tant que la base est petite (`chunkSizePixels`).
const CHUNK_PIXELS: u32 = 128;
/// Au-delà de 128 chunks de côté, le JS réduit les chunks pour garder l'image à
/// 128 × 128 chunks de 128 pixels.
const FULL_SIZE_CHUNKS: u32 = 128;
/// Pixels rendus par pixel de l'image, sur chaque axe.
const SUPERSAMPLING: u32 = 4;
/// Côté maximal du rendu d'un morceau, sous la limite garantie par wgpu (8192).
const MAX_RENDER_SIDE: u32 = 4096;
/// Images affichées avant la première capture, le temps que les chunks de la zone
/// apparaissent et que leurs textures arrivent sur la carte graphique.
const WARMUP_FRAMES: u8 = 3;
/// Images d'attente au plus pour les sprites encore en chargement.
const MAX_LOADING_FRAMES: u16 = 600;
/// Couche de rendu de l'export.
const EXPORT_LAYER: usize = 1;

/// Couches de rendu de ce qui figure dans l'export : l'écran et l'image. Tout le reste de
/// la partie n'est que sur la couche par défaut, donc absent de l'image.
pub fn map_layers() -> RenderLayers {
    RenderLayers::from_layers(&[0, EXPORT_LAYER])
}

/// Zone exportée, en chunks : `min` inclus, `max` exclu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportArea {
    pub min: ChunkPos,
    pub max: ChunkPos,
    /// Côté d'un chunk dans l'image, en pixels.
    pub chunk_pixels: u32,
}

impl ExportArea {
    /// `doExport` : la boîte des bâtiments, toujours avec l'origine, arrondie aux chunks.
    pub fn around(bounds: impl IntoIterator<Item = (TilePos, (i32, i32))>) -> Self {
        let (mut min, mut max) = ((0, 0), (0, 0));
        for (origin, (w, h)) in bounds {
            min = (min.0.min(origin.x), min.1.min(origin.y));
            max = (max.0.max(origin.x + w), max.1.max(origin.y + h));
        }
        let min = ChunkPos::new(min.0.div_euclid(CHUNK_SIZE), min.1.div_euclid(CHUNK_SIZE));
        let ceil = |v: i32| -(-v).div_euclid(CHUNK_SIZE);
        // Au moins un chunk, pour ne jamais demander une image vide.
        let max = ChunkPos::new(ceil(max.0).max(min.x + 1), ceil(max.1).max(min.y + 1));
        let side = (max.x - min.x).max(max.y - min.y) as u32;
        let mut chunk_pixels = CHUNK_PIXELS;
        if side > FULL_SIZE_CHUNKS {
            chunk_pixels = (CHUNK_PIXELS * FULL_SIZE_CHUNKS / side).max(1);
        }
        Self {
            min,
            max,
            chunk_pixels,
        }
    }

    /// Taille en chunks.
    fn chunks(&self) -> UVec2 {
        UVec2::new(
            (self.max.x - self.min.x) as u32,
            (self.max.y - self.min.y) as u32,
        )
    }

    /// Taille de l'image en pixels.
    pub fn size(&self) -> UVec2 {
        self.chunks() * self.chunk_pixels
    }

    /// Vrai si le chunk est dans la zone.
    pub fn contains(&self, chunk: ChunkPos) -> bool {
        (self.min.x..self.max.x).contains(&chunk.x) && (self.min.y..self.max.y).contains(&chunk.y)
    }

    /// Pixels de l'image par unité monde (`chunkScale`).
    pub fn zoom(&self) -> f32 {
        self.chunk_pixels as f32 / (CHUNK_SIZE as f32 * TILE_SIZE)
    }

    /// Point du monde Bevy (Y vers le haut) sous le pixel `pixel` de l'image.
    fn world_at(&self, pixel: Vec2) -> Vec2 {
        let chunk = CHUNK_SIZE as f32 * TILE_SIZE;
        let corner = Vec2::new(self.min.x as f32, -self.min.y as f32) * chunk;
        corner + Vec2::new(pixel.x, -pixel.y) / self.zoom()
    }

    /// Taille d'un morceau dans l'image, en pixels : un nombre entier de chunks, sans
    /// dépasser [`MAX_RENDER_SIDE`] une fois rendu en [`SUPERSAMPLING`].
    fn piece_size(&self) -> UVec2 {
        let most = MAX_RENDER_SIDE / (self.chunk_pixels * SUPERSAMPLING);
        self.chunks().min(UVec2::splat(most)) * self.chunk_pixels
    }

    /// Coins haut-gauche des morceaux qui couvrent l'image, en pixels. Ceux du bord droit
    /// et du bas peuvent en dépasser.
    fn pieces(&self) -> Vec<UVec2> {
        let (size, piece) = (self.size(), self.piece_size());
        (0..size.y.div_ceil(piece.y))
            .flat_map(|y| (0..size.x.div_ceil(piece.x)).map(move |x| UVec2::new(x, y) * piece))
            .collect()
    }
}

/// Image en cours d'assemblage, en RGBA.
#[derive(Debug)]
struct Canvas {
    size: UVec2,
    data: Vec<u8>,
}

impl Canvas {
    fn new(size: UVec2) -> Self {
        Self {
            size,
            data: vec![0xff; size.x as usize * size.y as usize * 4],
        }
    }

    /// Pose en `at` un morceau rendu `factor` fois trop grand, large de `width` pixels :
    /// chaque pixel est la moyenne d'un bloc. Ce qui dépasse de l'image est ignoré, et
    /// l'image reste opaque.
    fn paste(&mut self, at: UVec2, piece: &[u8], width: u32, factor: u32) {
        let row_bytes = width as usize * 4;
        let height = (piece.len() / row_bytes) as u32;
        let covered = (UVec2::new(width, height) / factor).min(self.size.saturating_sub(at));
        let count = factor * factor;
        for y in 0..covered.y {
            for x in 0..covered.x {
                let mut sum = [0u32; 3];
                for row in 0..factor {
                    let start = (y * factor + row) as usize * row_bytes + (x * factor) as usize * 4;
                    for pixel in piece[start..start + factor as usize * 4].chunks_exact(4) {
                        for (total, &value) in sum.iter_mut().zip(pixel) {
                            *total += u32::from(value);
                        }
                    }
                }
                let to = ((at.y + y) as usize * self.size.x as usize + (at.x + x) as usize) * 4;
                for (out, total) in self.data[to..to + 3].iter_mut().zip(sum) {
                    *out = ((total + count / 2) / count) as u8;
                }
            }
        }
    }

    fn into_image(self) -> Image {
        // Mêmes format et organisation que les captures de Bevy.
        let mut image = Image::new_target_texture(
            self.size.x,
            self.size.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        );
        image.data = Some(self.data);
        image
    }
}

/// Export en cours : la carte garde les chunks de la zone et reste en vue normale.
#[derive(Resource, Debug)]
pub struct Exporting {
    pub area: ExportArea,
    camera: Entity,
    target: Handle<Image>,
    canvas: Canvas,
    /// Morceaux à rendre, le prochain à la fin.
    pieces: Vec<UVec2>,
    /// Capture demandée, et la place de son morceau dans l'image.
    pending: Option<(Entity, UVec2)>,
    /// Images encore à attendre avant la première capture.
    warmup: u8,
    /// Images passées à attendre des sprites.
    loading: u16,
}

/// Image terminée, en cours d'écriture : `Err` porte la cause d'un échec.
#[derive(Resource, Debug)]
struct Saving {
    path: PathBuf,
    /// L'image est dans le presse-papiers.
    copied: bool,
    task: Task<Result<(), String>>,
}

/// Dossier des captures : `SHAPEZ_SCREENSHOT_DIR`, sinon `screenshots` dans le dossier
/// de données de la plateforme (à côté des sauvegardes).
pub fn screenshot_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SHAPEZ_SCREENSHOT_DIR") {
        return PathBuf::from(dir);
    }
    directories::ProjectDirs::from("", "", "shapez-rs")
        .map(|dirs| dirs.data_dir().join("screenshots"))
        .unwrap_or_else(|| PathBuf::from("screenshots"))
}

/// Nom du fichier : `base-<secondes depuis 1970>.png`, le JS proposait `base.png`.
fn file_name() -> String {
    let secs = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("base-{secs}.png")
}

#[derive(Debug, Default)]
pub struct ScreenshotPlugin;

impl Plugin for ScreenshotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnExit(AppState::InGame), cancel_export)
            .add_systems(
                Update,
                (
                    ask_export.run_if(game_input_allowed),
                    render_pieces,
                    finish_export,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            )
            // Hors de la partie aussi : l'écriture continue si le joueur la quitte.
            .add_systems(Update, announce_saved)
            .add_observer(on_confirm);
    }
}

/// Bouton OK de l'avertissement.
#[derive(Component, Debug)]
struct ConfirmExport;

/// `startExport` : l'avertissement du JS, Annuler en vert et OK en rouge.
fn ask_export(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    exporting: Option<Res<Exporting>>,
    saving: Option<Res<Saving>>,
    ui: UiPalette,
) {
    if !just_pressed(&keys, Action::ExportScreenshot) || exporting.is_some() || saving.is_some() {
        return;
    }
    let parts = spawn_confirm_dialog(
        &mut commands,
        ui.get(),
        DialogSpec::new(t("dialogs.exportScreenshotWarning.title"))
            .text(t("dialogs.exportScreenshotWarning.desc")),
        ((), t("dialogs.buttons.cancel")),
        (ConfirmExport, t("dialogs.buttons.ok"), ButtonStyle::Red),
    );
    commands.entity(parts.root).insert(InGameDialog);
}

/// `doExport` : prépare la caméra de l'export ; [`render_pieces`] fait la suite.
fn on_confirm(
    activate: On<Activate>,
    buttons: Query<&ChildOf, With<ConfirmExport>>,
    dialogs: Query<&DialogButtons>,
    // L'observateur voit tous les boutons, y compris hors de la partie.
    sim: Option<Res<Sim>>,
    settings: Res<Settings>,
    mut images: ResMut<Assets<Image>>,
    mut editor: ResMut<Editor>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: Commands,
) {
    let (Ok(&ChildOf(row)), Some(sim)) = (buttons.get(activate.event_target()), sim) else {
        return;
    };
    if let Ok(row) = dialogs.get(row) {
        commands.entity(row.dialog).try_despawn();
    }
    // Le clic sur OK ne doit pas poser un bâtiment dans la même image.
    mouse.clear_just_pressed(MouseButton::Left);

    let area = ExportArea::around(sim.buildings.iter().map(|(_, b)| b.bounds()));
    let size = area.size();
    info!("export de la base : {} x {} pixels", size.x, size.y);
    let theme = active(&settings);
    let target_size = area.piece_size() * SUPERSAMPLING;
    let target = images.add(Image::new_target_texture(
        target_size.x,
        target_size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                // Avant la caméra de jeu, qui n'a pas besoin de cette image.
                order: -1,
                clear_color: ClearColorConfig::Custom(theme.background),
                ..default()
            },
            // Les bords sont déjà lissés par la réduction.
            Msaa::Off,
            RenderTarget::Image(ImageRenderTarget::from(target.clone())),
            Projection::Orthographic(OrthographicProjection {
                scale: 1.0 / (area.zoom() * SUPERSAMPLING as f32),
                ..OrthographicProjection::default_2d()
            }),
            RenderLayers::layer(EXPORT_LAYER),
            PausesGame,
        ))
        .id();
    editor.say(t("port.notify.screenshotStarted"));
    let mut pieces = area.pieces();
    pieces.reverse();
    commands.insert_resource(Exporting {
        area,
        camera,
        target,
        canvas: Canvas::new(size),
        pieces,
        pending: None,
        warmup: WARMUP_FRAMES,
        loading: 0,
    });
}

/// Demande la capture du morceau suivant dès que le précédent est arrivé.
fn render_pieces(
    mut commands: Commands,
    exporting: Option<ResMut<Exporting>>,
    sprites: Query<(&Sprite, &RenderLayers)>,
    assets: Res<AssetServer>,
    mut cameras: Query<&mut Transform, With<Camera2d>>,
) {
    let Some(mut exporting) = exporting else {
        return;
    };
    if exporting.pending.is_some() {
        return;
    }
    if exporting.warmup > 0 {
        let export = RenderLayers::layer(EXPORT_LAYER);
        let loading = sprites.iter().any(|(sprite, layers)| {
            layers.intersects(&export)
                && assets
                    .get_load_state(&sprite.image)
                    .is_some_and(|state| state.is_loading())
        });
        if loading && exporting.loading < MAX_LOADING_FRAMES {
            exporting.loading += 1;
            exporting.warmup = WARMUP_FRAMES;
        } else {
            exporting.warmup -= 1;
        }
        return;
    }
    let Some(at) = exporting.pieces.pop() else {
        return;
    };
    let center = at.as_vec2() + exporting.area.piece_size().as_vec2() / 2.0;
    if let Ok(mut transform) = cameras.get_mut(exporting.camera) {
        transform.translation = exporting.area.world_at(center).extend(0.0);
    }
    let capture = commands
        .spawn(Screenshot::image(exporting.target.clone()))
        .observe(on_captured)
        .id();
    exporting.pending = Some((capture, at));
}

/// Range un morceau rendu dans l'image.
fn on_captured(captured: On<ScreenshotCaptured>, exporting: Option<ResMut<Exporting>>) {
    let Some(mut exporting) = exporting else {
        return;
    };
    // Une capture d'un export annulé ne compte pas pour le suivant.
    let Some((_, at)) = exporting
        .pending
        .take_if(|(capture, _)| *capture == captured.entity)
    else {
        return;
    };
    if let Some(data) = &captured.image.data {
        let width = captured.image.width();
        exporting.canvas.paste(at, data, width, SUPERSAMPLING);
    }
}

/// Tous les morceaux sont là : copie l'image, lance son écriture et rend la main au jeu.
fn finish_export(world: &mut World) {
    let finished = world
        .get_resource::<Exporting>()
        .is_some_and(|e| e.pieces.is_empty() && e.pending.is_none());
    if !finished {
        return;
    }
    let Some(exporting) = world.remove_resource::<Exporting>() else {
        return;
    };
    let image = clean_up(world, exporting).into_image();
    let copied = copy_image(world, &image);
    let path = screenshot_dir().join(file_name());
    let task = save_image(world, image, path.clone());
    world.insert_resource(Saving { path, copied, task });
}

/// Retire la caméra et la texture de l'export ; rend l'image.
fn clean_up(world: &mut World, exporting: Exporting) -> Canvas {
    world.despawn(exporting.camera);
    world
        .resource_mut::<Assets<Image>>()
        .remove(&exporting.target);
    exporting.canvas
}

fn cancel_export(world: &mut World) {
    if let Some(exporting) = world.remove_resource::<Exporting>() {
        clean_up(world, exporting);
    }
}

/// Met l'image dans le presse-papiers ; faux si le système n'en a pas ou la refuse.
#[cfg(not(target_arch = "wasm32"))]
fn copy_image(world: &mut World, image: &Image) -> bool {
    let Some(mut clipboard) = world.get_resource_mut::<bevy::clipboard::Clipboard>() else {
        return false;
    };
    match clipboard.set_image(image) {
        Ok(()) => true,
        Err(error) => {
            warn!("image non copiée dans le presse-papiers : {error}");
            false
        }
    }
}

/// Sur le web, Bevy ne copie pas d'image : le navigateur la télécharge seulement.
#[cfg(target_arch = "wasm32")]
fn copy_image(_: &mut World, _: &Image) -> bool {
    false
}

/// Écrit l'image en tâche de fond : une grande base prend plusieurs secondes à compresser.
#[cfg(not(target_arch = "wasm32"))]
fn save_image(_: &mut World, image: Image, path: PathBuf) -> Task<Result<(), String>> {
    AsyncComputeTaskPool::get().spawn(async move { write_png(image, &path) })
}

/// Sur le web, `save_to_disk` déclenche le téléchargement.
#[cfg(target_arch = "wasm32")]
fn save_image(world: &mut World, image: Image, path: PathBuf) -> Task<Result<(), String>> {
    let entity = world
        .spawn_empty()
        .observe(bevy::render::view::screenshot::save_to_disk(path))
        .id();
    world.trigger(ScreenshotCaptured { entity, image });
    world.despawn(entity);
    AsyncComputeTaskPool::get().spawn(async { Ok(()) })
}

/// Écrit l'image en PNG et crée son dossier au besoin.
#[cfg(not(target_arch = "wasm32"))]
fn write_png(image: Image, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let image = image.try_into_dynamic().map_err(|e| e.to_string())?;
    image.save(path).map_err(|e| e.to_string())
}

/// Annonce la fin de l'écriture, réussie ou non.
fn announce_saved(
    mut commands: Commands,
    saving: Option<ResMut<Saving>>,
    mut editor: ResMut<Editor>,
) {
    let Some(mut saving) = saving else {
        return;
    };
    let Some(result) = check_ready(&mut saving.task) else {
        return;
    };
    let path = saving.path.display().to_string();
    editor.say(match result {
        Ok(()) if saving.copied => tf("port.notify.screenshotSavedAndCopied", &[("path", &path)]),
        Ok(()) => tf("port.notify.screenshotSaved", &[("path", &path)]),
        Err(error) => {
            warn!("export de la base vers {path} : {error}");
            tf(
                "port.notify.screenshotFailed",
                &[("path", &path), ("error", &error)],
            )
        }
    });
    commands.remove_resource::<Saving>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: i32, y: i32, w: i32, h: i32) -> (TilePos, (i32, i32)) {
        (TilePos::new(x, y), (w, h))
    }

    #[test]
    fn area_always_includes_the_origin_and_rounds_to_chunks() {
        // Le hub du JS : 4 × 4 tuiles autour de l'origine.
        let area = ExportArea::around([bounds(-2, -2, 4, 4)]);
        assert_eq!(area.min, ChunkPos::new(-1, -1));
        assert_eq!(area.max, ChunkPos::new(1, 1));
        assert_eq!(area.chunk_pixels, 128);
        assert_eq!(area.size(), UVec2::new(256, 256));

        let area = ExportArea::around([bounds(20, 3, 1, 1)]);
        assert_eq!(area.min, ChunkPos::new(0, 0));
        assert_eq!(area.max, ChunkPos::new(2, 1));
        assert!(area.contains(ChunkPos::new(1, 0)));
        assert!(!area.contains(ChunkPos::new(2, 0)));
    }

    #[test]
    fn empty_base_still_gives_one_chunk() {
        let area = ExportArea::around([]);
        assert_eq!(area.size(), UVec2::new(128, 128));
    }

    #[test]
    fn big_bases_shrink_chunks_like_the_original() {
        // 100 chunks : pleine taille, au-delà de la limite d'une texture.
        let area = ExportArea::around([bounds(0, 0, 1600, 16)]);
        assert_eq!(area.chunk_pixels, 128);
        assert_eq!(area.size(), UVec2::new(12_800, 128));
        // 300 chunks : 128 × 128 / 300.
        let area = ExportArea::around([bounds(0, 0, 4800, 16)]);
        assert_eq!(area.chunk_pixels, 54);
    }

    #[test]
    fn pieces_cover_the_image_and_fit_a_texture() {
        for (w, h) in [(16, 16), (300, 40), (4800, 700), (60_000, 16)] {
            let area = ExportArea::around([bounds(0, 0, w, h)]);
            let (size, piece) = (area.size(), area.piece_size());
            assert!((piece * SUPERSAMPLING).max_element() <= MAX_RENDER_SIDE);
            let pieces = area.pieces();
            let end = pieces.iter().fold(UVec2::ZERO, |m, &at| m.max(at + piece));
            assert!(end.cmpge(size).all(), "{end} < {size}");
            assert!(pieces.iter().all(|at| at.cmplt(size).all()));
            let grid = size.x.div_ceil(piece.x) * size.y.div_ceil(piece.y);
            assert_eq!(pieces.len() as u32, grid);
        }
    }

    #[test]
    fn pixels_map_to_the_world_with_y_up() {
        let area = ExportArea::around([bounds(-2, -2, 4, 4)]);
        let chunk = CHUNK_SIZE as f32 * TILE_SIZE;
        assert_eq!(area.world_at(Vec2::ZERO), Vec2::new(-chunk, chunk));
        assert_eq!(area.world_at(Vec2::splat(128.0)), Vec2::ZERO);
    }

    #[test]
    fn pasting_averages_blocks_and_crops_what_sticks_out() {
        let mut canvas = Canvas::new(UVec2::new(3, 1));
        // Morceau de 2 × 2 pixels une fois réduit : noir et blanc en damier, puis rouge,
        // transparent comme peut l'être un rendu.
        let row = |a: [u8; 4], b: [u8; 4]| [a, b, [200, 0, 0, 0], [200, 0, 0, 0]].concat();
        let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
        let piece = [
            row(black, white),
            row(white, black),
            row(black, black),
            row(black, black),
        ]
        .concat();
        canvas.paste(UVec2::new(0, 0), &piece, 4, 2);
        assert_eq!(canvas.data[..8], [128, 128, 128, 255, 200, 0, 0, 255]);
        canvas.paste(UVec2::new(2, 0), &piece, 4, 2);
        assert_eq!(canvas.data[4..], [200, 0, 0, 255, 128, 128, 128, 255]);
    }

    #[test]
    fn png_is_written_with_its_folder_and_errors_are_reported() {
        let dir = std::env::temp_dir().join(format!("shapez-export-{}", std::process::id()));
        let path = dir.join("captures").join("base.png");
        let mut canvas = Canvas::new(UVec2::new(2, 1));
        canvas.data[..4].copy_from_slice(&[10, 20, 30, 255]);
        let image = canvas.into_image();
        write_png(image.clone(), &path).expect("écriture");
        let bytes = std::fs::read(&path).expect("lecture");
        assert!(bytes.starts_with(b"\x89PNG"));
        // Un fichier à la place du dossier : l'erreur remonte.
        assert!(write_png(image, &path.join("base.png")).is_err());
        std::fs::remove_dir_all(dir).expect("nettoyage");
    }

    /// Partie avec F3 enfoncée, sans moteur de rendu.
    fn app_with_f3() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            AssetPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Settings>()
        .init_resource::<Editor>()
        .insert_resource(Sim(shapez_sim::SimWorld::new_game(1)))
        .insert_state(AppState::InGame)
        .add_plugins(ScreenshotPlugin);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F3);
        app.update();
        app
    }

    #[test]
    fn export_starts_only_after_the_warning_is_accepted() {
        let mut app = app_with_f3();
        assert!(!app.world().contains_resource::<Exporting>());
        let ok = app
            .world_mut()
            .query_filtered::<Entity, With<ConfirmExport>>()
            .single(app.world())
            .expect("un seul avertissement, même si F3 reste enfoncée");
        app.world_mut().trigger(Activate { entity: ok });
        app.world_mut().flush();
        let mut dialogs = app.world_mut().query::<&crate::ui_kit::Modal>();
        assert_eq!(dialogs.iter(app.world()).count(), 0);
        assert_eq!(
            app.world().resource::<Exporting>().canvas.size,
            UVec2::splat(256)
        );
        // Le temps du jeu s'arrête pendant l'export, et repart s'il est annulé.
        let mut pausing = app.world_mut().query::<&PausesGame>();
        assert_eq!(pausing.iter(app.world()).count(), 1);
        cancel_export(app.world_mut());
        assert_eq!(pausing.iter(app.world()).count(), 0);
        assert!(!app.world().contains_resource::<Exporting>());
    }
}
