//! Import et export des sauvegardes par le sélecteur de fichiers du système (`rfd`) :
//! IMPORTER accepte un `.shapezsave` du portage (vérifié puis copié) ou un `.bin` du jeu
//! d'origine (converti), EXPORTER écrit l'un ou l'autre format.
//!
//! Le dialogue et la conversion tournent sur l'`IoTaskPool` pour ne pas figer le jeu ;
//! le résultat est déposé dans [`FileTask`] et relevé par le menu principal.

use std::sync::{Arc, Mutex};

use bevy::{
    prelude::*,
    tasks::{ConditionalSend, IoTaskPool},
};
use shapez_save::{
    SaveError,
    legacy::{self, ContainerError, ImportError, ImportWarning, Imported, SaveFormat},
    storage::{EXTENSION, SaveDir},
};

use crate::i18n::{t, tf};

/// Longueur maximale d'un nom de sauvegarde (voir `main_menu::valid_name`).
const MAX_NAME_LEN: usize = 20;

/// Résultat d'un dialogue de fichiers.
#[derive(Debug)]
pub enum FileOutcome {
    /// Le joueur a fermé le dialogue sans choisir de fichier.
    Cancelled,
    Imported {
        /// Nom du fichier choisi, pour nommer la sauvegarde.
        file_name: String,
        result: Result<Imported, ImportError>,
    },
    /// Fichier écrit (chemin ou nom affichable), ou message d'erreur.
    Exported(Result<String, String>),
    /// Comme `Exported`, pour l'image d'une forme (page « Formes »).
    ShapeExported(Result<String, String>),
}

/// Dialogue de fichiers en cours : un seul à la fois par type de résultat.
#[derive(Resource, Debug)]
pub struct FileTask<T: Send + 'static = FileOutcome> {
    slot: Option<Arc<Mutex<Option<T>>>>,
}

impl<T: Send + 'static> Default for FileTask<T> {
    fn default() -> Self {
        Self { slot: None }
    }
}

impl<T: Send + 'static> FileTask<T> {
    pub fn is_busy(&self) -> bool {
        self.slot.is_some()
    }

    pub(crate) fn spawn(
        &mut self,
        future: impl Future<Output = T> + ConditionalSend + 'static,
    ) -> Option<()> {
        if self.is_busy() {
            return None;
        }
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        IoTaskPool::get()
            .spawn(async move {
                let outcome = future.await;
                if let Ok(mut out) = out.lock() {
                    *out = Some(outcome);
                }
            })
            .detach();
        self.slot = Some(slot);
        Some(())
    }

    /// Résultat du dialogue, une fois terminé.
    pub fn poll(&mut self) -> Option<T> {
        let outcome = self.slot.as_ref()?.lock().ok()?.take()?;
        self.slot = None;
        Some(outcome)
    }
}

/// Ouvre le sélecteur de fichiers pour importer une sauvegarde.
pub fn start_import(task: &mut FileTask) {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title(t("mainMenu.importSavegame"))
        .add_filter(
            t("port.mainMenu.saveFilter"),
            &[EXTENSION, legacy::EXTENSION],
        );
    task.spawn(async move {
        let Some(file) = dialog.pick_file().await else {
            return FileOutcome::Cancelled;
        };
        let file_name = file.file_name();
        let bytes = file.read().await;
        FileOutcome::Imported {
            file_name,
            result: legacy::import_file(&bytes),
        }
    });
}

/// Extension d'un format.
pub fn extension(format: SaveFormat) -> &'static str {
    match format {
        SaveFormat::Native => EXTENSION,
        SaveFormat::Original => legacy::EXTENSION,
    }
}

/// Ouvre le dialogue d'enregistrement pour exporter `native` (contenu d'une sauvegarde
/// du portage) dans `format`.
pub fn start_export(task: &mut FileTask, name: &str, native: Vec<u8>, format: SaveFormat) {
    let ext = extension(format);
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(t("port.mainMenu.exportTitle"))
        .set_file_name(format!("{name}.{ext}"))
        .add_filter(t("port.mainMenu.saveFilter"), &[ext]);
    if let Some(dir) = export_dir() {
        dialog = dialog.set_directory(dir);
    }
    task.spawn(async move {
        // Conversion d'abord : un fichier abîmé ne laisse pas de fichier vide derrière.
        let bytes = match legacy::export_as(&native, format) {
            Ok(bytes) => bytes,
            Err(e) => return FileOutcome::Exported(Err(e.to_string())),
        };
        let Some(file) = dialog.save_file().await else {
            return FileOutcome::Cancelled;
        };
        match file.write(&bytes).await {
            Ok(()) => FileOutcome::Exported(Ok(shown_path(&file))),
            Err(e) => FileOutcome::Exported(Err(e.to_string())),
        }
    });
}

