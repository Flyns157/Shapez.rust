//! Point d'entrée du jeu.

// Pas de fenêtre de console sous Windows pour les builds de distribution.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bevy::prelude::*;
use shapez_game::{GamePlugin, asset_dir};

#[cfg(not(target_arch = "wasm32"))]
fn main() -> AppExit {
    app().run()
}

/// Dans le navigateur, les traductions et les polices sont téléchargées avant de
/// construire l'application, qui les lit au démarrage (voir `files.rs`).
#[cfg(target_arch = "wasm32")]
fn main() {
    wasm_bindgen_futures::spawn_local(async {
        shapez_game::files::preload(shapez_game::startup_asset_files()).await;
        app().run();
    });
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Shapez.rust".into(),
                    // Web : le canevas de `web/index.html`, à la taille de la page.
                    canvas: Some("#game".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: asset_dir(),
                // Pas de fichiers `.meta` à côté des assets : sur le web, chaque requête
                // de `.meta` manquant finirait en 404.
                meta_check: bevy::asset::AssetMetaCheck::Never,
                ..default()
            }),
    )
    .add_plugins(GamePlugin);
    #[cfg(not(target_arch = "wasm32"))]
    app.add_systems(Update, set_window_icon);
    app
}

/// Logo de Shapez.rust (voir `branding/`), affiché dans la barre de titre et la barre
/// des tâches. Sur le web, c'est le favicon de `web/index.html` qui en tient lieu.
#[cfg(not(target_arch = "wasm32"))]
const WINDOW_ICON: &[u8] = include_bytes!("../../../branding/icon-256.png");

/// Pose l'icône dès que la fenêtre winit existe (elle n'est créée qu'après les systèmes
/// de démarrage), puis ne fait plus rien. Les appels winit exigent le fil principal.
#[cfg(not(target_arch = "wasm32"))]
fn set_window_icon(mut done: Local<bool>, _main_thread: bevy::ecs::system::NonSendMarker) {
    use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
    use bevy::winit::WINIT_WINDOWS;

    if *done {
        return;
    }
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.windows.values().next() else {
            return;
        };
        *done = true;
        let image = Image::from_buffer(
            WINDOW_ICON,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            bevy::asset::RenderAssetUsages::default(),
        );
        let (width, height) = match &image {
            Ok(image) => (image.width(), image.height()),
            Err(_) => (0, 0),
        };
        match image
            .ok()
            .and_then(|image| image.data)
            .map(|rgba| winit::window::Icon::from_rgba(rgba, width, height))
        {
            Some(Ok(icon)) => window.set_window_icon(Some(icon)),
            _ => warn!("icône de fenêtre illisible : la fenêtre garde l'icône par défaut"),
        }
    });
}
