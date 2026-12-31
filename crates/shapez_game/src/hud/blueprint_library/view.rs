//! Fenêtre de la collection : barre d'outils (recherche, ordre, import, enregistrement),
//! tags, cartes des plans et message. Seuls les tags et les cartes sont refaits quand la
//! recherche change : le champ garde son curseur.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, TextEdit},
    ui_widgets::{ActivateOnPress, Button, ScrollArea},
};
use shapez_save::blueprints::{
    SavedBlueprint,
    library::{Entry, SortBy, same_tag},
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    hud::shop::{OpenPanel, PanelDialog},
    i18n::{t, tf},
    persistence::settings::Settings,
    sim::Sim,
    ui_kit::{
        self, ButtonStyle, DarkThemeInvert, DialogSpec, FocusOnOpen, HoverFade, Palette, RADIUS,
        colors, font, icon_button, styled_button, text, upper,
    },
};

use super::{
    Game, Library, LibraryButton, LibraryIcon, View, form,
    hotbar::pin_key,
    locked,
    thumbnail::{THUMBNAIL_HEIGHT, Thumbnail},
};

/// Largeur de la fenêtre et hauteur de la liste, en pixels CSS.
const WIDTH: f32 = 640.0;
const LIST_HEIGHT: f32 = 296.0;
const COLUMNS: u16 = 3;
/// Longueur maximale de la recherche, en caractères.
const MAX_SEARCH: usize = 60;

/// Dialogue de la collection : il se ferme avec le menu ou la partie qui l'a ouvert.
#[derive(Component, Debug)]
pub(super) struct PanelPart;

#[derive(Component, Debug)]
pub(super) struct SearchField;

/// Texte gris du champ de recherche vide.
#[derive(Component, Debug)]
pub(super) struct Placeholder;

#[derive(Component, Debug)]
pub(super) struct SortLabel;

/// Zone refaite par [`refresh`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Area {
    Tags,
    Cards,
    Status,
}

/// Nombre de bâtiments et dimensions d'un plan.
pub(super) fn summary(blueprint: &SavedBlueprint) -> String {
    let (width, height) = blueprint.size();
    let count = blueprint.buildings().len();
    let key = if count == 1 {
        "port.blueprintLibrary.oneBuilding"
    } else {
        "port.blueprintLibrary.buildings"
    };
    tf(
        key,
        &[
            ("count", &count.to_string()),
            ("width", &width.to_string()),
            ("height", &height.to_string()),
        ],
    )
}

pub(super) fn chip_colors(on: bool, palette: &Palette) -> (Color, Color) {
    if on {
        (colors::BLUE, Color::WHITE)
    } else {
        (palette.choice_bg, palette.text)
    }
}

/// Pastille d'un tag cliquable, bleue si `on`.
pub(super) fn chip(label: &str, on: bool, palette: &Palette) -> impl Bundle {
    let (bg, fg) = chip_colors(on, palette);
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(7.0), s.px(2.5));
            n.border_radius = BorderRadius::all(s.px(9.0));
        }),
        BackgroundColor(bg),
        children![(text(label, font::SMALL, fg), TextLayout::no_wrap())],
    )
}

/// Bouton du menu principal, sur toute la largeur du panneau.
pub fn menu_strip(icon: &LibraryIcon, background: Color, text_color: Color) -> impl Bundle {
    (
        LibraryButton::Open,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.margin = UiRect::new(s.px(10.0), s.px(10.0), s.px(10.0), s.px(0.0));
            n.padding = UiRect::axes(s.px(10.0), s.px(6.0));
            n.column_gap = s.px(7.0);
            n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
        }),
        BackgroundColor(background),
        children![
            (
                ImageNode::new(icon.0.clone()),
                DarkThemeInvert,
                Pickable::IGNORE,
                Node::default(),
                ScaledNode::new(|n, s| {
                    n.width = s.px(15.0);
                    n.height = s.px(15.0);
                }),
            ),
            (
                text(
                    upper(t("port.blueprintLibrary.title")),
                    font::PLAIN,
                    text_color
                ),
                TextLayout::no_wrap(),
            ),
        ],
    )
}