/// Ouvre le dialogue d'enregistrement pour l'image PNG d'une forme, `shape.png` comme
/// dans `shapez.io-viewer`. Une image ratée est annoncée sans ouvrir de dialogue.
pub fn start_shape_export(task: &mut FileTask, png: Result<Vec<u8>, String>) {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(t("port.viewer.exportTitle"))
        .set_file_name("shape.png")
        .add_filter("PNG", &["png"]);
    if let Some(dir) = export_dir() {
        dialog = dialog.set_directory(dir);
    }
    task.spawn(async move {
        let png = match png {
            Ok(png) => png,
            Err(e) => return FileOutcome::ShapeExported(Err(e)),
        };
        let Some(file) = dialog.save_file().await else {
            return FileOutcome::Cancelled;
        };
        let written = file.write(&png).await;
        FileOutcome::ShapeExported(match written {
            Ok(()) => Ok(shown_path(&file)),
            Err(e) => Err(e.to_string()),
        })
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn shown_path(file: &rfd::FileHandle) -> String {
    file.path().display().to_string()
}

#[cfg(target_arch = "wasm32")]
pub(super) fn shown_path(file: &rfd::FileHandle) -> String {
    file.file_name()
}

/// Dossier proposé à l'export : Téléchargements, sinon le dossier personnel.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_dir() -> Option<std::path::PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().to_path_buf(), std::path::PathBuf::from),
    )
}

#[cfg(target_arch = "wasm32")]
pub(super) fn export_dir() -> Option<std::path::PathBuf> {
    None
}

/// Nom de la sauvegarde importée : le nom du fichier, réduit aux caractères permis et à
/// 20 caractères, rendu unique par un numéro (« usine », « usine 2 »…).
pub fn import_name(dir: &SaveDir, file_name: &str) -> String {
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    let cleaned: String = stem
        .chars()
        .map(|c| if c == '.' { ' ' } else { c })
        .filter(|&c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
        .collect();
    let base: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME_LEN)
        .collect();
    let base = base.trim().to_owned();
    if base.is_empty() {
        return dir.fresh_name();
    }
    let taken = |name: &str| dir.list().iter().any(|e| e.name == name);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let keep = MAX_NAME_LEN - suffix.len();
            let head: String = base.chars().take(keep).collect();
            format!("{}{suffix}", head.trim_end())
        })
        .find(|name| !taken(name))
        .expect("un nom libre finit par exister")
}

fn container_detail(e: &ContainerError) -> String {
    match e {
        ContainerError::NotCompressed => "not compressed".to_owned(),
        ContainerError::Decompression => "decompression failed".to_owned(),
        ContainerError::TooSmall => "payload too small".to_owned(),
        ContainerError::Checksum => "checksum mismatch".to_owned(),
        ContainerError::Json(e) => format!("invalid JSON: {e}"),
        ContainerError::BadIndex => "invalid key table".to_owned(),
    }
}

/// Explication d'un échec d'import, dans la langue du jeu.
pub fn describe_error(e: &ImportError) -> String {
    match e {
        ImportError::Container(ContainerError::NotCompressed)
        | ImportError::Native(SaveError::NotASave)
        | ImportError::NotASavegame => t("port.mainMenu.importNotASave"),
        ImportError::Container(e) => tf(
            "port.mainMenu.importDamaged",
            &[("detail", &container_detail(e))],
        ),
        ImportError::Native(e) => e.to_string(),
        ImportError::EmptySavegame => t("port.mainMenu.importEmpty"),
        ImportError::TooOld { version } => tf(
            "port.mainMenu.importTooOld",
            &[("version", &version.to_string())],
        ),
        ImportError::TooNew { version } => tf(
            "port.mainMenu.importTooNew",
            &[("version", &version.to_string())],
        ),
        ImportError::Invalid(detail) => tf("port.mainMenu.importInvalid", &[("detail", detail)]),
    }
}

