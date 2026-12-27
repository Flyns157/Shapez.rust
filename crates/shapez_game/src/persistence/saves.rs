//! Sauvegarde de la partie en cours : autosave périodique (intervalle du réglage
//! `autosaveInterval`, désactivable) et bouton de sauvegarde, préparés et écrits en tâche
//! de fond, et sauvegarde immédiate à la sortie (retour au menu ou fermeture de la
//! fenêtre).

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use bevy::{prelude::*, tasks::AsyncComputeTaskPool};
use shapez_save::{SaveMeta, encode, storage::SaveDir};

use crate::{
    AppState,
    persistence::settings::{AutosaveInterval, Settings},
    sim::{CurrentSave, Sim, SimLifecycle},
};

/// Période de l'autosave pour le réglage, `None` s'il est désactivé.
pub fn autosave_period(interval: AutosaveInterval) -> Option<Duration> {
    let seconds = interval.value();
    (seconds > 0.0).then(|| Duration::from_secs_f32(seconds))
}

/// Dossier des sauvegardes ; `None` si la plateforme n'en fournit pas.
#[derive(Resource, Debug, Clone)]
pub struct Saves(pub Option<SaveDir>);

/// Dernière sauvegarde de fond réussie (ou erreur), pour le HUD.
#[derive(Resource, Debug, Default, Clone)]
pub struct LastSave(pub Option<Result<String, String>>);

#[derive(Resource, Debug)]
struct AutosaveTimer(Timer);

#[derive(Debug, Default)]
pub struct SavesPlugin;

impl Plugin for SavesPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Saves(SaveDir::default_location()))
            .init_resource::<LastSave>()
            .init_resource::<SaveQueue>()
            .insert_resource(AutosaveTimer(Timer::new(
                autosave_period(AutosaveInterval::default()).unwrap_or(Duration::MAX),
                TimerMode::Repeating,
            )))
            .add_systems(
                OnEnter(AppState::InGame),
                name_new_game.after(SimLifecycle::Start),
            )
            .add_systems(
                OnExit(AppState::InGame),
                save_on_exit.before(SimLifecycle::Stop),
            )
            .add_systems(
                Update,
                (autosave, report_background_save).run_if(in_state(AppState::InGame)),
            )
            .add_systems(Last, save_on_app_exit.run_if(in_state(AppState::InGame)));
    }
}

/// Une nouvelle partie reçoit le premier nom libre.
fn name_new_game(
    mut commands: Commands,
    saves: Res<Saves>,
    current: Option<Res<CurrentSave>>,
    mut timer: ResMut<AutosaveTimer>,
    mut last: ResMut<LastSave>,
) {
    timer.0.reset();
    last.0 = None;
    if current.is_none() {
        let name = saves
            .0
            .as_ref()
            .map_or_else(|| "partie".to_owned(), SaveDir::fresh_name);
        commands.insert_resource(CurrentSave(name));
    }
}

/// Ordre des écritures : une sauvegarde préparée en tâche de fond ne doit pas écraser
/// une sauvegarde demandée après elle.
#[derive(Resource, Debug, Default, Clone)]
pub(crate) struct SaveQueue(Arc<Mutex<QueueState>>);

#[derive(Debug, Default)]
struct QueueState {
    /// Numéro de la dernière sauvegarde demandée.
    latest: u64,
    /// Résultat d'une sauvegarde de fond, relevé par [`report_background_save`].
    finished: Option<Result<String, String>>,
}

impl SaveQueue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Demande une sauvegarde et renvoie son numéro ; les précédentes sont périmées.
    fn request(&self) -> u64 {
        let mut state = self.lock();
        state.latest += 1;
        state.finished = None;
        state.latest
    }

    /// Exécute `write` si aucune sauvegarde n'a été demandée depuis `ticket`. Le verrou
    /// reste pris pendant l'écriture : deux écritures ne se mélangent jamais.
    fn write<T>(&self, ticket: u64, write: impl FnOnce(&mut QueueState) -> T) -> Option<T> {
        let mut state = self.lock();
        (state.latest == ticket).then(|| write(&mut state))
    }
}

/// Sauvegarde la partie sans arrêter la simulation : seule la copie du monde se fait tout
/// de suite ; l'encodage, la compression et l'écriture partent en tâche de fond. Le
/// résultat arrive dans [`LastSave`]. (Dans le navigateur, qui n'a qu'un fil d'exécution,
/// la tâche de fond occupe quand même le jeu.)
pub(crate) fn save_in_background(
    saves: &Saves,
    queue: &SaveQueue,
    sim: &Sim,
    current: Option<&CurrentSave>,
) {
    let (Some(dir), Some(current)) = (saves.0.clone(), current) else {
        return;
    };
    let name = current.0.clone();
    let ticket = queue.request();
    let queue = queue.clone();
    let meta = SaveMeta::of(sim);
    let world = sim.0.clone();
    AsyncComputeTaskPool::get()
        .spawn(async move {
            let encoded = encode(&world, &meta);
            drop(world);
            queue.write(ticket, |state| {
                let result = encoded.and_then(|bytes| dir.write(&name, &bytes));
                state.finished = Some(result.map(|()| name).map_err(|e| e.to_string()));
            });
        })
        .detach();
}

/// Relève le résultat d'une sauvegarde de fond.
fn report_background_save(queue: Res<SaveQueue>, mut last: ResMut<LastSave>) {
    let Some(result) = queue.lock().finished.take() else {
        return;
    };
    if let Err(e) = &result {
        error!("sauvegarde impossible : {e}");
    }
    last.0 = Some(result);
}

