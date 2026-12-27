//! Menu pause (port de `hud/parts/settings_menu.js` et `ingame_hud/settings_menu.scss`) :
//! voile clair plein écran, trois grandes icônes blanches au centre (Reprendre, Options,
//! Quitter) et quatre valeurs en bas (convoyeurs, bâtiments,
//! temps de jeu et, ajout du portage, seed de la carte, qu'un clic copie).
//!
//! S'affiche quand [`MenuOverlay::Pause`] ; Échap l'ouvre et le ferme (`hud/notifications.rs`), la
//! simulation et les entrées de la partie sont arrêtées tant qu'il est ouvert. Quitter
//! revient au menu principal : la sauvegarde de sortie est faite par `saves.rs` en
//! quittant `AppState::InGame`.

use bevy::{
    asset::RenderAssetUsages, prelude::*, render::render_resource::TextureFormat,
    ui_widgets::Activate,
};
use shapez_sim::{SimWorld, building::BuildingKind, units};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{t, tf},
    persistence::settings::Settings,
    sim::Sim,
    state::{MenuOverlay, Screen},
    theme::ThemeId,
    ui_kit::{CopyText, HoverFade, colors, copy_text, font, icon_button, text, upper},
};

/// Au-dessus du HUD et des panneaux (10 à 20), sous les écrans des paramètres (500) et
/// les dialogues (1000+).
const Z_INDEX: i32 = 400;

/// Voile du thème sombre : `rgba(darken($darkModeGameBackground, 5), 0.9)`.
const DARK_VEIL: Color = Color::srgba(72.0 / 255.0, 76.0 / 255.0, 88.0 / 255.0, 0.9);

#[derive(Debug, Default)]
pub struct PauseMenuPlugin;

impl Plugin for PauseMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_icons)
            .add_systems(OnEnter(AppState::InGame), spawn_menu)
            .add_systems(
                Update,
                (
                    invert_icons,
                    (show_menu, refresh_stats, apply_theme)
                        .chain()
                        .run_if(in_state(AppState::InGame)),
                ),
            )
            .add_observer(on_activate);
    }
}

// ---------------------------------------------------------------------------
// Icônes

/// Les icônes du jeu sont noires et le CSS les blanchit avec `filter: invert(1)` :
/// on charge les originales et on remplit des copies inversées.
#[derive(Resource, Debug)]
struct PauseIcons {
    /// (originale, copie inversée) pour Reprendre, Options, Quitter.
    pairs: [(Handle<Image>, Handle<Image>); 3],
}

impl PauseIcons {
    fn get(&self, action: Action) -> Handle<Image> {
        self.pairs[action as usize].1.clone()
    }
}

fn load_icons(mut commands: Commands, server: Res<AssetServer>, mut images: ResMut<Assets<Image>>) {
    let pairs = Action::ALL.map(|action| {
        let source = server.load(format!("ui/icons/{}.png", action.icon()));
        // Image vide en attendant la copie, pour ne rien afficher de noir.
        let inverted = images.add(Image::transparent());
        (source, inverted)
    });
    commands.insert_resource(PauseIcons { pairs });
}

fn invert_icons(
    mut events: MessageReader<AssetEvent<Image>>,
    icons: Option<Res<PauseIcons>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(icons) = icons else {
        return;
    };
    for event in events.read() {
        let AssetEvent::LoadedWithDependencies { id } = event else {
            continue;
        };
        for (source, inverted) in &icons.pairs {
            if source.id() != *id {
                continue;
            }
            if let Some(white) = images.get(source).and_then(inverted_image) {
                let _ = images.insert(inverted.id(), white);
            }
        }
    }
}

/// `filter: invert(1)` : couleurs inversées, transparence gardée.
fn inverted_image(image: &Image) -> Option<Image> {
    let mut rgba = image.convert(TextureFormat::Rgba8UnormSrgb)?;
    let data = rgba.data.as_mut()?;
    for pixel in data.chunks_exact_mut(4) {
        for channel in &mut pixel[..3] {
            *channel = 255 - *channel;
        }
    }
    rgba.asset_usage = RenderAssetUsages::default();
    Some(rgba)
}

// ---------------------------------------------------------------------------
// Interface

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Resume,
    Settings,
    Quit,
}

impl Action {
    const ALL: [Self; 3] = [Self::Resume, Self::Settings, Self::Quit];

    fn icon(self) -> &'static str {
        match self {
            Self::Resume => "settings_menu_play",
            Self::Settings => "settings_menu_settings",
            Self::Quit => "settings_menu_exit",
        }
    }
}

