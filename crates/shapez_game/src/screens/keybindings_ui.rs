//! Écran des contrôles (port de `states/keybindings.js` et `css/states/keybindings.scss`),
//! ouvert depuis les paramètres, du menu principal ou par-dessus la partie.
//!
//! En-tête « ← CONTRÔLES » (avec, propres au portage, l'import et l'export des touches, voir
//! [`super::config_transfer`], et la recherche d'une action ou d'une touche), bandeau d'astuce
//! et bouton RÉINITIALISER LES CONTRÔLES (avec confirmation), puis la liste par catégories de `KEYMAPPINGS` : libellé gris, touche en
//! bleu, crayon (dialogue « CHANGER LES CONTRÔLES ») et réinitialisation, grisée tant que
//! la touche est celle par défaut.
//!
//! Les actions réassignables du portage sont celles de [`keybindings::Action`], y compris
//! les modificateurs (Ctrl et Maj des sélections et rotations) et les actions propres au
//! portage (pause, vitesse, annuler…). Les raccourcis d'édition s'affichent avec leur
//! Ctrl (« CTRL+C »). Entrée et Échap, que le portage garde fixes, sont affichées avec le
//! crayon grisé, comme `back` (`builtin`) dans l'original. Les lignes du JS dont l'action
//! n'existe pas dans le portage (ATH, info-bulle de forme…) ne sont pas affichées.

use bevy::{
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{MouseScrollUnit, MouseWheel},
    },
    picking::hover::Hovered,
    prelude::*,
    text::EditableText,
    ui::InteractionDisabled,
    ui_widgets::{Activate, ActivateOnPress, Button},
};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::t,
    input::keybindings::{self, Action, Category, canonical, is_assignable, set_key},
    persistence::{
        config_files::ConfigKind,
        settings::{Settings, toggle_fullscreen},
    },
    screens::config_transfer::spawn_transfer_buttons,
    state::{MenuOverlay, Screen, screen_back},
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, HoverFade, Modal, Palette, RADIUS, SearchQuery,
        UiPalette, clear_field, dialog_button, font, search_matches, spawn_confirm_dialog,
        spawn_dialog, spawn_header_search, styled_button, text, upper,
    },
};

/// Défilement d'un cran de molette, en pixels.
const LINE_PIXELS: f32 = 40.0;

#[derive(Debug, Default)]
pub struct KeybindingsUiPlugin;

impl Plugin for KeybindingsUiPlugin {
    fn build(&self, app: &mut App) {
        // L'écran s'ouvre depuis les paramètres du menu principal (état `Keybindings`)
        // ou depuis ceux de la partie (overlay `Keybindings`).
        app.init_resource::<Capturing>()
            .add_systems(Startup, load_icons)
            .add_systems(Update, (prepare_light_icons, sync_screen).chain())
            .add_systems(
                Update,
                (capture_key, back_on_escape, scroll, refresh)
                    .chain()
                    .after(sync_screen)
                    // La touche qui ferme la capture ne bascule pas aussi le plein
                    // écran.
                    .after(toggle_fullscreen)
                    .run_if(Screen::Keybindings.shown()),
            )
            .add_observer(on_activate);
    }
}

// ---------------------------------------------------------------------------
// Lignes de l'écran

/// Catégorie de l'écran, dans l'ordre de `KEYMAPPINGS` (`general` en tête).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// Touches fixes (Entrée, Échap) puis actions de [`Category::General`].
    General,
    Game(Category),
}

impl Section {
    const ALL: [Self; 7] = [
        Self::General,
        Self::Game(Category::Ingame),
        Self::Game(Category::Navigation),
        Self::Game(Category::Buildings),
        Self::Game(Category::Placement),
        Self::Game(Category::MassSelect),
        Self::Game(Category::PlacementModifiers),
    ];

    fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Game(category) => category.id(),
        }
    }

    fn title(self) -> String {
        t(&format!("keybindings.categoryLabels.{}", self.id()))
    }
}

/// Touche fixe du portage qui a sa ligne dans le JS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FixedKey {
    Enter,
    Escape,
}

impl FixedKey {
    /// Libellé de `getStringForKeyCode`. La police du jeu n'a pas « ⏎ » (le navigateur
    /// le prend dans une autre police) : Entrée est écrite en toutes lettres.
    fn label(self) -> String {
        match self {
            Self::Enter => t("port.keybindingsScreen.enter"),
            Self::Escape => t("global.keys.escape"),
        }
    }
}

