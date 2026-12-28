//! Texte à copier : un clic met une valeur dans le presse-papiers et le texte le confirme
//! un instant.

use std::time::Duration;

use bevy::{
    clipboard::Clipboard,
    picking::hover::Hovered,
    prelude::*,
    text::Underline,
    ui_widgets::{Activate, ActivateOnPress, Button},
};

use crate::i18n::t;

use super::text;

/// Durée de la confirmation.
const FEEDBACK: Duration = Duration::from_millis(1500);

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, (show_label, underline_hovered))
        .add_observer(on_activate);
}

/// Valeur copiée au clic et texte affiché le reste du temps.
#[derive(Component, Debug, Clone, Default)]
pub struct CopyText {
    label: String,
    value: String,
    /// Fin de la confirmation en cours (temps réel depuis le lancement).
    copied_until: Option<Duration>,
}

impl CopyText {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            copied_until: None,
        }
    }
}

/// Texte cliquable, souligné au survol, qui copie la valeur de `copy`.
pub fn copy_text(copy: CopyText, size: f32, color: Color) -> impl Bundle {
    (
        text(copy.label.clone(), size, color),
        TextLayout::no_wrap(),
        copy,
        Button,
        ActivateOnPress,
        Hovered::default(),
    )
}

fn on_activate(
    activate: On<Activate>,
    mut texts: Query<&mut CopyText>,
    clipboard: Option<ResMut<Clipboard>>,
    time: Res<Time<Real>>,
) {
    let Ok(mut copy) = texts.get_mut(activate.event_target()) else {
        return;
    };
    let Some(mut clipboard) = clipboard else {
        return;
    };
    match clipboard.set_text(copy.value.clone()) {
        Ok(()) => copy.copied_until = Some(time.elapsed() + FEEDBACK),
        Err(error) => warn!("presse-papiers indisponible : {error:?}"),
    }
}

/// Affiche la confirmation, puis de nouveau le texte normal.
fn show_label(time: Res<Time<Real>>, mut texts: Query<(&mut CopyText, &mut Text)>) {
    for (mut copy, mut text) in &mut texts {
        if copy.copied_until.is_some_and(|end| time.elapsed() >= end) {
            copy.copied_until = None;
        }
        if !copy.is_changed() {
            continue;
        }
        let shown = if copy.copied_until.is_some() {
            t("port.copied")
        } else {
            copy.label.clone()
        };
        text.set_if_neq(Text(shown));
    }
}

fn underline_hovered(
    mut commands: Commands,
    texts: Query<(Entity, &Hovered), (With<CopyText>, Changed<Hovered>)>,
) {
    for (entity, hovered) in &texts {
        if hovered.get() {
            commands.entity(entity).insert(Underline);
        } else {
            commands.entity(entity).remove::<Underline>();
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// La confirmation remplace le texte, puis le texte revient.
    #[test]
    fn a_click_confirms_the_copy_for_a_moment() {
        crate::i18n::tests::use_test_translations();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Clipboard>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(FEEDBACK * 2 / 3));
        build(&mut app);
        let entity = app
            .world_mut()
            .spawn((CopyText::new("Seed : 77", "77"), Text::default()))
            .id();
        let shown = |app: &App| app.world().get::<Text>(entity).expect("texte").0.clone();
        app.update();
        assert_eq!(shown(&app), "Seed : 77");

        // Sans serveur graphique (CI), le presse-papiers du système refuse la copie : on
        // pose alors l'état qu'aurait laissé une copie réussie.
        app.world_mut().trigger(Activate { entity });
        let end = app.world().resource::<Time<Real>>().elapsed() + FEEDBACK;
        app.world_mut()
            .get_mut::<CopyText>(entity)
            .expect("composant")
            .copied_until = Some(end);
        app.update();
        assert_eq!(shown(&app), t("port.copied"));
        app.update();
        assert_eq!(shown(&app), "Seed : 77");
    }
}
