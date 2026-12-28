//! Pont entre Bevy et `shapez_sim` : le monde avance dans `FixedUpdate`.
//!
//! Le pas fixe suit le réglage « Fréquence » (`refreshRate`), mais la simulation garde
//! ses [`TICKS_PER_SECOND`] ticks par seconde de jeu : comme le budget de
//! `game/time/game_time.js`, chaque pas ajoute son temps à un reliquat et exécute autant
//! de ticks entiers qu'il en contient (deux par pas à 30 Hz, un pas sur deux à 120 Hz).

use bevy::prelude::*;
use shapez_sim::{
    SimWorld, TICKS_PER_SECOND, history::TickHistory, mode::GameOptions, placement::SimEvent,
};

use crate::{
    AppState,
    persistence::settings::{RefreshRate, Settings},
};

/// Monde simulé, possédé par Bevy comme ressource.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Sim(pub SimWorld);

/// Vitesse de jeu, en dixièmes (10 = ×1), et pause. Seul le mode créatif la change.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameSpeed {
    /// Vitesse choisie, gardée pendant la pause.
    pub tenths: u32,
    pub paused: bool,
}

impl Default for GameSpeed {
    fn default() -> Self {
        Self {
            tenths: Self::NORMAL,
            paused: false,
        }
    }
}

impl GameSpeed {
    /// ×1.
    pub const NORMAL: u32 = 10;
    /// Vitesses proposées : ×0,1, ×0,5, ×1, ×2 et ×4.
    pub const CHOICES: [u32; 5] = [1, 5, 10, 20, 40];

    /// Vitesse appliquée, en dixièmes : 0 en pause.
    pub fn current(self) -> u32 {
        if self.paused { 0 } else { self.tenths }
    }

    /// Passe à la vitesse suivante, en boucle, et quitte la pause.
    pub fn cycle(&mut self) {
        let next = Self::CHOICES.iter().find(|&&choice| choice > self.tenths);
        self.set(next.copied().unwrap_or(Self::CHOICES[0]));
    }

    /// Choisit une vitesse et quitte la pause.
    pub fn set(&mut self, tenths: u32) {
        *self = Self {
            tenths,
            paused: false,
        };
    }
}

/// Derniers instants de la partie en mode créatif, pour revenir en arrière.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Rewind(pub TickHistory);

/// Demande d'avancer (ou, négative, de reculer) de quelques ticks ; elle met en pause.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepTicks(pub i32);

/// Dixièmes de vitesse dans ×1, sous une forme pratique pour les calculs en entiers.
const TENTHS: u32 = GameSpeed::NORMAL;

/// Ticks de simulation dus mais pas encore exécutés, en fraction de pas fixe : à
/// `rate` Hz, chaque pas vaut `TICKS_PER_SECOND / rate` ticks.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct TickBudget {
    /// Reliquat en « ticks × fréquence × dixièmes » (entier, donc sans dérive).
    remainder: u64,
}

impl TickBudget {
    /// Ticks à exécuter pour un pas fixe à `rate` Hz et à la vitesse `speed`, en dixièmes.
    pub fn step(&mut self, rate: u32, speed: u32) -> u32 {
        let rate = u64::from(rate.max(1)) * u64::from(TENTHS);
        self.remainder += u64::from(TICKS_PER_SECOND) * u64::from(speed);
        let ticks = self.remainder / rate;
        self.remainder %= rate;
        u32::try_from(ticks).unwrap_or(u32::MAX)
    }

    /// Ticks de jeu dus depuis le dernier tick exécuté, en fraction : le reliquat, plus
    /// la part déjà écoulée du pas fixe en cours (`overstep`, de 0 à 1).
    pub fn pending(&self, rate: u32, speed: u32, overstep: f64) -> f64 {
        let due = overstep * f64::from(TICKS_PER_SECOND) * f64::from(speed);
        (self.remainder as f64 + due) / f64::from(rate.max(1) * TENTHS)
    }
}

/// Pas fixes déjà exécutés pendant l'image en cours, pour plafonner le rattrapage : si
/// l'ordinateur ne suit plus, le jeu ralentit au lieu d'accumuler des ticks et de se figer
/// (`internalAddDeltaToBudget` de `game/time/game_time.js`).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StepsThisFrame(u32);