/// Une ligne de la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// Touche réassignable.
    Action(Action),
    /// Touche fixe : identifiant JS (`keybindings.mappings.<id>`) et touche.
    Fixed(&'static str, FixedKey),
}

impl Entry {
    fn title(self) -> String {
        match self {
            Self::Action(action) => action.title(),
            Self::Fixed(id, _) => t(&format!("keybindings.mappings.{id}")),
        }
    }
}

/// Lignes d'une catégorie, dans l'ordre de `KEYMAPPINGS`.
fn entries(section: Section) -> Vec<Entry> {
    match section {
        Section::General => [
            Entry::Fixed("confirm", FixedKey::Enter),
            Entry::Fixed("back", FixedKey::Escape),
        ]
        .into_iter()
        .chain(actions_of(Category::General))
        .collect(),
        Section::Game(category) => actions_of(category).collect(),
    }
}

/// La ligne répond à la recherche, par son libellé, sa touche affichée ou sa catégorie.
fn entry_matches(query: &str, section: Section, entry: Entry, key: &str) -> bool {
    search_matches(query, &[entry.title(), key.to_owned(), section.title()])
}

fn actions_of(category: Category) -> impl Iterator<Item = Entry> {
    Action::all()
        .filter(move |a| a.category() == category)
        .map(Entry::Action)
}

/// Capture en cours d'une touche (dialogue « Changer la touche » ouvert) : les
/// raccourcis globaux, comme le plein écran, l'attendent.
pub fn capturing_key(capturing: Option<Res<Capturing>>) -> bool {
    capturing.is_some_and(|c| c.0.is_some())
}

// ---------------------------------------------------------------------------
// Composants et ressources

/// Capture en cours : action dont on attend la touche et dialogue affiché.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Capturing(Option<(Action, Entity)>);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Change(Action),
    Reset(Action),
    ResetAll,
    ConfirmResetAll,
    Back,
}

/// Racine de l'écran.
#[derive(Component, Debug)]
struct Root;

/// Conteneur défilant (bandeau et liste).
#[derive(Component, Debug)]
struct Scroller;

/// Catégories et lignes, reconstruites quand une touche change.
#[derive(Component, Debug)]
struct List;

/// Champ de recherche de l'en-tête.
#[derive(Component, Debug)]
struct KeybindingsSearch;

/// Dialogue ouvert depuis l'écran, fermé avec lui.
#[derive(Component, Debug)]
struct ScreenDialog;

/// Icônes des boutons ; en thème sombre, copies claires (`filter: invert(1)` du CSS).
#[derive(Resource, Debug)]
struct Icons {
    edit: Handle<Image>,
    reset: Handle<Image>,
    light: Option<(Handle<Image>, Handle<Image>)>,
}

impl Icons {
    /// Icônes pour le thème, ou `None` si les copies claires ne sont pas encore prêtes.
    fn for_theme(&self, theme: ThemeId) -> Option<(Handle<Image>, Handle<Image>)> {
        match theme {
            ThemeId::Light => Some((self.edit.clone(), self.reset.clone())),
            ThemeId::Dark | ThemeId::Oled => self.light.clone(),
        }
    }
}

fn load_icons(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Icons {
        edit: assets.load("ui/icons/edit_key.png"),
        reset: assets.load("ui/icons/reset_key.png"),
        light: None,
    });
}

/// Inverse les couleurs d'une image RGBA 8 bits en gardant sa transparence.
fn inverted(image: &Image) -> Option<Image> {
    let mut copy = image.clone();
    let data = copy.data.as_mut()?;
    if image.texture_descriptor.format.block_copy_size(None) != Some(4) {
        return None;
    }
    for pixel in data.chunks_exact_mut(4) {
        for channel in &mut pixel[..3] {
            *channel = 255 - *channel;
        }
    }
    Some(copy)
}

fn prepare_light_icons(icons: Option<ResMut<Icons>>, mut images: ResMut<Assets<Image>>) {
    let Some(mut icons) = icons else {
        return;
    };
    if icons.light.is_some() {
        return;
    }
    let (Some(edit), Some(reset)) = (
        images.get(&icons.edit).and_then(inverted),
        images.get(&icons.reset).and_then(inverted),
    ) else {
        return;
    };
    icons.light = Some((images.add(edit), images.add(reset)));
}

