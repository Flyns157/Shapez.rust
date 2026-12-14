//! Sauvegarde de la partie en cours : autosave périodique écrite en tâche de fond
//! (intervalle du réglage `autosaveInterval`, désactivable), et sauvegarde à la sortie
//! (retour au menu ou fermeture de la fenêtre).

use std::time::Duration;

use bevy::{prelude::*, tasks::IoTaskPool};
use shapez_save::{SaveMeta, encode, storage::SaveDir};

use crate::{
    AppState,
    settings::{AutosaveInterval, Settings},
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

/// Dernière sauvegarde réussie (ou erreur), pour le HUD.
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
            .add_systems(Update, autosave.run_if(in_state(AppState::InGame)))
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

/// Encode le monde ; l'écriture peut ensuite partir en tâche de fond.
fn snapshot(sim: &Sim) -> Result<Vec<u8>, String> {
    encode(sim, &SaveMeta::of(sim)).map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
fn autosave(
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    mut timer: ResMut<AutosaveTimer>,
    saves: Res<Saves>,
    sim: Res<Sim>,
    current: Option<Res<CurrentSave>>,
    mut last: ResMut<LastSave>,
) {
    if !autosave_due(&mut timer.0, settings.autosave_interval, time.delta()) {
        return;
    }
    let (Some(dir), Some(current)) = (saves.0.clone(), current) else {
        return;
    };
    match snapshot(&sim) {
        Ok(bytes) => {
            let name = current.0.clone();
            IoTaskPool::get()
                .spawn(async move {
                    if let Err(e) = dir.write(&name, &bytes) {
                        error!("autosave de {name} impossible : {e}");
                    }
                })
                .detach();
            last.0 = Some(Ok(current.0.clone()));
        }
        Err(e) => {
            error!("autosave impossible : {e}");
            last.0 = Some(Err(e));
        }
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
/// Renvoie `true` si la partie a été écrite.
pub(crate) fn save_now(saves: &Saves, sim: &Sim, current: Option<&CurrentSave>) -> bool {
    let (Some(dir), Some(current)) = (&saves.0, current) else {
        return false;
    };
    match snapshot(sim).and_then(|bytes| dir.write(&current.0, &bytes).map_err(|e| e.to_string())) {
        Ok(()) => {
            info!(
                "partie sauvegardée dans {}",
                dir.path_of(&current.0).display()
            );
            true
        }
        Err(e) => {
            error!("sauvegarde de {} impossible : {e}", current.0);
            false
        }
    }
}

fn save_on_exit(saves: Res<Saves>, sim: Option<Res<Sim>>, current: Option<Res<CurrentSave>>) {
    if let Some(sim) = sim {
        save_now(&saves, &sim, current.as_deref());
    }
}

fn save_on_app_exit(
    mut exits: MessageReader<AppExit>,
    saves: Res<Saves>,
    sim: Option<Res<Sim>>,
    current: Option<Res<CurrentSave>>,
) {
    if exits.read().next().is_some()
        && let Some(sim) = sim
    {
        save_now(&saves, &sim, current.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
