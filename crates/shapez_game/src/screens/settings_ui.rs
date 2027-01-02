//! Écran des options (port de `states/settings.js` et `css/states/settings.scss`) :
//! en-tête « ← OPTIONS », barre latérale des catégories (Général, Interface utilisateur,
//! Performance, Avancé), accès aux contrôles, aux mods et à « À propos », pied de version,
//! et une ligne par réglage de `profile/application_settings.js`, dans le même ordre.
//! L'en-tête porte aussi l'import et l'export, propres au portage
//! ([`super::config_transfer`]).
//!
//! La recherche de l'en-tête, propre au portage, porte sur toutes les catégories à la fois.
//!
//! Les réglages s'enregistrent dès qu'ils changent (`settings::save_settings`). La langue
//! n'est prise en compte qu'au prochain lancement : le dialogue `restartRequired`
//! l'annonce, comme dans le jeu d'origine.

use bevy::{
    prelude::*,
    text::EditableText,
    ui::Checked,
    ui_widgets::{Activate, ScrollArea, ValueChange},
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{LANGUAGES, language_by_id, t, tf},
    input::camera::{MIN_ZOOM_PERCENT, OVERVIEW_ZOOM_PERCENT},
    persistence::{
        config_files::ConfigKind,
        settings::{
            AutosaveInterval, BlueprintAccess, EnumChoice, LaunchLanguage, MAX_RECENT_CODES,
            MAX_REWIND_TICKS, MovementSpeed, RecentCodesPosition, RefreshRate,
            ScrollWheelSensitivity, Settings, TierNumerals, UiScale, Vsync,
        },
    },
    screens::config_transfer::spawn_transfer_buttons,
    state::{MenuOverlay, Screen, screen_back},
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, InGameDialog, Palette, RADIUS, SearchQuery,
        UiPalette, clear_field, colors, font, search_matches, spawn_header_search,
    },
};

#[derive(Debug, Default)]
pub struct SettingsUiPlugin;

impl Plugin for SettingsUiPlugin {
    fn build(&self, app: &mut App) {
        // L'écran s'ouvre depuis le menu principal (état `Settings`) ou par-dessus la
        // partie (overlay `Settings` du menu pause).
        app.init_resource::<View>()
            .add_systems(Update, sync_screen)
            .add_systems(
                Update,
                (back_on_escape, rebuild, update_slider_texts, update_toggles)
                    .chain()
                    .after(sync_screen)
                    .run_if(Screen::Settings.shown()),
            )
            .add_observer(on_activate)
            .add_observer(on_toggle)
            .add_observer(on_slide);
    }
}

// ---------------------------------------------------------------------------
// Catalogue des réglages

/// Catégories de la barre latérale (`enumCategories`), dans l'ordre du JS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Category {
    #[default]
    General,
    UserInterface,
    Performance,
    Advanced,
}

impl Category {
    const ALL: [Self; 4] = [
        Self::General,
        Self::UserInterface,
        Self::Performance,
        Self::Advanced,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::UserInterface => "userInterface",
            Self::Performance => "performance",
            Self::Advanced => "advanced",
        }
    }
}

/// Réglage à liste de choix : libellés, valeur courante et choix.
trait ChoiceField: Sync {
    fn labels(&self) -> Vec<String>;
    fn index(&self, settings: &Settings) -> usize;
    fn select(&self, settings: &mut Settings, index: usize);
}

/// Réglage dont les valeurs implémentent [`EnumChoice`].
struct EnumField<T> {
    get: fn(&Settings) -> T,
    field: fn(&mut Settings) -> &mut T,
}

impl<T: EnumChoice + Sync> ChoiceField for EnumField<T> {
    fn labels(&self) -> Vec<String> {
        T::ALL.iter().map(|v| v.label()).collect()
    }

    fn index(&self, settings: &Settings) -> usize {
        let current = (self.get)(settings);
        T::ALL.iter().position(|&v| v == current).unwrap_or(0)
    }

    fn select(&self, settings: &mut Settings, index: usize) {
        if let Some(&value) = T::ALL.get(index) {
            *(self.field)(settings) = value;
        }
    }
}

/// Langue : celle du système (`auto-detect` du JS) puis les langues du jeu.
struct LanguageField;

/// Langues proposées, `None` = langue du système.
fn language_choices() -> Vec<Option<&'static str>> {
    std::iter::once(None)
        .chain(LANGUAGES.iter().map(|l| Some(l.id)))
        .collect()
}

fn language_label(id: Option<&str>) -> String {
    match id.and_then(language_by_id) {
        Some(language) => language.name.to_owned(),
        None => t("port.settings.systemLanguage"),
    }
}

impl ChoiceField for LanguageField {
    fn labels(&self) -> Vec<String> {
        language_choices().into_iter().map(language_label).collect()
    }

    fn index(&self, settings: &Settings) -> usize {
        language_choices()
            .iter()
            .position(|c| *c == settings.language.as_deref())
            .unwrap_or(0)
    }

    fn select(&self, settings: &mut Settings, index: usize) {
        if let Some(choice) = language_choices().get(index) {
            settings.language = choice.map(str::to_owned);
        }
    }
}

/// Thème : celui du système (propre au portage, voir `system_theme.rs`) puis ceux du jeu.
struct ThemeField;

