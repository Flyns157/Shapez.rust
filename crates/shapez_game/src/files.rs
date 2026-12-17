//! Lecture des fichiers d'assets.
//!
//! - [`read_asset`] lit ceux dont le jeu a besoin tout de suite, avant que l'`AssetServer`
//!   ne tourne : traductions et polices.
//! - Sur ordinateur, [`DiskThenEmbedded`] est le lecteur de l'`AssetServer` : un fichier
//!   présent dans `asset_dir()` passe avant la copie intégrée au binaire par le crate
//!   `shapez_assets`. L'exécutable se lance ainsi seul, sans dossier `assets/` à côté,
//!   tandis que `cargo run` voit tout de suite les assets réimportés, et que la musique
//!   (jamais intégrée) reste lue sur disque.
//! - Sur le web, il n'y a pas de système de fichiers : `preload` télécharge les fichiers de
//!   démarrage avec `fetch` avant de lancer Bevy, puis [`read_asset`] les sert depuis la
//!   mémoire.

use std::{io, path::Path};

/// Contenu d'un fichier d'assets (chemin complet, `asset_dir()` compris).
pub fn read_asset(path: &Path) -> io::Result<Vec<u8>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        match std::fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => path
                .strip_prefix(crate::asset_dir())
                .ok()
                .and_then(embedded)
                .map(<[u8]>::to_vec)
                .ok_or(e),
            result => result,
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::read(path)
    }
}

/// Copie intégrée au binaire de `path` (relatif à `assets/`).
#[cfg(not(target_arch = "wasm32"))]
pub fn embedded(path: &Path) -> Option<&'static [u8]> {
    shapez_assets::get(&embedded_key(path)?)
}

/// Vrai si `path` (relatif à `assets/`, fichier ou dossier) est intégré au binaire.
/// Toujours faux sur le web, où rien n'est intégré.
pub fn is_embedded(path: &Path) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return embedded_key(path).is_some_and(|key| shapez_assets::contains(&key));
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        false
    }
}

/// Clé de la table de `shapez_assets` : composants séparés par `/`, quel que soit le
/// système.
#[cfg(not(target_arch = "wasm32"))]
fn embedded_key(path: &Path) -> Option<String> {
    let mut key = String::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => {
                if !key.is_empty() {
                    key.push('/');
                }
                key.push_str(part.to_str()?);
            }
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    Some(key)
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::DiskThenEmbedded;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::Path;

    use bevy::asset::io::{
        AssetReader, AssetReaderError, AssetSource, ErasedAssetReader, PathStream, Reader,
        SliceReader,
    };

    /// Lecteur de l'`AssetServer` : le disque (`asset_dir()`), puis les assets intégrés.
    pub struct DiskThenEmbedded {
        disk: Box<dyn ErasedAssetReader>,
    }

    impl std::fmt::Debug for DiskThenEmbedded {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("DiskThenEmbedded").finish_non_exhaustive()
        }
    }

    impl DiskThenEmbedded {
        /// Lecteur des fichiers de `dir`, complétés par ceux du binaire.
        pub fn new(dir: &Path) -> Self {
            let disk = AssetSource::get_default_reader(dir.to_string_lossy().into_owned())();
            Self { disk }
        }
    }

    impl AssetReader for DiskThenEmbedded {
        async fn read<'a>(
            &'a self,
            path: &'a Path,
        ) -> Result<Box<dyn Reader + 'a>, AssetReaderError> {
            match self.disk.read(path).await {
                Err(AssetReaderError::NotFound(missing)) => match super::embedded(path) {
                    Some(bytes) => Ok(Box::new(SliceReader::new(bytes))),
                    None => Err(AssetReaderError::NotFound(missing)),
                },
                result => result,
            }
        }

        async fn read_meta<'a>(
            &'a self,
            path: &'a Path,
        ) -> Result<Box<dyn Reader + 'a>, AssetReaderError> {
            // Pas de `.meta` intégré (`AssetMetaCheck::Never`) : seul le disque en a.
            self.disk.read_meta(path).await
        }

        async fn read_directory<'a>(
            &'a self,
            path: &'a Path,
        ) -> Result<Box<PathStream>, AssetReaderError> {
            self.disk.read_directory(path).await
        }

        async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
            match self.disk.is_directory(path).await {
                Ok(true) => Ok(true),
                _ => Ok(super::embedded(path).is_none() && super::is_embedded(path)),
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::preload;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::{
        collections::HashMap,
        io,
        path::{Path, PathBuf},
        sync::{OnceLock, RwLock},
    };

    use bevy::log::warn;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    fn cache() -> &'static RwLock<HashMap<PathBuf, Vec<u8>>> {
        static CACHE: OnceLock<RwLock<HashMap<PathBuf, Vec<u8>>>> = OnceLock::new();
        CACHE.get_or_init(Default::default)
    }

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        cache()
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .cloned()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{} non préchargé", path.display()),
                )
            })
    }

    /// Télécharge `paths` (relatifs à la page), l'un après l'autre : il n'y en a que
    /// quatre au plus. Un fichier introuvable est simplement absent du cache : [`read`]
    /// renverra alors `NotFound`, comme sur disque.
    pub async fn preload(paths: Vec<PathBuf>) {
        for path in paths {
            match fetch(&path).await {
                Ok(bytes) => {
                    cache()
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(path, bytes);
                }
                Err(e) => warn!("{} : {e}", path.display()),
            }
        }
    }

    async fn fetch(path: &Path) -> Result<Vec<u8>, String> {
        let window = web_sys::window().ok_or("pas de fenêtre")?;
        let url = path.to_string_lossy().replace('\\', "/");
        let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&url))
            .await
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|e| format!("{e:?}"))?;
        if !response.ok() {
            return Err(format!("HTTP {}", response.status()));
        }
        let buffer = JsFuture::from(response.array_buffer().map_err(|e| format!("{e:?}"))?)
            .await
            .map_err(|e| format!("{e:?}"))?;
        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }
}
