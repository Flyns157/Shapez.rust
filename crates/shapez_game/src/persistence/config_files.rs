//! Import et export de la configuration, un fichier JSON pour les paramètres généraux et
//! un autre pour les touches. Chacun porte sa sorte ([`ConfigKind::id`]) et son contenu
//! sous une seule clé :
//!
//! ```json
//! { "shapez-rust-keybindings": { "pipette": "KeyH" } }
//! ```
//!
//! Un import est tolérant entrée par entrée : ce qui manque garde sa valeur actuelle, ce
//! qui est inconnu ou invalide est ignoré et signalé. Le fichier exporté contient toutes
//! les entrées, même par défaut, pour redonner partout la même configuration.

use serde_json::{Map, Value};

use crate::{
    i18n::{language_by_id, t},
    input::keybindings::{Action, key_from_name, key_name, parse_overrides, set_key},
};

use super::{
    save_files::{FileTask, export_dir, shown_path},
    settings::Settings,
};

/// Champ de [`Settings`] qui a son propre fichier.
const KEYBINDINGS_FIELD: &str = "keybindings";

/// Ce que contient un fichier de configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigKind {
    /// Tous les paramètres, sauf les touches.
    Settings,
    /// L'association des touches.
    Keybindings,
}

impl ConfigKind {
    /// Clé du contenu dans le fichier, et nom proposé à l'export.
    const fn id(self) -> &'static str {
        match self {
            Self::Settings => "shapez-rust-settings",
            Self::Keybindings => "shapez-rust-keybindings",
        }
    }

    const fn other(self) -> Self {
        match self {
            Self::Settings => Self::Keybindings,
            Self::Keybindings => Self::Settings,
        }
    }

    /// Texte propre à cette sorte de fichier (`port.configFiles.<sorte>.<field>`).
    pub fn text(self, field: &str) -> String {
        let kind = match self {
            Self::Settings => "settings",
            Self::Keybindings => "keybindings",
        };
        t(&format!("port.configFiles.{kind}.{field}"))
    }
}

/// Pourquoi un fichier est refusé ; les paramètres n'ont alors pas changé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    /// Ni l'une ni l'autre sorte de fichier, ou JSON abîmé.
    NotAConfigFile,
    /// Fichier de cette autre sorte.
    WrongKind(ConfigKind),
}

/// Contenu du fichier de cette sorte.
pub fn export(kind: ConfigKind, settings: &Settings) -> serde_json::Result<Vec<u8>> {
    let entries = match kind {
        ConfigKind::Settings => fields(settings)?,
        ConfigKind::Keybindings => {
            let overrides = parse_overrides(&settings.keybindings);
            Action::all()
                .map(|action| {
                    let key = overrides.get(&action).copied();
                    let name = key_name(key.unwrap_or_else(|| action.default_key()));
                    (action.id().to_owned(), Value::String(name))
                })
                .collect()
        }
    };
    let file = Map::from_iter([(kind.id().to_owned(), Value::Object(entries))]);
    serde_json::to_vec_pretty(&file)
}

/// Paramètres généraux, par nom de champ. Passer par le texte garde `0.3` tel quel : une
/// conversion directe d'un `f32` donnerait `0.30000001192092896`.
fn fields(settings: &Settings) -> serde_json::Result<Map<String, Value>> {
    let mut fields: Map<String, Value> = serde_json::from_str(&serde_json::to_string(settings)?)?;
    fields.remove(KEYBINDINGS_FIELD);
    Ok(fields)
}

/// Applique à `settings` un fichier de cette sorte. Renvoie les entrées ignorées.
pub fn import(
    kind: ConfigKind,
    settings: &mut Settings,
    bytes: &[u8],
) -> Result<Vec<String>, ConfigError> {
    // Le Bloc-notes de Windows peut ajouter un BOM, que le JSON n'admet pas.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut file: Map<String, Value> =
        serde_json::from_slice(bytes).map_err(|_| ConfigError::NotAConfigFile)?;
    let Some(Value::Object(entries)) = file.remove(kind.id()) else {
        return Err(if file.contains_key(kind.other().id()) {
            ConfigError::WrongKind(kind.other())
        } else {
            ConfigError::NotAConfigFile
        });
    };
    let mut ignored = Vec::new();
    for (id, value) in entries {
        let applied = match kind {
            ConfigKind::Settings => import_field(settings, &id, value),
            ConfigKind::Keybindings => import_key(settings, &id, &value),
        };
        if applied.is_none() {
            ignored.push(id);
        }
    }
    Ok(ignored)
}

/// Change un seul paramètre, `None` s'il est inconnu ou si sa valeur est invalide.
fn import_field(settings: &mut Settings, id: &str, value: Value) -> Option<()> {
    let mut all = fields(settings).ok()?;
    *all.get_mut(id)? = value;
    let mut changed: Settings = serde_json::from_value(Value::Object(all)).ok()?;
    if let Some(language) = &changed.language {
        language_by_id(language)?;
    }
    changed.keybindings = std::mem::take(&mut settings.keybindings);
    *settings = changed.clamped();
    Some(())
}

/// Change la touche d'une seule action, `None` si l'une ou l'autre est inconnue.
fn import_key(settings: &mut Settings, id: &str, value: &Value) -> Option<()> {
    let action = Action::from_id(id)?;
    let key = key_from_name(value.as_str()?)?;
    set_key(settings, action, key);
    Some(())
}

