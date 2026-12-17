//! Intègre au binaire le contenu de `assets/` à la racine du workspace (rempli par
//! `cargo xtask import-assets`), sauf la musique : elle pèse environ 185 Mo et ses
//! droits ne sont pas vérifiés (voir `NOTICE`). Elle reste lue sur disque si elle est
//! présente à côté de l'exécutable.
//!
//! Le script génère `$OUT_DIR/embedded.rs`, une table triée de chemins (séparés par
//! `/`, relatifs à `assets/`) et de `include_bytes!`. Il est relancé dès qu'un fichier
//! de `assets/` change. `SHAPEZ_EMBED_ASSETS=0` désactive l'intégration (compilation
//! plus rapide quand on ne lance le jeu que par `cargo run`).

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

/// Dossiers et fichiers de `assets/` non intégrés (chemins relatifs, séparés par `/`).
const EXCLUDED: &[&str] = &["sounds/music", "README.md", "IMPORTED.txt"];

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../../assets");
    // `assets/` est versionné (avec son README) : il existe toujours, et cargo surveille
    // alors tous les fichiers qu'il contient.
    println!("cargo:rerun-if-changed={}", root.display());
    println!("cargo:rerun-if-env-changed=SHAPEZ_EMBED_ASSETS");

    let enabled = env::var_os("SHAPEZ_EMBED_ASSETS").is_none_or(|v| v != "0");
    let mut files = Vec::new();
    if enabled && root.is_dir() {
        collect(&root, "", &mut files);
    }
    files.sort();
    // Avertissement en release seulement (`dist` en hérite) : la CI compile et teste en
    // debug sans importer les assets.
    if enabled && files.is_empty() && env::var("PROFILE").as_deref() == Ok("release") {
        println!(
            "cargo:warning=aucun asset à intégrer dans {} : lancez `cargo xtask import-assets --fonts`, \
             sinon l'exécutable n'aura ni textures ni traductions hors du dépôt",
            root.display()
        );
    }

    let mut code = String::from(
        "/// Fichiers intégrés, triés par chemin.\npub static FILES: &[(&str, &[u8])] = &[\n",
    );
    for (rel, path) in &files {
        let path = path.to_str().expect("chemin d'asset non UTF-8");
        writeln!(code, "    ({rel:?}, include_bytes!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("embedded.rs");
    fs::write(out, code).expect("écriture de embedded.rs");
}

/// Ajoute à `files` les fichiers de `dir` (récursivement) : (chemin relatif, chemin absolu).
fn collect(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("lecture de {} : {e}", dir.display()))
        .map(|entry| entry.expect("entrée de dossier illisible"))
        .collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            println!(
                "cargo:warning=asset ignoré, nom non UTF-8 : {}",
                entry.path().display()
            );
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let rel = format!("{prefix}{name}");
        if EXCLUDED.contains(&rel.as_str()) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            collect(&path, &format!("{rel}/"), files);
        } else {
            let path = path.canonicalize().unwrap_or(path);
            files.push((rel, path));
        }
    }
}