/// Ouvre ou ferme la fenêtre pour suivre [`OpenPanel`].
pub(super) fn sync_panel(
    mut commands: Commands,
    mut open: ResMut<OpenPanel>,
    state: Res<State<AppState>>,
    settings: Res<Settings>,
    parts: Query<Entity, With<PanelPart>>,
    game: Game,
    mut view: ResMut<View>,
    mut was_open: Local<bool>,
) {
    let wanted = *open == OpenPanel::Blueprints;
    if *was_open && !wanted {
        view.status = None;
    }
    *was_open = wanted;
    if wanted && !settings.blueprint_library {
        *open = OpenPanel::None;
    } else if wanted && parts.is_empty() {
        let in_game = game.sim.is_some();
        let can_save = in_game.then(|| game.held().is_some());
        spawn_panel(
            &mut commands,
            ui_kit::palette(settings.theme),
            *state.get(),
            &view,
            can_save,
        );
        // Les cartes sont à remplir.
        view.set_changed();
    } else if !wanted && !parts.is_empty() {
        for part in &parts {
            commands.entity(part).try_despawn();
        }
    }
}

/// `can_save` : en partie, y a-t-il quelque chose à enregistrer ?
fn spawn_panel(
    commands: &mut Commands,
    palette: &Palette,
    state: AppState,
    view: &View,
    can_save: Option<bool>,
) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("port.blueprintLibrary.title")).width(WIDTH),
    );
    commands.entity(parts.root).insert((
        PanelPart,
        PanelDialog(OpenPanel::Blueprints),
        DespawnOnExit(state),
    ));
    // Pas de rangée de boutons : elle ne laisserait qu'une marge vide.
    commands.entity(parts.buttons).insert(Node {
        display: Display::None,
        ..default()
    });
    commands
        .entity(parts.content)
        .insert(ScaledNode::new(|n, s| n.row_gap = s.px(8.0)));
    spawn_toolbar(commands, palette, parts.content, view, can_save);
    commands.spawn((
        Area::Tags,
        Node {
            flex_wrap: FlexWrap::Wrap,
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollArea,
        Hovered::default(),
        ScaledNode::new(|n, s| {
            n.column_gap = s.px(4.0);
            n.row_gap = s.px(4.0);
            // Trois rangées de tags ; au-delà, elles défilent.
            n.max_height = s.px(58.0);
        }),
        ChildOf(parts.content),
    ));
    let frame = commands
        .spawn((Node::default(), ChildOf(parts.content)))
        .id();
    let list = commands
        .spawn((
            Area::Cards,
            ScrollArea,
            Hovered::default(),
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(COLUMNS, 1.0),
                // Peu de cartes : elles gardent leur hauteur.
                align_content: AlignContent::Start,
                width: percent(100),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.height = s.px(LIST_HEIGHT);
                n.column_gap = s.px(8.0);
                n.row_gap = s.px(8.0);
                n.padding = UiRect::right(s.px(8.0));
            }),
            ChildOf(frame),
        ))
        .id();
    commands.spawn((ui_kit::list_scrollbar(list, palette), ChildOf(frame)));
    commands.spawn((
        Area::Status,
        Node::default(),
        ScaledNode::new(|n, s| n.min_height = s.px(14.0)),
        ChildOf(parts.content),
    ));
}

/// Recherche, ordre, IMPORTER et, en partie, ENREGISTRER.
fn spawn_toolbar(
    commands: &mut Commands,
    palette: &Palette,
    content: Entity,
    view: &View,
    can_save: Option<bool>,
) {
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Stretch,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(6.0)),
            ChildOf(content),
        ))
        .id();
    let search = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    commands.spawn((
        SearchField,
        form::field(&view.filter.text, MAX_SEARCH, palette),
        FocusOnOpen,
        ChildOf(search),
    ));
    commands.spawn((
        Placeholder,
        text(
            t("port.blueprintLibrary.search"),
            font::PLAIN,
            palette.text_dim,
        ),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| n.left = s.px(10.0)),
        ChildOf(search),
    ));
    let sort = commands
        .spawn((
            LibraryButton::Sort,
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade::default(),
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::horizontal(s.px(8.0));
                n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
            }),
            BackgroundColor(palette.choice_bg),
            ChildOf(row),
        ))
        .id();
    commands.spawn((
        SortLabel,
        text("", font::SMALL, palette.text),
        TextLayout::no_wrap(),
        ChildOf(sort),
    ));
    commands.spawn((
        LibraryButton::Import,
        styled_button(
            ButtonStyle::Blue,
            t("port.blueprintLibrary.import"),
            font::PLAIN,
        ),
        ChildOf(row),
    ));
    if let Some(can_save) = can_save {
        let style = if can_save {
            ButtonStyle::Green
        } else {
            ButtonStyle::Disabled
        };
        commands.spawn((
            LibraryButton::SaveHeld,
            styled_button(style, t("port.blueprintLibrary.save"), font::PLAIN),
            ChildOf(row),
        ));
    }
}

