//! Panneau central : CONTINUER / NOUVELLE PARTIE et liste défilante des sauvegardes,
//! avec leurs icônes inversées dans le thème sombre.

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    picking::hover::Hovered,
    prelude::*,
    text::{LetterSpacing, LineHeight},
    ui_widgets::{ActivateOnPress, Button},
};
use shapez_save::storage::{SaveDir, SaveEntry};

use crate::{
    hud::blueprint_library::{LibraryIcon, menu_strip},
    hud::hud_scale::{HudScale, ScaledNode},
    i18n::{t, tf},
    persistence::saves::Saves,
    persistence::settings::Settings,
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, CopyText, DarkThemeInvert, HoverFade, colors, copy_text, font,
        styled_button, text,
    },
};

use super::{
    BUTTONS_BG, DARK_CARD, DARK_CONTROLS, LINE_PIXELS, MainPanel, MenuButton, MenuState, RESUME_BG,
    RESUME_BG_DARK, SaveList,
};

/// « il y a 3 heures » (`formatSecondsToTimeAgo` de `core/utils.js`).
pub(super) fn time_ago(seconds: u64) -> String {
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    let (one, many, x) = if seconds < 60 {
        ("oneSecondAgo", "xSecondsAgo", seconds)
    } else if minutes < 60 {
        ("oneMinuteAgo", "xMinutesAgo", minutes)
    } else if hours < 24 {
        ("oneHourAgo", "xHoursAgo", hours)
    } else {
        ("oneDayAgo", "xDaysAgo", days)
    };
    if x == 1 {
        t(&format!("global.time.{one}"))
    } else {
        tf(&format!("global.time.{many}"), &[("x", &x.to_string())])
    }
}

pub(super) fn now_seconds() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Couleurs du panneau selon le thème.
pub(super) struct PanelColors {
    panel: Color,
    resume: Color,
    card: Color,
    text: Color,
    /// `text` à 50 % d'opacité, comme le navigateur la mélange : en sRGB, et non en
    /// linéaire comme Bevy.
    dim: Color,
}

pub(super) fn panel_colors(theme: ThemeId) -> PanelColors {
    match theme {
        ThemeId::Dark => PanelColors {
            panel: DARK_CONTROLS,
            resume: RESUME_BG_DARK,
            card: DARK_CARD,
            text: Color::WHITE,
            dim: Color::WHITE.with_alpha(0.32),
        },
        ThemeId::Oled => PanelColors {
            panel: ui_kit::OLED.panel_bg,
            resume: Color::srgb_u8(0x2a, 0x2c, 0x35),
            card: ui_kit::OLED.row_bg,
            text: ui_kit::OLED.heading,
            dim: ui_kit::OLED.text_dim,
        },
        ThemeId::Light => PanelColors {
            panel: Color::srgba(1.0, 1.0, 1.0, 0.9),
            resume: RESUME_BG,
            card: Color::srgb_u8(0xee, 0xee, 0xee),
            text: Color::srgb_u8(0x33, 0x33, 0x33),
            dim: Color::srgb_u8(0x33, 0x33, 0x33).with_alpha(0.7),
        },
    }
}

/// Petite icône d'une carte (crayon, télécharger, poubelle) à 40 % d'opacité.
pub(super) fn card_icon(
    action: MenuButton,
    image: Handle<Image>,
    size: f32,
    margin_left: f32,
    node: Node,
) -> impl Bundle {
    (
        action,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 0.4,
            hover: 0.55,
        },
        DarkThemeInvert,
        ImageNode::new(image),
        node,
        ScaledNode::new(move |n, s| {
            n.width = s.px(size);
            n.height = s.px(size);
            n.margin = UiRect::left(s.px(margin_left));
        }),
    )
}