// ---------------------------------------------------------------------------
// Couleurs propres à l'écran (`keybindings.scss`)

/// Couleur des libellés (`.entry { color }`).
fn entry_color(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => Color::srgb_u8(0x88, 0x8c, 0x8f),
        ThemeId::Dark => Color::srgb_u8(0xc0, 0xc4, 0xc8),
        ThemeId::Oled => ui_kit::OLED.text,
    }
}

/// Trait pointillé sous chaque ligne (`border-bottom: 1px dotted #eee`).
fn entry_border(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => Color::srgb_u8(0xee, 0xee, 0xee),
        ThemeId::Dark => Color::srgb_u8(0x88, 0x88, 0x88),
        ThemeId::Oled => Color::srgb_u8(0x3a, 0x3c, 0x44),
    }
}

/// Fond du bandeau d'astuce (`.hint`).
fn hint_bg(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => Color::srgb_u8(0xee, 0xee, 0xee),
        ThemeId::Dark => Color::srgb_u8(0x3e, 0x40, 0x48),
        ThemeId::Oled => ui_kit::OLED.row_bg,
    }
}

// ---------------------------------------------------------------------------
// Construction

/// Crée ou retire l'écran selon l'état et l'overlay.
fn sync_screen(
    mut commands: Commands,
    state: Res<State<AppState>>,
    overlay: Res<MenuOverlay>,
    roots: Query<Entity, With<Root>>,
    dialogs: Query<Entity, With<ScreenDialog>>,
    mut capturing: ResMut<Capturing>,
    settings: Res<Settings>,
    ui: UiPalette,
) {
    let visible = Screen::Keybindings.visible(*state.get(), *overlay);
    if visible && roots.is_empty() {
        capturing.0 = None;
        spawn_screen(&mut commands, ui.get(), settings.theme);
    } else if !visible && !roots.is_empty() {
        capturing.0 = None;
        for entity in roots.iter().chain(&dialogs) {
            commands.entity(entity).try_despawn();
        }
    }
}

fn spawn_screen(commands: &mut Commands, palette: &Palette, theme: ThemeId) {
    commands
        .spawn((Root, ui_kit::screen_root(palette)))
        .with_children(|root| {
            root.spawn(ui_kit::screen_header()).with_children(|header| {
                header
                    .spawn(ui_kit::header_side(JustifyContent::FlexStart))
                    .with_children(|side| {
                        side.spawn((Control::Back, ui_kit::back_button()));
                        side.spawn(ui_kit::screen_title(t("keybindings.title"), palette));
                    });
                spawn_header_search(
                    header,
                    palette,
                    KeybindingsSearch,
                    t("port.keybindingsScreen.search"),
                    "",
                );
                spawn_transfer_buttons(header, ConfigKind::Keybindings);
            });
            root.spawn(ui_kit::screen_panel(palette))
                .with_children(|panel| {
                    panel
                        .spawn((
                            Scroller,
                            Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                overflow: Overflow::scroll_y(),
                                ..default()
                            },
                            ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(5.0))),
                            ScrollPosition::default(),
                        ))
                        .with_children(|scroller| {
                            spawn_top_entries(scroller, theme);
                            scroller.spawn((
                                List,
                                Node {
                                    flex_direction: FlexDirection::Column,
                                    ..default()
                                },
                            ));
                        });
                });
        });
}

/// Bandeau d'astuce et bouton de réinitialisation (`.topEntries`).
fn spawn_top_entries(parent: &mut ChildSpawnerCommands, theme: ThemeId) {
    parent
        .spawn((
            Node {
                align_items: AlignItems::Stretch,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(5.0);
                n.margin = UiRect::bottom(s.px(10.0));
            }),
        ))
        .with_children(|top| {
            top.spawn((
                Node {
                    flex_grow: 1.0,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::axes(s.px(10.0), s.px(6.0));
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                BackgroundColor(hint_bg(theme)),
                children![text(t("keybindings.hint"), font::PLAIN, entry_text(theme))],
            ));
            top.spawn((
                Control::ResetAll,
                styled_button(
                    ButtonStyle::Blue,
                    t("keybindings.resetKeybindings"),
                    font::BUTTON,
                ),
            ));
        });
}

/// Texte du bandeau, un peu plus foncé que les libellés.
fn entry_text(theme: ThemeId) -> Color {
    match theme {
        ThemeId::Light => Color::srgb_u8(0x66, 0x66, 0x6b),
        ThemeId::Dark => Color::srgb_u8(0xdd, 0xdd, 0xdd),
        ThemeId::Oled => ui_kit::OLED.heading,
    }
}

