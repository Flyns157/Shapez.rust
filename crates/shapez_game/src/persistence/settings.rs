//! Paramètres de l'application (port de `profile/application_settings.js`). Ils sont
//! enregistrés en JSON à chaque changement ; un champ absent prend la valeur du JS.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use bevy::{
    prelude::*,
    window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode},
};
use serde::{Deserialize, Serialize};

use crate::{
    input::{
        camera::{MAX_ZOOM, MIN_ZOOM, MIN_ZOOM_PERCENT, OVERVIEW_ZOOM, OVERVIEW_ZOOM_PERCENT},
        keybindings::{Action, just_pressed},
    },
    screens::keybindings_ui::capturing_key,
    theme::ThemeId,
};

/// Plus grande valeur de [`Settings::tick_rewind_limit`], celle de l'historique.
pub const MAX_REWIND_TICKS: u32 = shapez_sim::history::MAX_REWIND as u32;
/// Plus grande valeur de [`Settings::recent_codes_limit`].
pub const MAX_RECENT_CODES: u32 = shapez_save::recent_codes::MAX_CODES as u32;

/// Paramètres enregistrés. Un champ absent du fichier prend sa valeur par défaut.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Identifiant de langue du jeu d'origine (`fr`, `pt-BR`…), `None` = langue du
    /// système (`auto-detect` du JS).
    pub language: Option<String>,
    /// Volume des effets, de 0 à 1.
    pub sound_volume: f32,
    /// Volume de la musique, de 0 à 1.
    pub music_volume: f32,
    pub fullscreen: bool,
    /// Thème affiché. Avec `follow_system_theme`, `system_theme.rs` y écrit celui du
    /// système.
    pub theme: ThemeId,
    /// Choix « Thème du système » ; absent du jeu d'origine.
    pub follow_system_theme: bool,
    /// `enableColorBlindHelper`.
    pub color_blind: bool,
    /// `keybindingOverrides` : identifiant JS de l'action → touche (`KeyW`…). Seules
    /// les touches changées y figurent.
    pub keybindings: BTreeMap<String, String>,

    // Réglages repris de `SettingsStorage` (JS) ; l'écran des options les affiche, chaque
    // module concerné les applique.
    pub ui_scale: UiScale,
    pub offer_hints: bool,
    pub vignette: bool,
    pub compact_building_info: bool,
    /// Formes dans les noms de balises (`{CuCuCuCu} usine`), option reprise du mod
    /// « Waypoint shapes » ; absente du jeu d'origine.
    pub waypoint_shapes: bool,
    /// Pourcentage d'utilisation sous chaque machine, repris d'un mod ; absent du jeu
    /// d'origine.
    pub machine_utilization: bool,
    /// Valeur des afficheurs redessinée au-dessus du voile de la couche wires, option
    /// reprise du mod « Displays on Wire Layer » ; absente du jeu d'origine.
    pub displays_on_wires_layer: bool,
    /// Chiffres du palier des améliorations ; absent du jeu d'origine, toujours en
    /// chiffres romains.
    pub upgrade_tier_numerals: TierNumerals,
    /// Poubelles affichées sans tenir compte de leur orientation, option reprise du mod
    /// « Trash Fixer » ; absente du jeu d'origine.
    pub upright_trash: bool,
    /// Collection de plans commune aux sauvegardes, idée reprise du mod « Blueprint
    /// Book » ; absente du jeu d'origine.
    pub blueprint_library: bool,
    /// Barre des plans épinglés de la collection ; sans effet sans `blueprint_library`.
    /// Absente du jeu d'origine.
    pub blueprint_access: BlueprintAccess,
    /// Dernières formes choisies proposées dans le dialogue des signaux constants, option
    /// reprise du mod « Recent Codes » ; absente du jeu d'origine.
    pub recent_codes: bool,
    /// Nombre de formes que `recent_codes` affiche, de 1 à [`MAX_RECENT_CODES`].
    pub recent_codes_limit: u32,
    /// Où `recent_codes` les affiche.
    pub recent_codes_position: RecentCodesPosition,
    pub refresh_rate: RefreshRate,
    /// Synchronisation verticale (réglage propre au portage : le navigateur s'en
    /// chargeait pour le JS).
    pub vsync: Vsync,
    pub low_quality_map_resources: bool,
    pub disable_tile_grid: bool,
    pub low_quality_textures: bool,
    pub simplified_belts: bool,
    /// Garde les derniers ticks d'une partie créative pour y revenir (réglage propre au
    /// portage : la partie est alors calculée deux fois).
    pub tick_rewind: bool,
    /// Nombre de ticks que `tick_rewind` permet de remonter, de 1 à [`MAX_REWIND_TICKS`].
    pub tick_rewind_limit: u32,
    pub autosave_interval: AutosaveInterval,
    pub scroll_wheel_sensitivity: ScrollWheelSensitivity,
    pub movement_speed: MovementSpeed,
    pub enable_mouse_pan: bool,
    pub shape_tooltip_always_on: bool,
    pub always_multiplace: bool,
    pub zoom_to_cursor: bool,
    pub clear_cursor_on_delete_while_placing: bool,
    pub enable_tunnel_smartplace: bool,
    /// Tunnels posés d'eux-mêmes sous les obstacles du planificateur de convoyeurs,
    /// option reprise du mod « Auto Tunnels » ; absente du jeu d'origine.
    pub auto_tunnels: bool,
    /// Pipette et suppression des bâtiments à connecteurs depuis la couche wires, option
    /// reprise du mod « Pipette and Delete on Wires Layer » ; absente du jeu d'origine.
    pub wires_layer_pick_and_delete: bool,
    pub disable_cut_delete_warnings: bool,
    pub rotation_by_building: bool,
    pub display_chunk_borders: bool,
    pub pick_miner_on_patch: bool,
    /// De 0 à 1.
    pub map_resources_scale: f32,
    /// Zoom sous lequel la vue carte remplace la vue normale (réglage propre au
    /// portage ; le JS fixe `mapChunkOverviewMinZoom` à 0,9).
    pub map_view_zoom: f32,
    /// Zoom le plus faible, donc distance maximale de dézoom (réglage propre au portage ;
    /// le JS fixe `minZoomLevel` à 0,1).
    pub min_zoom: f32,
}

