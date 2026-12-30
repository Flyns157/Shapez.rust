//! Saisie du nom et des tags d'un plan, à l'enregistrement, à l'import et à la modification.

use bevy::{
    input_focus::{FocusCause, InputFocus, tab_navigation::TabIndex},
    prelude::*,
    text::{EditableText, TextCursorStyle, TextEdit},
    ui_widgets::TextInput,
};
use shapez_save::blueprints::{
    SavedBlueprint,
    library::{BlueprintLibrary, MAX_NAME, MAX_TAG, MAX_TAGS, clean_name, parse_tags, same_tag},
};

use crate::{
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::{t, tf},
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, Palette, RADIUS, UiPalette, font,
        text,
    },
};

use super::{LibraryButton, LibraryState, PAGE, colors, view, view::PanelPart};

/// Tags existants proposés au plus.
const MAX_CHOICES: usize = 24;

/// Ce que la saisie enregistre.
#[derive(Debug, Clone)]
pub(super) enum Target {
    /// Nouveau plan.
    Add(SavedBlueprint),
    /// Plan de la collection.
    Edit(u64),
}

/// Dialogue de saisie, avec ses champs.
#[derive(Component, Debug)]
pub(super) struct Form {
    name: Entity,
    tags: Entity,
    target: Target,
}

/// Champ de texte de la collection, de `max` caractères au plus.
pub(super) fn field(value: &str, max: usize, palette: &Palette) -> impl Bundle {
    let mut editable = EditableText::new(value);
    editable.max_characters = Some(max);
    (
        TextInput,
        editable,
        TextLayout::no_wrap(),
        TextFont {
            font_size: bevy::text::FontSize::Px(font::PLAIN),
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
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(8.0), s.px(6.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
        }),
        BackgroundColor(palette.choice_bg),
        TabIndex(0),
    )
}

pub(super) fn spawn(
    commands: &mut Commands,
    palette: &Palette,
    library: &BlueprintLibrary,
    target: Target,
) {
    let (title, name, tags, blueprint) = match &target {
        Target::Add(blueprint) => (
            t("port.blueprintLibrary.addTitle"),
            String::new(),
            String::new(),
            blueprint,
        ),
        Target::Edit(id) => {
            let Some(entry) = library.get(*id) else {
                return;
            };
            (
                t("port.blueprintLibrary.editTitle"),
                entry.name.clone(),
                entry.tags.join(", "),
                &entry.blueprint,
            )
        }
    };
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(title).text(view::summary(blueprint)),
    );
    let label = |commands: &mut Commands, key: &str| {
        commands.spawn((
            text(t(key), font::SMALL, palette.text_dim),
            ChildOf(parts.content),
        ));
    };
    label(commands, "port.blueprintLibrary.name");
    let mut bundle = commands.spawn(field(&name, MAX_NAME, palette));
    bundle.insert((FocusOnOpen, ChildOf(parts.content)));
    let name = bundle.id();
    label(commands, "port.blueprintLibrary.tags");
    let tags = commands
        .spawn((
            field(&tags, MAX_TAGS * (MAX_TAG + 2), palette),
            ChildOf(parts.content),
        ))
        .id();
    // Tags déjà utilisés, à ajouter ou à retirer d'un clic.
    let row = commands
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(4.0);
                n.row_gap = s.px(4.0);
                n.margin = UiRect::top(s.px(3.0));
            }),
            ChildOf(parts.content),
        ))
        .id();
    let mut known = library.tags();
    known.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (tag, _) in known.into_iter().take(MAX_CHOICES) {
        commands.spawn((
            TagChoice {
                dialog: parts.root,
                tag: tag.clone(),
            },
            LibraryButton::FormTag {
                dialog: parts.root,
                tag: tag.clone(),
            },
            view::chip(&tag, false, palette),
            ChildOf(row),
        ));
    }
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Blue,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        LibraryButton::ConfirmForm(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
    commands
        .entity(parts.root)
        .insert((Form { name, tags, target }, PanelPart));
}

