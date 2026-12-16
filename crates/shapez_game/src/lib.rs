//! Couche Bevy du jeu. La logique vit dans `shapez_sim` ; ce crate ne fait
//! qu'afficher, lire les entrées et piloter le cycle de vie (plan, §3.1 et §3.5).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
///
/// Construit par [`GamePlugin::load`], qui lit les paramètres une seule fois : la version
/// web s'en sert aussi pour savoir quels fichiers télécharger avant le démarrage.
#[derive(Debug)]
pub struct GamePlugin {
    settings: settings::Settings,
    settings_path: Option<PathBuf>,
}

impl GamePlugin {
    /// Lit les paramètres du joueur (ou ceux par défaut s'il n'y en a pas).
    pub fn load() -> Self {
        let settings_path = settings::Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(settings::Settings::load)
            .unwrap_or_default();
        Self {
            settings,
            settings_path,
        }
    }

    /// Fichiers d'assets lus au démarrage, avant l'`AssetServer` : la version web les
    /// télécharge avec `files::preload` (wasm32 seulement) avant de construire l'application.
    pub fn startup_asset_files(&self) -> Vec<PathBuf> {
        i18n::startup_files(asset_dir(), self.settings.language.as_deref())
    }
}

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        // Les paramètres sont lus avant tout : la langue en dépend.
        let settings = self.settings.clone();
        app.add_plugins((
            i18n::I18nPlugin {
                asset_dir: asset_dir().to_path_buf(),
                preferred: settings.language.clone(),
            },
            settings::SettingsPlugin {
                settings,
                path: self.settings_path.clone(),
            },
            audio::AudioPlugin {
                asset_dir: asset_dir().to_path_buf(),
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

/// Dossiers et fichiers importés par `cargo xtask import-assets` qui manquent : une
/// mise à jour du jeu peut en demander de nouveaux (icônes de l'interface…). Vide sur
/// le web, où l'archive les contient tous.
pub fn missing_assets() -> Vec<&'static str> {
    if cfg!(target_arch = "wasm32") {
        return Vec::new();
    }
    let dir = asset_dir();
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

/// Dossier des assets, calculé au premier appel, dans cet ordre :
/// - `SHAPEZ_ASSETS`, s'il est défini ;
/// - `assets/` à côté de l'exécutable, comme dans les archives de `cargo xtask dist` ;
/// - `assets/` à la racine du workspace (rempli par `cargo xtask import-assets`), trouvé
///   par `CARGO_MANIFEST_DIR` : celui de `cargo run` (y compris `--release`), sinon, en
///   debug seulement, celui de la compilation. Un binaire de release ne contient donc pas
///   le chemin de la machine qui l'a compilé ;
/// - à défaut, `assets/` à côté de l'exécutable : le menu signale ce qui manque.
///
/// Sur le web, c'est `assets` à côté de la page, lu par HTTP.
pub fn asset_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(find_asset_dir)
}

fn find_asset_dir() -> PathBuf {
    if cfg!(target_arch = "wasm32") {
        return PathBuf::from("assets");
    }
    if let Some(dir) = std::env::var_os("SHAPEZ_ASSETS") {
        return PathBuf::from(dir);
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")));
    if let Some(dir) = beside_exe
        .as_ref()
        .filter(|dir| dir.join("sprites").is_dir())
    {
        return dir.clone();
    }
    let workspace = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .or_else(build_crate_dir)
        .map(|crate_dir| crate_dir.join("../../assets"));
    workspace
        .or(beside_exe)
        .unwrap_or_else(|| PathBuf::from("assets"))
}

/// Dossier de ce crate sur la machine qui l'a compilé, en debug seulement.
fn build_crate_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    return Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    #[cfg(not(debug_assertions))]
    None
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((Camera2d, camera::MainCamera, IsDefaultUiCamera));
}
