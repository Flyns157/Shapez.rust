//! Couche Bevy du jeu. La logique vit dans `shapez_sim` ; ce crate ne fait
//! qu'afficher, lire les entrées et piloter le cycle de vie (plan, §3.1 et §3.5).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use bevy::prelude::*;

pub(crate) mod audio;
#[cfg(feature = "capture")]
pub(crate) mod capture;
pub(crate) mod executor;
pub mod files;
pub(crate) mod frame_limit;
pub(crate) mod hud;
pub(crate) mod i18n;
pub(crate) mod input;
pub(crate) mod links;
pub(crate) mod persistence;
pub(crate) mod render;
pub(crate) mod screens;
pub(crate) mod sim;
pub(crate) mod state;
pub(crate) mod system_theme;
pub(crate) mod theme;
pub(crate) mod ui_kit;

pub(crate) use state::AppState;

/// Regroupe tous les plugins du jeu.
///
/// Construit par [`GamePlugin::load`], qui lit les paramètres une seule fois : la version
/// web s'en sert aussi pour savoir quels fichiers télécharger avant le démarrage.
#[derive(Debug)]
pub struct GamePlugin {
    settings: persistence::settings::Settings,
    settings_path: Option<PathBuf>,
}

impl GamePlugin {
    /// Lit les paramètres du joueur (ou ceux par défaut s'il n'y en a pas).
    pub fn load() -> Self {
        let settings_path = persistence::settings::Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(persistence::settings::Settings::load)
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
            persistence::settings::SettingsPlugin {
                settings,
                path: self.settings_path.clone(),
            },
            audio::AudioPlugin {
                asset_dir: asset_dir().to_path_buf(),
            },
            screens::settings_ui::SettingsUiPlugin,
            screens::config_transfer::ConfigTransferPlugin,
            (theme::ThemePlugin, system_theme::SystemThemePlugin),
            hud::color_blind::ColorBlindPlugin,
            state::AppStatePlugin,
            sim::SimPlugin,
            frame_limit::FrameLimitPlugin,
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
            render::pending_sprites::PendingSpritesPlugin,
            input::keybindings::KeybindingsPlugin,
            screens::keybindings_ui::KeybindingsUiPlugin,
            hud::click_through::ClickThroughPlugin,
            hud::toolbar_ui::ToolbarUiPlugin,
            hud::hud_scale::HudScalePlugin,
            hud::hud_ui::HudUiPlugin,
            hud::variant_picker::VariantPickerPlugin,
            hud::creative::CreativePlugin,
            hud::fps_counter::FpsCounterPlugin,
            hud::shape_tooltip::ShapeTooltipPlugin,
            hud::hud_toggle::HudTogglePlugin,
            render::low_quality::LowQualityPlugin,
            render::overview::OverviewPlugin,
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
            render::placement_preview::PlacementPreviewPlugin,
            hud::wire_info::WireInfoPlugin,
            hud::miner_highlight::MinerHighlightPlugin,
            render::belt_animation::BeltAnimationPlugin,
            hud::tutorial::TutorialPlugin,
        ))
        .add_plugins((
            hud::blueprint_library::BlueprintLibraryPlugin,
            hud::key_hints::KeyHintsPlugin,
            executor::ExecutorPlugin,
        ))
        .add_systems(Startup, spawn_camera);
        // Captures de `tools/visual-diff`.
        #[cfg(feature = "capture")]
        app.add_plugins(capture::CapturePlugin);
        // Profilage avec une usine de charge : temps d'image dans les logs.
        if std::env::var_os("SHAPEZ_STRESS").is_some() {
            // `FrameTimeDiagnosticsPlugin` est ajouté par le compteur d'images.
            app.add_plugins(bevy::diagnostic::LogDiagnosticsPlugin::default());
        }
    }
}

/// Dossiers et fichiers importés par `cargo xtask import-assets` qui manquent, ni sur
/// disque ni intégrés au binaire : une mise à jour du jeu peut en demander de nouveaux
/// (icônes de l'interface…). Vide sur le web, où l'archive les contient tous.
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
        "ui/interactive_tutorial",
        "ui/dialog_bg_pattern.png",
    ]
    .into_iter()
    .filter(|p| !dir.join(p).exists() && !files::is_embedded(Path::new(p)))
    .collect()
}

/// Dossier des assets, calculé au premier appel, dans cet ordre :
/// - `SHAPEZ_ASSETS`, s'il est défini ;
/// - `assets/` à côté de l'exécutable, comme dans les archives de `cargo xtask dist` ;
/// - `assets/` à la racine du workspace (rempli par `cargo xtask import-assets`), trouvé
///   par `CARGO_MANIFEST_DIR` : celui de `cargo run` (y compris `--release`), sinon, en
///   debug seulement, celui de la compilation. Un binaire de release ne contient donc pas
///   le chemin de la machine qui l'a compilé ;
/// - à défaut, `assets/` à côté de l'exécutable.
///
/// Tout fichier absent de ce dossier est cherché parmi les assets intégrés au binaire
/// (voir [`files`]) : le dossier n'est donc pas nécessaire pour lancer le jeu, et le menu
/// ne signale que ce qui manque des deux côtés.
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

/// Sans anticrénelage : tout est fait de sprites droits aux bords déjà lissés, et celui de
/// Bevy (×4 par défaut) double environ le travail de la carte graphique.
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Msaa::Off,
        input::camera::MainCamera,
        IsDefaultUiCamera,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_has_no_antialiasing() {
        let mut world = World::new();
        world.run_system_cached(spawn_camera).unwrap();
        let mut cameras = world.query_filtered::<&Msaa, With<input::camera::MainCamera>>();
        assert_eq!(cameras.single(&world).unwrap(), &Msaa::Off);
    }
}