impl Default for Settings {
    /// Valeurs du JS (thème clair compris), sauf le plein écran : désactivé tant que
    /// le portage se teste surtout en fenêtre.
    fn default() -> Self {
        Self {
            language: None,
            sound_volume: 1.0,
            music_volume: 1.0,
            fullscreen: false,
            theme: ThemeId::Light,
            follow_system_theme: false,
            color_blind: false,
            keybindings: BTreeMap::new(),
            ui_scale: UiScale::Regular,
            offer_hints: true,
            vignette: true,
            compact_building_info: false,
            waypoint_shapes: false,
            machine_utilization: false,
            displays_on_wires_layer: false,
            upgrade_tier_numerals: TierNumerals::Roman,
            upright_trash: false,
            blueprint_library: false,
            blueprint_access: BlueprintAccess::Off,
            recent_codes: false,
            recent_codes_limit: 15,
            recent_codes_position: RecentCodesPosition::GridStart,
            refresh_rate: RefreshRate::Hz60,
            vsync: Vsync::Enabled,
            low_quality_map_resources: false,
            disable_tile_grid: false,
            low_quality_textures: false,
            simplified_belts: false,
            tick_rewind: true,
            tick_rewind_limit: MAX_REWIND_TICKS,
            autosave_interval: AutosaveInterval::TwoMinutes,
            scroll_wheel_sensitivity: ScrollWheelSensitivity::Regular,
            movement_speed: MovementSpeed::Regular,
            enable_mouse_pan: true,
            shape_tooltip_always_on: false,
            always_multiplace: false,
            zoom_to_cursor: true,
            clear_cursor_on_delete_while_placing: true,
            enable_tunnel_smartplace: true,
            auto_tunnels: false,
            wires_layer_pick_and_delete: false,
            disable_cut_delete_warnings: false,
            rotation_by_building: true,
            display_chunk_borders: false,
            pick_miner_on_patch: true,
            map_resources_scale: 0.5,
            map_view_zoom: OVERVIEW_ZOOM,
            min_zoom: MIN_ZOOM,
        }
    }
}