/// Reconstruit la liste quand les touches ou la recherche changent (ou à l'arrivée des
/// icônes claires).
fn refresh(
    mut commands: Commands,
    settings: Res<Settings>,
    icons: Option<Res<Icons>>,
    list: Single<Entity, With<List>>,
    added: Query<(), Added<List>>,
    search: Single<Ref<SearchQuery>, With<KeybindingsSearch>>,
    mut scroller: Single<&mut ScrollPosition, With<Scroller>>,
    mut built: Local<bool>,
    ui: UiPalette,
) {
    let Some(icons) = icons else {
        return;
    };
    let fresh = !added.is_empty();
    if !fresh && *built && !settings.is_changed() && !icons.is_changed() && !search.is_changed() {
        return;
    }
    if search.is_changed() {
        scroller.y = 0.0;
    }
    let Some((edit, reset)) = icons.for_theme(settings.theme) else {
        *built = false;
        return;
    };
    *built = true;
    let palette = ui.get();
    let theme = settings.theme;
    let overrides = keybindings::parse_overrides(&settings.keybindings);
    let mut found = false;
    commands
        .entity(*list)
        .despawn_children()
        .with_children(|p| {
            for section in Section::ALL {
                let rows: Vec<_> = entries(section)
                    .into_iter()
                    .map(|entry| match entry {
                        Entry::Action(action) => {
                            let key = overrides.get(&action).copied();
                            let label = keybindings::label_with(action, key);
                            (entry, label, key.is_some())
                        }
                        Entry::Fixed(_, key) => (entry, key.label(), false),
                    })
                    .filter(|(entry, key, _)| entry_matches(&search.0, section, *entry, key))
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                found = true;
                p.spawn((
                    text(upper(section.title()), font::HEADING, palette.heading),
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.margin = UiRect::new(Val::ZERO, Val::ZERO, s.px(10.0), s.px(10.0));
                    }),
                ));
                for (entry, key, changed) in rows {
                    spawn_row(p, theme, entry, key, changed, (&edit, &reset));
                }
            }
            if !found {
                p.spawn(text(
                    t("port.keybindingsScreen.noResult"),
                    font::PLAIN,
                    palette.text_dim,
                ));
            }
        });
}

/// Ligne « libellé — touche — crayon — réinitialiser » (`.entry`).
fn spawn_row(
    p: &mut ChildSpawnerCommands,
    theme: ThemeId,
    entry: Entry,
    key: String,
    changed: bool,
    (edit, reset): (&Handle<Image>, &Handle<Image>),
) {
    p.spawn((
        Node {
            align_items: AlignItems::Center,
            border: UiRect::bottom(px(1)),
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.margin = UiRect::top(s.px(2.0));
            n.padding = UiRect::top(s.px(2.0));
            n.column_gap = s.px(4.0);
        }),
        BorderColor::all(entry_border(theme)),
    ))
    .with_children(|row| {
        row.spawn((
            text(entry.title(), font::TEXT, entry_color(theme)),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));
        row.spawn((
            text(key, font::TEXT, ui_kit::colors::BLUE),
            TextLayout::justify(Justify::Center),
            Node {
                justify_content: JustifyContent::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.width = s.px(100.0)),
        ));
        let action = match entry {
            Entry::Action(action) => Some(action),
            Entry::Fixed(..) => None,
        };
        row.spawn(key_button(
            action.map(Control::Change),
            edit.clone(),
            action.is_some(),
        ));
        row.spawn(key_button(
            action.map(Control::Reset),
            reset.clone(),
            changed,
        ));
    });
}

/// Bouton-icône d'une ligne : grisé à 10 % s'il est désactivé.
fn key_button(control: Option<Control>, image: Handle<Image>, enabled: bool) -> impl Bundle {
    let (rest, hover) = if enabled { (0.9, 1.0) } else { (0.1, 0.1) };
    let mut color = Color::WHITE;
    color.set_alpha(rest);
    (
        KeyButton { control, enabled },
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade { rest, hover },
        ImageNode {
            image,
            color,
            ..default()
        },
        Node::default(),
        // Bouton de 15 px, image centrée (`background: center / 40%` sur une image à
        // marges transparentes) : 12 px ici donnent la taille des captures.
        ScaledNode::new(|n, s| {
            n.width = s.px(15.0);
            n.height = s.px(15.0);
            n.padding = UiRect::all(s.px(1.5));
        }),
    )
}

