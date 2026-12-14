//! Convertit une sauvegarde en ligne de commande, comme le bouton IMPORTER :
//! `cargo run --release -p shapez_save --example convert -- partie.bin [sortie.shapezsave]`.
//! Avec `--bin`, convertit au contraire un `.shapezsave` en `.bin` du jeu d'origine.

use std::time::Instant;

use shapez_save::legacy::{SaveFormat, export_as, import_file};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let to_bin = args.iter().any(|a| a == "--bin");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--bin").collect();
    let Some(input) = files.first() else {
        eprintln!("usage : convert [--bin] <entrée> [sortie]");
        std::process::exit(2);
    };
    let bytes = std::fs::read(input).expect("lecture du fichier");
    let start = Instant::now();
    let out = if to_bin {
        export_as(&bytes, SaveFormat::Original).unwrap_or_else(|e| {
            eprintln!("échec : {e}");
            std::process::exit(1);
        })
    } else {
        match import_file(&bytes) {
            Ok(imported) => {
                println!(
                    "format : {:?}, niveau {}",
                    imported.format, imported.meta.level
                );
                for warning in &imported.warnings {
                    println!("avertissement : {warning:?}");
                }
                imported.bytes
            }
            Err(e) => {
                eprintln!("échec : {e}");
                std::process::exit(1);
            }
        }
    };
    println!("{} octets en {:?}", out.len(), start.elapsed());
    if let Some(output) = files.get(1) {
        std::fs::write(output, out).expect("écriture du fichier");
    }
}
