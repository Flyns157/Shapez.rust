//! Masquer le HUD (`toggleHud`, F2 par défaut) : `HUDGameHUD.toggleUi`, qui ajoute la
//! classe `uiHidden` au `body`. Tous les éléments du HUD disparaissent, sauf les
//! dialogues, le menu pause et la fenêtre de fin de niveau ; la carte et ce qui y est
//! dessiné (étiquettes des balises, fantômes de pose) restent.

use bevy::prelude::*;

use crate::{
    AppState,
    input::keybindings::{Action, just_pressed, shortcut_modifier},
    ui_kit::{Modal, game_input_allowed},
};

/// HUD masqué par `toggleHud`. Revient à chaque nouvelle partie.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HudHidden(pub bool);

/// Racine d'interface de la partie qui reste affichée quand le HUD est masqué : la
/// carte (étiquettes des balises) et le menu pause. Les dialogues ([`Modal`]) restent
/// aussi.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct KeepWithHiddenHud;

/// Visibilité qu'avait la racine avant d'être masquée, rendue au réaffichage.
#[derive(Component, Debug, Clone, Copy)]
struct HiddenByHud(Visibility);

/// Racines du HUD : nœuds d'interface sans parent, propres à la partie.
type HudRoot = (
    With<Node>,
    Without<ChildOf>,
    With<DespawnOnExit<AppState>>,
    Without<Modal>,
    Without<KeepWithHiddenHud>,
);

#[derive(Debug, Default)]
pub struct HudTogglePlugin;

impl Plugin for HudTogglePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudHidden>()
            .add_systems(OnEnter(AppState::InGame), show_hud)
            .add_systems(
                Update,
                (toggle_hud.run_if(game_input_allowed), apply_hud_visibility)
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn show_hud(mut hidden: ResMut<HudHidden>) {
    hidden.0 = false;
}

fn toggle_hud(keys: Res<ButtonInput<KeyCode>>, mut hidden: ResMut<HudHidden>) {
    if !shortcut_modifier(&keys) && just_pressed(&keys, Action::ToggleHud) {
        hidden.0 = !hidden.0;
    }
}

/// Masque les racines du HUD, y compris celles qui apparaissent ensuite, et rend leur
/// visibilité d'avant au réaffichage. Une racine qu'un autre système remontre pendant
/// que le HUD est masqué (compteur d'images, vignette) est masquée de nouveau, et sa
/// nouvelle visibilité retenue.
fn apply_hud_visibility(
    mut commands: Commands,
    hidden: Res<HudHidden>,
    mut roots: Query<(Entity, &mut Visibility, Option<&mut HiddenByHud>), HudRoot>,
) {
    for (entity, mut visibility, saved) in &mut roots {
        match (hidden.0, saved) {
            (true, None) => {
                commands.entity(entity).insert(HiddenByHud(*visibility));
                *visibility = Visibility::Hidden;
            }
            (true, Some(mut saved)) => {
                if *visibility != Visibility::Hidden {
                    saved.0 = *visibility;
                    *visibility = Visibility::Hidden;
                }
            }
            (false, Some(saved)) => {
                *visibility = saved.0;
                commands.entity(entity).remove::<HiddenByHud>();
            }
            (false, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<HudHidden>()
            .add_systems(Update, apply_hud_visibility);
        app
    }

    #[test]
    fn hiding_the_hud_keeps_dialogs_and_restores_visibility() {
        let mut app = app();
        let world = app.world_mut();
        let hud = world
            .spawn((Node::default(), DespawnOnExit(AppState::InGame)))
            .id();
        let off = world
            .spawn((
                Node::default(),
                DespawnOnExit(AppState::InGame),
                Visibility::Hidden,
            ))
            .id();
        let kept = world
            .spawn((
                Node::default(),
                DespawnOnExit(AppState::InGame),
                KeepWithHiddenHud,
            ))
            .id();
        let dialog = world.spawn((Node::default(), Modal::new(true))).id();
        let child = world.spawn((Node::default(), ChildOf(hud))).id();

        world.resource_mut::<HudHidden>().0 = true;
        app.update();
        let vis = |app: &App, e| *app.world().get::<Visibility>(e).unwrap();
        assert_eq!(vis(&app, hud), Visibility::Hidden);
        assert_eq!(vis(&app, off), Visibility::Hidden);
        assert_eq!(vis(&app, kept), Visibility::Inherited);
        assert_eq!(vis(&app, dialog), Visibility::Inherited);
        assert_eq!(vis(&app, child), Visibility::Inherited);

        // Un système qui remontre une racine masquée est contredit.
        *app.world_mut().get_mut::<Visibility>(off).unwrap() = Visibility::Inherited;
        app.update();
        assert_eq!(vis(&app, off), Visibility::Hidden);

        app.world_mut().resource_mut::<HudHidden>().0 = false;
        app.update();
        assert_eq!(vis(&app, hud), Visibility::Inherited);
        assert_eq!(vis(&app, off), Visibility::Inherited);
        assert!(app.world().get::<HiddenByHud>(hud).is_none());
    }
}
