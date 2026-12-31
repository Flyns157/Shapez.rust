//! Collection de plans nommés et étiquetés, dans un seul fichier JSON à côté des
//! sauvegardes, que toutes les parties partagent.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::SavedBlueprint;
use crate::disk;

/// Nom du fichier dans le dossier des sauvegardes ; il n'a pas leur extension et n'apparaît
/// donc pas dans leur liste.
pub const FILE_NAME: &str = "blueprints.json";
/// Version du fichier, à augmenter si une ancienne version du jeu ne peut plus le lire.
const FILE_VERSION: u32 = 1;
/// Longueur maximale d'un nom, en caractères.
pub const MAX_NAME: usize = 40;
/// Longueur maximale d'un tag, en caractères.
pub const MAX_TAG: usize = 20;
/// Nombre maximal de tags d'un plan.
pub const MAX_TAGS: usize = 8;
/// Nombre d'emplacements de la barre des plans épinglés.
pub const MAX_PINS: u8 = 9;

/// Un plan de la collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Identifiant, unique dans la collection. Tant que le jeu tourne, aucun autre
    /// plan ne le reprend.
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Date d'ajout, en secondes Unix.
    #[serde(default)]
    pub created_at: u64,
    /// Emplacement du plan dans la barre des plans épinglés, de 0 à [`MAX_PINS`] exclu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<u8>,
    pub blueprint: SavedBlueprint,
}

/// Contenu du fichier.
#[derive(Debug, Serialize, Deserialize)]
struct LibraryFile {
    version: u32,
    /// Lus un par un : un plan illisible ne fait pas perdre les autres.
    entries: Vec<serde_json::Value>,
}

/// Ordre d'affichage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortBy {
    /// Du plus récent au plus ancien.
    #[default]
    Newest,
    Name,
    /// Du plus grand nombre de bâtiments au plus petit.
    Size,
}

/// Ce que l'on cherche dans la collection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// Mots à trouver, tous, dans le nom ou les tags.
    pub text: String,
    /// Tags que le plan doit tous avoir.
    pub tags: Vec<String>,
    pub sort: SortBy,
}

/// Collection de plans et son fichier. Chaque changement est écrit aussitôt ; s'il ne peut
/// pas l'être, il est abandonné et l'erreur rendue.
#[derive(Debug, Clone, Default)]
pub struct BlueprintLibrary {
    entries: Vec<Entry>,
    /// `None` : la collection ne vit qu'en mémoire.
    path: Option<PathBuf>,
    /// Dernier identifiant donné : celui d'un plan supprimé n'est pas repris.
    last_id: u64,
}

/// Texte à comparer sans tenir compte des majuscules, des accents courants ni de la forme de
/// l'apostrophe.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            '’' => '\'',
            _ => c,
        })
        .collect()
}

/// Deux écritures du même tag (`Vert` et `vert`).
pub fn same_tag(a: &str, b: &str) -> bool {
    fold(a) == fold(b)
}

/// Espaces superflus retirés, et `max` caractères au plus.
fn tidy(text: &str, max: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = words.chars().take(max).collect();
    cut.trim_end().to_owned()
}

/// Nom prêt à être enregistré ; `None` s'il est vide.
pub fn clean_name(name: &str) -> Option<String> {
    Some(tidy(name, MAX_NAME)).filter(|name| !name.is_empty())
}

/// Tags d'une saisie séparée par des virgules, sans vide ni doublon.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split([',', ';', '\n']) {
        let tag = tidy(tag.trim_start_matches([' ', '#']), MAX_TAG);
        if !tag.is_empty() && !tags.iter().any(|t| same_tag(t, &tag)) {
            tags.push(tag);
        }
    }
    tags.truncate(MAX_TAGS);
    tags
}

