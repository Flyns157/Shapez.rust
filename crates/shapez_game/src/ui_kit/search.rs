//! Champs de texte et recherche : filtre des paramètres, des touches et de la collection
//! de plans.

use bevy::{
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    text::{EditableText, TextCursorStyle, TextEdit},
    ui_widgets::TextInput,
};
use shapez_save::blueprints::library::fold;

use crate::hud::hud_scale::{ScaledFont, ScaledNode};

use super::{Palette, RADIUS, colors, font, text};

/// Longueur maximale d'une recherche, en caractères.
const MAX_SEARCH: usize = 60;

/// Systèmes de la recherche, ajoutés par [`UiKitPlugin`](super::UiKitPlugin).
pub(super) fn build(app: &mut App) {
    app.add_systems(PreUpdate, sync_queries);
}

/// Texte cherché, sur l'entité du champ. Il suit la saisie ; `Changed<SearchQuery>` ne
/// réagit donc qu'à un vrai changement de texte, pas aux mouvements du curseur.
#[derive(Component, Debug, Default, Clone, PartialEq, Eq)]
pub struct SearchQuery(pub String);

/// Texte gris du champ de recherche vide.
#[derive(Component, Debug)]
struct Placeholder {
    field: Entity,
}

/// Champ de texte d'une ligne, de `max` caractères au plus.
pub fn text_field(value: &str, max: usize, palette: &Palette) -> impl Bundle {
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

/// Champ de recherche qui occupe la largeur libre de la rangée `row`, avec son texte
/// indicatif. Renvoie l'entité du champ, qui porte [`SearchQuery`].
pub fn spawn_search_field(
    commands: &mut Commands,
    row: Entity,
    palette: &Palette,
    placeholder: impl Into<String>,
    value: &str,
) -> Entity {
    let area = commands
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
    let field = commands
        .spawn((
            SearchQuery(value.to_owned()),
            text_field(value, MAX_SEARCH, palette),
            ChildOf(area),
        ))
        .id();
    commands.spawn((
        Placeholder { field },
        text(placeholder, font::PLAIN, palette.text_dim),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(|n, s| n.left = s.px(10.0)),
        ChildOf(area),
    ));
    field
}

/// Champ de recherche de l'en-tête d'un écran, entre le titre et les boutons de droite.
pub fn spawn_header_search(
    header: &mut ChildSpawnerCommands,
    palette: &Palette,
    marker: impl Component,
    placeholder: impl Into<String>,
    value: &str,
) {
    let area = header
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.max_width = s.px(320.0);
                n.margin = UiRect::horizontal(s.px(15.0));
            }),
        ))
        .id();
    let commands = header.commands_mut();
    let field = spawn_search_field(commands, area, palette, placeholder, value);
    commands.entity(field).insert((
        marker,
        BackgroundColor(palette.panel_bg),
        Outline::new(px(1), px(0), palette.outline),
    ));
}

/// Vide un champ de texte.
pub fn clear_field(field: &mut EditableText) {
    field.queue_edit(TextEdit::SelectAll);
    field.queue_edit(TextEdit::Delete);
}

fn sync_queries(
    mut fields: Query<(&EditableText, &mut SearchQuery)>,
    mut placeholders: Query<(&Placeholder, &mut Node)>,
) {
    for (input, mut query) in &mut fields {
        let value = input.value().to_string();
        if query.0 != value {
            query.0 = value;
        }
    }
    for (placeholder, mut node) in &mut placeholders {
        let empty = fields
            .get(placeholder.field)
            .is_ok_and(|(_, query)| query.0.is_empty());
        let display = if empty { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Chaque mot de `query` figure dans l'un des textes, sans tenir compte des majuscules ni
/// des accents. Une recherche vide accepte tout.
pub fn search_matches(query: &str, texts: &[String]) -> bool {
    let texts: Vec<String> = texts.iter().map(|text| fold(text)).collect();
    fold(query)
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_match_without_case_or_accents() {
        let texts = ["Thème de l’interface".to_owned(), "Sombre".to_owned()];
        for query in ["", "  ", "theme", "SOMBRE thè", "l'interface"] {
            assert!(search_matches(query, &texts), "{query}");
        }
        for query in ["clair", "theme clair"] {
            assert!(!search_matches(query, &texts), "{query}");
        }
    }

    #[test]
    fn the_query_and_the_placeholder_follow_the_field() {
        let mut app = App::new();
        app.add_systems(Update, sync_queries);
        let field = app
            .world_mut()
            .spawn((EditableText::new("zoom"), SearchQuery::default()))
            .id();
        let placeholder = app
            .world_mut()
            .spawn((Placeholder { field }, Node::default()))
            .id();
        let display = |app: &App| app.world().get::<Node>(placeholder).unwrap().display;
        app.update();
        assert_eq!(app.world().get::<SearchQuery>(field).unwrap().0, "zoom");
        assert_eq!(display(&app), Display::None);

        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new(""));
        app.update();
        assert_eq!(app.world().get::<SearchQuery>(field).unwrap().0, "");
        assert_eq!(display(&app), Display::Flex);
    }
}