/// Thèmes proposés, `None` = thème du système.
fn theme_choices() -> impl Iterator<Item = Option<ThemeId>> {
    std::iter::once(None).chain(ThemeId::ALL.into_iter().map(Some))
}

impl ChoiceField for ThemeField {
    fn labels(&self) -> Vec<String> {
        theme_choices()
            .map(|choice| match choice {
                // Absent des traductions du jeu d'origine.
                Some(ThemeId::Oled) => t("port.settings.oledTheme"),
                Some(theme) => t(&format!("settings.labels.theme.themes.{}", theme.id())),
                None => t("port.settings.systemTheme"),
            })
            .collect()
    }

    fn index(&self, settings: &Settings) -> usize {
        let current = (!settings.follow_system_theme).then_some(settings.theme);
        theme_choices().position(|c| c == current).unwrap_or(0)
    }

    fn select(&self, settings: &mut Settings, index: usize) {
        if let Some(choice) = theme_choices().nth(index) {
            settings.follow_system_theme = choice.is_none();
            if let Some(theme) = choice {
                settings.theme = theme;
            }
        }
    }
}

/// Contrôle d'une ligne : interrupteur (`BoolSetting`), curseur en pourcentage
/// (`RangeSetting`), curseur de nombres entiers (propre au portage) ou liste de choix
/// (`EnumSetting`).
#[derive(Clone, Copy)]
enum Kind {
    Toggle {
        get: fn(&Settings) -> bool,
        field: fn(&mut Settings) -> &mut bool,
    },
    Range {
        get: fn(&Settings) -> f32,
        field: fn(&mut Settings) -> &mut f32,
    },
    Count {
        min: u32,
        max: u32,
        /// Clé de traduction de la valeur affichée, avec `<amount>`.
        unit: &'static str,
        get: fn(&Settings) -> u32,
        field: fn(&mut Settings) -> &mut u32,
    },
    /// Fraction réglée de 1 % en 1 %, entre deux bornes en pourcentage.
    Percent {
        bounds: (u32, u32),
        get: fn(&Settings) -> f32,
        field: fn(&mut Settings) -> &mut f32,
    },
    Choice(&'static dyn ChoiceField),
}

impl Kind {
    /// Texte affiché à gauche d'un curseur ; `None` pour les autres contrôles.
    fn slider_label(self, settings: &Settings) -> Option<String> {
        match self {
            Self::Range { get, .. } | Self::Percent { get, .. } => {
                Some(percent_label(get(settings)))
            }
            Self::Count { unit, get, .. } => {
                Some(tf(unit, &[("amount", &get(settings).to_string())]))
            }
            Self::Toggle { .. } | Self::Choice(_) => None,
        }
    }
}

/// Un réglage de l'écran : identifiant du JS (clés `settings.labels.<id>`), catégorie et
/// contrôle.
struct Def {
    id: &'static str,
    category: Category,
    kind: Kind,
}

macro_rules! toggle {
    ($field:ident) => {
        Kind::Toggle {
            get: |s| s.$field,
            field: |s| &mut s.$field,
        }
    };
}

macro_rules! range {
    ($field:ident) => {
        Kind::Range {
            get: |s| s.$field,
            field: |s| &mut s.$field,
        }
    };
}

macro_rules! percent {
    ($field:ident, $bounds:expr) => {
        Kind::Percent {
            bounds: $bounds,
            get: |s| s.$field,
            field: |s| &mut s.$field,
        }
    };
}

macro_rules! choice {
    ($ty:ty, $field:ident) => {
        Kind::Choice(&EnumField::<$ty> {
            get: |s| s.$field,
            field: |s| &mut s.$field,
        })
    };
}

const fn def(id: &'static str, category: Category, kind: Kind) -> Def {
    Def { id, category, kind }
}

/// Tous les réglages affichés, dans l'ordre de `initializeSettings` (JS) : chaque
/// catégorie les montre dans cet ordre.
static SETTINGS: &[Def] = {
    use Category::*;
    &[
        def("language", General, Kind::Choice(&LanguageField)),
        def("uiScale", UserInterface, choice!(UiScale, ui_scale)),
        def("soundVolume", General, range!(sound_volume)),
        def("musicVolume", General, range!(music_volume)),
        def("fullscreen", General, toggle!(fullscreen)),
        def("enableColorBlindHelper", General, toggle!(color_blind)),
        def("offerHints", UserInterface, toggle!(offer_hints)),
        def("theme", UserInterface, Kind::Choice(&ThemeField)),
        def(
            "autosaveInterval",
            Advanced,
            choice!(AutosaveInterval, autosave_interval),
        ),
        def(
            "scrollWheelSensitivity",
            Advanced,
            choice!(ScrollWheelSensitivity, scroll_wheel_sensitivity),
        ),
        def(
            "movementSpeed",
            Advanced,
            choice!(MovementSpeed, movement_speed),
        ),
        def("enableMousePan", Advanced, toggle!(enable_mouse_pan)),
        def(
            "shapeTooltipAlwaysOn",
            Advanced,
            toggle!(shape_tooltip_always_on),
        ),
        def("alwaysMultiplace", Advanced, toggle!(always_multiplace)),
        def("zoomToCursor", Advanced, toggle!(zoom_to_cursor)),
        def(
            "clearCursorOnDeleteWhilePlacing",
            Advanced,
            toggle!(clear_cursor_on_delete_while_placing),
        ),
        def(
            "enableTunnelSmartplace",
            Advanced,
            toggle!(enable_tunnel_smartplace),
        ),
        def("autoTunnels", Advanced, toggle!(auto_tunnels)),
        def(
            "wiresLayerPickAndDelete",
            Advanced,
            toggle!(wires_layer_pick_and_delete),
        ),
        def("vignette", UserInterface, toggle!(vignette)),
        def(
            "compactBuildingInfo",
            UserInterface,
            toggle!(compact_building_info),
        ),
        def("waypointShapes", UserInterface, toggle!(waypoint_shapes)),
        def(
            "machineUtilization",
            UserInterface,
            toggle!(machine_utilization),
        ),
        def(
            "displaysOnWiresLayer",
            UserInterface,
            toggle!(displays_on_wires_layer),
        ),
        def(
            "upgradeTierNumerals",
            UserInterface,
            choice!(TierNumerals, upgrade_tier_numerals),
        ),
        def("uprightTrash", UserInterface, toggle!(upright_trash)),
        def(
            "blueprintLibrary",
            UserInterface,
            toggle!(blueprint_library),
        ),
        def(
            "blueprintAccess",
            UserInterface,
            choice!(BlueprintAccess, blueprint_access),
        ),
        def("recentCodes", UserInterface, toggle!(recent_codes)),
        def(
            "recentCodesLimit",
            UserInterface,
            Kind::Count {
                min: 1,
                max: MAX_RECENT_CODES,
                unit: "port.settings.shapes",
                get: |s| s.recent_codes_limit,
                field: |s| &mut s.recent_codes_limit,
            },
        ),
        def(
            "recentCodesPosition",
            UserInterface,
            choice!(RecentCodesPosition, recent_codes_position),
        ),
        def(
            "disableCutDeleteWarnings",
            Advanced,
            toggle!(disable_cut_delete_warnings),
        ),
        def(
            "rotationByBuilding",
            Advanced,
            toggle!(rotation_by_building),
        ),
        def(
            "displayChunkBorders",
            Advanced,
            toggle!(display_chunk_borders),
        ),
        def("pickMinerOnPatch", Advanced, toggle!(pick_miner_on_patch)),
        def("mapResourcesScale", Advanced, range!(map_resources_scale)),
        def(
            "mapViewZoom",
            Advanced,
            percent!(map_view_zoom, OVERVIEW_ZOOM_PERCENT),
        ),
        def("minZoom", Advanced, percent!(min_zoom, MIN_ZOOM_PERCENT)),
        def(
            "refreshRate",
            Performance,
            choice!(RefreshRate, refresh_rate),
        ),
        def(
            "lowQualityMapResources",
            Performance,
            toggle!(low_quality_map_resources),
        ),
        def("disableTileGrid", Performance, toggle!(disable_tile_grid)),
        def(
            "lowQualityTextures",
            Performance,
            toggle!(low_quality_textures),
        ),
        def("simplifiedBelts", Performance, toggle!(simplified_belts)),
        // Réglages du portage, après ceux du jeu d'origine.
        def("tickRewind", Performance, toggle!(tick_rewind)),
        def(
            "tickRewindLimit",
            Performance,
            Kind::Count {
                min: 1,
                max: MAX_REWIND_TICKS,
                unit: "port.settings.ticks",
                get: |s| s.tick_rewind_limit,
                field: |s| &mut s.tick_rewind_limit,
            },
        ),
        def("vsync", Performance, choice!(Vsync, vsync)),
    ]
};

/// Réglages absents du jeu d'origine : leurs textes sont sous `port.settings.labels`.
const PORT_SETTINGS: &[&str] = &[
    "mapViewZoom",
    "minZoom",
    "waypointShapes",
    "machineUtilization",
    "displaysOnWiresLayer",
    "upgradeTierNumerals",
    "uprightTrash",
    "blueprintLibrary",
    "blueprintAccess",
    "recentCodes",
    "recentCodesLimit",
    "recentCodesPosition",
    "autoTunnels",
    "wiresLayerPickAndDelete",
    "tickRewind",
    "tickRewindLimit",
    "vsync",
];

/// Texte `field` (`title`, `description`) du réglage `id`.
fn label(id: &str, field: &str) -> String {
    if PORT_SETTINGS.contains(&id) {
        t(&format!("port.settings.labels.{id}.{field}"))
    } else {
        t(&format!("settings.labels.{id}.{field}"))
    }
}

/// Réglages d'une catégorie, avec leur indice dans [`SETTINGS`].
fn settings_of(category: Category) -> impl Iterator<Item = (usize, &'static Def)> {
    SETTINGS
        .iter()
        .enumerate()
        .filter(move |(_, d)| d.category == category)
}

/// Textes d'un réglage où chercher : titre, description et choix proposés.
fn search_texts(def: &Def) -> Vec<String> {
    let mut texts = vec![label(def.id, "title"), label(def.id, "description")];
    if let Kind::Choice(field) = def.kind {
        texts.extend(field.labels());
    }
    texts
}

/// Réglages trouvés, par catégorie dans l'ordre de la barre latérale. Les catégories sans
/// résultat sont absentes.
fn search(query: &str) -> Vec<(Category, Vec<(usize, &'static Def)>)> {
    Category::ALL
        .into_iter()
        .map(|category| {
            let found = settings_of(category)
                .filter(|(_, def)| search_matches(query, &search_texts(def)))
                .collect::<Vec<_>>();
            (category, found)
        })
        .filter(|(_, found)| !found.is_empty())
        .collect()
}

/// Fraction en pourcentage entier.
fn to_percent(value: f32) -> u32 {
    (value * 100.0).round() as u32
}

fn percent_label(value: f32) -> String {
    tf(
        "settings.rangeSliderPercentage",
        &[("amount", &to_percent(value).to_string())],
    )
}

/// Pied de la barre latérale : « version @ build » (`renderBuildText`).
fn version_label() -> String {
    let badge = if cfg!(debug_assertions) {
        "dev"
    } else {
        "prod"
    };
    format!(
        "{} @ {} @ Shapez.rust",
        env!("CARGO_PKG_VERSION"),
        t(&format!("settings.versionBadges.{badge}"))
    )
}

// ---------------------------------------------------------------------------
// Construction de l'écran

/// Catégorie affichée, et demande de reconstruction (après un choix dans une liste ou
/// l'import d'un fichier).
#[derive(Resource, Debug, Default)]
pub(super) struct View {
    category: Category,
    pub(super) dirty: bool,
}

/// Racine de l'écran ; retient ce qui a servi à le construire.
#[derive(Component, Debug, Default)]
struct SettingsScreen {
    /// Cadre (en-tête et panneau) : son thème, et l'entité où va le contenu.
    frame: Option<(ThemeId, Entity)>,
    /// Contenu (barre latérale et liste) : catégorie et recherche.
    content: Option<(Category, String)>,
}

/// Champ de recherche de l'en-tête.
#[derive(Component, Debug)]
struct SettingsSearch;

/// Liste défilante des réglages.
#[derive(Component, Debug)]
struct SettingsList;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Back,
    Category(Category),
    Keybindings,
    Mods,
    About,
    /// Ouvre le dialogue de choix du réglage `SETTINGS[i]`.
    Choose(usize),
}

/// Interrupteur ou curseur du réglage `SETTINGS[i]`.
#[derive(Component, Debug, Clone, Copy)]
struct Widget(usize);

/// Valeur affichée à gauche du curseur `SETTINGS[i]`.
#[derive(Component, Debug, Clone, Copy)]
struct SliderText(usize);

/// Crée ou retire l'écran selon l'état et l'overlay.
fn sync_screen(
    mut commands: Commands,
    state: Res<State<AppState>>,
    overlay: Res<MenuOverlay>,
    screens: Query<Entity, With<SettingsScreen>>,
    mut view: ResMut<View>,
    ui: UiPalette,
) {
    let visible = Screen::Settings.visible(*state.get(), *overlay);
    if visible && screens.is_empty() {
        // Comme le JS, l'écran s'ouvre sur la première catégorie.
        *view = View::default();
        commands.spawn((SettingsScreen::default(), ui_kit::screen_root(ui.get())));
    } else if !visible {
        for screen in &screens {
            commands.entity(screen).despawn();
        }
    }
}

/// (Re)construit le cadre quand le thème change, et le contenu quand la catégorie, la
/// recherche ou une valeur de liste change : le champ de recherche garde ainsi son curseur
/// pendant la frappe.
fn rebuild(
    mut commands: Commands,
    mut screen: Single<(Entity, &mut SettingsScreen, &mut BackgroundColor)>,
    mut view: ResMut<View>,
    settings: Res<Settings>,
    state: Res<State<AppState>>,
    lists: Query<&ScrollPosition, With<SettingsList>>,
    search: Query<&SearchQuery, With<SettingsSearch>>,
) {
    let query = search.iter().next().cloned().unwrap_or_default().0;
    let (root, ref mut screen, ref mut background) = *screen;
    let frame = screen
        .frame
        .filter(|&(theme, _)| theme == settings.theme)
        .map(|(_, content)| content);
    let same_list = screen
        .content
        .as_ref()
        .is_some_and(|(category, text)| *category == view.category && *text == query);
    if frame.is_some() && same_list && !view.dirty {
        return;
    }
    // Un choix dans une liste reconstruit les mêmes lignes : garder le défilement.
    let scroll = if same_list {
        lists.iter().next().cloned().unwrap_or_default()
    } else {
        ScrollPosition::default()
    };
    view.dirty = false;
    let palette = ui_kit::palette(settings.theme);
    let content = frame.unwrap_or_else(|| {
        background.0 = palette.page_bg;
        spawn_frame(&mut commands, root, palette, &query)
    });
    screen.frame = Some((settings.theme, content));
    let in_game = *state.get() == AppState::InGame;
    let category = view.category;
    // La recherche porte sur toutes les catégories : aucune n'est active.
    let active = query.trim().is_empty().then_some(category);
    commands
        .entity(content)
        .despawn_children()
        .with_children(|p| {
            spawn_sidebar(p, settings.theme, active, in_game);
            spawn_list(p, palette, &settings, category, &query, scroll);
        });
    screen.content = Some((category, query));
}

/// En-tête et panneau de l'écran ; renvoie l'entité où va le contenu.
fn spawn_frame(commands: &mut Commands, root: Entity, palette: &Palette, query: &str) -> Entity {
    let content = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(5.0));
                n.column_gap = s.px(10.0);
            }),
        ))
        .id();
    commands.entity(root).despawn_children().with_children(|p| {
        p.spawn(ui_kit::screen_header()).with_children(|header| {
            header
                .spawn(ui_kit::header_side(JustifyContent::FlexStart))
                .with_children(|side| {
                    side.spawn((Action::Back, ui_kit::back_button()));
                    side.spawn(ui_kit::screen_title(t("settings.title"), palette));
                });
            spawn_header_search(
                header,
                palette,
                SettingsSearch,
                t("port.settingsScreen.search"),
                query,
            );
            spawn_transfer_buttons(header, ConfigKind::Settings);
        });
        p.spawn(ui_kit::screen_panel(palette)).add_child(content);
    });
    content
}