impl BlueprintLibrary {
    /// Lit la collection de `path`. Un fichier absent donne une collection vide. Si le
    /// fichier est illisible, en tout ou en partie, il est d'abord copié à côté
    /// (`blueprints.json.bak`) ; si cette copie échoue, la collection reste en mémoire pour ne
    /// pas l'écraser. Renvoie aussi un message d'erreur, s'il y a lieu.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let empty = |path: Option<&Path>| Self {
            path: path.map(Path::to_owned),
            ..Self::default()
        };
        if !disk::exists(path) {
            return (empty(Some(path)), None);
        }
        let bytes = match disk::read(path) {
            Ok(bytes) => bytes,
            Err(e) => return (empty(None), Some(e.to_string())),
        };
        let (mut library, problem) = match Self::decode(&bytes) {
            Ok((entries, 0)) => (
                Self {
                    entries,
                    ..Self::default()
                },
                None,
            ),
            Ok((entries, lost)) => (
                Self {
                    entries,
                    ..Self::default()
                },
                Some(format!("{lost} plan(s) illisible(s)")),
            ),
            Err(e) => (empty(None), Some(e)),
        };
        if problem.is_none() || disk::write_atomic(&backup_path(path), &bytes).is_ok() {
            library.path = Some(path.to_owned());
        }
        (library, problem)
    }

    /// Plans lisibles d'un fichier, et nombre de ceux qui ne le sont pas.
    fn decode(bytes: &[u8]) -> Result<(Vec<Entry>, usize), String> {
        let file: LibraryFile = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if file.version > FILE_VERSION {
            return Err(format!("format {} plus récent que ce jeu", file.version));
        }
        let total = file.entries.len();
        let mut entries: Vec<Entry> = Vec::with_capacity(total);
        for value in file.entries {
            if let Ok(mut entry) = serde_json::from_value::<Entry>(value)
                && entries.iter().all(|e| e.id != entry.id)
            {
                // Un seul plan par emplacement.
                entry.pin = entry
                    .pin
                    .filter(|&pin| pin < MAX_PINS && entries.iter().all(|e| e.pin != Some(pin)));
                entries.push(entry);
            }
        }
        let lost = total - entries.len();
        Ok((entries, lost))
    }

    fn write(&self, entries: &[Entry]) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let entries = entries
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<_, _>>()?;
        let file = LibraryFile {
            version: FILE_VERSION,
            entries,
        };
        disk::write_atomic(path, &serde_json::to_vec(&file)?)
    }

    /// Applique `change` à une copie, l'écrit, puis la garde.
    fn change<T>(&mut self, change: impl FnOnce(&mut Vec<Entry>) -> T) -> io::Result<T> {
        let mut entries = self.entries.clone();
        let result = change(&mut entries);
        self.write(&entries)?;
        self.entries = entries;
        Ok(result)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Ajoute un plan et renvoie son identifiant.
    pub fn add(
        &mut self,
        name: String,
        tags: Vec<String>,
        blueprint: SavedBlueprint,
    ) -> io::Result<u64> {
        let created_at = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let highest = self.entries.iter().map(|e| e.id).max().unwrap_or(0);
        self.last_id = self.last_id.max(highest) + 1;
        let id = self.last_id;
        self.change(|entries| {
            entries.push(Entry {
                id,
                name,
                tags,
                created_at,
                pin: None,
                blueprint,
            });
            id
        })
    }

    /// Change le nom et les tags d'un plan ; sans effet s'il n'existe plus.
    pub fn edit(&mut self, id: u64, name: String, tags: Vec<String>) -> io::Result<()> {
        self.change(|entries| {
            if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
                entry.name = name;
                entry.tags = tags;
            }
        })
    }

    pub fn remove(&mut self, id: u64) -> io::Result<()> {
        self.change(|entries| entries.retain(|e| e.id != id))
    }

    /// Épingle un plan au premier emplacement libre, et renvoie celui-ci. `None` si tous
    /// sont pris ou si le plan n'existe plus. Un plan déjà épinglé garde sa place : ses
    /// voisins ne bougent pas non plus quand on en retire un.
    pub fn pin(&mut self, id: u64) -> io::Result<Option<u8>> {
        let Some(entry) = self.get(id) else {
            return Ok(None);
        };
        if entry.pin.is_some() {
            return Ok(entry.pin);
        }
        let free = (0..MAX_PINS).find(|&pin| self.pinned(pin).is_none());
        if free.is_some() {
            self.set_pin(id, free)?;
        }
        Ok(free)
    }

    /// Retire un plan de la barre ; sans effet s'il n'y est pas.
    pub fn unpin(&mut self, id: u64) -> io::Result<()> {
        self.set_pin(id, None)
    }

    fn set_pin(&mut self, id: u64, pin: Option<u8>) -> io::Result<()> {
        self.change(|entries| {
            if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
                entry.pin = pin;
            }
        })
    }

    /// Plan épinglé à un emplacement.
    pub fn pinned(&self, pin: u8) -> Option<&Entry> {
        self.entries.iter().find(|e| e.pin == Some(pin))
    }

    /// Tags de la collection, par ordre alphabétique, avec leur nombre de plans. Un tag
    /// écrit de plusieurs façons garde la première.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut tags: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for tag in self.entries.iter().flat_map(|e| &e.tags) {
            tags.entry(fold(tag)).or_insert_with(|| (tag.clone(), 0)).1 += 1;
        }
        tags.into_values().collect()
    }

    /// Plans qui répondent à `filter`, dans l'ordre demandé.
    pub fn search(&self, filter: &Filter) -> Vec<&Entry> {
        let text = fold(&filter.text);
        let words: Vec<&str> = text
            .split_whitespace()
            .map(|word| word.trim_start_matches('#'))
            .collect();
        let mut found: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                let texts: Vec<String> = std::iter::once(&entry.name)
                    .chain(&entry.tags)
                    .map(|text| fold(text))
                    .collect();
                words.iter().all(|w| texts.iter().any(|t| t.contains(w)))
                    && filter
                        .tags
                        .iter()
                        .all(|tag| entry.tags.iter().any(|t| same_tag(t, tag)))
            })
            .collect();
        // À égalité, le plus récent d'abord : les identifiants croissent.
        found.sort_by_key(|e| std::cmp::Reverse(e.id));
        match filter.sort {
            SortBy::Newest => {}
            SortBy::Name => found.sort_by_cached_key(|e| fold(&e.name)),
            SortBy::Size => {
                found.sort_by_key(|e| std::cmp::Reverse(e.blueprint.buildings().len()));
            }
        }
        found
    }
}

