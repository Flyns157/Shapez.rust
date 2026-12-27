//! Écran « À propos de ce jeu » (port de `states/about.js` et `css/states/about.scss`),
//! état `AppState::About` : logo, puis le texte `about.body` avec ses liens en bleu.
//!
//! Le module porte aussi ce que partagent les écrans textuels du lot (À propos,
//! Historique, Mods) : le rendu des petits bouts de HTML des traductions et du
//! changelog (`rich_spans`) et le retour vers l'écran d'où l'on vient
//! (`InfoReturn`). Les liens sont rendus en texte bleu, sans ouvrir le navigateur.

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    state::state::StateTransitionEvent,
    ui_widgets::Activate,
};

use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::{t, t_raw},
    ui_kit::{self, Palette, UiPalette, colors, font},
};

/// Logo du portage (`branding/`), embarqué pour ne pas dépendre des assets importés.
const LOGO: &[u8] = include_bytes!("../../../../branding/icon-256.png");

/// Liens de `THIRDPARTY_URLS` (`core/config.js`) remplacés dans `about.body`.
const GITHUB_URL: &str = "https://github.com/tobspr-games/shapez.io";
const DISCORD_URL: &str = "https://discord.gg/HN7EVzV";

#[derive(Debug, Default)]
pub struct AboutPlugin;

impl Plugin for AboutPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InfoReturn>()
            .add_systems(PreUpdate, remember_origin)
            .add_systems(OnEnter(AppState::About), spawn_screen)
            .add_systems(Update, back_on_escape.run_if(in_state(AppState::About)))
            .add_observer(on_back);
    }
}

// ---------------------------------------------------------------------------
// Retour

/// État d'où l'on a ouvert À propos ou Mods : le bouton retour et Échap y ramènent
/// (`getDefaultPreviousState` du JS : les paramètres, à défaut).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InfoReturn(pub AppState);

impl Default for InfoReturn {
    fn default() -> Self {
        Self(AppState::Settings)
    }
}

/// Écrans qui reviennent à l'écran précédent.
fn returns_to_origin(state: AppState) -> bool {
    matches!(state, AppState::About | AppState::Mods)
}

/// Écran où ramène le retour, depuis `exited` vers `entered`.
fn origin_after(
    current: AppState,
    exited: Option<AppState>,
    entered: Option<AppState>,
) -> AppState {
    match (exited, entered) {
        // Ouverts depuis le menu principal ou les paramètres ; d'ailleurs (démarrage,
        // partie, qui ne se reprend pas d'ici), retour aux paramètres comme le JS.
        (Some(from @ (AppState::MainMenu | AppState::Settings)), Some(to))
            if returns_to_origin(to) =>
        {
            from
        }
        (_, Some(to)) if returns_to_origin(to) => AppState::Settings,
        _ => current,
    }
}

fn remember_origin(
    mut transitions: MessageReader<StateTransitionEvent<AppState>>,
    mut origin: ResMut<InfoReturn>,
) {
    for event in transitions.read() {
        let next = origin_after(origin.0, event.exited, event.entered);
        if next != origin.0 {
            origin.0 = next;
        }
    }
}

/// Bouton « ← » d'un écran du lot ; le retour suit [`back_target`].
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct InfoBack;

/// Destination du retour depuis `state` : Historique et Formes → menu principal, À propos et
/// Mods → écran d'origine.
pub(crate) fn back_target(state: AppState, origin: InfoReturn) -> Option<AppState> {
    match state {
        AppState::Changelog | AppState::ShapeGallery => Some(AppState::MainMenu),
        s if returns_to_origin(s) => Some(origin.0),
        _ => None,
    }
}

fn go_back(state: &State<AppState>, origin: InfoReturn, next: &mut NextState<AppState>) {
    if let Some(target) = back_target(*state.get(), origin) {
        next.set(target);
    }
}

fn on_back(
    activate: On<Activate>,
    buttons: Query<(), With<InfoBack>>,
    state: Res<State<AppState>>,
    origin: Res<InfoReturn>,
    mut next: ResMut<NextState<AppState>>,
) {
    if buttons.contains(activate.entity) {
        go_back(&state, *origin, &mut next);
    }
}

/// Échap revient en arrière, sauf si un dialogue l'a pris.
pub(crate) fn back_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    modals: Query<(), With<ui_kit::Modal>>,
    state: Res<State<AppState>>,
    origin: Res<InfoReturn>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) && modals.is_empty() {
        go_back(&state, *origin, &mut next);
    }
}

/// Fond, en-tête « ← TITRE » ; renvoie la racine, détruite en quittant `state`.
pub(crate) fn spawn_screen_root(
    commands: &mut Commands,
    palette: &Palette,
    state: AppState,
    title: &str,
) -> Entity {
    commands
        .spawn((
            ui_kit::screen_root(palette),
            DespawnOnExit(state),
            children![(
                ui_kit::screen_header(),
                children![
                    (InfoBack, ui_kit::back_button()),
                    ui_kit::screen_title(title, palette),
                ],
            )],
        ))
        .id()
}