/// Racine du menu (voile plein écran).
#[derive(Component, Debug)]
struct PauseMenu;

/// Valeur d'un compteur du bas.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Stat {
    Belts,
    Buildings,
    Playtime,
    /// Absente du jeu d'origine.
    Seed,
}

impl Stat {
    const ALL: [Self; 4] = [Self::Belts, Self::Buildings, Self::Playtime, Self::Seed];

    fn title_key(self) -> &'static str {
        match self {
            Self::Belts => "ingame.settingsMenu.beltsPlaced",
            Self::Buildings => "ingame.settingsMenu.buildingsPlaced",
            Self::Playtime => "ingame.settingsMenu.playtime",
            Self::Seed => "port.pauseMenu.seed",
        }
    }
}

fn veil(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => colors::MODAL_VEIL,
        ThemeId::Dark => DARK_VEIL,
        ThemeId::Oled => Color::BLACK.with_alpha(0.9),
    }
}

fn spawn_menu(mut commands: Commands, icons: Res<PauseIcons>, settings: Res<Settings>) {
    commands
        .spawn((
            PauseMenu,
            crate::hud::hud_toggle::KeepWithHiddenHud,
            Name::new("Menu pause"),
            DespawnOnExit(AppState::InGame),
            GlobalZIndex(Z_INDEX),
            BackgroundColor(veil(settings.theme)),
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            // `.buttons` : grille horizontale, 50 px d'écart, remontée de 10 px.
            root.spawn((
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.column_gap = s.px(50.0);
                    n.margin.top = s.px(-10.0);
                }),
            ))
            .with_children(|row| {
                for action in Action::ALL {
                    // `opacity: 0.8`, `&:hover { opacity: 0.6 }` : remplace l'atténuation
                    // par défaut de `icon_button`.
                    row.spawn((action, icon_button(icons.get(action), 35.0)))
                        .insert(HoverFade {
                            rest: 0.8,
                            hover: 0.6,
                        });
                }
            });
            // `.statsElement` : 30 px des bords, une colonne par compteur.
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.left = s.px(30.0);
                    n.right = s.px(30.0);
                    n.bottom = s.px(30.0);
                }),
            ))
            .with_children(|stats| {
                for stat in Stat::ALL {
                    stats
                        .spawn(Node {
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|column| {
                            column.spawn(text(
                                upper(t(stat.title_key())),
                                font::PLAIN,
                                Color::WHITE.with_alpha(0.5),
                            ));
                            if stat == Stat::Seed {
                                let copy = CopyText::default();
                                column.spawn((stat, copy_text(copy, font::HEADING, Color::WHITE)));
                            } else {
                                column.spawn((stat, text("", font::HEADING, Color::WHITE)));
                            }
                        });
                }
            });
        });
}

