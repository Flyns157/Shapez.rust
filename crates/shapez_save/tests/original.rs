//! Import et export des sauvegardes du jeu d'origine.
//!
//! `fixtures/original-1010.bin` a été écrit par le code du jeu d'origine
//! (`compressObject`, `compressX64` et la somme de contrôle de `ReadWriteProxy`) à partir
//! d'un état fait à la main : hub, convoyeurs chargés, tunnel, découpeur, stockage
//! rempli, émetteurs constants, levier enclenché, câble, bâtiments de mods, un
//! bâtiment qui en chevauche un autre, repères et formes épinglées.

use shapez_core::{Color, Item, ShapeDef, TilePos};
use shapez_save::{
    decode, encode,
    legacy::{
        ImportError, ImportWarning, SaveFormat, container, export_as, import_file, read_original,
        write_original,
    },
};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Layer},
    mode::GameMode,
    units::SECOND,
    upgrades::UpgradeKind,
};

const FIXTURE: &[u8] = include_bytes!("fixtures/original-1010.bin");

fn building(world: &SimWorld, x: i32, y: i32, layer: Layer) -> shapez_sim::building::Building {
    *world
        .buildings
        .building_at_layer(TilePos::new(x, y), layer)
        .unwrap_or_else(|| panic!("rien en ({x}, {y})"))
        .1
}

fn shape(world: &SimWorld, key: &str) -> shapez_core::ShapeId {
    world
        .registry
        .find(&ShapeDef::from_short_key(key).unwrap())
        .unwrap_or_else(|| panic!("{key} absente"))
}

#[test]
fn imports_an_original_savegame() {
    let (world, warnings) = read_original(FIXTURE).unwrap();
    assert_eq!(world.map.seed(), 1234);
    assert_eq!(world.time(), 754 * SECOND + SECOND / 2);

    // Bâtiments : 14 entités, dont 2 de mods et 1 qui chevauche un convoyeur.
    assert_eq!(world.buildings.len(), 12);
    assert_eq!(
        building(&world, 0, 0, Layer::Regular).kind,
        BuildingKind::Hub
    );
    assert_eq!(
        building(&world, 6, 0, Layer::Regular).kind,
        BuildingKind::Belt
    );
    assert_eq!(
        building(&world, 10, 3, Layer::Regular).kind,
        BuildingKind::UndergroundBelt
    );
    assert_eq!(
        building(&world, 11, 6, Layer::Regular).kind,
        BuildingKind::Cutter
    );
    let signal = building(&world, 4, 8, Layer::Wires);
    assert_eq!(signal.config, Some(Item::Shape(shape(&world, "RuRu----"))));
    assert_eq!(
        building(&world, 6, 8, Layer::Wires).config,
        Some(Item::Bool(true))
    );
    assert_eq!(
        building(&world, 5, 8, Layer::Regular).config,
        Some(Item::Bool(true))
    );
    assert_eq!(
        building(&world, 4, 9, Layer::Wires).kind,
        BuildingKind::Wire
    );
    let (storage_id, _) = world
        .buildings
        .building_at_layer(TilePos::new(1, 9), Layer::Regular)
        .unwrap();
    let storage = world.factory.storage(storage_id).unwrap();
    assert_eq!(
        (storage.item, storage.count),
        (Some(Item::Color(Color::Red)), 42)
    );

    // Progression.
    assert_eq!(world.hub.level, 7);
    assert_eq!(world.hub.stored(shape(&world, "CuCuCuCu")), 1500);
    assert_eq!(world.hub.stored(shape(&world, "----CuCu")), 30);
    assert_eq!(world.hub.upgrade_level(UpgradeKind::Belt), 2);
    assert_eq!(world.hub.upgrade_level(UpgradeKind::Painting), 3);
    assert!(
        world
            .hub
            .is_reward_unlocked(shapez_sim::hub_goals::Reward::CutterAndTrash)
    );

    // Un producteur de formes vient d'un bac à sable : la partie devient créative.
    assert_eq!(world.mode(), GameMode::Creative);

    // Repères (sans celui du hub) et formes épinglées.
    assert_eq!(world.marks.waypoints.len(), 1);
    let w = &world.marks.waypoints[0];
    assert_eq!(
        (w.label.as_str(), w.x, w.y, w.zoom),
        ("Usine à cercles", 10.0, -2.0, 0.5)
    );
    assert_eq!(world.marks.pinned.len(), 2);

    assert_eq!(
        warnings,
        vec![
            ImportWarning::Mods(vec!["Sandbox".to_owned()]),
            ImportWarning::UnsupportedBuildings(vec![("modded_building".to_owned(), 1),]),
            ImportWarning::Overlapping(1),
            ImportWarning::ItemsInTransit(3),
            ImportWarning::UnknownUpgrades(vec!["modded".to_owned()]),
            ImportWarning::UnknownShapes(1),
        ]
    );
}