/// Résultat d'un dialogue d'import ou d'export de la configuration.
#[derive(Debug)]
pub enum ConfigOutcome {
    /// Le joueur a fermé le dialogue sans choisir de fichier.
    Cancelled,
    /// Contenu du fichier choisi, à passer à [`import`].
    Picked(ConfigKind, Vec<u8>),
    /// Fichier écrit (chemin ou nom affichable), ou message d'erreur.
    Exported(ConfigKind, Result<String, String>),
}

/// Ouvre le sélecteur de fichiers pour importer une configuration.
pub fn start_import(task: &mut FileTask<ConfigOutcome>, kind: ConfigKind) {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title(kind.text("importTitle"))
        .add_filter(t("port.configFiles.filter"), &["json"]);
    task.spawn(async move {
        match dialog.pick_file().await {
            Some(file) => ConfigOutcome::Picked(kind, file.read().await),
            None => ConfigOutcome::Cancelled,
        }
    });
}

/// Ouvre le dialogue d'enregistrement pour exporter une configuration.
pub fn start_export(task: &mut FileTask<ConfigOutcome>, kind: ConfigKind, settings: &Settings) {
    let content = export(kind, settings);
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(kind.text("exportTitle"))
        .set_file_name(format!("{}.json", kind.id()))
        .add_filter(t("port.configFiles.filter"), &["json"]);
    if let Some(dir) = export_dir() {
        dialog = dialog.set_directory(dir);
    }
    task.spawn(async move {
        let content = match content {
            Ok(content) => content,
            Err(e) => return ConfigOutcome::Exported(kind, Err(e.to_string())),
        };
        let Some(file) = dialog.save_file().await else {
            return ConfigOutcome::Cancelled;
        };
        let written = file.write(&content).await;
        ConfigOutcome::Exported(
            kind,
            written
                .map(|()| shown_path(&file))
                .map_err(|e| e.to_string()),
        )
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{persistence::settings::UiScale, theme::ThemeId};

    fn custom() -> Settings {
        Settings {
            language: Some("de".into()),
            sound_volume: 0.3,
            theme: ThemeId::Oled,
            ui_scale: UiScale::Huge,
            vignette: false,
            keybindings: BTreeMap::from([
                ("pipette".into(), "KeyH".into()),
                ("undo".into(), "KeyU".into()),
            ]),
            ..Settings::default()
        }
    }

    #[test]
    fn settings_file_restores_everything_but_the_keys() {
        let bytes = export(ConfigKind::Settings, &custom()).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(!text.contains("\"keybindings\""), "{text}");
        assert!(text.contains("\"soundVolume\": 0.3,"), "{text}");

        let keys = BTreeMap::from([("redo".into(), "KeyJ".into())]);
        let mut settings = Settings {
            music_volume: 0.1,
            keybindings: keys.clone(),
            ..Settings::default()
        };
        let ignored = import(ConfigKind::Settings, &mut settings, &bytes).unwrap();
        assert!(ignored.is_empty(), "{ignored:?}");
        let expected = Settings {
            keybindings: keys,
            ..custom()
        };
        assert_eq!(settings, expected);
    }

    #[test]
    fn keybindings_file_restores_only_the_keys() {
        let bytes = export(ConfigKind::Keybindings, &custom()).unwrap();
        let mut settings = Settings {
            music_volume: 0.1,
            // Par défaut dans le fichier : l'import doit y revenir.
            keybindings: BTreeMap::from([("redo".into(), "KeyJ".into())]),
            ..Settings::default()
        };
        let ignored = import(ConfigKind::Keybindings, &mut settings, &bytes).unwrap();
        assert!(ignored.is_empty(), "{ignored:?}");
        let expected = Settings {
            music_volume: 0.1,
            keybindings: custom().keybindings,
            ..Settings::default()
        };
        assert_eq!(settings, expected);
    }

    #[test]
    fn partial_files_keep_the_rest_and_report_bad_entries() {
        let mut settings = custom();
        let file = "\u{feff}{\"shapez-rust-settings\": {\"musicVolume\": 7, \"uiScale\": \"giant\", \
                    \"language\": \"xx\", \"keybindings\": {}, \"future\": 1}}";
        let ignored = import(ConfigKind::Settings, &mut settings, file.as_bytes()).unwrap();
        assert_eq!(ignored, ["future", "keybindings", "language", "uiScale"]);
        // 7 est ramené à 1, déjà la valeur courante : rien d'autre n'a bougé.
        assert_eq!(settings, custom());

        let file = br#"{"shapez-rust-keybindings":
            {"redo": "KeyJ", "pipette": "Escape", "undo": 3, "fly": "KeyA"}}"#;
        let ignored = import(ConfigKind::Keybindings, &mut settings, file).unwrap();
        assert_eq!(ignored, ["fly", "pipette", "undo"]);
        let mut expected = custom();
        expected.keybindings.insert("redo".into(), "KeyJ".into());
        assert_eq!(settings, expected);
    }

    #[test]
    fn other_files_are_refused_without_any_change() {
        for kind in [ConfigKind::Settings, ConfigKind::Keybindings] {
            let mut settings = custom();
            let other = export(kind.other(), &Settings::default()).unwrap();
            assert_eq!(
                import(kind, &mut settings, &other),
                Err(ConfigError::WrongKind(kind.other()))
            );
            let not_an_object = format!("{{\"{}\": 3}}", kind.id());
            for bytes in [&b"pas du json"[..], b"[]", b"{}", not_an_object.as_bytes()] {
                assert_eq!(
                    import(kind, &mut settings, bytes),
                    Err(ConfigError::NotAConfigFile)
                );
            }
            assert_eq!(settings, custom());
        }
    }
}