/// Copie d'un fichier illisible.
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    name.into()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use shapez_core::{Rotation, TilePos};

    use super::{super::SavedBuilding, *};

    fn row(count: i32) -> SavedBlueprint {
        let belts = (0..count)
            .map(|x| {
                SavedBuilding::from_code(1, TilePos::new(x, 0), Rotation::R0, Rotation::R0, None)
                    .unwrap()
            })
            .collect();
        SavedBlueprint::new(belts).unwrap()
    }

    fn temp_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shapez-library-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join(FILE_NAME)
    }

    fn names(library: &BlueprintLibrary, filter: &Filter) -> Vec<String> {
        let found = library.search(filter);
        found.into_iter().map(|e| e.name.clone()).collect()
    }

    fn library() -> BlueprintLibrary {
        let mut library = BlueprintLibrary::default();
        for (name, tags, count) in [
            ("Mélangeur vert", "couleur, compact", 3),
            ("Équilibreur 4-4", "Compact", 9),
            ("Tapis", "", 1),
        ] {
            library
                .add(name.to_owned(), parse_tags(tags), row(count))
                .unwrap();
        }
        library
    }

    /// Les aperçus sont gardés par identifiant : un nouveau plan ne doit pas hériter de
    /// celui du plan supprimé juste avant.
    #[test]
    fn the_id_of_a_removed_blueprint_is_not_reused() {
        let mut library = BlueprintLibrary::default();
        let first = library.add("A".into(), vec![], row(1)).unwrap();
        library.remove(first).unwrap();
        assert_ne!(library.add("B".into(), vec![], row(1)).unwrap(), first);
    }

    #[test]
    fn changes_are_kept_on_disk() {
        let path = temp_file("disk");
        let (mut library, problem) = BlueprintLibrary::load(&path);
        assert_eq!(problem, None);
        let a = library.add("A".into(), vec!["x".into()], row(2)).unwrap();
        let b = library.add("B".into(), vec![], row(3)).unwrap();
        library.edit(a, "A2".into(), vec!["y".into()]).unwrap();
        library.remove(b).unwrap();
        let (again, problem) = BlueprintLibrary::load(&path);
        assert_eq!(problem, None);
        assert_eq!(again.entries(), library.entries());
        assert_eq!(again.get(a).unwrap().name, "A2");
        assert_eq!(again.get(a).unwrap().blueprint, row(2));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_damaged_file_is_copied_and_its_good_entries_kept() {
        let path = temp_file("damaged");
        let (mut library, _) = BlueprintLibrary::load(&path);
        library.add("Bon".into(), vec![], row(1)).unwrap();
        let good = fs::read_to_string(&path).unwrap();
        let mixed = good.replacen("\"entries\":[", "\"entries\":[{\"id\":7},", 1);
        for (text, kept) in [
            (mixed.as_str(), 1),
            ("{", 0),
            (r#"{"version":99,"entries":[]}"#, 0),
        ] {
            fs::write(&path, text).unwrap();
            let (mut library, problem) = BlueprintLibrary::load(&path);
            assert!(problem.is_some(), "{text}");
            assert_eq!(library.entries().len(), kept);
            library.add("Autre".into(), vec![], row(1)).unwrap();
            assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), text);
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_change_that_cannot_be_written_is_dropped() {
        let path = temp_file("readonly");
        // Un fichier à la place du dossier : l'écriture échoue.
        fs::write(path.parent().unwrap(), "x").unwrap();
        let mut library = BlueprintLibrary {
            path: Some(path.clone()),
            ..Default::default()
        };
        assert!(library.add("A".into(), vec![], row(1)).is_err());
        assert!(library.entries().is_empty());
        fs::remove_file(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn pins_keep_their_place_and_are_saved() {
        let path = temp_file("pins");
        let (mut library, _) = BlueprintLibrary::load(&path);
        let ids: Vec<u64> = (0..=MAX_PINS)
            .map(|i| library.add(i.to_string(), vec![], row(1)).unwrap())
            .collect();
        for (&id, pin) in ids.iter().zip(0..MAX_PINS) {
            assert_eq!(library.pin(id).unwrap(), Some(pin));
        }
        assert_eq!(library.pin(ids[3]).unwrap(), Some(3));
        let extra = ids[usize::from(MAX_PINS)];
        assert_eq!(library.pin(extra).unwrap(), None);
        // La place libérée sert au suivant, les autres ne bougent pas.
        library.unpin(ids[1]).unwrap();
        library.remove(ids[4]).unwrap();
        assert_eq!(library.pin(extra).unwrap(), Some(1));
        let (again, problem) = BlueprintLibrary::load(&path);
        assert_eq!(problem, None);
        assert_eq!(again.pinned(0).unwrap().id, ids[0]);
        assert_eq!(again.pinned(1).unwrap().id, extra);
        assert!(again.pinned(4).is_none());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_wrong_or_shared_pin_is_dropped_but_not_its_blueprint() {
        let mut library = library();
        let ids: Vec<u64> = library.entries().iter().map(|e| e.id).collect();
        for (entry, pin) in library.entries.iter_mut().zip([2, 2, MAX_PINS]) {
            entry.pin = Some(pin);
        }
        let path = temp_file("wrong_pins");
        library.path = Some(path.clone());
        library.write(&library.entries).unwrap();
        let (again, problem) = BlueprintLibrary::load(&path);
        assert_eq!(problem, None);
        let pins: Vec<_> = again.entries().iter().map(|e| (e.id, e.pin)).collect();
        assert_eq!(pins, [(ids[0], Some(2)), (ids[1], None), (ids[2], None)]);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let library = library();
        let find = |text: &str| {
            names(
                &library,
                &Filter {
                    text: text.into(),
                    ..Filter::default()
                },
            )
        };
        assert_eq!(find("").len(), 3);
        assert_eq!(find("MELANGEUR"), ["Mélangeur vert"]);
        assert_eq!(find("equi 4-4"), ["Équilibreur 4-4"]);
        // Un mot dans le nom, l'autre dans un tag.
        assert_eq!(find("vert #coul"), ["Mélangeur vert"]);
        assert!(find("vert tapis").is_empty());
    }

    #[test]
    fn tags_combine_and_order_changes() {
        let library = library();
        assert_eq!(
            library.tags(),
            [("compact".to_owned(), 2), ("couleur".to_owned(), 1)]
        );
        let mut filter = Filter {
            tags: vec!["compact".into()],
            ..Filter::default()
        };
        assert_eq!(
            names(&library, &filter),
            ["Équilibreur 4-4", "Mélangeur vert"]
        );
        filter.tags.push("couleur".into());
        assert_eq!(names(&library, &filter), ["Mélangeur vert"]);
        filter.tags.clear();
        filter.sort = SortBy::Name;
        assert_eq!(
            names(&library, &filter),
            ["Équilibreur 4-4", "Mélangeur vert", "Tapis"]
        );
        filter.sort = SortBy::Size;
        assert_eq!(
            names(&library, &filter),
            ["Équilibreur 4-4", "Mélangeur vert", "Tapis"]
        );
        filter.sort = SortBy::Newest;
        assert_eq!(names(&library, &filter)[0], "Tapis");
    }

    #[test]
    fn names_and_tags_are_tidied() {
        assert_eq!(clean_name("  a \n b "), Some("a b".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"é".repeat(99)).unwrap().chars().count(), 40);
        assert_eq!(
            parse_tags(" #vert, Vert,, deux  mots ;x"),
            ["vert", "deux mots", "x"]
        );
        assert_eq!(parse_tags("1,2,3,4,5,6,7,8,9").len(), MAX_TAGS);
    }
}