fn autosave(
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    mut timer: ResMut<AutosaveTimer>,
    saves: Res<Saves>,
    queue: Res<SaveQueue>,
    sim: Res<Sim>,
    current: Option<Res<CurrentSave>>,
) {
    if autosave_due(&mut timer.0, settings.autosave_interval, time.delta()) {
        save_in_background(&saves, &queue, &sim, current.as_deref());
    }
}

/// Fait avancer le minuteur ; `true` quand une sauvegarde est due. Un changement
/// d'intervalle repart de zéro ; désactivé, le minuteur ne tourne pas.
fn autosave_due(timer: &mut Timer, interval: AutosaveInterval, delta: Duration) -> bool {
    let Some(period) = autosave_period(interval) else {
        return false;
    };
    if timer.duration() != period {
        timer.set_duration(period);
        timer.reset();
    }
    timer.tick(delta).just_finished()
}

/// Écriture synchrone : l'application ou la partie se ferme juste après.
/// Elle attend une écriture de fond en cours et périme celles qui sont encore en préparation.
fn save_now(saves: &Saves, queue: &SaveQueue, sim: &Sim, current: Option<&CurrentSave>) {
    let (Some(dir), Some(current)) = (&saves.0, current) else {
        return;
    };
    let ticket = queue.request();
    let written = encode(sim, &SaveMeta::of(sim)).and_then(|bytes| {
        queue
            .write(ticket, |_| dir.write(&current.0, &bytes))
            .unwrap_or(Ok(()))
    });
    match written {
        Ok(()) => info!(
            "partie sauvegardée dans {}",
            dir.path_of(&current.0).display()
        ),
        Err(e) => error!("sauvegarde de {} impossible : {e}", current.0),
    }
}

fn save_on_exit(
    saves: Res<Saves>,
    queue: Res<SaveQueue>,
    sim: Option<Res<Sim>>,
    current: Option<Res<CurrentSave>>,
) {
    if let Some(sim) = sim {
        save_now(&saves, &queue, &sim, current.as_deref());
    }
}

fn save_on_app_exit(
    mut exits: MessageReader<AppExit>,
    saves: Res<Saves>,
    queue: Res<SaveQueue>,
    sim: Option<Res<Sim>>,
    current: Option<Res<CurrentSave>>,
) {
    if exits.read().next().is_some()
        && let Some(sim) = sim
    {
        save_now(&saves, &queue, &sim, current.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use bevy::tasks::TaskPool;
    use shapez_save::decode;
    use shapez_sim::SimWorld;

    use super::*;

    fn temp_dir(test: &str) -> SaveDir {
        let root = std::env::temp_dir().join(format!("shapez-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        SaveDir::new(root)
    }

    fn saved_ticks(dir: &SaveDir) -> u64 {
        decode(&dir.read("usine").unwrap()).unwrap().0.ticks
    }

    /// La sauvegarde de fond garde l'état du moment où elle est demandée, pendant que la
    /// partie avance.
    #[test]
    fn background_saves_keep_the_state_of_the_request() {
        AsyncComputeTaskPool::get_or_init(TaskPool::default);
        let dir = temp_dir("fond");
        let mut app = App::new();
        app.init_resource::<SaveQueue>()
            .init_resource::<LastSave>()
            .add_systems(Update, report_background_save);
        let queue = app.world().resource::<SaveQueue>().clone();
        let mut sim = Sim(SimWorld::new_game(1));
        sim.advance(10);
        let current = CurrentSave("usine".into());
        save_in_background(&Saves(Some(dir.clone())), &queue, &sim, Some(&current));
        sim.advance(5);
        for _ in 0..500 {
            app.update();
            if app.world().resource::<LastSave>().0.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            app.world().resource::<LastSave>().0,
            Some(Ok("usine".to_owned()))
        );
        assert_eq!(saved_ticks(&dir), 10);
        let _ = std::fs::remove_dir_all(dir.root());
    }

    /// Une sauvegarde de fond en retard n'écrase pas celle de la sortie.
    #[test]
    fn a_late_background_save_never_overwrites_a_newer_one() {
        let dir = temp_dir("retard");
        let queue = SaveQueue::default();
        let late = queue.request();
        let mut sim = Sim(SimWorld::new_game(1));
        sim.advance(20);
        let current = CurrentSave("usine".into());
        save_now(&Saves(Some(dir.clone())), &queue, &sim, Some(&current));
        assert!(
            queue
                .write(late, |_| dir.write("usine", b"vieux"))
                .is_none()
        );
        assert_eq!(saved_ticks(&dir), 20);
        let _ = std::fs::remove_dir_all(dir.root());
    }

    #[test]
    fn autosave_follows_the_interval_setting() {
        assert_eq!(
            autosave_period(AutosaveInterval::TwoMinutes),
            Some(Duration::from_secs(120))
        );
        assert_eq!(
            autosave_period(AutosaveInterval::TwentyMinutes),
            Some(Duration::from_secs(1200))
        );
        assert_eq!(autosave_period(AutosaveInterval::Disabled), None);

        let mut timer = Timer::new(Duration::from_secs(120), TimerMode::Repeating);
        let step = Duration::from_secs(30);
        assert!(!autosave_due(&mut timer, AutosaveInterval::OneMinute, step));
        assert!(autosave_due(&mut timer, AutosaveInterval::OneMinute, step));
        // Désactivé : jamais de sauvegarde.
        for _ in 0..100 {
            assert!(!autosave_due(&mut timer, AutosaveInterval::Disabled, step));
        }
        // Le minuteur repart de zéro avec le nouvel intervalle.
        assert!(!autosave_due(
            &mut timer,
            AutosaveInterval::FiveMinutes,
            Duration::from_secs(299)
        ));
        assert!(autosave_due(
            &mut timer,
            AutosaveInterval::FiveMinutes,
            Duration::from_secs(1)
        ));
    }
}