pub(super) fn refresh_saves(
    mut commands: Commands,
    mut state: ResMut<MenuState>,
    saves: Res<Saves>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    library: Option<Res<LibraryIcon>>,
    panel: Single<Entity, With<MainPanel>>,
) {
    if !state.dirty {
        return;
    }
    state.dirty = false;
    let colors = panel_colors(settings.theme);
    let entries = saves.0.as_ref().map(SaveDir::list).unwrap_or_default();
    let latest = entries.iter().find(|e| e.meta.is_ok()).cloned();

    commands.entity(*panel).despawn_children();
    let container = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::clip(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(290.0);
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
            }),
            BackgroundColor(colors.panel),
            Outline::new(px(1), px(0), ui_kit::palette(settings.theme).outline),
            BoxShadow::new(
                Color::srgba(0.0, 0.0, 0.0, 0.2),
                px(0),
                px(9),
                px(0),
                px(15),
            ),
            ChildOf(*panel),
        ))
        .id();
    spawn_play_buttons(&mut commands, latest.as_ref(), container);
    if let Some(icon) = library.filter(|_| settings.blueprint_library) {
        commands.spawn((
            menu_strip(&icon, colors.card, colors.text),
            ChildOf(container),
        ));
    }
    spawn_save_entries(&mut commands, &assets, &colors, &entries, container);
}

pub(super) fn spawn_card(
    commands: &mut Commands,
    assets: &AssetServer,
    colors: &PanelColors,
    entry: &SaveEntry,
    now: u64,
    list: Entity,
) {
    let card = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: vec![
                    GridTrack::flex(1.0),
                    GridTrack::flex(1.0),
                    GridTrack::auto(),
                    GridTrack::auto(),
                ],
                grid_template_rows: vec![GridTrack::auto(); 3],
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(5.0));
                n.column_gap = s.px(4.0);
                n.row_gap = s.px(1.0);
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
            }),
            BackgroundColor(colors.card),
            ChildOf(list),
        ))
        .id();
    // Nom et crayon.
    commands.spawn((
        Node {
            grid_column: GridPlacement::start_span(1, 2),
            grid_row: GridPlacement::start(1),
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(card),
        children![
            (
                text(entry.name.clone(), font::PLAIN, colors.text),
                TextLayout::no_wrap(),
            ),
            card_icon(
                MenuButton::Rename(entry.name.clone()),
                assets.load("ui/icons/edit_key.png"),
                10.0,
                4.0,
                Node::default(),
            ),
        ],
    ));
    spawn_card_details(commands, entry, now, colors.dim, card);
    spawn_card_buttons(commands, assets, colors, entry, card);
}

pub(super) fn scroll_saves(
    mut wheel: MessageReader<MouseWheel>,
    mut list: Query<&mut ScrollPosition, With<SaveList>>,
    modals: Query<(), With<ui_kit::Modal>>,
) {
    let Ok(mut list) = list.single_mut() else {
        wheel.clear();
        return;
    };
    if !modals.is_empty() {
        wheel.clear();
        return;
    }
    for event in wheel.read() {
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * LINE_PIXELS,
            MouseScrollUnit::Pixel => event.y,
        };
        // La mise en page ramène la position dans les bornes de la liste.
        list.y = (list.y - dy).max(0.0);
    }
}

/// Niveau d'une sauvegarde pour le dialogue de suppression (« ? » si illisible).
pub(super) fn saves_level(dir: Option<&SaveDir>, name: &str) -> String {
    dir.into_iter()
        .flat_map(SaveDir::list)
        .find(|e| e.name == name)
        .and_then(|e| e.meta.ok())
        .map_or_else(|| "?".to_owned(), |m| m.level.to_string())
}

/// Gros bouton du panneau, à la taille de police donnée : ses lettres sont espacées.
#[derive(Component, Debug)]
pub(super) struct BigLabel(f32);

/// `letter-spacing: 0.1em` du gros bouton, à l'échelle de l'interface, et hauteur de ligne
/// de sa police.
pub(super) fn space_big_label(
    scale: Res<HudScale>,
    buttons: Query<(&BigLabel, &Children)>,
    mut labels: Query<(&mut LetterSpacing, &mut LineHeight)>,
) {
    for (BigLabel(size), children) in &buttons {
        for &child in children {
            if let Ok((mut spacing, mut line)) = labels.get_mut(child) {
                spacing.set_if_neq(LetterSpacing::Px(0.1 * size * scale.0));
                // `$superHeadingLineHeight` et `$headingLineHeight`.
                let height = if *size == font::SUPER_HEADING {
                    24.0
                } else {
                    21.0
                };
                line.set_if_neq(LineHeight::RelativeToFont(height / size));
            }
        }
    }
}