/// Bouton crayon ou réinitialisation ; pose son action et `InteractionDisabled` à
/// l'ajout.
#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = key_button_on_add)]
struct KeyButton {
    control: Option<Control>,
    enabled: bool,
}

fn key_button_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let Some(&KeyButton { control, enabled }) = world.get::<KeyButton>(ctx.entity) else {
        return;
    };
    let mut commands = world.commands();
    let mut entity = commands.entity(ctx.entity);
    match control {
        Some(control) if enabled => {
            entity.insert(control);
        }
        _ => {
            entity.insert(InteractionDisabled);
        }
    }
}

// ---------------------------------------------------------------------------
// Actions

/// Ouvre le dialogue « CHANGER LES CONTRÔLES » (`editKeybinding`).
fn spawn_capture_dialog(commands: &mut Commands, palette: &Palette) -> Entity {
    let parts = spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.editKeybinding.title"))
            .text(t("dialogs.editKeybinding.desc"))
            .closable(false),
    );
    commands.entity(parts.root).insert(ScreenDialog);
    commands.spawn((
        DialogClose(parts.root),
        dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    parts.root
}

/// Confirmation de la réinitialisation (`resetKeybindingsConfirmation`).
fn spawn_reset_confirmation(commands: &mut Commands, palette: &Palette) {
    let parts = spawn_confirm_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.resetKeybindingsConfirmation.title"))
            .text(t("dialogs.resetKeybindingsConfirmation.desc")),
        ((), t("dialogs.buttons.cancel")),
        (
            Control::ConfirmResetAll,
            t("dialogs.buttons.reset"),
            ButtonStyle::Red,
        ),
    );
    commands.entity(parts.root).insert(ScreenDialog);
}

/// Message `keybindingsResetOk` (`showInfo`).
fn spawn_reset_ok(commands: &mut Commands, palette: &Palette) {
    let parts = spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.keybindingsResetOk.title"))
            .text(t("dialogs.keybindingsResetOk.desc"))
            .closable(false),
    );
    commands.entity(parts.root).insert(ScreenDialog);
    commands.spawn((
        DialogClose(parts.root),
        dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&Control>,
    parents: Query<&ChildOf>,
    modals: Query<(), With<Modal>>,
    settings: Option<ResMut<Settings>>,
    mut capturing: ResMut<Capturing>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    let (Ok(&button), Some(mut settings)) = (buttons.get(target), settings) else {
        return;
    };
    let palette = ui_kit::palette(settings.theme);
    match button {
        Control::Change(action) => {
            if capturing.0.is_none() {
                let dialog = spawn_capture_dialog(&mut commands, palette);
                capturing.0 = Some((action, dialog));
            }
        }
        Control::Reset(action) => {
            if settings.keybindings.contains_key(action.id()) {
                settings.keybindings.remove(action.id());
            }
        }
        Control::ResetAll => spawn_reset_confirmation(&mut commands, palette),
        Control::ConfirmResetAll => {
            if !settings.keybindings.is_empty() {
                settings.keybindings.clear();
            }
            if let Some(dialog) = parents.iter_ancestors(target).find(|&e| modals.contains(e)) {
                commands.entity(dialog).try_despawn();
            }
            spawn_reset_ok(&mut commands, palette);
        }
        Control::Back => screen_back(Screen::Keybindings, *state.get(), &mut next, &mut overlay),
    }
}

/// Pendant la capture, la prochaine touche assignable devient celle de l'action et
/// ferme le dialogue (un modificateur de droite compte pour celui de gauche). Échap
/// annule (bouton ANNULER du dialogue) ; Entrée et les touches que le portage garde
/// fixes sont ignorées.
fn capture_key(
    mut input: MessageReader<KeyboardInput>,
    mut capturing: ResMut<Capturing>,
    mut settings: ResMut<Settings>,
    modals: Query<(), With<Modal>>,
    mut commands: Commands,
) {
    let Some((action, dialog)) = capturing.0 else {
        input.clear();
        return;
    };
    if !modals.contains(dialog) {
        // Fermé par ANNULER ou Échap.
        capturing.0 = None;
        input.clear();
        return;
    }
    for event in input.read() {
        if event.state != ButtonState::Pressed || event.repeat {
            continue;
        }
        if event.key_code == KeyCode::Escape {
            capturing.0 = None;
            commands.entity(dialog).try_despawn();
            return;
        }
        let key = canonical(event.key_code);
        if is_assignable(key) {
            set_key(&mut settings, action, key);
            capturing.0 = None;
            commands.entity(dialog).try_despawn();
            return;
        }
    }
}

/// Échap vide la recherche, puis revient aux paramètres. Avec un dialogue ouvert, `ui_kit`
/// garde Échap pour lui.
fn back_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    capturing: Res<Capturing>,
    modals: Query<(), With<Modal>>,
    mut search: Query<(&mut EditableText, &SearchQuery), With<KeybindingsSearch>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut overlay: ResMut<MenuOverlay>,
) {
    if keys.just_pressed(KeyCode::Escape)
        && capturing.0.is_none()
        && !capturing.is_changed()
        && modals.is_empty()
    {
        for (mut field, query) in &mut search {
            if !query.0.is_empty() {
                clear_field(&mut field);
                return;
            }
        }
        screen_back(Screen::Keybindings, *state.get(), &mut next, &mut overlay);
    }
}

