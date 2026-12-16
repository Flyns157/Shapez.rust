//! Couche Bevy du jeu. La logique vit dans `shapez_sim` ; ce crate ne fait
//! qu'afficher, lire les entrées et piloter le cycle de vie (plan, §3.1 et §3.5).

use bevy::prelude::*;

pub mod about;
pub mod audio;
pub mod building_info;
pub mod buildings_view;
pub mod camera;
pub mod changelog;
pub mod color_blind;
pub mod editing_ui;
pub mod files;
pub mod fps_counter;
pub mod gallery;
pub mod hud_scale;
pub mod hud_ui;
pub mod i18n;
pub mod items_view;
pub mod keybindings;
pub mod keybindings_ui;
pub mod main_menu;
pub mod map_render;
pub mod marks_ui;
pub mod menu;
pub mod mods_screen;
pub mod overlays;
pub mod pause_menu;
pub mod placement_ui;
pub mod save_files;
pub mod saves;
pub mod screenshot;
pub mod settings;
pub mod settings_ui;
pub mod shape_textures;
pub mod shape_viewer;
pub mod shop;
pub mod signal_edit;
pub mod silhouettes;
pub mod sim;
pub mod state;
pub mod statistics;
pub mod theme;
pub mod toolbar_ui;
pub mod ui_kit;
pub mod underlays;
pub mod unlock_notification;
pub mod vignette;
pub mod wires_ui;

pub use state::AppState;

/// Regroupe tous les plugins du jeu.
#[derive(Debug, Default)]
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        // Les paramètres sont lus avant tout : la langue en dépend.
        let settings_path = settings::Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(settings::Settings::load)
            .unwrap_or_default();
        app.add_plugins((
            i18n::I18nPlugin {
                asset_dir: asset_dir(),
                preferred: settings.language.clone(),
            },
            settings::SettingsPlugin {
                settings,
                path: settings_path,
            },
            audio::AudioPlugin {
                asset_dir: asset_dir(),
            },
            settings_ui::SettingsUiPlugin,
            theme::ThemePlugin,
            color_blind::ColorBlindPlugin,
            state::AppStatePlugin,
            sim::SimPlugin,
            menu::MenuPlugin,
            main_menu::MainMenuPlugin,
        ))
        .add_plugins((
            shape_textures::ShapeTexturesPlugin,
            gallery::GalleryPlugin,
            camera::CameraPlugin,
            map_render::MapRenderPlugin,
            buildings_view::BuildingsViewPlugin,
            items_view::ItemsViewPlugin,
            placement_ui::PlacementUiPlugin,
            shop::PanelsPlugin,
            saves::SavesPlugin,
            editing_ui::EditingUiPlugin,
            marks_ui::MarksUiPlugin,
            wires_ui::WiresUiPlugin,
            overlays::OverlaysPlugin,
            underlays::UnderlaysPlugin,
            signal_edit::SignalEditPlugin,
        ))
        .add_plugins((
            screenshot::ScreenshotPlugin,
            keybindings::KeybindingsPlugin,
            keybindings_ui::KeybindingsUiPlugin,
            toolbar_ui::ToolbarUiPlugin,
            hud_scale::HudScalePlugin,
            hud_ui::HudUiPlugin,
            fps_counter::FpsCounterPlugin,
        ))
        // Écrans et fenêtres repris des menus du jeu d'origine : un module par lot
        // (`reference-ui/LOTS.md` dans les fichiers du projet).
        .add_plugins((
            ui_kit::UiKitPlugin,
            pause_menu::PauseMenuPlugin,
            unlock_notification::UnlockNotificationPlugin,
            about::AboutPlugin,
            changelog::ChangelogPlugin,
            mods_screen::ModsScreenPlugin,
            building_info::BuildingInfoPlugin,
            vignette::VignettePlugin,
            statistics::StatisticsPlugin,
            shape_viewer::ShapeViewerPlugin,
        ))
        .add_systems(Startup, spawn_camera);
        // Profilage avec une usine de charge : temps d'image dans les logs.
        if std::env::var_os("SHAPEZ_STRESS").is_some() {
            // `FrameTimeDiagnosticsPlugin` est ajouté par le compteur d'images.
            app.add_plugins(bevy::diagnostic::LogDiagnosticsPlugin::default());
        }
    }
}

/// Fichiers d'assets lus au démarrage, avant l'`AssetServer` : la version web les
/// télécharge avec `files::preload` (wasm32 seulement) avant de construire l'application.
pub fn startup_asset_files() -> Vec<std::path::PathBuf> {
    let language = settings::Settings::default_path()
        .as_deref()
        .map(settings::Settings::load)
        .unwrap_or_default()
        .language;
    i18n::startup_files(std::path::Path::new(&asset_dir()), language.as_deref())
}

/// Dossiers et fichiers importés par `cargo xtask import-assets` qui manquent : une
/// mise à jour du jeu peut en demander de nouveaux (icônes de l'interface…). Vide sur
/// le web, où l'archive les contient tous.
pub fn missing_assets() -> Vec<&'static str> {
    if cfg!(target_arch = "wasm32") {
        return Vec::new();
    }
    let dir = std::path::PathBuf::from(asset_dir());
    [
        "sprites",
        "sounds/sfx",
        "i18n",
        "fonts",
        "ui/building_icons",
        "ui/icons",
        "ui/locked_building.png",
        "ui/main_menu",
        "ui/languages",
        "ui/building_tutorials",
        "ui/dialog_bg_pattern.png",
    ]
    .into_iter()
    .filter(|p| !dir.join(p).exists())
    .collect()
}

/// Dossier des assets, dans cet ordre :
/// - `SHAPEZ_ASSETS`, s'il est défini ;
/// - `assets/` à côté de l'exécutable, comme dans les archives de `cargo xtask dist` ;
/// - `assets/` à la racine du workspace (rempli par `cargo xtask import-assets`).
///
/// Sur le web, c'est `assets` à côté de la page, lu par HTTP.
pub fn asset_dir() -> String {
    if cfg!(target_arch = "wasm32") {
        return "assets".to_string();
    }
    if let Ok(dir) = std::env::var("SHAPEZ_ASSETS") {
        return dir;
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
        .filter(|dir| dir.join("sprites").is_dir());
    match beside_exe {
        Some(dir) => dir.to_string_lossy().into_owned(),
        None => concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").to_string(),
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((Camera2d, camera::MainCamera, IsDefaultUiCamera));
}