fn show_menu(overlay: Res<MenuOverlay>, mut menus: Query<&mut Node, With<PauseMenu>>) {
    if !overlay.is_changed() {
        return;
    }
    let display = if *overlay == MenuOverlay::Pause {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut menus {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Recalcule les compteurs à chaque ouverture (`show()` du JS).
fn refresh_stats(
    overlay: Res<MenuOverlay>,
    sim: Option<Res<Sim>>,
    added: Query<(), Added<PauseMenu>>,
    mut values: Query<(&Stat, &mut Text, Option<&mut CopyText>)>,
) {
    if *overlay != MenuOverlay::Pause || !(overlay.is_changed() || !added.is_empty()) {
        return;
    }
    let Some(sim) = sim else {
        return;
    };
    let counts = PauseStats::of(&sim);
    for (stat, mut value, copy) in &mut values {
        let label = counts.label(*stat);
        if let Some(mut copy) = copy {
            *copy = CopyText::new(label.clone(), label.clone());
        }
        value.0 = label;
    }
}

fn apply_theme(settings: Res<Settings>, mut menus: Query<&mut BackgroundColor, With<PauseMenu>>) {
    if !settings.is_changed() {
        return;
    }
    for mut background in &mut menus {
        background.0 = veil(settings.theme);
    }
}

fn on_activate(
    activate: On<Activate>,
    actions: Query<&Action>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
) {
    let Ok(&action) = actions.get(activate.event_target()) else {
        return;
    };
    if *overlay != MenuOverlay::Pause {
        return;
    }
    match action {
        Action::Resume => *overlay = MenuOverlay::None,
        Action::Settings => Screen::Settings.open(*state.get(), &mut next, &mut overlay),
        // La sauvegarde a lieu en quittant `InGame` (`saves.rs`).
        Action::Quit => next.set(AppState::MainMenu),
    }
}

// ---------------------------------------------------------------------------
// Compteurs

/// Compteurs du menu pause, comptés comme `HUDSettingsMenu.show`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PauseStats {
    /// Entités avec `BeltComponent` : les tuiles de convoyeur.
    belts: usize,
    /// Entités avec `StaticMapEntityComponent` moins les convoyeurs (le hub et les
    /// câbles compris, comme dans le JS).
    buildings: usize,
    /// `Math.ceil(root.time.now() / 60)`.
    minutes: u64,
    /// Seed de la carte.
    seed: u32,
}

impl PauseStats {
    fn of(world: &SimWorld) -> Self {
        let total = world.buildings.len();
        let belts = world
            .buildings
            .iter()
            .filter(|(_, b)| b.kind == BuildingKind::Belt)
            .count();
        let minute = 60 * units::SECOND;
        Self {
            belts,
            buildings: total - belts,
            minutes: world.time().div_ceil(minute),
            seed: world.map.seed(),
        }
    }

    fn label(&self, stat: Stat) -> String {
        let divider = t("global.thousandsDivider");
        match stat {
            Stat::Belts => format_big_number_full(self.belts as u64, &divider),
            Stat::Buildings => format_big_number_full(self.buildings as u64, &divider),
            Stat::Playtime => tf("global.time.xMinutes", &[("x", &self.minutes.to_string())]),
            // Sans séparateur de milliers : elle se retape telle quelle.
            Stat::Seed => self.seed.to_string(),
        }
    }
}

/// `formatBigNumberFull` de `core/utils.js` : 12345 → « 12,345 ».
pub(crate) fn format_big_number_full(num: u64, divider: &str) -> String {
    let digits = num.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * divider.len());
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(divider);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapez_core::{Rotation, TilePos};
    use shapez_sim::placement::{Placement, SimCommand};

    fn place(world: &mut SimWorld, kind: BuildingKind, x: i32, y: i32) {
        world
            .apply(SimCommand::Place(Placement::new(
                kind,
                TilePos::new(x, y),
                Rotation::R0,
            )))
            .expect("tuile libre");
    }

    #[test]
    fn counts_belts_and_other_buildings() {
        // Partie neuve : le hub seul.
        let mut world = SimWorld::new_game(1);
        assert_eq!(
            PauseStats::of(&world),
            PauseStats {
                belts: 0,
                buildings: 1,
                minutes: 0,
                seed: 1,
            }
        );
        for x in 5..12 {
            place(&mut world, BuildingKind::Belt, x, 0);
        }
        place(&mut world, BuildingKind::Trash, 5, 3);
        place(&mut world, BuildingKind::Rotater, 6, 3);
        place(&mut world, BuildingKind::Wire, 7, 3);
        let stats = PauseStats::of(&world);
        assert_eq!(stats.belts, 7);
        assert_eq!(stats.buildings, 4);
    }

    #[test]
    fn playtime_rounds_minutes_up() {
        let mut world = SimWorld::new(1);
        world.advance(1);
        assert_eq!(PauseStats::of(&world).minutes, 1);
        world.advance(60 * shapez_sim::TICKS_PER_SECOND - 1);
        assert_eq!(world.time(), 60 * units::SECOND);
        assert_eq!(PauseStats::of(&world).minutes, 1);
        world.advance(1);
        assert_eq!(PauseStats::of(&world).minutes, 2);
    }

    #[test]
    fn the_seed_has_no_thousands_divider() {
        let stats = PauseStats::of(&SimWorld::new_game(1_234_567));
        assert_eq!(stats.label(Stat::Seed), "1234567");
    }

    #[test]
    fn big_numbers_get_thousands_dividers() {
        assert_eq!(format_big_number_full(0, ","), "0");
        assert_eq!(format_big_number_full(999, ","), "999");
        assert_eq!(format_big_number_full(1000, ","), "1,000");
        assert_eq!(format_big_number_full(1234567, " "), "1 234 567");
    }

    #[test]
    fn icons_are_inverted_and_keep_their_alpha() {
        let image = Image::new(
            bevy::render::render_resource::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            vec![0, 0, 0, 255, 10, 20, 30, 0],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        let white = inverted_image(&image).expect("format convertible");
        assert_eq!(
            white.data.as_deref(),
            Some(&[255, 255, 255, 255, 245, 235, 225, 0][..])
        );
    }
}