/// Le champ de recherche filtre pendant la frappe. Quand la recherche est vidée d'ailleurs
/// (plan enregistré), le champ suit.
pub(super) fn read_search(
    field: Option<Single<(&mut EditableText, Ref<SearchField>)>>,
    mut placeholder: Query<&mut Node, With<Placeholder>>,
    mut view: ResMut<View>,
    mut typed: Local<String>,
) {
    let Some(field) = field else {
        return;
    };
    let (mut input, field) = field.into_inner();
    let value = input.value().to_string();
    if field.is_added() {
        typed.clone_from(&value);
    } else if *typed != value {
        view.filter.text.clone_from(&value);
        view.limit = super::PAGE;
        typed.clone_from(&value);
    } else if view.filter.text != value && input.pending_edits.is_empty() {
        input.queue_edit(TextEdit::SelectAll);
        input.queue_edit(TextEdit::Insert(view.filter.text.as_str().into()));
    }
    let display = if value.is_empty() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut placeholder {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Refait les tags, les cartes et le message quand la vue ou la collection change.
pub(super) fn refresh(
    mut commands: Commands,
    view: Res<View>,
    library: Res<Library>,
    settings: Res<Settings>,
    sim: Option<Res<Sim>>,
    assets: Res<AssetServer>,
    areas: Query<(Entity, &Area)>,
    mut sort: Query<&mut Text, With<SortLabel>>,
) {
    if areas.is_empty() || !(view.is_changed() || library.is_changed()) {
        return;
    }
    let palette = ui_kit::palette(settings.theme);
    for mut label in &mut sort {
        label.0 = t(match view.filter.sort {
            SortBy::Newest => "port.blueprintLibrary.sortNewest",
            SortBy::Name => "port.blueprintLibrary.sortName",
            SortBy::Size => "port.blueprintLibrary.sortSize",
        });
    }
    let found = library.0.search(&view.filter);
    let total = library.0.entries().len();
    for (area, kind) in &areas {
        commands.entity(area).despawn_children();
        match kind {
            Area::Tags => spawn_tags(&mut commands, palette, &library, &view, area),
            Area::Cards => {
                if found.is_empty() {
                    spawn_empty(&mut commands, palette, total == 0, area);
                }
                for entry in found.iter().take(view.limit) {
                    let card = Card {
                        entry,
                        palette,
                        sim: sim.as_deref(),
                        pins: settings.shows_blueprint_hotbar(),
                    };
                    spawn_card(&mut commands, &assets, card, area);
                }
                if found.len() > view.limit {
                    commands.spawn((
                        LibraryButton::ShowMore,
                        styled_button(
                            ButtonStyle::Blue,
                            t("port.blueprintLibrary.showMore"),
                            font::PLAIN,
                        ),
                        ChildOf(area),
                    ));
                }
            }
            Area::Status => {
                let (message, color) = match &view.status {
                    Some(status) if status.error => (status.text.clone(), colors::RED),
                    Some(status) => (status.text.clone(), colors::GREEN),
                    None => (
                        tf(
                            "port.blueprintLibrary.count",
                            &[
                                ("shown", &found.len().to_string()),
                                ("total", &total.to_string()),
                            ],
                        ),
                        palette.text_dim,
                    ),
                };
                commands.spawn((text(message, font::SMALL, color), ChildOf(area)));
            }
        }
    }
}

fn spawn_tags(
    commands: &mut Commands,
    palette: &Palette,
    library: &Library,
    view: &View,
    area: Entity,
) {
    let tags = library.0.tags();
    if tags.is_empty() {
        return;
    }
    let chosen = &view.filter.tags;
    commands.spawn((
        LibraryButton::AllTags,
        chip(
            &t("port.blueprintLibrary.allTags"),
            chosen.is_empty(),
            palette,
        ),
        ChildOf(area),
    ));
    for (tag, count) in tags {
        let on = chosen.iter().any(|t| same_tag(t, &tag));
        commands.spawn((
            chip(&format!("{tag} ({count})"), on, palette),
            LibraryButton::Tag(tag),
            ChildOf(area),
        ));
    }
}

/// Texte d'une liste vide : collection sans plan, ou recherche sans résultat.
fn spawn_empty(commands: &mut Commands, palette: &Palette, no_blueprint: bool, area: Entity) {
    let key = if no_blueprint {
        "port.blueprintLibrary.empty"
    } else {
        "port.blueprintLibrary.noResult"
    };
    commands.spawn((
        Node {
            grid_column: GridPlacement::span(COLUMNS),
            justify_content: JustifyContent::Center,
            ..default()
        },
        ScaledNode::new(|n, s| n.padding = UiRect::axes(s.px(60.0), s.px(100.0))),
        children![(
            text(t(key), font::PLAIN, palette.text_dim),
            TextLayout::justify(Justify::Center),
        )],
        ChildOf(area),
    ));
}

/// Ce que montre une carte.
#[derive(Debug, Clone, Copy)]
struct Card<'a> {
    entry: &'a Entry,
    palette: &'a Palette,
    /// Partie en cours.
    sim: Option<&'a Sim>,
    /// La barre des plans épinglés est affichée : la carte a une épingle.
    pins: bool,
}

fn spawn_card(commands: &mut Commands, assets: &AssetServer, shown: Card, area: Entity) {
    let Card { entry, palette, .. } = shown;
    let card = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                // Les colonnes restent égales même avec un nom long.
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::all(s.px(6.0));
                n.row_gap = s.px(3.0);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(palette.row_bg),
            ChildOf(area),
        ))
        .id();
    let mut preview = commands.spawn((
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.height = s.px(THUMBNAIL_HEIGHT);
            n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
        }),
        BackgroundColor(palette.dialog_bg),
        children![(
            Thumbnail {
                id: entry.id,
                rect: None,
            },
            Node {
                height: percent(90),
                ..default()
            },
        )],
        ChildOf(card),
    ));
    if let Some(pin) = entry.pin.filter(|_| shown.pins) {
        preview.with_child((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.left = s.px(4.0);
                n.top = s.px(4.0);
                n.padding = UiRect::axes(s.px(4.0), s.px(1.0));
                n.border_radius = BorderRadius::all(s.px(3.0));
            }),
            BackgroundColor(colors::BLUE),
            children![(
                text(pin_key(pin), font::SMALL * 0.9, Color::WHITE),
                TextLayout::no_wrap(),
            )],
        ));
    }
    commands.spawn((
        text(entry.name.clone(), font::PLAIN, palette.heading),
        TextLayout::no_wrap(),
        ChildOf(card),
    ));
    commands.spawn((
        text(
            summary(&entry.blueprint),
            font::SMALL * 0.9,
            palette.text_dim,
        ),
        TextLayout::no_wrap(),
        ChildOf(card),
    ));
    // Une ligne, même sans tag : les boutons s'alignent d'une carte à l'autre.
    commands.spawn((
        text(
            entry
                .tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join("  "),
            font::SMALL * 0.9,
            colors::BLUE,
        ),
        TextLayout::no_wrap(),
        Node::default(),
        ScaledNode::new(|n, s| n.min_height = s.px(11.0)),
        ChildOf(card),
    ));
    spawn_actions(commands, assets, shown, card);
}