/// Gros bouton CONTINUER (ou JOUER) et colonne IMPORTER / NOUVELLE PARTIE / MODS.
fn spawn_play_buttons(commands: &mut Commands, latest: Option<&SaveEntry>, container: Entity) {
    // Gros bouton vert et colonne de boutons.
    let buttons = commands
        .spawn((
            Node {
                display: Display::Grid,
                // La place restante se partage également (`auto auto`).
                grid_template_columns: vec![GridTrack::auto(), GridTrack::auto()],
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(10.0));
                n.column_gap = s.px(10.0);
            }),
            BackgroundColor(BUTTONS_BG),
            ChildOf(container),
        ))
        .id();
    let (big_action, big_label, big_font) = match latest {
        Some(latest) => (
            MenuButton::Continue(latest.name.clone()),
            t("mainMenu.continue"),
            font::HEADING,
        ),
        None => (MenuButton::NewGame, t("mainMenu.play"), font::SUPER_HEADING),
    };
    commands
        .spawn((
            big_action,
            styled_button(ButtonStyle::Green, big_label, big_font),
            BigLabel(big_font),
            ChildOf(buttons),
        ))
        .insert(ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(10.0), s.px(15.0));
            n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
        }));
    let outer = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(5.0)),
            ChildOf(buttons),
        ))
        .id();
    let mut side: Vec<(MenuButton, String, ButtonStyle)> = Vec::new();
    if !cfg!(target_arch = "wasm32") {
        side.push((
            MenuButton::Import,
            t("mainMenu.importSavegame"),
            ButtonStyle::Blue,
        ));
    }
    if latest.is_some() {
        side.push((
            MenuButton::NewGame,
            t("mainMenu.newGame"),
            ButtonStyle::Blue,
        ));
    }
    side.push((MenuButton::Mods, t("mods.title"), ButtonStyle::Mods));
    for (action, label, style) in side {
        commands
            .spawn((
                action,
                styled_button(style, label, font::BUTTON),
                ChildOf(outer),
            ))
            .insert(ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(6.0), s.px(3.0));
                // Les boutons se partagent la hauteur du gros (`1fr 1fr 1fr`).
                n.flex_grow = 1.0;
                n.min_height = s.px(24.0);
                n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
            }));
    }
}

/// Liste défilante des sauvegardes (`.savegamesMount`), ou le texte « aucune ».
fn spawn_save_entries(
    commands: &mut Commands,
    assets: &AssetServer,
    colors: &PanelColors,
    entries: &[SaveEntry],
    container: Entity,
) {
    let now = now_seconds();
    // Sauvegardes (`.savegamesMount`).
    let mount = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(10.0));
                n.min_height = s.px(150.0);
            }),
            ChildOf(container),
        ))
        .id();
    if entries.is_empty() {
        commands.spawn((
            Node {
                flex_grow: 1.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.padding = UiRect::axes(s.px(20.0), s.px(0.0))),
            children![(
                text(t("mainMenu.noActiveSavegames"), font::PLAIN, colors.dim,),
                TextLayout::justify(Justify::Center),
            )],
            ChildOf(mount),
        ));
        return;
    }
    let list = commands
        .spawn((
            SaveList,
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            ScaledNode::new(|n, s| {
                n.max_height = s.px(150.0);
                n.row_gap = s.px(5.0);
                n.padding = UiRect::right(s.px(5.0));
            }),
            ChildOf(mount),
        ))
        .id();
    for entry in entries {
        spawn_card(commands, assets, colors, entry, now, list);
    }
}