fn spawn_sidebar(
    parent: &mut ChildSpawnerCommands,
    theme: ThemeId,
    active: Option<Category>,
    in_game: bool,
) {
    let palette = ui_kit::palette(theme);
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(265.0);
                n.row_gap = s.px(3.0);
            }),
        ))
        .with_children(|bar| {
            for category in Category::ALL {
                bar.spawn((
                    Action::Category(category),
                    ui_kit::side_tab(
                        t(&format!("settings.categories.{}", category.id())),
                        Some(category) == active,
                        palette,
                    ),
                ));
            }
            bar.spawn((
                Action::Keybindings,
                ui_kit::side_tab(t("keybindings.title"), false, palette),
            ));
            // Les mods et « À propos » sont des états à part : en partie, y aller
            // quitterait la partie, ils sont donc masqués.
            if !in_game {
                bar.spawn((Action::Mods, mods_tab(theme)));
            }
            bar.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    margin: UiRect::top(auto()),
                    ..default()
                },
                ScaledNode::new(|n, s| n.row_gap = s.px(3.0)),
            ))
            .with_children(|other| {
                if !in_game {
                    other.spawn((
                        Action::About,
                        ui_kit::side_tab(t("about.title"), false, palette),
                    ));
                }
                other.spawn((
                    ui_kit::text(version_label(), font::SMALL, VERSION_COLOR),
                    ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(7.0))),
                ));
            });
        });
}

