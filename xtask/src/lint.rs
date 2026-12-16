//! `cargo xtask lint` : les vérifications de la CI, en une commande.
//!
//! - `cargo fmt` (Rust) et `taplo fmt` (TOML) ;
//! - `yamllint` (traductions du portage, workflows) et `actionlint` (workflows) ;
//! - sauf avec `--fast` : `cargo clippy` et `cargo doc`, avertissements bloquants.
//!
//! Avec `--fix`, les deux formateurs réécrivent les fichiers au lieu de les vérifier.
//! `taplo`, `yamllint` et `actionlint` sont facultatifs en local : absents, l'étape est sautée avec
//! un avertissement (la CI, elle, les lance toujours).
//!
//! `cargo xtask install-hooks` branche les hooks de `.githooks/` : `lint --fast` avant
//! chaque commit, `lint` complet avant chaque push.

use std::{
    env, io,
    path::Path,
    process::{Command, Stdio},
};

/// Options de `cargo xtask lint`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Reformater au lieu de vérifier.
    pub fix: bool,
    /// Sauter clippy et rustdoc (les plus lents), pour le hook de pré-commit.
    pub fast: bool,
}

/// Lance toutes les vérifications, même après un échec, puis les résume.
pub fn run(workspace: &Path, options: Options) -> io::Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut failed = Vec::new();
    let mut skipped = Vec::new();

    let mut check = |name: &'static str, command: &mut Command| -> io::Result<()> {
        eprintln!("\n==> {name}");
        match command.current_dir(workspace).status() {
            Ok(status) if status.success() => {}
            Ok(_) => failed.push(name),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                eprintln!("    {name} non installé : étape sautée (voir CONTRIBUTING.md)");
                skipped.push(name);
            }
            Err(err) => return Err(err),
        }
        Ok(())
    };

    let mut fmt = Command::new(&cargo);
    fmt.args(["fmt", "--all"]);
    if !options.fix {
        fmt.arg("--check");
    }
    check("cargo fmt", &mut fmt)?;

    let mut taplo = Command::new("taplo");
    taplo.arg("fmt");
    if !options.fix {
        taplo.arg("--check");
    }
    // Sans `RUST_LOG`, taplo affiche chaque fichier trouvé.
    taplo.env("RUST_LOG", "warn");
    check("taplo (TOML)", &mut taplo)?;

    let mut yaml = Command::new("yamllint");
    yaml.args(["--strict", "."]);
    check("yamllint (YAML)", &mut yaml)?;

    check("actionlint (workflows)", &mut Command::new("actionlint"))?;

    if !options.fast {
        let mut clippy = Command::new(&cargo);
        clippy.args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ]);
        check("cargo clippy", &mut clippy)?;

        let mut doc = Command::new(&cargo);
        doc.args(["doc", "--workspace", "--no-deps"])
            .env("RUSTDOCFLAGS", "-D warnings")
            .stdout(Stdio::null());
        check("cargo doc", &mut doc)?;
    }

    eprintln!();
    if !skipped.is_empty() {
        eprintln!("sautés : {}", skipped.join(", "));
    }
    if failed.is_empty() {
        eprintln!("lint : tout est propre");
        Ok(())
    } else {
        let hint = if options.fix {
            ""
        } else {
            " (`cargo xtask lint --fix` corrige le formatage)"
        };
        Err(io::Error::other(format!(
            "échec de : {}{hint}",
            failed.join(", ")
        )))
    }
}

/// Fait pointer `core.hooksPath` vers `.githooks/` dans le clone courant.
pub fn install_hooks(workspace: &Path) -> io::Result<()> {
    let status = Command::new("git")
        .current_dir(workspace)
        .args(["config", "core.hooksPath", ".githooks"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!("échec de git config ({status})")));
    }
    eprintln!(
        "hooks installés : `cargo xtask lint --fast` avant chaque commit, \
         `cargo xtask lint` avant chaque push (contourner : --no-verify)"
    );
    Ok(())
}
