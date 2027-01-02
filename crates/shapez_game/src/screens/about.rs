//! Écran « À propos de ce jeu » (port de `states/about.js` et `css/states/about.scss`),
//! état `AppState::About` : logo, présentation de Shapez.rust, puis du jeu d'origine et
//! de ses auteurs. Le texte d'origine (`about.body`), où l'auteur de shapez parle à la
//! première personne, n'est pas repris : sous le nom du portage, il prêtait à confusion.
//!
//! Le module porte aussi ce que partagent les écrans textuels du lot (À propos,
//! Historique, Mods) : le rendu des petits bouts de HTML des traductions et du
//! changelog (`rich_spans`) et le retour vers l'écran d'où l'on vient
//! (`InfoReturn`). Les liens, en bleu, s'ouvrent dans le navigateur.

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
    links::open_link,
    ui_kit::{self, Palette, UiPalette, colors, font},
};

/// Logo du portage (`branding/`), embarqué pour ne pas dépendre des assets importés.
const LOGO: &[u8] = include_bytes!("../../../../branding/icon-256.png");

/// Adresses à la place des `<nom>` des textes de la page.
const LINKS: [(&str, &str); 7] = [
    ("<portGithub>", env!("CARGO_PKG_REPOSITORY")),
    (
        "<portIssues>",
        concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
    ),
    // `THIRDPARTY_URLS` (`core/config.js`) et crédits du jeu d'origine.
    (
        "<originalGithub>",
        "https://github.com/tobspr-games/shapez.io",
    ),
    ("<originalDiscord>", "https://discord.gg/HN7EVzV"),
    ("<tobias>", "https://github.com/tobspr"),
    ("<peppsen>", "https://soundcloud.com/pettersumelius"),
    ("<niklas>", "https://github.com/niklas-dahl"),
];

/// Parties de la page : titre, puis texte.
const SECTIONS: [(&str, &str); 2] = [
    (
        "port.infoScreens.aboutPortTitle",
        "port.infoScreens.aboutPortBody",
    ),
    (
        "port.infoScreens.aboutOriginalTitle",
        "port.infoScreens.aboutOriginalBody",
    ),
];

#[derive(Debug, Default)]
pub struct AboutPlugin;

