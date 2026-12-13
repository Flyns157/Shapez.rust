//! Menu pause (port de `hud/parts/settings_menu.js`) : voile, boutons Reprendre /
//! Options / Quitter, compteurs de la partie. Lot L5, à remplir.
//! S'affiche quand `MenuOverlay::Pause` ; Échap l'ouvre et le ferme déjà (`menu.rs`).

use bevy::prelude::*;

#[derive(Debug, Default)]
pub struct PauseMenuPlugin;

impl Plugin for PauseMenuPlugin {
    fn build(&self, _app: &mut App) {}
}
