//! Dialogues du menu : information, renommage, langue, et retour du sélecteur de
//! fichiers.

use bevy::{
    input_focus::tab_navigation::TabIndex,
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, EditableTextFilter, TextCursorStyle, TextEdit},
    ui_widgets::{ActivateOnPress, Button, TextInput},
};
use shapez_save::storage::SaveDir;

use crate::{
    hud::hud_scale::ScaledNode,
    i18n::{LANGUAGES, t, tf},
    persistence::save_files::{self, FileOutcome, FileTask},
    persistence::saves::Saves,
    persistence::settings::Settings,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, HoverFade, Palette, colors, font,
        text,
    },
};

use super::{MAX_NAME_LEN, MenuButton, MenuState};

/// Nom de sauvegarde valide (regex `^[a-zA-Z0-9_\- ]{1,20}$` de `requestRenameSavegame`,
/// et non vide une fois les espaces retirés). Il sert aussi de nom de fichier.
pub(super) fn valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_LEN && !name.trim().is_empty() && name.chars().all(name_char)
}

pub(super) fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ')
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RenameError {
    Invalid,
    Exists,
    Io(String),
}

/// Renomme la sauvegarde `old` en `new` (le nom est celui du fichier) : copie puis
/// suppression, pour passer aussi par le stockage du navigateur.
pub(super) fn rename_save(dir: &SaveDir, old: &str, new: &str) -> Result<(), RenameError> {
    let new = new.trim();
    if !valid_name(new) {
        return Err(RenameError::Invalid);
    }
    if new == old {
        return Ok(());
    }
    if dir.list().iter().any(|e| e.name == new) {
        return Err(RenameError::Exists);
    }
    let bytes = dir.read(old).map_err(|e| RenameError::Io(e.to_string()))?;
    dir.write(new, &bytes)
        .map_err(|e| RenameError::Io(e.to_string()))?;
    dir.delete(old).map_err(|e| RenameError::Io(e.to_string()))
}

/// Relève le résultat du sélecteur de fichiers (import ou export) et l'annonce, dans le
/// menu principal comme dans la page « Formes ».
pub(super) fn finish_file_dialog(
    mut files: ResMut<FileTask>,
    saves: Res<Saves>,
    settings: Res<Settings>,
    mut state: ResMut<MenuState>,
    mut commands: Commands,
) {
    let Some(outcome) = files.poll() else {
        return;
    };
    let palette = ui_kit::palette(settings.theme);
    let (title, body) = match outcome {
        FileOutcome::Cancelled => return,
        FileOutcome::Imported { file_name, result } => {
            state.dirty = true;
            save_files::import_report(saves.0.as_ref(), &file_name, result)
        }
        FileOutcome::Exported(Ok(path)) => (
            t("port.mainMenu.exportedTitle"),
            tf("port.mainMenu.exportedText", &[("path", &path)]),
        ),
        FileOutcome::Exported(Err(e)) => (
            t("port.mainMenu.exportFailedTitle"),
            tf("port.mainMenu.exportFailedText", &[("error", &e)]),
        ),
        FileOutcome::ShapeExported(Ok(path)) => (
            t("port.viewer.exportedTitle"),
            tf("port.viewer.exportedText", &[("path", &path)]),
        ),
        FileOutcome::ShapeExported(Err(e)) => (
            t("port.mainMenu.exportFailedTitle"),
            tf("port.viewer.exportFailedText", &[("error", &e)]),
        ),
    };
    show_info(&mut commands, palette, title, body);
}

/// Dialogue d'information avec un bouton OK (`showInfo`).
pub(super) fn show_info(commands: &mut Commands, palette: &Palette, title: String, body: String) {
    let parts = ui_kit::spawn_dialog(commands, palette, DialogSpec::new(title).text(body));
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

/// Dialogue « Renommer la sauvegarde » : champ texte, ANNULER rouge (Échap), OK vert
/// (Entrée).
pub(super) fn spawn_rename_dialog(commands: &mut Commands, palette: &Palette, name: &str) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.renameSavegame.title")).text(t("dialogs.renameSavegame.desc")),
    );
    let mut editable = EditableText::new(name);
    editable.max_characters = Some(MAX_NAME_LEN);
    editable.queue_edit(TextEdit::SelectAll);
    let input = commands
        .spawn((
            TextInput,
            editable,
            EditableTextFilter::new(name_char),
            TextLayout::no_wrap(),
            TextFont {
                font_size: bevy::text::FontSize::Px(font::TEXT),
                ..default()
            },
            crate::hud::hud_scale::ScaledFont(font::TEXT),
            TextColor(palette.text),
            TextCursorStyle {
                color: palette.text,
                selection_color: colors::GREEN,
                ..default()
            },
            Node {
                width: percent(100),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(10.0), s.px(8.0));
                n.margin = UiRect::vertical(s.px(6.0));
                n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS * 0.6));
            }),
            BackgroundColor(palette.choice_bg),
            // Un clic dans le champ lui rend le focus ; il le reçoit à l'ouverture.
            TabIndex(0),
            FocusOnOpen,
            ChildOf(parts.content),
        ))
        .id();
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Red,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        MenuButton::ConfirmRename {
            old: name.to_owned(),
            dialog: parts.root,
            input,
        },
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