impl Settings {
    /// Où s'affichent les plans épinglés ; nulle part sans la collection, dont ils viennent.
    pub fn pins_access(&self) -> BlueprintAccess {
        if self.blueprint_library {
            self.blueprint_access
        } else {
            BlueprintAccess::Off
        }
    }

    /// Fichier des paramètres : `SHAPEZ_SETTINGS`, sinon le dossier de configuration
    /// de la plateforme (`~/.config/shapez-rs/settings.json` sous Linux), ou
    /// `settings.json` dans le `localStorage` du navigateur.
    pub fn default_path() -> Option<PathBuf> {
        if cfg!(target_arch = "wasm32") {
            return Some(PathBuf::from("settings.json"));
        }
        if let Some(path) = std::env::var_os("SHAPEZ_SETTINGS") {
            return Some(PathBuf::from(path));
        }
        directories::ProjectDirs::from("", "", "shapez-rs")
            .map(|dirs| dirs.config_dir().join("settings.json"))
    }

    /// Lit `path` ; un fichier absent ou illisible donne les valeurs par défaut.
    pub fn load(path: &Path) -> Self {
        match shapez_save::disk::read(path) {
            Ok(bytes) => serde_json::from_slice::<Self>(&bytes)
                .map(Self::clamped)
                .unwrap_or_else(|e| {
                    warn!("paramètres illisibles ({}) : {e}", path.display());
                    Self::default()
                }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        shapez_save::disk::write_atomic(path, text.as_bytes())
    }

    /// Ramène les valeurs numériques dans leurs bornes.
    pub(super) fn clamped(mut self) -> Self {
        self.sound_volume = clamp_volume(self.sound_volume);
        self.music_volume = clamp_volume(self.music_volume);
        self.tick_rewind_limit = self.tick_rewind_limit.clamp(1, MAX_REWIND_TICKS);
        self.recent_codes_limit = self.recent_codes_limit.clamp(1, MAX_RECENT_CODES);
        self.map_resources_scale = if self.map_resources_scale.is_nan() {
            0.5
        } else {
            self.map_resources_scale.clamp(0.0, 1.0)
        };
        self.map_view_zoom =
            clamp_percent(self.map_view_zoom, OVERVIEW_ZOOM_PERCENT, OVERVIEW_ZOOM);
        self.min_zoom = clamp_percent(self.min_zoom, MIN_ZOOM_PERCENT, MIN_ZOOM);
        self
    }

    /// `zoom` ramené entre le dézoom maximal choisi et le zoom maximal.
    pub fn clamp_zoom(&self, zoom: f32) -> f32 {
        zoom.max(self.min_zoom).min(MAX_ZOOM)
    }
}

/// Réglage à liste de choix (`EnumSetting` du JS) : valeurs dans l'ordre de l'écran et
/// clé de traduction de chacune.
pub trait EnumChoice: Sized + Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    /// Identifiant du JS (`"two_minutes"`, `"60"`…).
    fn id(self) -> &'static str;
    /// Libellé traduit.
    fn label(self) -> String;
}

macro_rules! enum_setting {
    (
        $(#[$meta:meta])*
        $name:ident, $key:literal, default $default:ident {
            $($variant:ident = $id:literal => $value:expr),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[serde(rename = $id)]
                $variant,
            )+
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }

        impl $name {
            /// Valeur numérique du JS (`size`, `scale`, `multiplier`, secondes…).
            pub fn value(self) -> f32 {
                match self {
                    $(Self::$variant => $value,)+
                }
            }
        }

        impl EnumChoice for $name {
            const ALL: &'static [Self] = &[$(Self::$variant),+];
            fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)+
                }
            }
            fn label(self) -> String {
                if $key.is_empty() {
                    return crate::i18n::tf("port.settings.hertz", &[("amount", self.id())]);
                }
                crate::i18n::t(&format!(concat!("settings.labels.", $key, ".{}"), self.id()))
            }
        }
    };
}

enum_setting! {
    /// `uiScale` : facteur appliqué à l'échelle de l'interface.
    UiScale, "uiScale.scales", default Regular {
        SuperSmall = "super_small" => 0.6,
        Small = "small" => 0.8,
        Regular = "regular" => 1.0,
        Large = "large" => 1.05,
        Huge = "huge" => 1.1,
    }
}