// ---------------------------------------------------------------------------
// Texte enrichi

/// Style d'un morceau de texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpanKind {
    Plain,
    /// `<a>` : bleu (`$colorBlueBright`).
    Link,
    /// `<strong>` du changelog : gris clair, en capitales.
    Strong,
}

/// Découpe un bout de HTML des traductions ou du changelog (`<a>`, `<strong>`, `<br>`)
/// en morceaux de texte. Les blancs se replient comme en HTML, `<br>` devient un saut
/// de ligne, les autres balises sont ignorées et les emoji retirés (la police du jeu ne
/// les a pas).
pub(crate) fn rich_spans(html: &str) -> Vec<(String, SpanKind)> {
    let mut spans: Vec<(String, SpanKind)> = Vec::new();
    let mut kind = SpanKind::Plain;
    let mut current = String::new();
    let mut rest = html;
    let flush = |spans: &mut Vec<(String, SpanKind)>, current: &mut String, kind| {
        if !current.is_empty() {
            spans.push((std::mem::take(current), kind));
        }
    };
    while !rest.is_empty() {
        if let Some(tag_start) = rest.strip_prefix('<')
            && let Some(end) = tag_start.find('>')
        {
            let tag = tag_start[..end].trim().to_ascii_lowercase();
            rest = &tag_start[end + 1..];
            let name = tag
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or_default();
            let closing = tag.starts_with('/');
            match name {
                "br" => current.push(LINE_BREAK),
                "a" | "strong" | "b" => {
                    flush(&mut spans, &mut current, kind);
                    kind = match (closing, name) {
                        (true, _) => SpanKind::Plain,
                        (false, "a") => SpanKind::Link,
                        (false, _) => SpanKind::Strong,
                    };
                }
                _ => {}
            }
            continue;
        }
        // Jusqu'au prochain `<` (un `<` sans `>` reste du texte).
        let next = rest
            .char_indices()
            .skip(1)
            .find(|&(_, c)| c == '<')
            .map_or(rest.len(), |(i, _)| i);
        current.push_str(&decode_entities(&rest[..next]));
        rest = &rest[next..];
    }
    flush(&mut spans, &mut current, kind);
    collapse_whitespace(spans)
}

/// `<br>`, distinct des retours à la ligne du source, qui se replient en espaces.
const LINE_BREAK: char = '\u{2028}';

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", "\u{a0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D)
}

/// Repli des blancs : une suite d'espaces ou de retours à la ligne du source devient un
/// espace, sans espace en début ou fin de ligne.
fn collapse_whitespace(spans: Vec<(String, SpanKind)>) -> Vec<(String, SpanKind)> {
    let mut out: Vec<(String, SpanKind)> = Vec::new();
    // Le dernier caractère écrit, tous morceaux confondus.
    let mut last: Option<char> = None;
    for (text, kind) in spans {
        let mut piece = String::new();
        for c in text.chars().filter(|c| !is_emoji(*c)) {
            if c == LINE_BREAK {
                if last == Some(' ') {
                    trim_trailing_space(&mut piece, &mut out);
                }
                piece.push('\n');
                last = Some('\n');
            } else if c.is_whitespace() && c != '\u{a0}' {
                if !matches!(last, None | Some(' ') | Some('\n')) {
                    piece.push(' ');
                    last = Some(' ');
                }
            } else {
                piece.push(c);
                last = Some(c);
            }
        }
        if !piece.is_empty() {
            out.push((piece, kind));
        }
    }
    if last == Some(' ') {
        let mut empty = String::new();
        trim_trailing_space(&mut empty, &mut out);
    }
    out.retain(|(text, _)| !text.is_empty());
    out
}

/// Retire l'espace final du morceau en cours, ou à défaut du dernier morceau écrit.
fn trim_trailing_space(piece: &mut String, out: &mut [(String, SpanKind)]) {
    if piece.ends_with(' ') {
        piece.pop();
    } else if let Some((text, _)) = out.last_mut()
        && text.ends_with(' ')
    {
        text.pop();
    }
}

