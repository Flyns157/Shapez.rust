//! Page « Formes » du menu principal : visualiseur de formes, équivalent de
//! [shapez.io-viewer](https://github.com/tobspr-games/shapez.io-viewer).
//!
//! À gauche, le code court à saisir, l'aperçu, l'export en PNG et le partage. À droite,
//! deux onglets ([`side`]) : le guide des codes, ouvert par défaut, et les formes
//! découvertes dans toutes les parties, lues seulement quand on ouvre leur onglet.

mod code;
mod side;

use bevy::{
    clipboard::Clipboard,
    ecs::system::SystemParam,
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    text::{EditableText, FontSize, TextCursorStyle, TextEdit},
    ui_widgets::{Activate, TextInput},
};
use shapez_core::{ShapeDef, rng::Alea};
use shapez_render_shapes::{ShapeTheme, render_png};

use self::side::{Side, Tab};
use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::t,
    links::open_link,
    persistence::{
        save_files::{self, FileTask},
        saves::Saves,
        settings::Settings,
    },
    render::shape_textures::shape_image,
    screens::about::{back_on_escape, spawn_screen_root},
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, Palette, RADIUS, UiPalette,
        colors, font, styled_button,
    },
};

/// Forme affichée à l'ouverture, comme dans l'original.
const FIRST_SHAPE: &str = "CuCuCuCu";
/// Longueur maximale de la saisie : assez pour un lien de partage de quatre couches.
const MAX_INPUT: usize = 80;
/// Côté de l'aperçu et de l'image exportée, en pixels (`#result` de l'original).
const PREVIEW_SIZE: u32 = 512;
/// Largeur de la colonne de gauche, en pixels CSS.
const LEFT_WIDTH: f32 = 270.0;

#[derive(Debug, Default)]
pub struct GalleryPlugin;

impl Plugin for GalleryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Viewer>()
            .init_resource::<Side>()
            .add_systems(
                OnEnter(AppState::ShapeGallery),
                (reset, spawn_screen).chain(),
            )
            // Les formes et leurs images ne restent pas en mémoire hors de la page.
            .add_systems(OnExit(AppState::ShapeGallery), reset)
            .add_systems(
                Update,
                (
                    back_on_escape,
                    (read_input, show_shape).chain(),
                    (side::receive, side::refresh).chain(),
                )
                    .run_if(in_state(AppState::ShapeGallery)),
            )
            .add_observer(on_activate);
    }
}

/// Saisie lue et forme affichée.
#[derive(Resource, Debug, Default)]
struct Viewer {
    /// Dernier texte lu dans le champ.
    input: Option<String>,
    /// Dernière forme valide : elle reste affichée pendant qu'on corrige le code, et
    /// c'est elle qu'on exporte et partage.
    shape: Option<ShapeDef>,
    /// Pourquoi le code est refusé.
    error: Option<String>,
}

/// Boutons de la page.
#[derive(Component, Debug, Clone, Copy)]
enum ViewerButton {
    /// Affiche cette forme (exemples et formes découvertes).
    View(ShapeDef),
    Random,
    Export,
    Share,
    /// Ouvre le lien de partage de cette forme dans le navigateur.
    OpenLink(ShapeDef),
    Tab(Tab),
    /// Va à cette page des formes découvertes.
    Page(usize),
}

#[derive(Component, Debug)]
struct CodeInput;

/// Ligne sous le champ : « Forme générée », ou l'erreur.
#[derive(Component, Debug)]
struct StatusLine;

#[derive(Component, Debug)]
struct Preview;

fn reset(mut viewer: ResMut<Viewer>, mut side: ResMut<Side>) {
    *viewer = Viewer::default();
    *side = Side::default();
}

/// Couleurs de dessin des formes sur le fond des panneaux du thème.
fn shape_theme(theme: ThemeId) -> &'static ShapeTheme {
    match theme {
        ThemeId::Light => &ShapeTheme::LIGHT,
        ThemeId::Dark | ThemeId::Oled => &ShapeTheme::DARK,
    }
}

fn spawn_screen(mut commands: Commands, ui: UiPalette) {
    let palette = ui.get();
    let root = spawn_screen_root(
        &mut commands,
        palette,
        AppState::ShapeGallery,
        &t("port.viewer.title"),
    );
    commands.entity(root).with_children(|root| {
        root.spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(10.0)),
        ))
        .with_children(|columns| {
            columns
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.width = s.px(LEFT_WIDTH);
                        n.row_gap = s.px(6.0);
                    }),
                ))
                .with_children(|left| spawn_left(left, palette));
            side::spawn_panel(columns, palette);
        });
    });
}

