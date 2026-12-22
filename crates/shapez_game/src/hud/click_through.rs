//! Éléments du HUD qui laissent passer la souris vers la carte. Dans le jeu d'origine,
//! rien ne capte la souris par défaut (`* { pointer-events: none }` de `common.scss`) et
//! seuls les boutons la reprennent (`pointer-events: all`). Bevy fait l'inverse : tout
//! nœud d'interface sans [`Pickable`] capte la souris, même transparent.

use bevy::{picking::hover::Hovered, prelude::*};

/// Racine d'interface dont seuls les éléments interactifs (ceux qui ont [`Hovered`] :
/// boutons, listes) captent la souris. Le reste, y compris ce qui y est ajouté ensuite,
/// reçoit [`Pickable::IGNORE`], sauf s'il a déjà un [`Pickable`].
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(Pickable = Pickable::IGNORE)]
pub struct ClickThrough;

#[derive(Debug, Default)]
pub struct ClickThroughPlugin;

impl Plugin for ClickThroughPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, ignore_decorations);
    }
}

/// Nœud ou morceau de texte tout juste apparu, sans réglage propre de la souris. Un
/// `TextSpan` n'a pas de `Node`, mais il est visé à la place de son texte.
type NewDecoration = (
    Or<(Added<Node>, Added<TextSpan>)>,
    Without<Pickable>,
    Without<Hovered>,
);

fn ignore_decorations(
    mut commands: Commands,
    added: Query<Entity, NewDecoration>,
    parents: Query<&ChildOf>,
    roots: Query<(), With<ClickThrough>>,
) {
    for entity in &added {
        if parents.iter_ancestors(entity).any(|a| roots.contains(a)) {
            commands.entity(entity).try_insert(Pickable::IGNORE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_interactive_nodes_of_a_click_through_root_catch_the_mouse() {
        let mut app = App::new();
        app.add_plugins(ClickThroughPlugin);
        let world = app.world_mut();
        let root = world.spawn((ClickThrough, Node::default())).id();
        let row = world.spawn((Node::default(), ChildOf(root))).id();
        let button = world
            .spawn((Node::default(), Hovered::default(), ChildOf(row)))
            .id();
        let icon = world.spawn((Node::default(), ChildOf(button))).id();
        let other = world.spawn(Node::default()).id();
        app.update();
        // Contenu ajouté plus tard (formes épinglées, description d'un bâtiment).
        let late = app.world_mut().spawn((Node::default(), ChildOf(row))).id();
        let span = app
            .world_mut()
            .spawn((TextSpan::default(), ChildOf(late)))
            .id();
        app.update();

        let pickable = |e| app.world().get::<Pickable>(e).copied();
        for ignored in [root, row, icon, late, span] {
            assert_eq!(pickable(ignored), Some(Pickable::IGNORE));
        }
        assert_eq!(pickable(button), None);
        assert_eq!(pickable(other), None);
    }
}
