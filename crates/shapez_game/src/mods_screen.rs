//! Écran des mods (port de `states/mods.js`, liste vide), état `AppState::Mods`.
//! Lot L8, à remplir.

use bevy::prelude::*;

#[derive(Debug, Default)]
pub struct ModsScreenPlugin;

impl Plugin for ModsScreenPlugin {
    fn build(&self, _app: &mut App) {}
}
