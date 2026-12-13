//! Écran de l'historique des versions (port de `states/changelog.js`), état
//! `AppState::Changelog`. Lot L8, à remplir.

use bevy::prelude::*;

#[derive(Debug, Default)]
pub struct ChangelogPlugin;

impl Plugin for ChangelogPlugin {
    fn build(&self, _app: &mut App) {}
}