#[test]
fn import_file_converts_originals_and_checks_native_files() {
    let imported = import_file(FIXTURE).unwrap();
    assert_eq!(imported.format, SaveFormat::Original);
    assert_eq!(imported.meta.level, 7);
    let (meta, world) = decode(&imported.bytes).unwrap();
    assert_eq!(meta, imported.meta);
    assert_eq!(world.buildings.len(), 12);

    // Un fichier natif est gardé tel quel.
    let native = import_file(&imported.bytes).unwrap();
    assert_eq!(native.format, SaveFormat::Native);
    assert_eq!(native.bytes, imported.bytes);
    assert!(native.warnings.is_empty());

    // Un fichier natif abîmé est refusé.
    let mut damaged = imported.bytes.clone();
    let last = damaged.len() - 10;
    damaged[last] ^= 0xff;
    assert!(matches!(import_file(&damaged), Err(ImportError::Native(_))));
}

#[test]
fn reports_errors_instead_of_crashing() {
    assert!(matches!(
        import_file(b"pas une sauvegarde"),
        Err(ImportError::Container(_))
    ));
    assert!(matches!(import_file(b""), Err(ImportError::Container(_))));
    // Fichier tronqué.
    assert!(matches!(
        import_file(&FIXTURE[..FIXTURE.len() / 2]),
        Err(ImportError::Container(_))
    ));
    // Chaque octet modifié est détecté (décompression ou somme de contrôle), ou donne
    // au pire une erreur : jamais de panique.
    for i in (1..FIXTURE.len()).step_by(3) {
        let mut damaged = FIXTURE.to_vec();
        damaged[i] = if damaged[i] == b'A' { b'z' } else { b'A' };
        assert!(import_file(&damaged).is_err(), "octet {i}");
    }

    let reencode = |value: serde_json::Value| import_file(&container::encode(&value));
    assert!(matches!(
        reencode(serde_json::json!({ "hello": 1 })),
        Err(ImportError::NotASavegame)
    ));
    assert!(matches!(
        reencode(serde_json::json!({ "version": 1010 })),
        Err(ImportError::EmptySavegame)
    ));
    assert!(matches!(
        reencode(serde_json::json!({ "version": 1005, "dump": {} })),
        Err(ImportError::TooOld { version: 1005 })
    ));
    assert!(matches!(
        reencode(serde_json::json!({ "version": 1011, "dump": {} })),
        Err(ImportError::TooNew { version: 1011 })
    ));
    let mut data = container::decode(FIXTURE).unwrap();
    data["dump"]["entities"][1]["components"]["StaticMapEntity"]["rotation"] =
        serde_json::json!(45);
    assert!(matches!(reencode(data), Err(ImportError::Invalid(_))));
}

#[test]
fn export_to_the_original_format_roundtrips() {
    let (world, _) = read_original(FIXTURE).unwrap();
    let bin = write_original(&world);
    let data = container::decode(&bin).unwrap();
    assert_eq!(data["version"], 1010);
    assert_eq!(data["dump"]["entities"].as_array().unwrap().len(), 12);
    assert_eq!(data["dump"]["beltPaths"], serde_json::json!([]));

    let (again, warnings) = read_original(&bin).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let sorted = |w: &SimWorld| {
        let mut b: Vec<_> = w.buildings.iter().map(|(_, b)| format!("{b:?}")).collect();
        b.sort();
        b
    };
    assert_eq!(sorted(&again), sorted(&world));
    assert_eq!(again.hub.level, world.hub.level);
    assert_eq!(again.marks, world.marks);
    assert_eq!(again.time(), world.time());

    // Depuis un fichier natif.
    let native = encode(&world, &shapez_save::SaveMeta::of(&world)).unwrap();
    assert_eq!(export_as(&native, SaveFormat::Native).unwrap(), native);
    let bin = export_as(&native, SaveFormat::Original).unwrap();
    assert_eq!(read_original(&bin).unwrap().0.buildings.len(), 12);
    assert!(export_as(b"abime", SaveFormat::Original).is_err());
}