enum_setting! {
    /// `refreshRate` : ticks de simulation par seconde.
    RefreshRate, "", default Hz60 {
        Hz30 = "30" => 30.0,
        Hz60 = "60" => 60.0,
        Hz120 = "120" => 120.0,
        Hz180 = "180" => 180.0,
        Hz240 = "240" => 240.0,
    }
}

/// Synchronisation verticale de l'affichage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vsync {
    /// Une image par rafraîchissement de l'écran (`Fifo`, le défaut de Bevy). Avec un
    /// écran FreeSync ou G-Sync, l'écran suit le jeu tant qu'il reste sous sa fréquence
    /// maximale.
    #[default]
    Enabled,
    /// Comme `Enabled`, mais une image en retard s'affiche tout de suite au lieu
    /// d'attendre le rafraîchissement suivant (`FifoRelaxed` quand le pilote le permet).
    /// Le limiteur de `frame_limit.rs` plafonne les images à la fréquence de l'écran,
    /// car certains pilotes ne le font pas dans ce mode.
    Adaptive,
    /// Aucune attente : le jeu affiche ses images dès qu'elles sont prêtes, l'écran à
    /// fréquence variable les suit (`Immediate`, sinon `Mailbox`).
    Disabled,
}

impl Vsync {
    pub fn present_mode(self) -> PresentMode {
        match self {
            Self::Enabled => PresentMode::Fifo,
            Self::Adaptive => PresentMode::AutoVsync,
            Self::Disabled => PresentMode::AutoNoVsync,
        }
    }
}

impl EnumChoice for Vsync {
    const ALL: &'static [Self] = &[Self::Enabled, Self::Adaptive, Self::Disabled];
    fn id(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Adaptive => "adaptive",
            Self::Disabled => "disabled",
        }
    }
    fn label(self) -> String {
        crate::i18n::t(&format!("port.settings.labels.vsync.modes.{}", self.id()))
    }
}

/// Chiffres du palier des améliorations (menu et notification d'achat).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierNumerals {
    /// I, II, III… comme dans le jeu d'origine.
    #[default]
    Roman,
    /// 1, 2, 3…
    Arabic,
}

impl EnumChoice for TierNumerals {
    const ALL: &'static [Self] = &[Self::Roman, Self::Arabic];
    fn id(self) -> &'static str {
        match self {
            Self::Roman => "roman",
            Self::Arabic => "arabic",
        }
    }
    fn label(self) -> String {
        crate::i18n::t(&format!(
            "port.settings.labels.upgradeTierNumerals.numerals.{}",
            self.id()
        ))
    }
}

/// Interface des plans épinglés depuis la collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlueprintAccess {
    #[default]
    Off,
    /// Une seconde page de la barre des bâtiments.
    Pages,
    /// Une roue autour du curseur, tant que la touche est maintenue.
    Wheel,
    /// Un tiroir au bord droit de l'écran.
    Drawer,
    /// Une grille au-dessus d'une case de la barre des bâtiments.
    Menu,
}

impl EnumChoice for BlueprintAccess {
    const ALL: &'static [Self] = &[
        Self::Off,
        Self::Pages,
        Self::Wheel,
        Self::Drawer,
        Self::Menu,
    ];
    fn id(self) -> &'static str {
        match self {
            Self::Off => "disabled",
            Self::Pages => "pages",
            Self::Wheel => "wheel",
            Self::Drawer => "drawer",
            Self::Menu => "menu",
        }
    }
    fn label(self) -> String {
        crate::i18n::t(&format!(
            "port.settings.labels.blueprintAccess.styles.{}",
            self.id()
        ))
    }
}

/// Place des formes récentes dans le dialogue des signaux constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecentCodesPosition {
    /// En tête de la grille des objets prédéfinis, comme le mod « Recent Codes ».
    #[default]
    GridStart,
    /// Dans une grille à part, sous celle des objets prédéfinis, qui ne change pas.
    Separate,
}

impl EnumChoice for RecentCodesPosition {
    const ALL: &'static [Self] = &[Self::GridStart, Self::Separate];
    fn id(self) -> &'static str {
        match self {
            Self::GridStart => "gridStart",
            Self::Separate => "separate",
        }
    }
    fn label(self) -> String {
        crate::i18n::t(&format!(
            "port.settings.labels.recentCodesPosition.positions.{}",
            self.id()
        ))
    }
}

