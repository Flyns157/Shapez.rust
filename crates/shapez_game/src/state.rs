//! États de haut niveau de l'application.

use bevy::prelude::*;

/// `Boot → Loading → MainMenu → InGame` (et le visualiseur de formes depuis le menu).
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash, States)]
pub enum AppState {
    #[default]
    Boot,
    Loading,
    MainMenu,
    InGame,
    /// Page « Formes » : visualiseur de codes courts et formes découvertes.
    ShapeGallery,
    /// Écran des paramètres, ouvert depuis le menu principal.
    Settings,
    /// Écran des contrôles, ouvert depuis les paramètres.
    Keybindings,
    /// « À propos de ce jeu », ouvert depuis les paramètres (`AboutState`).
    About,
    /// Historique des versions, ouvert depuis le menu principal (`ChangelogState`).
    Changelog,
    /// Liste des mods, ouverte depuis le menu principal ou les paramètres (`ModsState`).
    Mods,
}

/// Écran posé par-dessus la partie. Le JS quitte la partie pour ouvrir les paramètres
/// puis la recharge ; ici les écrans des paramètres et des contrôles s'affichent
/// au-dessus du jeu, qui reste en pause tant qu'un overlay est ouvert
/// (`shouldPauseGame` du menu pause).
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MenuOverlay {
    #[default]
    None,
    /// Menu pause (`HUDSettingsMenu`).
    Pause,
    /// Écran des paramètres ouvert depuis le menu pause.
    Settings,
    /// Écran des contrôles ouvert depuis ces paramètres.
    Keybindings,
}

impl MenuOverlay {
    pub fn is_open(self) -> bool {
        self != Self::None
    }
}

/// Fenêtre de la partie qui arrête le temps tant qu'elle existe (`shouldPauseGame`),
/// comme la fenêtre de fin de niveau.
#[derive(Component, Debug, Default)]
pub struct PausesGame;

/// Condition : aucun overlay n'est ouvert au-dessus de la partie, ni aucune fenêtre
/// [`PausesGame`].
pub fn no_overlay(overlay: Option<Res<MenuOverlay>>, pausing: Query<(), With<PausesGame>>) -> bool {
    overlay.is_none_or(|o| !o.is_open()) && pausing.is_empty()
}

/// Écran plein, affiché soit comme état à part (depuis le menu principal), soit comme
/// overlay de la partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Settings,
    Keybindings,
}

impl Screen {
    fn state(self) -> AppState {
        match self {
            Self::Settings => AppState::Settings,
            Self::Keybindings => AppState::Keybindings,
        }
    }

    fn overlay(self) -> MenuOverlay {
        match self {
            Self::Settings => MenuOverlay::Settings,
            Self::Keybindings => MenuOverlay::Keybindings,
        }
    }

    /// L'écran doit-il être affiché ?
    pub fn visible(self, state: AppState, overlay: MenuOverlay) -> bool {
        state == self.state() || (state == AppState::InGame && overlay == self.overlay())
    }

    /// Condition d'exécution des systèmes de l'écran.
    pub fn shown(self) -> impl Fn(Res<State<AppState>>, Res<MenuOverlay>) -> bool + Clone {
        move |state, overlay| self.visible(*state.get(), *overlay)
    }

    /// Ouvre l'écran depuis le contexte courant (menu ou partie).
    pub fn open(self, state: AppState, next: &mut NextState<AppState>, overlay: &mut MenuOverlay) {
        if state == AppState::InGame {
            *overlay = self.overlay();
        } else {
            next.set(self.state());
        }
    }
}

/// Retour depuis un écran : Paramètres → menu principal ou menu pause,
/// Contrôles → Paramètres.
pub fn screen_back(
    screen: Screen,
    state: AppState,
    next: &mut NextState<AppState>,
    overlay: &mut MenuOverlay,
) {
    match screen {
        Screen::Settings if state == AppState::InGame => *overlay = MenuOverlay::Pause,
        Screen::Settings => next.set(AppState::MainMenu),
        Screen::Keybindings => Screen::Settings.open(state, next, overlay),
    }
}

#[derive(Debug, Default)]
pub struct AppStatePlugin;

impl Plugin for AppStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .init_resource::<MenuOverlay>()
            // Une partie quittée ne garde pas son overlay.
            .add_systems(
                OnExit(AppState::InGame),
                |mut overlay: ResMut<MenuOverlay>| *overlay = MenuOverlay::None,
            )
            .add_systems(
                OnEnter(AppState::Boot),
                |mut next: ResMut<NextState<AppState>>| {
                    next.set(AppState::Loading);
                },
            )
            // Rien à charger pour l'instant : les collections d'assets arrivent avec M1/M2.
            .add_systems(
                OnEnter(AppState::Loading),
                |mut next: ResMut<NextState<AppState>>| {
                    next.set(AppState::MainMenu);
                },
            );

        #[cfg(feature = "dev")]
        app.add_systems(Update, bevy::dev_tools::states::log_transitions::<AppState>);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_show_as_states_or_as_overlays_of_the_game() {
        use AppState::*;
        assert!(Screen::Settings.visible(Settings, MenuOverlay::None));
        assert!(Screen::Settings.visible(InGame, MenuOverlay::Settings));
        assert!(!Screen::Settings.visible(InGame, MenuOverlay::Pause));
        assert!(!Screen::Settings.visible(MainMenu, MenuOverlay::Settings));
        assert!(Screen::Keybindings.visible(InGame, MenuOverlay::Keybindings));
    }

    #[test]
    fn back_goes_to_the_pause_menu_in_game_and_to_the_menu_otherwise() {
        let mut next = NextState::<AppState>::default();
        let mut overlay = MenuOverlay::Settings;
        screen_back(Screen::Settings, AppState::InGame, &mut next, &mut overlay);
        assert_eq!(overlay, MenuOverlay::Pause);

        let mut overlay = MenuOverlay::Keybindings;
        screen_back(
            Screen::Keybindings,
            AppState::InGame,
            &mut next,
            &mut overlay,
        );
        assert_eq!(overlay, MenuOverlay::Settings);

        let mut overlay = MenuOverlay::None;
        screen_back(
            Screen::Settings,
            AppState::Settings,
            &mut next,
            &mut overlay,
        );
        assert_eq!(overlay, MenuOverlay::None);
        assert!(matches!(next, NextState::Pending(AppState::MainMenu)));
    }
}
