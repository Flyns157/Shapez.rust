//! Liens ouverts dans le navigateur du joueur (`platformWrapper.openExternalLink`).

use bevy::log::warn;

/// Ouvre `url` dans le navigateur par défaut, ou dans un nouvel onglet sur le web.
pub fn open_link(url: &str) {
    if let Err(e) = webbrowser::open(url) {
        warn!("impossible d'ouvrir {url} : {e}");
    }
}
