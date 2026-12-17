//! Limiteur d'images de la synchronisation verticale adaptative.
//!
//! « Adaptative » demande `FifoRelaxed` au pilote. Ce mode devrait attendre le
//! rafraîchissement de l'écran, mais certains pilotes ne le font pas : avec Vulkan
//! sur une carte NVIDIA sous Windows, le jeu dépasse 450 images par seconde sur un
//! écran à 165 Hz. Comme Bevy ne propose pas de limiteur, celui-ci attend à la fin de
//! chaque image pour ne jamais dépasser la fréquence de l'écran qui affiche la
//! fenêtre. Une image en retard part aussitôt, comme le veut le mode adaptatif.
//!
//! Sur le web, le navigateur cadence déjà les images, donc le limiteur n'est pas
//! utilisé.

use std::time::{Duration, Instant};

use bevy::{
    prelude::*,
    window::{Monitor, OnMonitor, PrimaryMonitor, PrimaryWindow},
};

use crate::persistence::settings::{Settings, Vsync};

/// Fréquence prise quand l'écran ne donne pas la sienne.
const FALLBACK_HZ: f64 = 60.0;

/// Fin de l'attente : le système endort le fil d'exécution par tranches assez
/// imprécises, donc les dernières microsecondes se passent à attendre activement.
const SPIN: Duration = Duration::from_micros(1500);

#[derive(Debug, Default)]
pub struct FrameLimitPlugin;

impl Plugin for FrameLimitPlugin {
    fn build(&self, app: &mut App) {
        if cfg!(target_arch = "wasm32") {
            return;
        }
        app.init_resource::<FrameLimiter>()
            .add_systems(Last, limit_frame_rate);
    }
}

/// Date prévue de la fin de la prochaine image.
#[derive(Resource, Debug, Default)]
struct FrameLimiter {
    next: Option<Instant>,
}

impl FrameLimiter {
    /// Date à attendre pour finir l'image `now` au rythme de `period`. Si l'image est
    /// en retard de plus d'une période, le rythme repart de `now`, sans images en
    /// rafale pour rattraper le retard.
    fn deadline(&mut self, now: Instant, period: Duration) -> Instant {
        let target = match self.next {
            Some(next) if next + period > now => next,
            _ => now,
        };
        self.next = Some(target.max(now) + period);
        target
    }
}

/// Fréquence de l'écran qui affiche la fenêtre principale, sinon de l'écran principal.
fn monitor_hz(
    window: Option<&OnMonitor>,
    monitors: &Query<(&Monitor, Has<PrimaryMonitor>)>,
) -> f64 {
    let on_window = window.and_then(|m| monitors.get(m.0).ok()).map(|(m, _)| m);
    let primary = || monitors.iter().find(|(_, p)| *p).map(|(m, _)| m);
    on_window
        .or_else(primary)
        .and_then(|m| m.refresh_rate_millihertz)
        .filter(|&mhz| mhz >= 1000)
        .map_or(FALLBACK_HZ, |mhz| f64::from(mhz) / 1000.0)
}

fn limit_frame_rate(
    settings: Res<Settings>,
    window: Query<Option<&OnMonitor>, With<PrimaryWindow>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    mut limiter: ResMut<FrameLimiter>,
) {
    if settings.vsync != Vsync::Adaptive {
        limiter.next = None;
        return;
    }
    let hz = monitor_hz(window.iter().next().flatten(), &monitors);
    let period = Duration::from_secs_f64(1.0 / hz);
    let deadline = limiter.deadline(Instant::now(), period);
    wait_until(deadline);
}

fn wait_until(deadline: Instant) {
    let now = Instant::now();
    if deadline <= now {
        return;
    }
    let left = deadline - now;
    if left > SPIN {
        std::thread::sleep(left - SPIN);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(6);

    #[test]
    fn fast_frames_wait_for_the_next_period() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::default();
        assert_eq!(limiter.deadline(start, PERIOD), start);
        // Une image finie en 1 ms attend la fin de la période.
        let t = start + Duration::from_millis(1);
        assert_eq!(limiter.deadline(t, PERIOD), start + PERIOD);
        // Le rythme ne dérive pas : la suivante est calée sur la précédente.
        let t = start + PERIOD + Duration::from_millis(2);
        assert_eq!(limiter.deadline(t, PERIOD), start + 2 * PERIOD);
    }

    #[test]
    fn late_frames_go_at_once_without_catching_up() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::default();
        limiter.deadline(start, PERIOD);
        // Très en retard : elle part tout de suite, et la suivante une période après.
        let late = start + 5 * PERIOD;
        assert_eq!(limiter.deadline(late, PERIOD), late);
        assert_eq!(limiter.next, Some(late + PERIOD));
        // Un peu en retard (moins d'une période) : elle part aussi tout de suite.
        let slightly = late + PERIOD + Duration::from_millis(1);
        assert_eq!(limiter.deadline(slightly, PERIOD), late + PERIOD);
        assert_eq!(limiter.next, Some(slightly + PERIOD));
    }
}
