//! Couche Bevy du jeu. La logique vit dans `shapez_sim` ; ce crate ne fait
//! qu'afficher, lire les entrées et piloter le cycle de vie (plan, §3.1 et §3.5).

use bevy::prelude::*;

pub(crate) mod audio;
pub mod files;
pub(crate) mod hud;
pub(crate) mod i18n;
pub(crate) mod input;
pub(crate) mod persistence;
pub(crate) mod render;
pub(crate) mod screens;
pub(crate) mod sim;
pub(crate) mod state;
pub(crate) mod theme;
pub(crate) mod ui_kit;

pub(crate) use state::AppState;

/// Regroupe tous les plugins du jeu.
#[derive(Debug, Default)]
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        // Les paramètres sont lus avant tout : la langue en dépend.
        let settings_path = persistence::settings::Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(persistence::settings::Settings::load)
            .unwrap_or_default();
        app.add_plugins((
            i18n::I18nPlugin {
                asset_dir: asset_dir(),
                preferred: settings.language.clone(),
            },
            persistence::settings::SettingsPlugin {
                settings,
                path: settings_path,
            },
            audio::AudioPlugin {
                asset_dir: asset_dir(),
            },
            screens::settings_ui::SettingsUiPlugin,
            theme::ThemePlugin,
            hud::color_blind::ColorBlindPlugin,
            state::AppStatePlugin,
            sim::SimPlugin,
            hud::notifications::NotificationsPlugin,
            screens::main_menu::MainMenuPlugin,
        ))
        .add_plugins((
            render::shape_textures::ShapeTexturesPlugin,
            screens::gallery::GalleryPlugin,
            input::camera::CameraPlugin,
            render::map_render::MapRenderPlugin,
            render::buildings_view::BuildingsViewPlugin,
            render::items_view::ItemsViewPlugin,
            input::placement_ui::PlacementUiPlugin,
            hud::shop::ShopPlugin,
            persistence::saves::SavesPlugin,
            input::editing_ui::EditingUiPlugin,
            hud::marks_ui::MarksUiPlugin,
            hud::wires_ui::WiresUiPlugin,
            render::overlays::OverlaysPlugin,
            render::underlays::UnderlaysPlugin,
            hud::signal_edit::SignalEditPlugin,
        ))
        .add_plugins((
            render::screenshot::ScreenshotPlugin,
            input::keybindings::KeybindingsPlugin,
            screens::keybindings_ui::KeybindingsUiPlugin,
            hud::toolbar_ui::ToolbarUiPlugin,
            hud::hud_scale::HudScalePlugin,
            hud::hud_ui::HudUiPlugin,
            hud::fps_counter::FpsCounterPlugin,
        ))
        // Écrans et fenêtres repris des menus du jeu d'origine : un module par lot
        // (`reference-ui/LOTS.md` dans les fichiers du projet).
        .add_plugins((
            ui_kit::UiKitPlugin,
            screens::pause_menu::PauseMenuPlugin,
            hud::unlock_notification::UnlockNotificationPlugin,
            screens::about::AboutPlugin,
            screens::changelog::ChangelogPlugin,
            screens::mods_screen::ModsScreenPlugin,
            hud::building_info::BuildingInfoPlugin,
            render::vignette::VignettePlugin,
            hud::statistics::StatisticsPlugin,
            hud::shape_viewer::ShapeViewerPlugin,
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
    let language = persistence::settings::Settings::default_path()
        .as_deref()
        .map(persistence::settings::Settings::load)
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
    commands.spawn((Camera2d, input::camera::MainCamera, IsDefaultUiCamera));
}