enum_setting! {
    /// `autosaveInterval` : secondes entre deux sauvegardes, 0 = désactivé.
    AutosaveInterval, "autosaveInterval.intervals", default TwoMinutes {
        OneMinute = "one_minute" => 60.0,
        TwoMinutes = "two_minutes" => 120.0,
        FiveMinutes = "five_minutes" => 300.0,
        TenMinutes = "ten_minutes" => 600.0,
        TwentyMinutes = "twenty_minutes" => 1200.0,
        Disabled = "disabled" => 0.0,
    }
}

enum_setting! {
    /// `scrollWheelSensitivity` : multiplicateur du zoom à la molette.
    ScrollWheelSensitivity, "scrollWheelSensitivity.sensitivity", default Regular {
        SuperSlow = "super_slow" => 0.25,
        Slow = "slow" => 0.5,
        Regular = "regular" => 1.0,
        Fast = "fast" => 2.0,
        SuperFast = "super_fast" => 4.0,
    }
}

enum_setting! {
    /// `movementSpeed` : multiplicateur du déplacement au clavier.
    MovementSpeed, "movementSpeed.speeds", default Regular {
        SuperSlow = "super_slow" => 0.25,
        Slow = "slow" => 0.5,
        Regular = "regular" => 1.0,
        Fast = "fast" => 2.0,
        SuperFast = "super_fast" => 4.0,
        ExtremelyFast = "extremely_fast" => 8.0,
    }
}

/// Volume ramené entre 0 et 1 (les curseurs des options sont continus, comme le
/// `RangeSetting` du JS).
pub fn clamp_volume(v: f32) -> f32 {
    if v.is_nan() {
        return 1.0;
    }
    v.clamp(0.0, 1.0)
}

/// Fraction ramenée entre les bornes `min` et `max`, données en pourcentage ; `default`
/// si elle n'est pas un nombre.
fn clamp_percent(value: f32, (min, max): (u32, u32), default: f32) -> f32 {
    if value.is_nan() {
        return default;
    }
    value.clamp(min as f32 / 100.0, max as f32 / 100.0)
}

/// Langue des paramètres au lancement : une autre demande de relancer le jeu.
#[derive(Resource, Debug, Clone)]
pub struct LaunchLanguage(pub Option<String>);

/// Emplacement du fichier, `None` si la plateforme n'en fournit pas.
#[derive(Resource, Debug, Clone)]
pub struct SettingsPath(pub Option<PathBuf>);

#[derive(Debug)]
pub struct SettingsPlugin {
    pub settings: Settings,
    pub path: Option<PathBuf>,
}

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.settings.clone())
            .insert_resource(SettingsPath(self.path.clone()))
            .insert_resource(LaunchLanguage(self.settings.language.clone()))
            .add_systems(
                Update,
                (
                    save_settings,
                    (
                        toggle_fullscreen.run_if(not(capturing_key)),
                        apply_fullscreen,
                    )
                        .chain(),
                    apply_vsync,
                ),
            );
    }
}

/// Enregistre les paramètres quand ils changent.
fn save_settings(settings: Res<Settings>, path: Res<SettingsPath>) {
    if !settings.is_changed() || settings.is_added() {
        return;
    }
    if let Some(path) = &path.0
        && let Err(e) = settings.save(path)
    {
        warn!("paramètres non enregistrés ({}) : {e}", path.display());
    }
}

/// La touche du plein écran (F11 par défaut, réassignable) bascule le réglage
/// « Plein écran », partout, menus compris ; [`apply_fullscreen`] suit. Elle attend
/// pendant que l'écran des contrôles capture une touche, qui peut être celle-ci.
pub(crate) fn toggle_fullscreen(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut settings: ResMut<Settings>,
) {
    if keys.is_some_and(|keys| just_pressed(&keys, Action::ToggleFullscreen)) {
        settings.fullscreen = !settings.fullscreen;
    }
}

fn apply_fullscreen(settings: Res<Settings>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    let wanted = if settings.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    } else {
        WindowMode::Windowed
    };
    if window.mode != wanted {
        window.mode = wanted;
    }
}