/// Une ligne par avertissement.
pub fn describe_warning(w: &ImportWarning) -> String {
    let count = |key: &str, n: usize| tf(key, &[("count", &n.to_string())]);
    match w {
        ImportWarning::Mods(names) => tf("port.mainMenu.warnMods", &[("list", &names.join(", "))]),
        ImportWarning::UnsupportedBuildings(codes) => {
            let list: Vec<String> = codes.iter().map(|(c, n)| format!("{c} x{n}")).collect();
            tf("port.mainMenu.warnBuildings", &[("list", &list.join(", "))])
        }
        ImportWarning::Overlapping(n) => count("port.mainMenu.warnOverlapping", *n),
        ImportWarning::ItemsInTransit(n) => count("port.mainMenu.warnItems", *n),
        ImportWarning::UnknownShapes(n) => count("port.mainMenu.warnShapes", *n),
        ImportWarning::UnknownUpgrades(ids) => {
            tf("port.mainMenu.warnUpgrades", &[("list", &ids.join(", "))])
        }
        ImportWarning::HubAdded => t("port.mainMenu.warnHub"),
    }
}

/// Titre et texte du dialogue qui conclut un import.
pub fn import_report(
    dir: Option<&SaveDir>,
    file_name: &str,
    result: Result<Imported, ImportError>,
) -> (String, String) {
    let failure = |detail: String| {
        (
            t("dialogs.importSavegameError.title"),
            format!("{}\n\n{detail}", t("dialogs.importSavegameError.text")),
        )
    };
    let imported = match result {
        Ok(imported) => imported,
        Err(e) => return failure(describe_error(&e)),
    };
    let Some(dir) = dir else {
        return failure(t("port.menu.noSaveFolder"));
    };
    let name = import_name(dir, file_name);
    if let Err(e) = dir.write(&name, &imported.bytes) {
        return failure(e.to_string());
    }
    let mut body = format!(
        "{}\n\n{}",
        t("dialogs.importSavegameSuccess.text"),
        tf(
            "port.mainMenu.importedAs",
            &[("name", &name), ("level", &imported.meta.level.to_string()),],
        )
    );
    if imported.format == SaveFormat::Original {
        body.push_str("\n\n");
        body.push_str(&t("port.mainMenu.importConverted"));
    }
    if !imported.warnings.is_empty() {
        body.push_str("\n\n");
        body.push_str(&t("port.mainMenu.importWarnings"));
        for w in &imported.warnings {
            body.push_str("\n- ");
            body.push_str(&describe_warning(w));
        }
    }
    (t("dialogs.importSavegameSuccess.title"), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> SaveDir {
        let dir = std::env::temp_dir().join(format!("shapez-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        SaveDir::new(dir)
    }

    #[test]
    fn import_names_are_valid_and_unique() {
        let dir = temp_dir("names");
        assert_eq!(
            import_name(&dir, "kipyminyman TMAM.bin"),
            "kipyminyman TMAM"
        );
        assert_eq!(import_name(&dir, "savegame-6d1f.bin"), "savegame-6d1f");
        assert_eq!(
            import_name(&dir, "une très longue sauvegarde.shapezsave"),
            "une trs longue sauve"
        );
        assert_eq!(import_name(&dir, "éé.bin"), "partie-1");
        assert_eq!(import_name(&dir, "a.b.c.bin"), "a b c");
        dir.write("usine", b"x").unwrap();
        assert_eq!(import_name(&dir, "usine.bin"), "usine 2");
        dir.write("usine 2", b"x").unwrap();
        assert_eq!(import_name(&dir, "usine.bin"), "usine 3");
        dir.write("abcdefghijklmnopqrst", b"x").unwrap();
        assert_eq!(
            import_name(&dir, "abcdefghijklmnopqrstuvwxyz.bin"),
            "abcdefghijklmnopqr 2"
        );
        let _ = std::fs::remove_dir_all(dir.root());
    }

    #[test]
    fn reports_import_errors_and_warnings() {
        crate::i18n::tests::use_test_translations();
        let dir = temp_dir("report");
        let (title, body) = import_report(
            Some(&dir),
            "x.bin",
            legacy::import_file(b"pas une sauvegarde"),
        );
        assert_eq!(title, t("dialogs.importSavegameError.title"));
        assert!(body.contains(&t("port.mainMenu.importNotASave")), "{body}");
        assert!(dir.list().is_empty());
        let _ = std::fs::remove_dir_all(dir.root());
    }
}