impl StepsThisFrame {
    /// Compte un pas ; faux si l'image a déjà eu les siens.
    fn try_step(&mut self, rate: u32) -> bool {
        self.0 += 1;
        self.0 <= max_steps_per_frame(rate)
    }
}

/// Nombre maximal de pas fixes par image à `rate` Hz : trois ticks à 60 Hz (multipliés par
/// la vitesse de jeu, qui multiplie les ticks de chaque pas), et jamais moins de trois pas.
pub fn max_steps_per_frame(rate: u32) -> u32 {
    (3 * rate / TICKS_PER_SECOND).max(3)
}

/// Retard du rendu sur la simulation, en ticks entiers : le plus grand
/// [`TickBudget::pending`] possible, arrondi au-dessus. Le rendu montre le monde à
/// `tick - retard + pending`, toujours entre deux états déjà calculés.
pub fn render_delay(rate: u32, speed: u32) -> u32 {
    let rate = rate.max(1) * TENTHS;
    let per_step = TICKS_PER_SECOND * speed;
    if per_step == 0 {
        return 0;
    }
    // Le reliquat est un multiple de pgcd(per_step, rate), au plus rate - pgcd.
    let (mut a, mut b) = (per_step, rate);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (rate - a + per_step).div_ceil(rate)
}

/// Instant du monde que montre le rendu, en ticks (fractionnaires) : un peu en retard
/// sur le dernier tick, pour interpoler entre deux états calculés. En pause, c'est le
/// dernier tick.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct DisplayTick(pub f64);

/// [`DisplayTick`] est à jour après ce set.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DisplayTickSet;

/// Durée moyenne d'un tick de simulation, en millisecondes (`averageTickDuration` de
/// `dynamic_tickrate.js`) : moyenne des derniers ticks, recalculée chaque fois que
/// plus de deux secondes de pas fixes ont été mesurées.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct TickDuration {
    /// Moyenne publiée.
    pub average_ms: f64,
    /// Durées par tick mesurées depuis la dernière moyenne.
    samples: Vec<f64>,
    /// Somme et nombre des durées mesurées depuis [`Self::take_recent`].
    recent: (f64, u32),
}

impl TickDuration {
    /// Ajoute la durée d'un pas qui a exécuté `ticks` ticks, à `rate` Hz.
    fn record(&mut self, elapsed_ms: f64, ticks: u32, rate: u32) {
        if ticks == 0 {
            return;
        }
        let per_tick = elapsed_ms / f64::from(ticks);
        self.recent.0 += per_tick;
        self.recent.1 += 1;
        self.samples.push(per_tick);
        if self.samples.len() > 2 * rate.max(1) as usize {
            self.average_ms = self.samples.iter().sum::<f64>() / self.samples.len() as f64;
            self.samples.clear();
        }
    }

    /// Durée moyenne d'un tick depuis l'appel précédent, pour le graphique du débogage ;
    /// `None` si aucun tick n'a tourné.
    pub fn take_recent(&mut self) -> Option<f64> {
        let (sum, count) = std::mem::take(&mut self.recent);
        (count > 0).then(|| sum / f64::from(count))
    }
}

/// Fréquence du pas fixe pour le réglage.
pub fn fixed_hz(rate: RefreshRate) -> u32 {
    rate.value() as u32
}

/// Partie à lancer au prochain passage en jeu, choisie par le menu.
#[derive(Resource, Debug, Default)]
pub enum NextGame {
    #[default]
    /// Partie de survie sur une carte au hasard.
    Default,
    /// Partie créée par le dialogue « Nouvelle partie ».
    New(GameOptions),
    /// Partie chargée depuis la sauvegarde `name`.
    Load { name: String, world: Box<SimWorld> },
}

/// Nom de la sauvegarde de la partie en cours.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct CurrentSave(pub String);

/// Mise en place et retrait du monde ; les sauvegardes s'ordonnent autour.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimLifecycle {
    Start,
    Stop,
}

/// Événement de la simulation, relayé aux systèmes de rendu et d'interface.
#[derive(Message, Debug, Clone, Copy)]
pub struct SimEventMsg(pub SimEvent);