/// Niveau et ancienneté de la sauvegarde, sous son nom, puis sa seed (ajout du portage).
fn spawn_card_details(
    commands: &mut Commands,
    entry: &SaveEntry,
    now: u64,
    dim: Color,
    card: Entity,
) {
    let (level, ago) = match &entry.meta {
        Ok(meta) => (
            tf(
                "port.menu.levelAndMode",
                &[
                    (
                        "level",
                        &tf("mainMenu.savegameLevel", &[("x", &meta.level.to_string())]),
                    ),
                    ("mode", &super::new_game::mode_name(meta.mode)),
                ],
            ),
            time_ago(now.saturating_sub(meta.saved_at)),
        ),
        Err(_) => (
            t("mainMenu.savegameLevelUnknown"),
            tf("port.menu.unreadable", &[("name", &entry.name)]),
        ),
    };
    commands.spawn((
        text(level, font::SMALL, dim),
        Node {
            grid_column: GridPlacement::start(1),
            grid_row: GridPlacement::start(2),
            ..default()
        },
        ChildOf(card),
    ));
    commands.spawn((
        text(ago, font::SMALL, dim),
        TextLayout::no_wrap(),
        Node {
            grid_column: GridPlacement::start(2),
            grid_row: GridPlacement::start(2),
            ..default()
        },
        ChildOf(card),
    ));
    if let Ok(meta) = &entry.meta {
        let seed = meta.seed.to_string();
        let label = tf("port.menu.seed", &[("seed", &seed)]);
        commands.spawn((
            copy_text(CopyText::new(label, seed), font::SMALL, dim),
            Node {
                grid_column: GridPlacement::start_span(1, 2),
                grid_row: GridPlacement::start(3),
                // La zone cliquable s'arrête au texte.
                justify_self: JustifySelf::Start,
                ..default()
            },
            ChildOf(card),
        ));
    }
}

/// Icônes exporter et supprimer, et bouton de reprise (grisé si illisible).
fn spawn_card_buttons(
    commands: &mut Commands,
    assets: &AssetServer,
    colors: &PanelColors,
    entry: &SaveEntry,
    card: Entity,
) {
    if !cfg!(target_arch = "wasm32") {
        commands.spawn((
            card_icon(
                MenuButton::Export(entry.name.clone()),
                assets.load("ui/icons/download.png"),
                15.0,
                0.0,
                Node {
                    grid_column: GridPlacement::start(3),
                    grid_row: GridPlacement::start(1),
                    align_self: AlignSelf::Start,
                    ..default()
                },
            ),
            ChildOf(card),
        ));
    }
    commands.spawn((
        card_icon(
            MenuButton::Delete(entry.name.clone()),
            assets.load("ui/icons/delete.png"),
            15.0,
            0.0,
            Node {
                grid_column: GridPlacement::start(3),
                grid_row: GridPlacement::start_span(2, 2),
                align_self: AlignSelf::End,
                ..default()
            },
        ),
        ChildOf(card),
    ));
    let readable = entry.meta.is_ok();
    let resume = commands
        .spawn((
            Node {
                grid_column: GridPlacement::start(4),
                grid_row: GridPlacement::start_span(1, 3),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(32.0);
                n.margin = UiRect::left(s.px(4.0));
                n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
            }),
            BackgroundColor(if readable {
                colors.resume
            } else {
                colors::DISABLED
            }),
            children![(
                ImageNode::new(assets.load("ui/icons/play.png")),
                Pickable::IGNORE,
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(13.0);
                    n.height = s.px(13.0);
                }),
            )],
            ChildOf(card),
        ))
        .id();
    if readable {
        commands.entity(resume).insert((
            MenuButton::Resume(entry.name.clone()),
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade::default(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use shapez_save::SaveMeta;
    use shapez_sim::SimWorld;

    use super::*;

    /// Textes affichés sous le nom de `entry`.
    fn details(entry: SaveEntry) -> Vec<String> {
        crate::i18n::tests::use_test_translations();
        let mut world = World::new();
        world
            .run_system_once(move |mut commands: Commands| {
                let card = commands.spawn_empty().id();
                spawn_card_details(&mut commands, &entry, 0, Color::WHITE, card);
            })
            .expect("carte");
        world
            .query::<&Text>()
            .iter(&world)
            .map(|text| text.0.clone())
            .collect()
    }

    #[test]
    fn a_card_shows_the_seed_of_its_save() {
        let meta = SaveMeta::of(&SimWorld::new_game(98_765));
        let texts = details(SaveEntry {
            name: "partie".to_owned(),
            path: "partie.shapezsave".into(),
            meta: Ok(meta),
        });
        assert!(texts.contains(&tf("port.menu.seed", &[("seed", "98765")])));
    }
}