/// Dialogue de langue (`showOptionChooser`) : grille de deux colonnes, langue courante
/// en bleu, chaque nom dans sa propre écriture. Plus serré que
/// [`ui_kit::spawn_choice_dialog`] pour que les 24 langues tiennent à l'écran.
pub(super) fn spawn_language_dialog(
    commands: &mut Commands,
    palette: &Palette,
    name_fonts: &NameFonts,
    current: &str,
) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("settings.labels.language.title")),
    );
    let grid = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(4.0);
                n.column_gap = s.px(4.0);
            }),
            ChildOf(parts.content),
        ))
        .id();
    for language in LANGUAGES {
        let active = language.id == current;
        let (bg, fg) = if active {
            (colors::BLUE, Color::WHITE)
        } else {
            (palette.choice_bg, palette.text)
        };
        let label = commands.spawn(text(language.name, font::PLAIN, fg)).id();
        if let Some(handle) = name_fonts.get(language.font) {
            commands.entity(label).insert(TextFont {
                font: bevy::text::FontSource::List(vec![
                    bevy::text::FontSource::default(),
                    bevy::text::FontSource::Handle(handle),
                ]),
                font_size: bevy::text::FontSize::Px(font::PLAIN),
                ..default()
            });
        }
        commands
            .spawn((
                MenuButton::PickLanguage {
                    id: language.id,
                    dialog: parts.root,
                },
                Button,
                ActivateOnPress,
                Hovered::default(),
                HoverFade::default(),
                Node {
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::axes(s.px(8.0), s.px(6.0));
                    n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS * 0.6));
                }),
                BackgroundColor(bg),
                ChildOf(grid),
            ))
            .add_child(label);
    }
}

/// Polices des noms de langue en écriture non latine : sous-ensembles des polices Noto
/// réduits à ces noms (`fonts/README.md`), embarqués pour qu'ils s'affichent même sans
/// `cargo xtask import-assets --fonts`. Clé : la police complète de [`Language::font`].
///
/// [`Language::font`]: crate::i18n::Language::font
pub(super) const NAME_FONTS: [(&str, &[u8]); 6] = [
    (
        "NotoSansSC-Regular.otf",
        include_bytes!("../../../fonts/NotoSansSC-Regular-names.otf"),
    ),
    (
        "NotoSansTC-Regular.otf",
        include_bytes!("../../../fonts/NotoSansTC-Regular-names.otf"),
    ),
    (
        "NotoSansJP-Regular.otf",
        include_bytes!("../../../fonts/NotoSansJP-Regular-names.otf"),
    ),
    (
        "NotoSansKR-Regular.otf",
        include_bytes!("../../../fonts/NotoSansKR-Regular-names.otf"),
    ),
    (
        "NotoSans-Regular.ttf",
        include_bytes!("../../../fonts/NotoSans-Regular-names.ttf"),
    ),
    (
        "NotoSansHebrew-Regular.ttf",
        include_bytes!("../../../fonts/NotoSansHebrew-Regular-names.ttf"),
    ),
];

/// Polices de [`NAME_FONTS`] chargées.
#[derive(Resource, Debug, Default)]
pub(super) struct NameFonts(Vec<(&'static str, Handle<Font>)>);

impl NameFonts {
    fn get(&self, font: Option<&str>) -> Option<Handle<Font>> {
        let font = font?;
        self.0
            .iter()
            .find(|(file, _)| *file == font)
            .map(|(_, handle)| handle.clone())
    }
}

pub(super) fn load_name_fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let loaded = NAME_FONTS
        .iter()
        .map(|&(file, bytes)| (file, fonts.add(Font::from_bytes(bytes.to_vec()))))
        .collect();
    commands.insert_resource(NameFonts(loaded));
}