/// Texte multicolore : un `Text` vide et un `TextSpan` par morceau. `size` en pixels CSS.
pub(crate) fn spawn_rich_text(
    parent: &mut ChildSpawnerCommands,
    html: &str,
    size: f32,
    color: Color,
    extra: impl Bundle,
) {
    parent
        .spawn((ui_kit::text("", size, color), extra))
        .with_children(|text| {
            for (piece, kind) in rich_spans(html) {
                let (piece, color) = match kind {
                    SpanKind::Plain => (piece, color),
                    SpanKind::Link => (piece, colors::BLUE),
                    SpanKind::Strong => (ui_kit::upper(piece), Color::srgb_u8(0xaa, 0xaa, 0xaa)),
                };
                text.spawn((
                    TextSpan::new(piece),
                    TextFont {
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    ScaledFont(size),
                    TextColor(color),
                ));
            }
        });
}

// ---------------------------------------------------------------------------
// Écran

fn logo_image(images: &mut Assets<Image>) -> Handle<Image> {
    let image = Image::from_buffer(
        LOGO,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::default(),
    )
    .unwrap_or_default();
    images.add(image)
}

/// Texte `about.body` avec les liens de `THIRDPARTY_URLS`.
fn about_body() -> String {
    t_raw("about.body")
        .replace("<githublink>", GITHUB_URL)
        .replace("<discordlink>", DISCORD_URL)
}

fn spawn_screen(mut commands: Commands, ui: UiPalette, mut images: ResMut<Assets<Image>>) {
    let palette = ui.get();
    let root = spawn_screen_root(&mut commands, palette, AppState::About, &t("about.title"));
    let logo = logo_image(&mut images);
    commands.entity(root).with_children(|root| {
        // `.container` : colonne centrée, défilante si la fenêtre est basse.
        root.spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            overflow: Overflow::scroll_y(),
            ..default()
        })
        .with_children(|container| {
            // `.content` : 600 px au plus, sans fond.
            container
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScaledNode::new(|n, s| n.max_width = s.px(600.0)),
                ))
                .with_children(|content| {
                    // `.head` : logo du portage et son nom, centrés.
                    content
                        .spawn((
                            Node {
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            ScaledNode::new(|n, s| {
                                n.padding = UiRect::all(s.px(20.0));
                                n.column_gap = s.px(8.0);
                            }),
                        ))
                        .with_children(|head| {
                            head.spawn((
                                ImageNode::new(logo),
                                Node::default(),
                                ScaledNode::new(|n, s| {
                                    n.width = s.px(48.0);
                                    n.height = s.px(48.0);
                                }),
                            ));
                            head.spawn(ui_kit::text(
                                "Shapez.rust",
                                font::SUPER_HEADING * 1.6,
                                palette.heading,
                            ));
                        });
                    spawn_rich_text(
                        content,
                        &about_body(),
                        font::PLAIN,
                        palette.text,
                        ScaledNode::new(|n, s| n.margin = UiRect::all(s.px(10.0))),
                    );
                    // Mention propre au portage, sous le texte d'origine.
                    content.spawn((
                        ui_kit::text(
                            t("port.infoScreens.aboutPort"),
                            font::PLAIN,
                            palette.text_dim,
                        ),
                        ScaledNode::new(|n, s| n.margin = UiRect::all(s.px(10.0))),
                    ));
                });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spans: &[(String, SpanKind)]) -> Vec<(&str, SpanKind)> {
        spans.iter().map(|(t, k)| (t.as_str(), *k)).collect()
    }

    #[test]
    fn links_and_line_breaks_become_spans() {
        let spans = rich_spans(
            "Open source by <a\n href=\"https://x\" target=\"_blank\">Tobias</a>\n (me).<br><br>\n\nNext  line",
        );
        assert_eq!(
            texts(&spans),
            vec![
                ("Open source by ", SpanKind::Plain),
                ("Tobias", SpanKind::Link),
                (" (me).\n\nNext line", SpanKind::Plain),
            ]
        );
    }

    #[test]
    fn strong_entities_and_emoji() {
        let spans = rich_spans("🎉 There are <strong>45 Achievements!</strong> &amp; more ⚠️");
        assert_eq!(
            texts(&spans),
            vec![
                ("There are ", SpanKind::Plain),
                ("45 Achievements!", SpanKind::Strong),
                (" & more", SpanKind::Plain),
            ]
        );
    }

    #[test]
    fn about_and_mods_return_where_they_came_from() {
        use AppState::*;
        assert_eq!(origin_after(Settings, Some(MainMenu), Some(Mods)), MainMenu);
        assert_eq!(
            origin_after(MainMenu, Some(Settings), Some(About)),
            Settings
        );
        // Changer d'écran ailleurs ne touche pas l'origine retenue.
        assert_eq!(origin_after(MainMenu, Some(Mods), Some(MainMenu)), MainMenu);
        assert_eq!(origin_after(MainMenu, Some(InGame), Some(About)), Settings);
        assert_eq!(origin_after(MainMenu, Some(Loading), Some(Mods)), Settings);

        let origin = InfoReturn(MainMenu);
        assert_eq!(back_target(Mods, origin), Some(MainMenu));
        assert_eq!(back_target(About, InfoReturn(Settings)), Some(Settings));
        assert_eq!(back_target(Changelog, InfoReturn(Settings)), Some(MainMenu));
        assert_eq!(back_target(InGame, origin), None);
    }

    #[test]
    fn escape_goes_back() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Mods)
            .insert_resource(InfoReturn(AppState::MainMenu))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, back_on_escape);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::MainMenu
        );
    }
}