fn scroll(
    mut wheel: MessageReader<MouseWheel>,
    modals: Query<(), With<Modal>>,
    mut scroller: Single<&mut ScrollPosition, With<Scroller>>,
) {
    for event in wheel.read() {
        if !modals.is_empty() {
            continue;
        }
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * LINE_PIXELS,
            MouseScrollUnit::Pixel => event.y,
        };
        // La mise en page ramène la position dans les bornes de la liste.
        scroller.y = (scroller.y - dy).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use bevy::ecs::system::RunSystemOnce;

    use shapez_sim::building::BuildingKind;

    use super::*;

    #[test]
    fn default_key_clears_the_override() {
        let mut settings = Settings::default();
        set_key(&mut settings, Action::Pipette, KeyCode::KeyH);
        assert_eq!(settings.keybindings["pipette"], "KeyH");
        set_key(&mut settings, Action::Pipette, KeyCode::KeyQ);
        assert!(settings.keybindings.is_empty());

        let belt = Action::Building(BuildingKind::Belt);
        set_key(&mut settings, belt, KeyCode::Numpad1);
        assert_eq!(
            keybindings::parse_overrides(&settings.keybindings)[&belt],
            KeyCode::Numpad1
        );
    }

    /// Chaque action réassignable a sa ligne, une seule fois, dans sa catégorie.
    #[test]
    fn every_action_is_listed_once_in_its_category() {
        let mut seen = HashSet::new();
        for section in Section::ALL {
            for entry in entries(section) {
                if let Entry::Action(action) = entry {
                    let expected = match action.category() {
                        Category::General => Section::General,
                        category => Section::Game(category),
                    };
                    assert_eq!(section, expected);
                    assert!(seen.insert(action), "{} en double", action.id());
                }
            }
        }
        assert_eq!(seen.len(), Action::all().count());
    }

    /// Une ligne se trouve par son libellé, sa touche ou sa catégorie.
    #[test]
    fn search_finds_a_row_by_title_key_or_category() {
        crate::i18n::tests::use_test_translations();
        let section = Section::Game(Category::Placement);
        let entry = Entry::Action(Action::Pipette);
        let matches = |query: &str| entry_matches(query, section, entry, "Q");
        assert!(matches(""));
        assert!(matches(&entry.title().to_uppercase()));
        assert!(matches("q"));
        assert!(matches(&section.title()));
        assert!(!matches("zzzz"));
    }

    /// L'ordre des lignes suit `KEYMAPPINGS` du JS.
    #[test]
    fn rows_follow_the_js_order() {
        let ids = |section| -> Vec<&'static str> {
            entries(section)
                .into_iter()
                .map(|e| match e {
                    Entry::Action(a) => a.id(),
                    Entry::Fixed(id, _) => id,
                })
                .collect()
        };
        assert_eq!(
            ids(Section::General),
            ["confirm", "back", "toggleFullscreen"]
        );
        assert_eq!(
            ids(Section::Game(Category::Ingame)),
            [
                "menuOpenShop",
                "menuOpenStats",
                // Portage, juste après les autres fenêtres.
                "menuOpenBlueprints",
                "openPinnedBlueprints",
                "blueprintPin1",
                "blueprintPin2",
                "blueprintPin3",
                "blueprintPin4",
                "blueprintPin5",
                "blueprintPin6",
                "blueprintPin7",
                "blueprintPin8",
                "blueprintPin9",
                "toggleHud",
                "exportScreenshot",
                "toggleFPSInfo",
                "switchLayers",
                "showShapeTooltip",
                "togglePause",
                "cycleGameSpeed",
                "stepTickBack",
                "stepTickForward",
                "stepTenTicksBack",
                "stepTenTicksForward",
                "speedTenth",
                "speedHalf",
                "speedNormal",
                "speedDouble",
                "speedQuadruple",
            ]
        );
        assert_eq!(
            ids(Section::Game(Category::Navigation)),
            [
                "mapMoveUp",
                "mapMoveRight",
                "mapMoveDown",
                "mapMoveLeft",
                "mapMoveFaster",
                "centerMap",
                "mapZoomIn",
                "mapZoomOut",
                "createMarker",
                "returnFromMarker"
            ]
        );
        assert_eq!(
            ids(Section::Game(Category::Placement)),
            [
                "pipette",
                "rotateWhilePlacing",
                "rotateInverseModifier",
                "rotateToUp",
                "rotateToDown",
                "rotateToRight",
                "rotateToLeft",
                "cycleBuildingVariants",
                "cycleBuildings",
                "switchDirectionLockSide",
                "copyWireValue",
                "destroyUnderCursor"
            ]
        );
        assert_eq!(
            ids(Section::Game(Category::MassSelect)),
            [
                "massSelectStart",
                "massSelectSelectMultiple",
                "massSelectAllLayers",
                "massSelectLine",
                "massSelectCopy",
                "massSelectCut",
                "massSelectClear",
                "massSelectInvertWires",
                "confirmMassDelete",
                "pasteLastBlueprint",
                "undo",
                "redo"
            ]
        );
        assert_eq!(
            ids(Section::Game(Category::PlacementModifiers)),
            [
                "lockBeltDirection",
                "placementDisableAutoOrientation",
                "placeMultiple",
                "placeInverse"
            ]
        );
        let buildings = ids(Section::Game(Category::Buildings));
        assert_eq!(buildings.first(), Some(&"belt"));
        assert_eq!(buildings.last(), Some(&"transistor"));
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    /// Le dialogue de capture prend la prochaine touche assignable, ignore Entrée et
    /// les touches non assignables, et se ferme ; Échap annule sans rien changer. Un
    /// modificateur de droite est enregistré comme celui de gauche.
    #[test]
    fn capture_assigns_the_next_key_and_closes_the_dialog() {
        let mut app = App::new();
        app.add_message::<KeyboardInput>()
            .insert_resource(Settings::default())
            .init_resource::<Capturing>()
            .add_systems(Update, capture_key);
        let open = |app: &mut App| {
            let dialog = app
                .world_mut()
                .run_system_once(|mut commands: Commands| {
                    spawn_dialog(
                        &mut commands,
                        &ui_kit::LIGHT,
                        DialogSpec::new("").closable(false),
                    )
                    .root
                })
                .expect("dialogue");
            app.world_mut().resource_mut::<Capturing>().0 = Some((Action::MenuOpenShop, dialog));
            dialog
        };

        let dialog = open(&mut app);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::PrintScreen);
        assert!(app.world().get_entity(dialog).is_ok());
        press(&mut app, KeyCode::KeyK);
        assert_eq!(
            app.world().resource::<Settings>().keybindings["menuOpenShop"],
            "KeyK"
        );
        assert_eq!(app.world().resource::<Capturing>().0, None);
        assert!(app.world().get_entity(dialog).is_err());

        let dialog = open(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<Settings>().keybindings["menuOpenShop"],
            "KeyK"
        );
        assert!(app.world().get_entity(dialog).is_err());

        let dialog = open(&mut app);
        press(&mut app, KeyCode::ControlRight);
        assert_eq!(
            app.world().resource::<Settings>().keybindings["menuOpenShop"],
            "ControlLeft"
        );
        assert!(app.world().get_entity(dialog).is_err());
    }

    #[test]
    fn inverted_icons_keep_alpha() {
        let image = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[51, 52, 56, 200],
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        let light = inverted(&image).expect("image RGBA");
        assert_eq!(light.data.as_deref(), Some(&[204, 203, 199, 200][..]));
    }
}
