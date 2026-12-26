//! Sprites dont le matériau de rendu n'est pas encore prêt : ne rien dessiner plutôt
//! que la texture d'un autre.
//!
//! Bevy 0.20 dessine chaque `Sprite` avec un matériau rangé dans une table partagée.
//! Quand un sprite déjà à l'écran reçoit une image encore en chargement, son nouveau
//! matériau n'a pas de place dans cette table ; `queue_material2d_meshes` le met en
//! attente, mais laisse l'ancien élément dans la phase de rendu, et `extract_2d_mesh`
//! lui donne en attendant la place 0. Le sprite apparaît donc, le temps du chargement,
//! avec l'image et la taille du matériau qui occupe cette place : le hub, ou un
//! rectangle blanc.

use bevy::{
    core_pipeline::core_2d::Transparent2d,
    prelude::*,
    render::{Render, RenderApp, RenderSystems, render_phase::ViewSortedRenderPhases},
    sprite_render::{PendingMeshMaterial2dQueues, queue_material2d_meshes},
};

#[derive(Debug, Default)]
pub struct PendingSpritesPlugin;

impl Plugin for PendingSpritesPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            Render,
            skip_pending_sprites
                .in_set(RenderSystems::QueueMeshes)
                .after(queue_material2d_meshes),
        );
    }
}

/// Retire de la phase de rendu les sprites en attente de leur matériau. Bevy les y
/// remet de lui-même dès qu'il est prêt.
fn skip_pending_sprites(
    pending: Res<PendingMeshMaterial2dQueues>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent2d>>,
) {
    for (view, queues) in pending.iter() {
        let Some(phase) = phases.get_mut(view) else {
            continue;
        };
        for &(_, entity) in &queues.current_frame {
            // Bevy range ces éléments sous `Entity::PLACEHOLDER`, pas sous leur entité
            // de rendu.
            phase.remove(Entity::PLACEHOLDER, entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        ecs::system::RunSystemOnce,
        math::FloatOrd,
        render::{
            render_phase::{DrawFunctionId, PhaseItemExtraIndex},
            render_resource::CachedRenderPipelineId,
            sync_world::MainEntity,
            view::RetainedViewEntity,
        },
    };

    use super::*;

    fn item(entity: MainEntity) -> Transparent2d {
        Transparent2d {
            sort_key: FloatOrd(0.0),
            entity: (Entity::PLACEHOLDER, entity),
            pipeline: CachedRenderPipelineId::INVALID,
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extracted_index: usize::MAX,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        }
    }

    #[test]
    fn only_sprites_waiting_for_their_material_are_skipped() {
        let mut world = World::new();
        let [camera, ghost, building] =
            std::array::from_fn(|_| MainEntity::from(world.spawn_empty().id()));
        let ghost_render = world.spawn_empty().id();
        let view = RetainedViewEntity::new(camera, None, 0);

        let mut phases = ViewSortedRenderPhases::<Transparent2d>::default();
        let phase = phases.entry(view).or_default();
        phase.add_retained(item(ghost));
        phase.add_retained(item(building));
        let mut pending = PendingMeshMaterial2dQueues::default();
        pending
            .prepare_for_new_frame(view)
            .current_frame
            .insert((ghost_render, ghost));
        world.insert_resource(phases);
        world.insert_resource(pending);

        world
            .run_system_once(skip_pending_sprites)
            .expect("ressources présentes");

        let phases = world.resource::<ViewSortedRenderPhases<Transparent2d>>();
        let left: Vec<MainEntity> = phases[&view].items.keys().map(|&(_, e)| e).collect();
        assert_eq!(left, [building]);
    }
}
