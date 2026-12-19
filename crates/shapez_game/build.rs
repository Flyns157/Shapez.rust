//! Script de compilation du binaire :
//!
//! - icône de l'exécutable Windows : le logo de `branding/` est intégré au `.exe` comme
//!   ressource, pour l'Explorateur et la barre des tâches. Il faut pour cela `rc.exe`
//!   (MSVC) ou `windres` (MinGW, fourni avec `gcc-mingw-w64`). S'ils manquent, la
//!   compilation continue sans icône plutôt que d'échouer ;
//! - commit compilé, exposé dans `SHAPEZ_BUILD_COMMIT` (le `G_BUILD_COMMIT_HASH` du JS,
//!   affiché sous le compteur d'images par seconde). Une variable d'environnement du même
//!   nom le remplace (archive sans `.git`) ; sans l'un ni l'autre, il vaut `unknown`.

use std::process::Command;

fn main() {
    embed_commit();
    embed_icon();
}

fn embed_icon() {
    const ICON: &str = "../../branding/logo.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(ICON);
    if let Err(error) = resource.compile() {
        println!("cargo:warning=icône de l'exécutable non intégrée ({error})");
    }
}

fn embed_commit() {
    println!("cargo:rerun-if-env-changed=SHAPEZ_BUILD_COMMIT");
    let commit = std::env::var("SHAPEZ_BUILD_COMMIT")
        .ok()
        .filter(|c| !c.trim().is_empty())
        .or_else(|| {
            watch_git_head();
            git(&["rev-parse", "--short=8", "HEAD"])
        })
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=SHAPEZ_BUILD_COMMIT={}", commit.trim());
}

/// Recompile quand le commit change : `HEAD`, la branche qu'il désigne et les
/// références empaquetées.
fn watch_git_head() {
    let Some(head) = git(&["rev-parse", "--path-format=absolute", "--git-path", "HEAD"]) else {
        return;
    };
    println!("cargo:rerun-if-changed={head}");
    if let Some(packed) = git(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "packed-refs",
    ]) {
        println!("cargo:rerun-if-changed={packed}");
    }
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", &branch])
    {
        println!("cargo:rerun-if-changed={path}");
    }
}

/// Sortie de `git <args>`, sans espaces autour ; `None` si git manque ou échoue.
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}