/// Tag existant proposé sous le champ, en bleu quand la saisie le contient.
#[derive(Component, Debug)]
pub(super) struct TagChoice {
    dialog: Entity,
    tag: String,
}

pub(super) fn show_tag_choices(
    forms: Query<&Form>,
    inputs: Query<&EditableText>,
    mut choices: Query<(&TagChoice, &mut BackgroundColor, &Children)>,
    mut texts: Query<&mut TextColor>,
    ui: UiPalette,
) {
    for (choice, mut background, children) in &mut choices {
        let Some(input) = forms
            .get(choice.dialog)
            .ok()
            .and_then(|form| inputs.get(form.tags).ok())
        else {
            continue;
        };
        let on = parse_tags(&input.value().to_string())
            .iter()
            .any(|tag| same_tag(tag, &choice.tag));
        let (bg, fg) = view::chip_colors(on, ui.get());
        // Garde l'opacité du survol.
        let bg = bg.with_alpha(background.0.alpha());
        background.set_if_neq(BackgroundColor(bg));
        for &child in children {
            if let Ok(mut color) = texts.get_mut(child) {
                color.set_if_neq(TextColor(fg));
            }
        }
    }
}

/// Tab passe du nom aux tags, et inversement.
pub(super) fn switch_field(
    keys: Res<ButtonInput<KeyCode>>,
    forms: Query<&Form>,
    mut focus: ResMut<InputFocus>,
) {
    if !keys.just_pressed(KeyCode::Tab) {
        return;
    }
    if let Some(form) = forms.iter().next() {
        let next = if focus.get() == Some(form.name) {
            form.tags
        } else {
            form.name
        };
        focus.set(next, FocusCause::Navigated);
    }
}

/// `tags` avec `tag` en plus, ou en moins s'il y était.
fn toggled(tags: &str, tag: &str) -> String {
    let mut tags = parse_tags(tags);
    if let Some(i) = tags.iter().position(|t| same_tag(t, tag)) {
        tags.remove(i);
    } else {
        tags.push(tag.to_owned());
    }
    tags.join(", ")
}

pub(super) fn toggle_tag(form: &Form, inputs: &mut Query<&mut EditableText>, tag: &str) {
    if let Ok(mut input) = inputs.get_mut(form.tags) {
        let tags = toggled(&input.value().to_string(), tag);
        input.queue_edit(TextEdit::SelectAll);
        input.queue_edit(TextEdit::Insert(tags.into()));
    }
}

/// OK de la saisie : vrai si le dialogue peut se fermer. Un nom vide est remplacé par un nom
/// par défaut.
pub(super) fn confirm(
    form: &Form,
    inputs: &Query<&mut EditableText>,
    state: &mut LibraryState,
) -> bool {
    let value = |field| {
        inputs
            .get(field)
            .map(|input| input.value().to_string())
            .unwrap_or_default()
    };
    let tags = parse_tags(&value(form.tags));
    let library = &mut state.library.0;
    let name = clean_name(&value(form.name)).unwrap_or_else(|| {
        let next = library.entries().len() + 1;
        tf(
            "port.blueprintLibrary.defaultName",
            &[("number", &next.to_string())],
        )
    });
    let done = tf("port.blueprintLibrary.saved", &[("name", &name)]);
    let result = match &form.target {
        Target::Add(blueprint) => library.add(name, tags, blueprint.clone()).map(|_| ()),
        Target::Edit(id) => library.edit(*id, name, tags),
    };
    let written = state.report(result, done);
    let LibraryState { library, view, .. } = state;
    if written && matches!(form.target, Target::Add(_)) {
        // Le nouveau plan doit se voir : il pourrait ne pas répondre à la recherche.
        view.filter.text.clear();
        view.filter.tags.clear();
        view.limit = PAGE;
    }
    view.drop_missing_tags(&library.0);
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_tag_is_added_then_removed() {
        assert_eq!(toggled("", "vert"), "vert");
        assert_eq!(toggled("vert, compact", "bleu"), "vert, compact, bleu");
        assert_eq!(toggled("Vert, compact", "vert"), "compact");
    }
}