/// `.buildVersion`.
const VERSION_COLOR: Color = Color::srgb_u8(0xaa, 0xad, 0xaf);
/// `lighten($modsColor, 38)` : fond du bouton des mods.
const MODS_TAB_BG: Color = Color::srgb_u8(0xfa, 0xe1, 0xfc);
/// Le même en thème OLED, qui évite les grands aplats clairs.
const MODS_TAB_BG_OLED: Color = Color::srgb_u8(0x2a, 0x0c, 0x2d);

/// Bouton rose des mods avec la pastille « NEW! » (`button.manageMods`).
fn mods_tab(theme: ThemeId) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        bevy::ui_widgets::ActivateOnPress,
        bevy::picking::hover::Hovered::default(),
        ui_kit::HoverFade::default(),
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::new(s.px(5.0), s.px(2.5), s.px(2.5), s.px(2.5));
            n.border_radius = BorderRadius::all(s.px(3.0));
        }),
        BackgroundColor(match theme {
            ThemeId::Dark | ThemeId::Light => MODS_TAB_BG,
            ThemeId::Oled => MODS_TAB_BG_OLED,
        }),
        children![
            ui_kit::text(
                ui_kit::upper(t("mods.title")),
                font::TEXT * 0.85,
                colors::MODS
            ),
            (
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::axes(s.px(3.0), s.px(0.0));
                    n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
                }),
                BackgroundColor(colors::MODS),
                children![ui_kit::text(
                    ui_kit::upper(t("settings.newBadge")),
                    font::TEXT * 0.85,
                    Color::WHITE,
                )],
            ),
        ],
    )
}

