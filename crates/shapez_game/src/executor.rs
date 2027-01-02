//! Exécution des systèmes sur un seul fil.
//!
//! Chaque image lance des centaines de systèmes, presque tous de quelques microsecondes.
//! L'exécuteur multi-fil de Bevy les distribue un par un entre les fils : réveiller un fil
//! coûte alors plus que le système lui-même, surtout sur un processeur à deux cœurs. Les
//! enchaîner sur un seul fil est plus rapide et occupe moins le processeur.
//!
//! Le parallélisme utile reste : le rendu a toujours son propre fil
//! (`PipelinedRenderingPlugin`), et les boucles parallèles de Bevy (`par_iter`) se
//! partagent toujours entre les fils.
//!
//! Sur le web, tout tourne déjà sur un seul fil.

use bevy::{
    ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
    prelude::*,
};

#[derive(Debug, Default)]
pub struct ExecutorPlugin;

impl Plugin for ExecutorPlugin {
    fn build(&self, app: &mut App) {
        single_threaded(app.main_mut(), First);
        single_threaded(app.main_mut(), PreUpdate);
        single_threaded(app.main_mut(), StateTransition);
        single_threaded(app.main_mut(), FixedFirst);
        single_threaded(app.main_mut(), FixedPreUpdate);
        single_threaded(app.main_mut(), FixedUpdate);
        single_threaded(app.main_mut(), FixedPostUpdate);
        single_threaded(app.main_mut(), FixedLast);
        single_threaded(app.main_mut(), Update);
        single_threaded(app.main_mut(), SpawnScene);
        single_threaded(app.main_mut(), PostUpdate);
        single_threaded(app.main_mut(), Last);
    }

    /// Le rendu aussi, sauf sous macOS : `create_surfaces` y exige le fil principal, que
    /// seul l'exécuteur multi-fil sait joindre depuis le fil du rendu.
    fn finish(&self, app: &mut App) {
        if cfg!(target_os = "macos") {
            return;
        }
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            single_threaded(render, bevy::render::Render);
        }
    }
}

fn single_threaded(app: &mut SubApp, label: impl ScheduleLabel) {
    app.edit_schedule(label, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Mutex,
        thread::{self, ThreadId},
    };

    use super::*;

    #[derive(Resource, Default)]
    struct Threads(Mutex<Vec<ThreadId>>);

    /// Les systèmes tournent tous sur le fil qui fait avancer l'application, y compris
    /// ceux ajoutés après le plugin.
    #[test]
    fn systems_run_on_the_calling_thread() {
        fn note(threads: Res<Threads>) {
            threads.0.lock().unwrap().push(thread::current().id());
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, ExecutorPlugin))
            .init_resource::<Threads>();
        for _ in 0..50 {
            app.add_systems(Update, note).add_systems(PostUpdate, note);
        }
        app.update();
        let threads = app.world().resource::<Threads>().0.lock().unwrap();
        assert_eq!(threads.len(), 100);
        assert!(threads.iter().all(|&id| id == thread::current().id()));
    }
}
