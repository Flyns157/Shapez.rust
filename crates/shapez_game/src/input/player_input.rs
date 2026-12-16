//! Clavier et souris réunis en un seul paramètre de système : les systèmes de la
//! partie lisent presque toujours les deux, et les touches réassignables passent par
//! [`keybindings`](super::keybindings).

use bevy::{ecs::system::SystemParam, input::keyboard::Key, prelude::*};

use super::keybindings::{self, Action};

/// État du clavier (touches physiques et logiques) et de la souris.
#[derive(SystemParam)]
pub struct PlayerInput<'w> {
    pub keys: Res<'w, ButtonInput<KeyCode>>,
    pub letters: Res<'w, ButtonInput<Key>>,
    pub mouse: Res<'w, ButtonInput<MouseButton>>,
}

impl PlayerInput<'_> {
    /// Touche de l'action enfoncée à cette image.
    pub fn just_pressed(&self, action: Action) -> bool {
        keybindings::just_pressed(&self.keys, action)
    }

    /// Touche de l'action maintenue.
    pub fn pressed(&self, action: Action) -> bool {
        keybindings::pressed(&self.keys, action)
    }

    /// Ctrl (ou Cmd) maintenu, voir [`keybindings::shortcut_modifier`].
    pub fn shortcut_modifier(&self) -> bool {
        keybindings::shortcut_modifier(&self.keys)
    }

    /// Maj maintenue.
    pub fn shift_held(&self) -> bool {
        keybindings::shift_held(&self.keys)
    }

    /// Lettre d'un raccourci d'édition, sans regarder Ctrl.
    pub fn shortcut_key_just_pressed(&self, action: Action) -> bool {
        keybindings::shortcut_key_just_pressed(&self.keys, &self.letters, action)
    }

    /// Raccourci d'édition (Ctrl + lettre de l'action) tapé à cette image.
    pub fn shortcut_just_pressed(&self, action: Action) -> bool {
        keybindings::shortcut_just_pressed(&self.keys, &self.letters, action)
    }
}