/// UTILISER (en partie), COPIER, épingle (avec la barre des plans épinglés), crayon et
/// corbeille.
fn spawn_actions(commands: &mut Commands, assets: &AssetServer, shown: Card, card: Entity) {
    let Card {
        entry, sim, pins, ..
    } = shown;
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(5.0);
                n.margin = UiRect::top(s.px(2.0));
            }),
            ChildOf(card),
        ))
        .id();
    if let Some(sim) = sim {
        // Verrouillé, le bouton reste cliquable : il dit alors pourquoi.
        let style = if locked(&entry.blueprint, sim).is_some() {
            ButtonStyle::Dark
        } else {
            ButtonStyle::Green
        };
        commands.spawn((
            LibraryButton::Use(entry.id),
            styled_button(style, t("port.blueprintLibrary.use"), font::SMALL),
            ChildOf(row),
        ));
    }
    commands.spawn((
        LibraryButton::Copy(entry.id),
        styled_button(
            ButtonStyle::Blue,
            t("port.blueprintLibrary.copy"),
            font::SMALL,
        ),
        ChildOf(row),
    ));
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(row),
    ));
    if pins {
        // Pleine quand le plan est épinglé.
        let rest = if entry.pin.is_some() { 1.0 } else { 0.35 };
        commands
            .spawn((
                LibraryButton::Pin(entry.id),
                icon_button(assets.load("ui/icons/pin.png"), 12.0),
                ChildOf(row),
            ))
            .insert((DarkThemeInvert, HoverFade { rest, hover: 0.8 }));
    }
    for (button, icon) in [
        (LibraryButton::Edit(entry.id), "ui/icons/edit_key.png"),
        (LibraryButton::Delete(entry.id), "ui/icons/delete.png"),
    ] {
        commands
            .spawn((button, icon_button(assets.load(icon), 12.0), ChildOf(row)))
            .insert((
                DarkThemeInvert,
                HoverFade {
                    rest: 0.5,
                    hover: 0.8,
                },
            ));
    }
}