impl Plugin for AboutPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InfoReturn>()
            .add_systems(PreUpdate, remember_origin)
            .add_systems(OnEnter(AppState::About), spawn_screen)
            .add_systems(Update, back_on_escape.run_if(in_state(AppState::About)))
            .add_observer(on_back)
            .add_observer(on_link_click)
            .add_observer(on_link_over)
            .add_observer(on_link_out);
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SpanKind {
    Plain,
    /// `<a>` : bleu (`$colorBlueBright`), avec l'adresse de son `href` s'il en a un.
    Link(Option<String>),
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
    let flush = |spans: &mut Vec<(String, SpanKind)>, current: &mut String, kind: &SpanKind| {
        if !current.is_empty() {
            spans.push((std::mem::take(current), kind.clone()));
        }
    };
    while !rest.is_empty() {
        if let Some(tag_start) = rest.strip_prefix('<')
            && let Some(end) = tag_start.find('>')
        {
            let source = &tag_start[..end];
            let tag = source.trim().to_ascii_lowercase();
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
                    flush(&mut spans, &mut current, &kind);
                    kind = match (closing, name) {
                        (true, _) => SpanKind::Plain,
                        (false, "a") => SpanKind::Link(href(source)),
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
    flush(&mut spans, &mut current, &kind);
    collapse_whitespace(spans)
}

/// Adresse de l'attribut `href="…"` d'une balise `<a>`.
fn href(tag: &str) -> Option<String> {
    let (_, value) = tag.split_once("href=\"")?;
    let (url, _) = value.split_once('"')?;
    (!url.is_empty()).then(|| decode_entities(url))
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

/// Morceau de texte qui ouvre une adresse au clic (`trackClicks` sur `a[href]` du JS).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
struct TextLink(String);

/// Adresse qu'ouvre un clic de `button` sur `entity`.
fn clicked_url<'a>(
    entity: Entity,
    button: PointerButton,
    links: &'a Query<&TextLink>,
) -> Option<&'a str> {
    (button == PointerButton::Primary)
        .then(|| links.get(entity).ok())
        .flatten()
        .map(|link| link.0.as_str())
}

fn on_link_click(click: On<PointerClick>, links: Query<&TextLink>) {
    if let Some(url) = clicked_url(click.entity, click.button, &links) {
        open_link(url);
    }
}

/// Souligne le lien survolé.
fn on_link_over(over: On<PointerOver>, links: Query<(), With<TextLink>>, mut commands: Commands) {
    if links.contains(over.entity) {
        commands.entity(over.entity).try_insert(Underline);
    }
}

fn on_link_out(out: On<PointerOut>, links: Query<(), With<TextLink>>, mut commands: Commands) {
    if links.contains(out.entity) {
        commands.entity(out.entity).try_remove::<Underline>();
    }
}

/// Texte multicolore : un `Text` vide et un `TextSpan` par morceau, cliquable si c'est un
/// lien. `size` en pixels CSS.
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
                let (piece, color, url) = match kind {
                    SpanKind::Plain => (piece, color, None),
                    SpanKind::Link(url) => (piece, colors::BLUE, url),
                    SpanKind::Strong => {
                        (ui_kit::upper(piece), Color::srgb_u8(0xaa, 0xaa, 0xaa), None)
                    }
                };
                let mut span = text.spawn((
                    TextSpan::new(piece),
                    TextFont {
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    ScaledFont(size),
                    TextColor(color),
                ));
                if let Some(url) = url {
                    span.insert(TextLink(url));
                }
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

/// Texte traduit de `key`, avec les adresses de [`LINKS`].
fn linked_text(key: &str) -> String {
    LINKS.iter().fold(t_raw(key), |text, (placeholder, url)| {
        text.replace(placeholder, url)
    })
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
                    for (title, body) in SECTIONS {
                        content.spawn((
                            ui_kit::text(t(title), font::HEADING, palette.heading),
                            ScaledNode::new(|n, s| {
                                n.margin = UiRect::new(s.px(10.0), s.px(10.0), s.px(10.0), px(0));
                            }),
                        ));
                        spawn_rich_text(
                            content,
                            &linked_text(body),
                            font::PLAIN,
                            palette.text,
                            ScaledNode::new(|n, s| n.margin = UiRect::all(s.px(10.0))),
                        );
                    }
                });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn texts(spans: &[(String, SpanKind)]) -> Vec<(&str, SpanKind)> {
        spans.iter().map(|(t, k)| (t.as_str(), k.clone())).collect()
    }

    #[test]
    fn links_and_line_breaks_become_spans() {
        let spans = rich_spans(
            "Open source by <a\n href=\"https://x/Path?a=1&amp;b\" target=\"_blank\">Tobias</a>\n (me).<br><br>\n\nNext  line",
        );
        assert_eq!(
            texts(&spans),
            vec![
                ("Open source by ", SpanKind::Plain),
                (
                    "Tobias",
                    SpanKind::Link(Some("https://x/Path?a=1&b".to_owned()))
                ),
                (" (me).\n\nNext line", SpanKind::Plain),
            ]
        );
    }

    #[test]
    fn link_without_address_stays_plain_blue_text() {
        assert_eq!(
            texts(&rich_spans("<a>here</a>")),
            vec![("here", SpanKind::Link(None))]
        );
    }

    /// Dans chaque langue du portage, tous les liens de la page ont une vraie adresse et
    /// chacun de [`LINKS`] sert.
    #[test]
    fn every_link_of_the_page_has_an_address() {
        for yaml in [
            include_str!("../../i18n/port-fr.yaml"),
            include_str!("../../i18n/port-en.yaml"),
        ] {
            let line = |key: &str| {
                let name = format!("{}:", key.rsplit('.').next().unwrap_or(key));
                yaml.lines()
                    .find_map(|l| l.trim_start().strip_prefix(&name))
                    .unwrap_or_else(|| panic!("{key} absent"))
                    .to_owned()
            };
            let mut html: String = SECTIONS.iter().map(|(_, body)| line(body)).collect();
            for (placeholder, url) in LINKS {
                assert!(html.contains(placeholder), "{placeholder} inutilisé");
                html = html.replace(placeholder, url);
            }
            let links: Vec<_> = rich_spans(&html)
                .into_iter()
                .filter_map(|(text, kind)| match kind {
                    SpanKind::Link(url) => Some((text, url)),
                    _ => None,
                })
                .collect();
            assert_eq!(links.len(), LINKS.len());
            for (text, url) in links {
                let url = url.unwrap_or_default();
                assert!(url.starts_with("https://"), "{text} : {url:?}");
            }
        }
    }

    #[test]
    fn only_a_primary_click_on_a_link_opens_it() {
        let mut world = World::new();
        let link = world.spawn(TextLink("https://x".to_owned())).id();
        let plain = world.spawn_empty().id();
        world
            .run_system_once(move |links: Query<&TextLink>| {
                let url = |entity, button| clicked_url(entity, button, &links).map(str::to_owned);
                assert_eq!(
                    url(link, PointerButton::Primary).as_deref(),
                    Some("https://x")
                );
                assert_eq!(url(link, PointerButton::Secondary), None);
                assert_eq!(url(plain, PointerButton::Primary), None);
            })
            .expect("système exécuté");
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