/// Applique la synchronisation verticale sans relancer le jeu.
fn apply_vsync(settings: Res<Settings>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    let wanted = settings.vsync.present_mode();
    if window.present_mode != wanted {
        window.present_mode = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F11 bascule le réglage dans les deux sens.
    #[test]
    fn fullscreen_key_toggles_the_setting() {
        let mut app = App::new();
        app.insert_resource(Settings::default())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle_fullscreen);
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.release(KeyCode::F11);
            keys.press(KeyCode::F11);
            app.update();
        };
        app.update();
        assert!(!app.world().resource::<Settings>().fullscreen);
        press(&mut app);
        assert!(app.world().resource::<Settings>().fullscreen);
        press(&mut app);
        assert!(!app.world().resource::<Settings>().fullscreen);
    }

    #[test]
    fn settings_round_trip_and_fill_missing_fields() {
        let dir = std::env::temp_dir().join(format!("shapez-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = Settings {
            language: Some("de".into()),
            sound_volume: 0.3,
            music_volume: 0.0,
            fullscreen: true,
            theme: ThemeId::Light,
            follow_system_theme: true,
            color_blind: true,
            keybindings: BTreeMap::from([("pipette".into(), "KeyH".into())]),
            ui_scale: UiScale::Huge,
            refresh_rate: RefreshRate::Hz120,
            vsync: Vsync::Disabled,
            upgrade_tier_numerals: TierNumerals::Arabic,
            upright_trash: true,
            autosave_interval: AutosaveInterval::Disabled,
            movement_speed: MovementSpeed::ExtremelyFast,
            vignette: false,
            map_resources_scale: 0.8,
            map_view_zoom: 0.5,
            tick_rewind_limit: 12,
            min_zoom: 0.05,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        std::fs::write(&path, r#"{"musicVolume": 7}"#).unwrap();
        let partial = Settings::load(&path);
        assert_eq!(partial.music_volume, 1.0);
        assert_eq!(partial.sound_volume, 1.0);
        assert_eq!(partial.language, None);
        assert_eq!(partial.autosave_interval, AutosaveInterval::TwoMinutes);
        assert!(partial.vignette);
        assert!(!partial.follow_system_theme);
        assert_eq!(partial.upgrade_tier_numerals, TierNumerals::Roman);
        assert!(!partial.upright_trash);
        assert_eq!(partial.map_view_zoom, OVERVIEW_ZOOM);
        assert_eq!(partial.tick_rewind_limit, 60);

        for (saved, loaded) in [(0, 1), (30, 30), (500, 60)] {
            std::fs::write(&path, format!(r#"{{"tickRewindLimit": {saved}}}"#)).unwrap();
            assert_eq!(Settings::load(&path).tick_rewind_limit, loaded);
        }
        assert_eq!(partial.recent_codes_limit, 15);
        for (saved, loaded) in [(0, 1), (20, 20), (500, MAX_RECENT_CODES)] {
            std::fs::write(&path, format!(r#"{{"recentCodesLimit": {saved}}}"#)).unwrap();
            assert_eq!(Settings::load(&path).recent_codes_limit, loaded);
        }
        assert_eq!(partial.min_zoom, MIN_ZOOM);

        for (saved, map_view, min) in [("0", 0.2, 0.01), ("7", 1.0, 0.5)] {
            let text = format!(r#"{{"mapViewZoom": {saved}, "minZoom": {saved}}}"#);
            std::fs::write(&path, text).unwrap();
            let settings = Settings::load(&path);
            assert_eq!((settings.map_view_zoom, settings.min_zoom), (map_view, min));
        }

        // Identifiants du JS dans le fichier.
        let text = serde_json::to_string(&Settings::default()).unwrap();
        assert!(
            text.contains(r#""autosaveInterval":"two_minutes""#),
            "{text}"
        );
        assert!(text.contains(r#""refreshRate":"60""#), "{text}");
        assert!(text.contains(r#""vsync":"enabled""#), "{text}");

        std::fs::write(&path, "pas du json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn volumes_stay_between_zero_and_one() {
        assert_eq!(clamp_volume(0.34), 0.34);
        assert_eq!(clamp_volume(1.5), 1.0);
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(f32::NAN), 1.0);
        assert!((clamp_volume(0.7) - 0.7).abs() < 1e-6);
    }
}