/// Colonne de gauche : champ, message, aperçu, puis EXPORTER et PARTAGER.
fn spawn_left(left: &mut ChildSpawnerCommands, palette: &Palette) {
    let mut editable = EditableText::new(FIRST_SHAPE);
    editable.max_characters = Some(MAX_INPUT);
    editable.queue_edit(TextEdit::SelectAll);
    left.spawn((
        CodeInput,
        TextInput,
        editable,
        TextLayout::no_wrap(),
        TextFont {
            font_size: FontSize::Px(font::PLAIN),
            font_features: ui_kit::code_features(),
            ..default()
        },
        ScaledFont(font::PLAIN),
        TextColor(palette.text),
        TextCursorStyle {
            color: palette.text,
            selection_color: colors::GREEN,
            ..default()
        },
        Node {
            width: percent(100),
            flex_shrink: 0.0,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::all(s.px(10.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
        }),
        BackgroundColor(palette.panel_bg),
        TabIndex(0),
        FocusOnOpen,
    ));
    left.spawn((
        StatusLine,
        ui_kit::text("", font::PLAIN * 0.85, colors::GREEN),
        // Place gardée pour une erreur sur deux lignes : l'aperçu ne saute pas.
        Node::default(),
        ScaledNode::new(|n, s| n.min_height = s.px(28.0)),
    ));
    left.spawn((
        Node {
            justify_content: JustifyContent::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::all(s.px(20.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(palette.panel_bg),
        children![(
            Preview,
            ImageNode::default(),
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(LEFT_WIDTH - 40.0);
                n.height = s.px(LEFT_WIDTH - 40.0);
            }),
        )],
    ));
    left.spawn((
        Node::default(),
        ScaledNode::new(|n, s| n.column_gap = s.px(6.0)),
        children![
            (
                ViewerButton::Export,
                styled_button(ButtonStyle::Blue, t("port.viewer.export"), font::PLAIN),
            ),
            (
                ViewerButton::Share,
                styled_button(ButtonStyle::Blue, t("port.viewer.share"), font::PLAIN),
            ),
        ],
    ));
}

/// Relit le champ quand son texte change.
fn read_input(input: Single<&EditableText, With<CodeInput>>, mut viewer: ResMut<Viewer>) {
    let value = input.value().to_string();
    if viewer.input.as_ref() == Some(&value) {
        return;
    }
    match code::parse_input(&value) {
        Ok(def) => {
            viewer.shape = Some(def);
            viewer.error = None;
        }
        Err(e) => viewer.error = Some(code::describe_error(&e)),
    }
    viewer.input = Some(value);
}

fn show_shape(
    viewer: Res<Viewer>,
    settings: Res<Settings>,
    status: Single<(&mut Text, &mut TextColor), With<StatusLine>>,
    mut preview: Single<&mut ImageNode, With<Preview>>,
    mut images: ResMut<Assets<Image>>,
    mut shown: Local<Option<(ShapeDef, AssetId<Image>)>>,
) {
    if !viewer.is_changed() {
        return;
    }
    let (mut text, mut color) = status.into_inner();
    (text.0, color.0) = match &viewer.error {
        Some(error) => (error.clone(), colors::RED),
        None => (t("port.viewer.generated"), colors::GREEN),
    };
    let Some(def) = viewer.shape else {
        return;
    };
    // L'image change avec la forme, ou quand la page vient d'être rouverte.
    if *shown != Some((def, preview.image.id())) {
        preview.image = images.add(shape_image(&def, PREVIEW_SIZE, shape_theme(settings.theme)));
        *shown = Some((def, preview.image.id()));
    }
}

/// Ce que les boutons de la page modifient.
#[derive(SystemParam)]
struct PageState<'w, 's> {
    viewer: Res<'w, Viewer>,
    side: ResMut<'w, Side>,
    saves: Res<'w, Saves>,
    files: ResMut<'w, FileTask>,
    clipboard: Option<ResMut<'w, Clipboard>>,
    inputs: Query<'w, 's, &'static mut EditableText, With<CodeInput>>,
}

impl PageState<'_, '_> {
    /// Écrit le code de `def` dans le champ ; [`read_input`] l'affiche ensuite.
    fn view(&mut self, def: ShapeDef) {
        for mut input in &mut self.inputs {
            input.queue_edit(TextEdit::SelectAll);
            input.queue_edit(TextEdit::Insert(def.short_key().into()));
        }
    }
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&ViewerButton>,
    mut page: PageState,
    ui: UiPalette,
    mut commands: Commands,
) {
    let Ok(&button) = buttons.get(activate.event_target()) else {
        return;
    };
    match button {
        ViewerButton::View(def) => page.view(def),
        ViewerButton::Random => {
            let seed = web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            page.view(code::random_shape(&mut Alea::new(&seed.to_string())));
        }
        ViewerButton::Export => {
            if let Some(def) = page.viewer.shape {
                save_files::start_shape_export(&mut page.files, render_png(&def, PREVIEW_SIZE));
            }
        }
        ViewerButton::Share => {
            if let Some(def) = page.viewer.shape {
                let url = code::share_url(&def);
                let copied = page
                    .clipboard
                    .as_mut()
                    .is_some_and(|clipboard| clipboard.set_text(url.clone()).is_ok());
                spawn_share_dialog(&mut commands, ui.get(), def, url, copied);
            }
        }
        ViewerButton::OpenLink(def) => open_link(&code::share_url(&def)),
        ViewerButton::Tab(tab) => page.side.open(tab, page.saves.0.as_ref()),
        ViewerButton::Page(index) => page.side.page = index,
    }
}

/// Dialogue du lien de partage, déjà copié si `copied`.
fn spawn_share_dialog(
    commands: &mut Commands,
    palette: &Palette,
    def: ShapeDef,
    url: String,
    copied: bool,
) {
    let intro = if copied {
        "port.viewer.shareCopied"
    } else {
        "port.viewer.shareText"
    };
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("port.viewer.share"))
            .text(t(intro))
            .text(url),
    );
    commands.spawn((
        ViewerButton::OpenLink(def),
        ui_kit::dialog_button(ButtonStyle::Blue, t("port.viewer.openLink"), None),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}