/// Les systèmes qui lisent [`SimEventMsg`] s'exécutent après ce set.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimEventsSet;

#[derive(Debug, Default)]
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(f64::from(TICKS_PER_SECOND)))
            .init_resource::<GameSpeed>()
            .init_resource::<Rewind>()
            .add_message::<StepTicks>()
            .init_resource::<TickBudget>()
            .init_resource::<TickDuration>()
            .init_resource::<StepsThisFrame>()
            .init_resource::<NextGame>()
            .add_systems(
                OnEnter(AppState::InGame),
                start_world.in_set(SimLifecycle::Start),
            )
            .add_systems(
                OnExit(AppState::InGame),
                (|mut commands: Commands| {
                    commands.remove_resource::<Sim>();
                    commands.remove_resource::<CurrentSave>();
                })
                .in_set(SimLifecycle::Stop),
            )
            .add_message::<SimEventMsg>()
            // Le menu pause et les écrans ouverts par-dessus arrêtent le temps
            // (`shouldPauseGame`).
            .add_systems(
                FixedUpdate,
                step_sim
                    .run_if(in_state(AppState::InGame))
                    .run_if(crate::state::no_overlay),
            )
            .init_resource::<DisplayTick>()
            .add_systems(PreUpdate, |mut steps: ResMut<StepsThisFrame>| {
                *steps = StepsThisFrame::default();
            })
            .add_systems(Update, apply_refresh_rate)
            .add_systems(
                Update,
                update_display_tick
                    .in_set(DisplayTickSet)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                (step_by_hand, forward_events)
                    .chain()
                    .in_set(SimEventsSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Règle la fréquence du pas fixe sur le réglage `refreshRate`.
fn apply_refresh_rate(settings: Option<Res<Settings>>, mut fixed: ResMut<Time<Fixed>>) {
    let rate = settings.map(|s| s.refresh_rate).unwrap_or_default();
    let wanted = std::time::Duration::from_secs_f64(1.0 / f64::from(fixed_hz(rate)));
    if fixed.timestep() != wanted {
        fixed.set_timestep(wanted);
    }
}

fn update_display_tick(
    sim: Res<Sim>,
    speed: Res<GameSpeed>,
    settings: Option<Res<Settings>>,
    budget: Res<TickBudget>,
    fixed: Res<Time<Fixed>>,
    overlay: Option<Res<crate::state::MenuOverlay>>,
    pausing: Query<(), With<crate::state::PausesGame>>,
    mut display: ResMut<DisplayTick>,
) {
    let tick = sim.tick_count() as f64;
    let speed = speed.current();
    let running = speed > 0 && crate::state::no_overlay(overlay, pausing);
    display.0 = if running {
        let rate = fixed_hz(settings.map(|s| s.refresh_rate).unwrap_or_default());
        let pending = budget.pending(rate, speed, fixed.overstep_fraction_f64());
        tick - f64::from(render_delay(rate, speed)) + pending
    } else {
        tick
    };
}

fn start_world(mut commands: Commands, mut next: ResMut<NextGame>, mut budget: ResMut<TickBudget>) {
    *budget = TickBudget::default();
    commands.insert_resource(TickDuration::default());
    // La vitesse et l'historique d'une autre partie ne comptent pas pour celle-ci.
    commands.insert_resource(GameSpeed::default());
    commands.insert_resource(Rewind::default());
    match std::mem::take(&mut *next) {
        next @ (NextGame::Default | NextGame::New(_)) => {
            let options = match next {
                NextGame::New(options) => options,
                _ => GameOptions::new(new_game_seed()),
            };
            let mut world = SimWorld::new_game_with(options);
            if std::env::var_os("SHAPEZ_SANDBOX").is_some() {
                sandbox(&mut world);
            }
            stress(&mut world);
            commands.insert_resource(Sim(world));
        }
        NextGame::Load { name, world } => {
            commands.insert_resource(Sim(*world));
            commands.insert_resource(CurrentSave(name));
        }
    }
}

/// Usine de charge (`SHAPEZ_STRESS=<tuiles>`), pour profiler le rendu : des anneaux de
/// convoyeurs chargés d'items, à droite du hub.
fn stress(world: &mut SimWorld) {
    let Some(tiles) = std::env::var("SHAPEZ_STRESS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    else {
        return;
    };
    info!("usine de charge : {tiles} tuiles de convoyeur");
    shapez_sim::stress::add_rings(world, shapez_core::TilePos::new(4, -12), tiles);
}

/// Bac à sable de développement (`SHAPEZ_SANDBOX=1`) : toutes les récompenses de
/// l'histoire et de quoi payer les plans, pour essayer chaque outil sans jouer.
fn sandbox(world: &mut SimWorld) {
    for def in shapez_sim::hub_goals::LEVELS {
        world.hub.grant_reward(def.reward);
    }
    let shape = world
        .registry
        .intern(shapez_sim::editing::blueprint_shape());
    world.hub.add_stored(shape, 1_000_000);
}

/// Graine d'une nouvelle partie, entre 0 et 100 000 comme `randomInt(0, 100000)` du JS.
/// `SHAPEZ_SEED` permet de la fixer (pour comparer avec une partie JS).
pub fn new_game_seed() -> u32 {
    if let Some(seed) = std::env::var("SHAPEZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        return seed;
    }
    let nanos = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    nanos % 100_001
}

fn forward_events(mut sim: ResMut<Sim>, mut out: MessageWriter<SimEventMsg>) {
    for event in sim.drain_events() {
        out.write(SimEventMsg(event));
    }
}

/// Le retour en arrière est-il possible : mode créatif, et réglage `tickRewind`.
pub fn keeps_history(sim: &SimWorld, settings: Option<&Settings>) -> bool {
    sim.mode().is_creative() && settings.is_none_or(|s| s.tick_rewind)
}

/// Donne à l'historique la limite choisie dans les paramètres (`tickRewindLimit`).
fn apply_rewind_limit(rewind: &mut Rewind, settings: Option<&Settings>) {
    if let Some(settings) = settings {
        rewind.set_limit(u64::from(settings.tick_rewind_limit));
    }
}

/// Pas à pas du mode créatif ([`StepTicks`]) : la partie passe en pause, puis avance ou
/// recule du nombre de ticks demandé.
fn step_by_hand(
    mut steps: MessageReader<StepTicks>,
    mut sim: ResMut<Sim>,
    settings: Option<Res<Settings>>,
    mut speed: ResMut<GameSpeed>,
    mut rewind: ResMut<Rewind>,
    mut budget: ResMut<TickBudget>,
) {
    for &StepTicks(ticks) in steps.read() {
        if !sim.mode().is_creative() {
            continue;
        }
        speed.paused = true;
        *budget = TickBudget::default();
        let history = keeps_history(&sim, settings.as_deref());
        apply_rewind_limit(&mut rewind, settings.as_deref());
        let count = ticks.unsigned_abs();
        match (ticks < 0, history) {
            (true, true) => {
                rewind.rewind(&mut sim, u64::from(count));
            }
            (true, false) => {}
            (false, true) => rewind.advance(&mut sim, count),
            (false, false) => {
                rewind.stop(&mut sim);
                sim.advance(count);
            }
        }
    }
}

/// On ne modifie jamais `dt` : accélérer revient à exécuter plusieurs ticks, et la
/// fréquence du pas fixe ne change que leur répartition.
fn step_sim(
    mut sim: ResMut<Sim>,
    speed: Res<GameSpeed>,
    settings: Option<Res<Settings>>,
    mut rewind: ResMut<Rewind>,
    mut budget: ResMut<TickBudget>,
    mut duration: ResMut<TickDuration>,
    mut steps: ResMut<StepsThisFrame>,
) {
    let rate = fixed_hz(
        settings
            .as_ref()
            .map(|s| s.refresh_rate)
            .unwrap_or_default(),
    );
    if !steps.try_step(rate) {
        return;
    }
    let history = keeps_history(&sim, settings.as_deref());
    apply_rewind_limit(&mut rewind, settings.as_deref());
    // Même en pause, pour libérer la mémoire dès que l'option est désactivée.
    if !history && rewind.is_active() {
        rewind.stop(&mut sim);
    }
    let ticks = budget.step(rate, speed.current());
    if ticks > 0 {
        let start = web_time::Instant::now();
        if history {
            rewind.advance(&mut sim, ticks);
        } else {
            sim.advance(ticks);
        }
        duration.record(start.elapsed().as_secs_f64() * 1000.0, ticks, rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn app_in_game(speed: u32) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SimPlugin))
            .insert_state(AppState::InGame);
        app.update();
        app.insert_resource(GameSpeed {
            tenths: speed.max(1),
            paused: speed == 0,
        });
        app
    }

    #[test]
    fn tick_duration_averages_two_seconds_of_ticks() {
        let mut d = TickDuration::default();
        for _ in 0..4 {
            d.record(2.0, 1, 2);
        }
        assert_eq!(d.average_ms, 0.0);
        d.record(8.0, 2, 2);
        assert_eq!(d.average_ms, 2.4);
        d.record(5.0, 0, 2);
        assert_eq!(d.average_ms, 2.4);
    }

    #[test]
    fn recent_tick_duration_restarts_at_each_reading() {
        let mut d = TickDuration::default();
        assert_eq!(d.take_recent(), None);
        d.record(2.0, 1, 60);
        d.record(8.0, 2, 60);
        assert_eq!(d.take_recent(), Some(3.0));
        assert_eq!(d.take_recent(), None);
    }

    #[test]
    fn speed_runs_n_ticks_per_fixed_step() {
        let mut app = app_in_game(40);
        let before = app.world().resource::<Sim>().tick_count();
        app.world_mut().run_schedule(FixedUpdate);
        let after = app.world().resource::<Sim>().tick_count();
        assert_eq!(after - before, 4);
    }

    #[test]
    fn slow_frames_catch_up_three_ticks_at_most() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        for (speed, frame_ms, expected) in [(10, 200, 3), (20, 200, 6), (10, 34, 2)] {
            let mut app = app_in_game(speed);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                frame_ms,
            )));
            // Deux images : le plafond repart de zéro à chacune.
            app.update();
            let before = app.world().resource::<Sim>().tick_count();
            app.update();
            let after = app.world().resource::<Sim>().tick_count();
            assert_eq!(
                after - before,
                expected,
                "{speed} dixièmes, image de {frame_ms} ms"
            );
        }
        assert_eq!(max_steps_per_frame(30), 3);
        assert_eq!(max_steps_per_frame(120), 6);
    }

    #[test]
    fn refresh_rate_keeps_ticks_per_game_second() {
        use crate::persistence::settings::EnumChoice;
        for &rate in RefreshRate::ALL {
            for speed in [0, 1, 5, 10, 30] {
                let mut budget = TickBudget::default();
                let hz = fixed_hz(rate);
                let ticks: u32 = (0..hz).map(|_| budget.step(hz, speed)).sum();
                assert_eq!(ticks, TICKS_PER_SECOND * speed / 10, "{rate:?} ×{speed}");
            }
        }
        // 30 Hz : deux ticks par pas ; 120 Hz : un pas sur deux.
        let mut budget = TickBudget::default();
        assert_eq!(budget.step(30, 10), 2);
        let mut budget = TickBudget::default();
        assert_eq!([budget.step(120, 10), budget.step(120, 10)], [0, 1]);
    }

    #[test]
    fn fixed_step_follows_the_setting() {
        let mut app = app_in_game(10);
        app.insert_resource(Settings {
            refresh_rate: RefreshRate::Hz120,
            ..Settings::default()
        });
        app.update();
        let step = app.world().resource::<Time<Fixed>>().timestep();
        assert!((step.as_secs_f64() - 1.0 / 120.0).abs() < 1e-9);
    }

    #[test]
    fn display_tick_stays_between_computed_ticks() {
        use crate::persistence::settings::EnumChoice;
        for &rate in RefreshRate::ALL {
            for speed in GameSpeed::CHOICES {
                let hz = fixed_hz(rate);
                let delay = f64::from(render_delay(hz, speed));
                let mut budget = TickBudget::default();
                let mut tick = 0_u64;
                let mut last = f64::MIN;
                for _ in 0..(2 * hz) {
                    tick += u64::from(budget.step(hz, speed));
                    for i in 0..10 {
                        let overstep = f64::from(i) / 10.0;
                        let shown = tick as f64 - delay + budget.pending(hz, speed, overstep);
                        // Jamais au-delà du dernier tick, jamais plus d'un pas en arrière
                        // de lui, et toujours croissant : pas de saccade ni de recul.
                        assert!(shown <= tick as f64 + 1e-9, "{rate:?} ×{speed}");
                        assert!(shown >= last - 1e-9, "{rate:?} ×{speed}");
                        last = shown;
                    }
                }
            }
        }
    }

    #[test]
    fn paused_runs_no_tick() {
        let mut app = app_in_game(0);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Sim>().tick_count(), 0);
    }

    /// Partie créative en pause.
    fn creative_app(settings: Settings) -> App {
        let mut app = app_in_game(0);
        app.insert_resource(settings)
            .insert_resource(Sim(SimWorld::new_game_with(GameOptions::creative(1))));
        app
    }

    fn step(app: &mut App, ticks: i32) -> u64 {
        app.world_mut().write_message(StepTicks(ticks));
        app.update();
        app.world().resource::<Sim>().tick_count()
    }

    #[test]
    fn ticks_go_forward_and_back_by_hand() {
        let mut app = creative_app(Settings::default());
        app.world_mut().resource_mut::<GameSpeed>().set(20);
        assert_eq!(step(&mut app, 10), 10);
        let speed = *app.world().resource::<GameSpeed>();
        assert_eq!((speed.tenths, speed.paused), (20, true));
        assert_eq!(step(&mut app, -3), 7);
        assert_eq!(step(&mut app, -60), 0);

        let mut app = creative_app(Settings {
            tick_rewind: false,
            ..Settings::default()
        });
        assert_eq!(step(&mut app, 10), 10);
        assert_eq!(step(&mut app, -3), 10, "retour en arrière désactivé");

        app.insert_resource(Sim(SimWorld::new_game(1)));
        assert_eq!(step(&mut app, 10), 0, "refusé en survie");
    }

    #[test]
    fn rewinding_stops_at_the_chosen_limit() {
        let mut app = creative_app(Settings {
            tick_rewind_limit: 5,
            ..Settings::default()
        });
        assert_eq!(step(&mut app, 20), 20);
        assert_eq!(step(&mut app, -10), 15);
        assert_eq!(step(&mut app, -1), 15, "limite atteinte");
        app.world_mut().resource_mut::<Settings>().tick_rewind_limit = 8;
        assert_eq!(step(&mut app, 10), 25);
        assert_eq!(step(&mut app, -10), 17);
    }

    /// Les ticks joués sans historique le rendent périmé : on ne revient pas au-delà.
    #[test]
    fn stepping_without_rewind_forgets_the_history() {
        let mut app = creative_app(Settings::default());
        let set_rewind = |app: &mut App, on| {
            app.world_mut().resource_mut::<Settings>().tick_rewind = on;
        };
        assert_eq!(step(&mut app, 10), 10);
        set_rewind(&mut app, false);
        assert_eq!(step(&mut app, 10), 20);
        set_rewind(&mut app, true);
        assert_eq!(step(&mut app, -5), 20, "rien à remonter");
        assert_eq!(step(&mut app, 4), 24);
        assert_eq!(step(&mut app, -60), 20);
    }

    #[test]
    fn speed_cycles_through_the_choices() {
        let mut speed = GameSpeed::default();
        let seen = [(); 5].map(|()| {
            speed.cycle();
            speed.tenths
        });
        assert_eq!(seen, [20, 40, 1, 5, 10]);
    }

    #[test]
    fn a_new_game_starts_with_its_options() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SimPlugin))
            .insert_resource(NextGame::New(GameOptions {
                resources: false,
                ..GameOptions::creative(42)
            }))
            .insert_state(AppState::InGame);
        app.update();
        let sim = app.world().resource::<Sim>();
        assert!(sim.mode().is_creative());
        assert_eq!(sim.map.seed(), 42);
        assert!(!sim.map.has_resources());
    }
}