fn spawn_list(
    parent: &mut ChildSpawnerCommands,
    palette: &Palette,
    settings: &Settings,
    category: Category,
    query: &str,
    scroll: ScrollPosition,
) {
    parent
        .spawn(Node {
            flex_grow: 1.0,
            min_width: px(0),
            min_height: px(0),
            ..default()
        })
        .with_children(|area| {
            let list = area
                .spawn((
                    SettingsList,
                    ScrollArea,
                    scroll,
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.row_gap = s.px(5.0);
                        n.padding = UiRect::right(s.px(10.0));
                    }),
                ))
                .with_children(|list| {
                    if query.trim().is_empty() {
                        for (index, def) in settings_of(category) {
                            spawn_row(list, palette, settings, index, def);
                        }
                        return;
                    }
                    let found = search(query);
                    if found.is_empty() {
                        list.spawn(ui_kit::text(
                            t("port.settingsScreen.noResult"),
                            font::PLAIN,
                            palette.text_dim,
                        ));
                    }
                    for (category, rows) in found {
                        list.spawn((
                            ui_kit::text(
                                ui_kit::upper(t(&format!("settings.categories.{}", category.id()))),
                                font::TEXT,
                                palette.heading,
                            ),
                            ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(5.0))),
                        ));
                        for (index, def) in rows {
                            spawn_row(list, palette, settings, index, def);
                        }
                    }
                })
                .id();
            area.spawn(ui_kit::list_scrollbar(list, palette));
        });
}

fn spawn_row(
    list: &mut ChildSpawnerCommands,
    palette: &Palette,
    settings: &Settings,
    index: usize,
    def: &Def,
) {
    let control = ui_kit::spawn_setting_row(
        list,
        palette,
        label(def.id, "title"),
        label(def.id, "description"),
    );
    let mut commands = list.commands();
    match def.kind {
        Kind::Toggle { get, .. } => {
            commands.spawn((
                Widget(index),
                ui_kit::toggle(get(settings)),
                ChildOf(control),
            ));
        }
        Kind::Range { .. } | Kind::Count { .. } | Kind::Percent { .. } => {
            commands.spawn((
                SliderText(index),
                ui_kit::text(
                    def.kind.slider_label(settings).unwrap_or_default(),
                    font::PLAIN,
                    palette.text,
                ),
                ScaledNode::new(|n, s| n.margin = UiRect::right(s.px(2.0))),
                ChildOf(control),
            ));
            let mut slider = commands.spawn((Widget(index), ChildOf(control)));
            match def.kind {
                Kind::Range { get, .. } => {
                    slider.insert(ui_kit::slider(get(settings)));
                }
                Kind::Count { min, max, get, .. } => {
                    slider.insert(ui_kit::count_slider(get(settings), min, max));
                }
                Kind::Percent { bounds, get, .. } => {
                    let (min, max) = bounds;
                    slider.insert(ui_kit::count_slider(to_percent(get(settings)), min, max));
                }
                Kind::Toggle { .. } | Kind::Choice(_) => {}
            }
        }
        Kind::Choice(field) => {
            let labels = field.labels();
            let current = labels
                .get(field.index(settings))
                .cloned()
                .unwrap_or_default();
            commands.spawn((
                Action::Choose(index),
                ui_kit::enum_button(current, palette),
                ChildOf(control),
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Réactions

fn update_slider_texts(settings: Res<Settings>, mut texts: Query<(&SliderText, &mut Text)>) {
    if !settings.is_changed() {
        return;
    }
    for (&SliderText(index), mut text) in &mut texts {
        if let Some(label) = SETTINGS[index].kind.slider_label(&settings)
            && text.0 != label
        {
            text.0 = label;
        }
    }
}

/// Les interrupteurs suivent les réglages changés hors de l'écran (F11 pour le plein
/// écran).
fn update_toggles(
    settings: Res<Settings>,
    toggles: Query<(Entity, &Widget, Has<Checked>)>,
    mut commands: Commands,
) {
    if !settings.is_changed() {
        return;
    }
    for (entity, &Widget(index), checked) in &toggles {
        if let Kind::Toggle { get, .. } = SETTINGS[index].kind
            && get(&settings) != checked
        {
            if checked {
                commands.entity(entity).remove::<Checked>();
            } else {
                commands.entity(entity).insert(Checked);
            }
        }
    }
}

fn on_toggle(
    change: On<ValueChange<bool>>,
    widgets: Query<&Widget>,
    settings: Option<ResMut<Settings>>,
) {
    let (Ok(&Widget(index)), Some(mut settings)) = (widgets.get(change.source), settings) else {
        return;
    };
    if let Kind::Toggle { field, .. } = SETTINGS[index].kind {
        *field(&mut settings) = change.value;
    }
}

fn on_slide(
    change: On<ValueChange<f32>>,
    widgets: Query<&Widget>,
    settings: Option<ResMut<Settings>>,
) {
    let (Ok(&Widget(index)), Some(mut settings)) = (widgets.get(change.source), settings) else {
        return;
    };
    // `settings` n'est modifié que si la valeur change, pour ne pas l'enregistrer sans fin.
    match SETTINGS[index].kind {
        Kind::Range { get, field } => {
            let value = change.value.clamp(0.0, 1.0);
            if get(&settings) != value {
                *field(&mut settings) = value;
            }
        }
        Kind::Count {
            min,
            max,
            get,
            field,
            ..
        } => {
            let value = (change.value.round() as u32).clamp(min, max);
            if get(&settings) != value {
                *field(&mut settings) = value;
            }
        }
        Kind::Percent { bounds, get, field } => {
            let (min, max) = bounds;
            let percent = (change.value.round() as u32).clamp(min, max);
            let value = percent as f32 / 100.0;
            if get(&settings) != value {
                *field(&mut settings) = value;
            }
        }
        Kind::Toggle { .. } | Kind::Choice(_) => {}
    }
}

fn on_activate(
    activate: On<Activate>,
    actions: Query<&Action>,
    mut commands: Commands,
    settings: Option<Res<Settings>>,
    mut view: ResMut<View>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
    mut search: Query<&mut EditableText, With<SettingsSearch>>,
) {
    let (Ok(&action), Some(settings)) = (actions.get(activate.event_target()), settings) else {
        return;
    };
    let state = *state.get();
    match action {
        Action::Back => screen_back(Screen::Settings, state, &mut next, &mut overlay),
        Action::Category(category) => {
            if view.category != category {
                view.category = category;
            }
            // Choisir une catégorie quitte la recherche.
            for mut field in &mut search {
                clear_field(&mut field);
            }
        }
        Action::Keybindings => Screen::Keybindings.open(state, &mut next, &mut overlay),
        Action::Mods => next.set(AppState::Mods),
        Action::About => next.set(AppState::About),
        Action::Choose(index) => {
            let def = &SETTINGS[index];
            let Kind::Choice(field) = def.kind else {
                return;
            };
            let palette = ui_kit::palette(settings.theme);
            let dialog = ui_kit::spawn_choice_dialog(
                &mut commands,
                palette,
                label(def.id, "title"),
                field.labels(),
                Some(field.index(&settings)),
            );
            if state == AppState::InGame {
                commands.entity(dialog).insert(InGameDialog);
            }
            commands.entity(dialog).observe(
                move |made: On<ui_kit::ChoiceMade>,
                      mut commands: Commands,
                      mut settings: ResMut<Settings>,
                      launch: Res<LaunchLanguage>,
                      mut view: ResMut<View>,
                      state: Res<State<AppState>>| {
                    if field.index(&settings) == made.index {
                        return;
                    }
                    field.select(&mut settings, made.index);
                    view.dirty = true;
                    // `restartRequired` : la langue change au prochain lancement.
                    if SETTINGS[index].id == "language" && settings.language != launch.0 {
                        let palette = ui_kit::palette(settings.theme);
                        let parts = ui_kit::spawn_dialog(
                            &mut commands,
                            palette,
                            DialogSpec::new(t("dialogs.restartRequired.title"))
                                .text(t("dialogs.restartRequired.text"))
                                .closable(false),
                        );
                        commands.spawn((
                            DialogClose(parts.root),
                            ui_kit::dialog_button(
                                ButtonStyle::Green,
                                t("dialogs.buttons.ok"),
                                Some(KeyCode::Enter),
                            ),
                            ChildOf(parts.buttons),
                        ));
                        if *state.get() == AppState::InGame {
                            commands.entity(parts.root).insert(InGameDialog);
                        }
                    }
                },
            );
        }
    }
}

/// Échap vide la recherche, puis quitte l'écran.
fn back_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut search: Query<(&mut EditableText, &SearchQuery), With<SettingsSearch>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        for (mut field, query) in &mut search {
            if !query.0.is_empty() {
                clear_field(&mut field);
                return;
            }
        }
        screen_back(Screen::Settings, *state.get(), &mut next, &mut overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_list_the_settings_of_the_original_in_order() {
        let ids = |c| settings_of(c).map(|(_, d)| d.id).collect::<Vec<_>>();
        assert_eq!(
            ids(Category::General),
            [
                "language",
                "soundVolume",
                "musicVolume",
                "fullscreen",
                "enableColorBlindHelper"
            ]
        );
        assert_eq!(
            ids(Category::UserInterface),
            [
                "uiScale",
                "offerHints",
                "theme",
                "vignette",
                "compactBuildingInfo",
                "waypointShapes",
                "machineUtilization",
                "displaysOnWiresLayer",
                "upgradeTierNumerals",
                "uprightTrash",
                "blueprintLibrary",
                "blueprintAccess",
                "recentCodes",
                "recentCodesLimit",
                "recentCodesPosition"
            ]
        );
        assert_eq!(
            ids(Category::Performance),
            [
                "refreshRate",
                "lowQualityMapResources",
                "disableTileGrid",
                "lowQualityTextures",
                "simplifiedBelts",
                "tickRewind",
                "tickRewindLimit",
                "vsync"
            ]
        );
        let advanced = ids(Category::Advanced);
        assert_eq!(advanced.len(), 18);
        assert_eq!(advanced[0], "autosaveInterval");
        // Juste après `enableTunnelSmartplace`, l'autre réglage des tunnels.
        assert_eq!(advanced[8], "enableTunnelSmartplace");
        assert_eq!(advanced[9], "autoTunnels");
        assert_eq!(advanced[10], "wiresLayerPickAndDelete");
        assert_eq!(advanced[15], "mapResourcesScale");
        assert_eq!(advanced[16], "mapViewZoom");
        assert_eq!(advanced[17], "minZoom");
    }

    #[test]
    fn every_setting_reads_and_writes_its_own_field() {
        for def in SETTINGS {
            let mut settings = Settings::default();
            match def.kind {
                Kind::Toggle { get, field } => {
                    let before = get(&settings);
                    *field(&mut settings) = !before;
                    assert_eq!(get(&settings), !before, "{}", def.id);
                    assert_ne!(settings, Settings::default(), "{}", def.id);
                }
                Kind::Range { get, field } | Kind::Percent { get, field, .. } => {
                    *field(&mut settings) = 0.25;
                    assert_eq!(get(&settings), 0.25, "{}", def.id);
                }
                Kind::Count {
                    min,
                    max,
                    get,
                    field,
                    ..
                } => {
                    assert!((min..=max).contains(&get(&settings)), "{}", def.id);
                    *field(&mut settings) = min;
                    assert_eq!(get(&settings), min, "{}", def.id);
                    assert_ne!(settings, Settings::default(), "{}", def.id);
                }
                Kind::Choice(choice) => {
                    let labels = choice.labels();
                    assert!(labels.len() >= 2, "{}", def.id);
                    let other = (choice.index(&settings) + 1) % labels.len();
                    choice.select(&mut settings, other);
                    assert_eq!(choice.index(&settings), other, "{}", def.id);
                    assert_ne!(settings, Settings::default(), "{}", def.id);
                }
            }
        }
    }

    #[test]
    fn every_toggle_changes_a_different_field() {
        let mut seen: Vec<Settings> = Vec::new();
        for def in SETTINGS {
            if let Kind::Toggle { get, field } = def.kind {
                let mut settings = Settings::default();
                *field(&mut settings) = !get(&settings);
                assert!(!seen.contains(&settings), "{} en double", def.id);
                seen.push(settings);
            }
        }
    }

    /// Les curseurs des zooms vont de 1 % en 1 % entre leurs bornes, et le défaut du jeu
    /// d'origine y tombe juste.
    #[test]
    fn the_zoom_sliders_store_whole_percents() {
        crate::i18n::tests::use_test_translations();
        let cases = [
            (
                "mapViewZoom",
                0.9,
                [(43.4_f32, 0.43), (0.0, 0.2), (500.0, 1.0)],
            ),
            ("minZoom", 0.1, [(6.6_f32, 0.07), (0.0, 0.01), (500.0, 0.5)]),
        ];
        for (id, default, slides) in cases {
            let index = SETTINGS.iter().position(|d| d.id == id).unwrap();
            let Kind::Percent { get, .. } = SETTINGS[index].kind else {
                panic!("{id} n'est pas un curseur en pourcentage");
            };
            let mut app = App::new();
            app.init_resource::<Settings>().add_observer(on_slide);
            let source = app.world_mut().spawn(Widget(index)).id();
            let slide = |app: &mut App, value: f32| {
                app.world_mut().trigger(ValueChange {
                    source,
                    value,
                    is_final: true,
                });
                get(app.world().resource::<Settings>())
            };
            assert_eq!(get(app.world().resource::<Settings>()), default, "{id}");
            assert_eq!(slide(&mut app, default * 100.0), default, "{id}");
            for (slid, expected) in slides {
                assert_eq!(slide(&mut app, slid), expected, "{id}");
            }
        }
    }

    /// Le curseur des ticks arrondit à l'entier et reste entre ses bornes.
    #[test]
    fn the_rewind_slider_stores_whole_ticks() {
        crate::i18n::tests::use_test_translations();
        let index = SETTINGS
            .iter()
            .position(|d| d.id == "tickRewindLimit")
            .unwrap();
        let mut app = App::new();
        app.init_resource::<Settings>().add_observer(on_slide);
        let source = app.world_mut().spawn(Widget(index)).id();
        for (slid, expected) in [(12.4_f32, 12), (0.0, 1), (99.0, 60)] {
            app.world_mut().trigger(ValueChange {
                source,
                value: slid,
                is_final: true,
            });
            let settings = app.world().resource::<Settings>();
            assert_eq!(settings.tick_rewind_limit, expected);
            let label = SETTINGS[index].kind.slider_label(settings).unwrap();
            assert!(label.starts_with(&expected.to_string()), "{label}");
        }
    }

    /// La recherche couvre toutes les catégories, et trouve un réglage par son titre, sa
    /// description ou l'un de ses choix.
    #[test]
    fn search_looks_in_titles_descriptions_and_choices() {
        crate::i18n::tests::use_test_translations();
        let total: usize = search("").iter().map(|(_, rows)| rows.len()).sum();
        assert_eq!(total, SETTINGS.len());
        let finds = |query: &str, id: &str| {
            search(query)
                .iter()
                .any(|(_, rows)| rows.iter().any(|(_, def)| def.id == id))
        };
        for id in ["minZoom", "vsync", "blueprintLibrary"] {
            assert!(finds(&label(id, "title").to_uppercase(), id), "{id}");
            assert!(finds(&label(id, "description"), id), "{id}");
        }
        assert!(finds(&t("port.settings.oledTheme"), "theme"));
        assert!(!finds(&t("port.settings.oledTheme"), "minZoom"));
        assert!(search("zzzz").is_empty());
    }

    #[test]
    fn port_settings_have_their_own_texts() {
        crate::i18n::tests::use_test_translations();
        for &id in PORT_SETTINGS {
            assert!(SETTINGS.iter().any(|d| d.id == id), "{id}");
            for field in ["title", "description"] {
                let key = format!("port.settings.labels.{id}.{field}");
                assert_ne!(t(&key), key);
            }
        }
    }

    #[test]
    fn language_choices_start_with_the_system_language() {
        let choices = language_choices();
        assert_eq!(choices[0], None);
        assert_eq!(choices.len(), LANGUAGES.len() + 1);
        let mut settings = Settings::default();
        LanguageField.select(&mut settings, 1);
        assert_eq!(settings.language.as_deref(), Some(LANGUAGES[0].id));
        assert_eq!(LanguageField.index(&settings), 1);
    }

    #[test]
    fn theme_choices_start_with_the_system_theme() {
        let mut settings = Settings::default();
        assert_eq!(ThemeField.labels().len(), ThemeId::ALL.len() + 1);
        assert_ne!(ThemeField.index(&settings), 0);
        ThemeField.select(&mut settings, 0);
        assert!(settings.follow_system_theme);
        // Le libellé reste « Thème du système » quel que soit le thème suivi.
        for theme in ThemeId::ALL {
            settings.theme = theme;
            assert_eq!(ThemeField.index(&settings), 0);
        }
        ThemeField.select(&mut settings, 1);
        assert!(!settings.follow_system_theme);
        assert_eq!(settings.theme, ThemeId::ALL[0]);
    }
}
