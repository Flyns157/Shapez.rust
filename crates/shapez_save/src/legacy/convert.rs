//! Conversion entre l'état d'une partie du jeu d'origine (`SavegameData`, versions 1006 à
//! 1010) et [`SimWorld`].
//!
//! Ce qui est repris : graine, durée de jeu, bâtiments (avec le signal des émetteurs
//! constants, l'état des leviers et le contenu des stockages), niveau, améliorations,
//! stock du hub, repères et formes épinglées. Les items en transit (convoyeurs,
//! machines) et les statistiques ne le sont pas : ils sont signalés par un
//! avertissement à l'import, ou perdus à l'export.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use shapez_core::{Color, Item, Rotation, ShapeDef, TilePos};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Layer, Variant, belt_variant, tunnel_variant, wire_type},
    factory::Storage,
    marks::Waypoint,
    mode::GameMode,
    placement::{Placement, SimCommand},
    units::SECOND,
    upgrades::UpgradeKind,
};

use super::{ImportError, ImportWarning};

/// Plus ancienne version lue : avant 1006, les bâtiments étaient décrits par leur
/// sprite et non par un code.
pub const OLDEST_VERSION: u64 = 1006;
/// Version écrite par shapez 1.5 (`Savegame.getCurrentVersion`).
pub const CURRENT_VERSION: u64 = 1010;
/// Taille d'une tuile en pixels du monde (`globalConfig.tileSize`).
const TILE_SIZE: f64 = 32.0;
/// Capacité d'un stockage (`maximumStorage` du bâtiment de stockage).
const STORAGE_CAPACITY: u64 = 5000;

/// Bâtiment du jeu d'origine correspondant à un code (`building_codes.js`).
pub fn building_of_code(code: u32) -> Option<(BuildingKind, Variant, u8)> {
    use BuildingKind as K;
    use Variant as V;
    Some(match code {
        1 => (K::Belt, V::Default, belt_variant::STRAIGHT),
        2 => (K::Belt, V::Default, belt_variant::LEFT),
        3 => (K::Belt, V::Default, belt_variant::RIGHT),
        4 => (K::Balancer, V::Default, 0),
        5 => (K::Balancer, V::Merger, 0),
        6 => (K::Balancer, V::MergerInverse, 0),
        47 => (K::Balancer, V::Splitter, 0),
        48 => (K::Balancer, V::SplitterInverse, 0),
        7 => (K::Miner, V::Default, 0),
        8 => (K::Miner, V::Chainable, 0),
        9 => (K::Cutter, V::Default, 0),
        10 => (K::Cutter, V::Quad, 0),
        11 => (K::Rotater, V::Default, 0),
        12 => (K::Rotater, V::Ccw, 0),
        13 => (K::Rotater, V::Rotate180, 0),
        14 => (K::Stacker, V::Default, 0),
        15 => (K::Mixer, V::Default, 0),
        16 => (K::Painter, V::Default, 0),
        17 => (K::Painter, V::Mirrored, 0),
        18 => (K::Painter, V::Double, 0),
        19 => (K::Painter, V::Quad, 0),
        20 => (K::Trash, V::Default, 0),
        21 => (K::Storage, V::Default, 0),
        22 => (K::UndergroundBelt, V::Default, tunnel_variant::SENDER),
        23 => (K::UndergroundBelt, V::Default, tunnel_variant::RECEIVER),
        24 => (K::UndergroundBelt, V::Tier2, tunnel_variant::SENDER),
        25 => (K::UndergroundBelt, V::Tier2, tunnel_variant::RECEIVER),
        26 => (K::Hub, V::Default, 0),
        27 => (K::Wire, V::Default, wire_type::FORWARD),
        28 => (K::Wire, V::Default, wire_type::TURN),
        29 => (K::Wire, V::Default, wire_type::SPLIT),
        30 => (K::Wire, V::Default, wire_type::CROSS),
        52 => (K::Wire, V::Second, wire_type::FORWARD),
        53 => (K::Wire, V::Second, wire_type::TURN),
        54 => (K::Wire, V::Second, wire_type::SPLIT),
        55 => (K::Wire, V::Second, wire_type::CROSS),
        31 => (K::ConstantSignal, V::Default, 0),
        32 => (K::LogicGate, V::Default, 0),
        34 => (K::LogicGate, V::Not, 0),
        35 => (K::LogicGate, V::Xor, 0),
        36 => (K::LogicGate, V::Or, 0),
        33 => (K::Lever, V::Default, 0),
        37 => (K::Filter, V::Default, 0),
        38 => (K::Transistor, V::Default, 0),
        60 => (K::Transistor, V::Mirrored, 0),
        39 => (K::WireTunnel, V::Default, 0),
        40 => (K::Display, V::Default, 0),
        42 => (K::VirtualProcessor, V::Default, 0),
        44 => (K::VirtualProcessor, V::Rotate, 0),
        45 => (K::VirtualProcessor, V::Unstack, 0),
        50 => (K::VirtualProcessor, V::Stack, 0),
        51 => (K::VirtualProcessor, V::Paint, 0),
        43 => (K::Analyzer, V::Default, 0),
        46 => (K::Comparator, V::Default, 0),
        49 => (K::Reader, V::Default, 0),
        61 => (K::ItemProducer, V::Default, 0),
        _ => return None,
    })
}

/// Code du jeu d'origine d'un bâtiment (inverse de [`building_of_code`]).
pub fn code_of_building(kind: BuildingKind, variant: Variant, rotation_variant: u8) -> u32 {
    // Seuls les convoyeurs, tunnels et câbles distinguent leurs variantes de rotation.
    let rv = match kind {
        BuildingKind::Belt | BuildingKind::UndergroundBelt | BuildingKind::Wire => rotation_variant,
        _ => 0,
    };
    (1..=64)
        .find(|&code| building_of_code(code) == Some((kind, variant, rv)))
        .expect("chaque bâtiment du portage a un code dans le jeu d'origine")
}

/// Nom lisible d'un code inconnu, pour les avertissements.
fn unsupported_name(code: &Value) -> String {
    match code.as_u64() {
        Some(41) => "41".to_owned(),
        Some(62) => "constant_producer".to_owned(),
        Some(63) => "goal_acceptor".to_owned(),
        Some(64) => "block".to_owned(),
        Some(n) => n.to_string(),
        None => code
            .as_str()
            .map_or_else(|| code.to_string(), str::to_owned),
    }
}

fn invalid(what: impl Into<String>) -> ImportError {
    ImportError::Invalid(what.into())
}

/// Item sérialisé (`typeItemSingleton` : `{ "$": "shape", "data": "CuCuCuCu" }`).
fn parse_item(value: &Value, world: &mut SimWorld) -> Option<Item> {
    let data = value.get("data")?;
    match value.get("$")?.as_str()? {
        "shape" => {
            let def = ShapeDef::from_short_key(data.as_str()?).ok()?;
            Some(Item::Shape(world.registry.intern(def)))
        }
        "color" => Color::from_js_name(data.as_str()?).map(Item::Color),
        "boolean_item" => Some(Item::Bool(match data {
            Value::Bool(b) => *b,
            other => other.as_f64()? != 0.0,
        })),
        _ => None,
    }
}

fn item_json(item: Item, world: &SimWorld) -> Value {
    match item {
        Item::Shape(id) => json!({ "$": "shape", "data": world.registry.get(id).short_key() }),
        Item::Color(c) => json!({ "$": "color", "data": c.js_name() }),
        Item::Bool(b) => json!({ "$": "boolean_item", "data": u8::from(b) }),
    }
}

fn rotation(value: Option<&Value>) -> Option<Rotation> {
    let degrees = value?.as_f64()?;
    if degrees.fract() != 0.0 {
        return None;
    }
    let degrees = (degrees as i64).rem_euclid(360);
    Rotation::from_degrees(u16::try_from(degrees).ok()?)
}

fn tile(value: Option<&Value>) -> Option<TilePos> {
    let value = value?;
    let coord = |k: &str| {
        let v = value.get(k)?.as_f64()?;
        (v.fract() == 0.0 && v.abs() < 1e9).then_some(v as i32)
    };
    Some(TilePos::new(coord("x")?, coord("y")?))
}

/// Nombre d'items en transit dans une entité (éjecteurs, tunnels, machines…).
fn items_in(components: &serde_json::Map<String, Value>) -> usize {
    let len = |v: Option<&Value>| v.and_then(Value::as_array).map_or(0, Vec::len);
    let mut n = 0;
    if let Some(slots) = components
        .get("ItemEjector")
        .and_then(|e| e.get("slots"))
        .and_then(Value::as_array)
    {
        n += slots
            .iter()
            .filter(|s| s.get("item").is_some_and(|i| !i.is_null()))
            .count();
    }
    if let Some(c) = components.get("UndergroundBelt") {
        n += len(c.get("pendingItems"));
    }
    if let Some(c) = components.get("Filter") {
        n += len(c.get("pendingItemsToLeaveThrough")) + len(c.get("pendingItemsToReject"));
    }
    if let Some(c) = components.get("ItemProcessor") {
        n += len(c.get("inputSlots"));
    }
    n
}

/// Convertit l'objet décompressé d'un `.bin` en monde du portage.
pub fn to_world(data: &Value) -> Result<(SimWorld, Vec<ImportWarning>), ImportError> {
    let version = data
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(ImportError::NotASavegame)?;
    if version < OLDEST_VERSION {
        return Err(ImportError::TooOld { version });
    }
    if version > CURRENT_VERSION {
        return Err(ImportError::TooNew { version });
    }
    let dump = data
        .get("dump")
        .filter(|d| d.is_object())
        .ok_or(ImportError::EmptySavegame)?;
    let mut warnings = Vec::new();

    let mods: Vec<String> = data
        .get("mods")
        .and_then(Value::as_array)
        .map(|mods| {
            mods.iter()
                .map(|m| {
                    m.get("name")
                        .or_else(|| m.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                        .to_owned()
                })
                .collect()
        })
        .unwrap_or_default();
    if !mods.is_empty() {
        warnings.push(ImportWarning::Mods(mods));
    }
    if let Some(mode) = dump
        .get("gameMode")
        .and_then(|m| m.get("$"))
        .and_then(Value::as_str)
        && mode != "regularMode"
    {
        return Err(invalid(format!("unsupported game mode: {mode}")));
    }

    let seed = dump
        .get("map")
        .and_then(|m| m.get("seed"))
        .and_then(Value::as_u64)
        .and_then(|s| u32::try_from(s).ok())
        .ok_or_else(|| invalid("map.seed is missing"))?;
    let mut world = SimWorld::new(seed);
    if let Some(seconds) = dump
        .get("time")
        .and_then(|t| t.get("timeSeconds"))
        .and_then(Value::as_f64)
        .filter(|s| s.is_finite() && *s >= 0.0)
    {
        world.restore_time((seconds.min(1e12) * SECOND as f64) as u64);
    }

    // --- Bâtiments
    let entities = dump
        .get("entities")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("dump.entities is not an array"))?;
    let mut unsupported: BTreeMap<String, usize> = BTreeMap::new();
    let mut blocked = 0;
    let mut items = 0;
    let mut has_hub = false;
    let mut storages = Vec::new();
    for (i, entity) in entities.iter().enumerate() {
        let components = entity
            .get("components")
            .and_then(Value::as_object)
            .ok_or_else(|| invalid(format!("entity #{i} has no components")))?;
        let statics = components
            .get("StaticMapEntity")
            .ok_or_else(|| invalid(format!("entity #{i} has no StaticMapEntity")))?;
        let code = statics.get("code").unwrap_or(&Value::Null);
        let Some((kind, variant, rotation_variant)) = code
            .as_u64()
            .and_then(|c| u32::try_from(c).ok())
            .and_then(building_of_code)
        else {
            *unsupported.entry(unsupported_name(code)).or_default() += 1;
            continue;
        };
        let origin = tile(statics.get("origin"))
            .ok_or_else(|| invalid(format!("entity #{i} has an invalid origin")))?;
        let rot = rotation(statics.get("rotation"))
            .ok_or_else(|| invalid(format!("entity #{i} has an invalid rotation")))?;
        let original = rotation(statics.get("originalRotation")).unwrap_or(rot);
        let config = match kind {
            BuildingKind::ConstantSignal => components
                .get("ConstantSignal")
                .and_then(|c| c.get("signal"))
                .and_then(|s| parse_item(s, &mut world)),
            BuildingKind::Lever => components
                .get("Lever")
                .and_then(|c| c.get("toggled"))
                .and_then(Value::as_bool)
                .filter(|&on| on)
                .map(Item::Bool),
            _ => None,
        };
        items += items_in(components);
        let placement = Placement {
            kind,
            variant,
            origin,
            rotation: rot,
            rotation_variant,
            original_rotation: original,
            config,
        };
        // Deux bâtiments sur une même tuile : le premier reste (`place` remplacerait
        // un convoyeur sans le dire).
        let layer = kind.layer();
        if placement
            .building()
            .tiles()
            .any(|t| world.buildings.building_at_layer(t, layer).is_some())
        {
            blocked += 1;
            continue;
        }
        // Le jeu d'origine n'a ce bâtiment qu'en bac à sable, son mode créatif.
        if kind.is_creative_only() {
            world.set_mode(GameMode::Creative);
        }
        match world.apply(SimCommand::Place(placement)) {
            Ok(Some(id)) => {
                has_hub |= kind == BuildingKind::Hub;
                if kind == BuildingKind::Storage
                    && let Some(storage) = components.get("Storage")
                {
                    storages.push((id, storage.clone()));
                }
            }
            _ => blocked += 1,
        }
    }
    for (id, storage) in storages {
        let item = storage
            .get("storedItem")
            .and_then(|s| parse_item(s, &mut world));
        let count = storage
            .get("storedCount")
            .and_then(Value::as_f64)
            .map_or(0, |c| c.clamp(0.0, STORAGE_CAPACITY as f64) as u32);
        if let Some(item) = item
            && count > 0
        {
            world.factory.set_storage(
                id,
                Storage {
                    item: Some(item),
                    count,
                },
            );
        }
    }
    if !has_hub {
        let hub = Placement::new(BuildingKind::Hub, TilePos::new(-2, -2), Rotation::R0);
        if world.apply(SimCommand::Place(hub)).is_err() {
            return Err(invalid("no hub, and its place is taken"));
        }
        warnings.push(ImportWarning::HubAdded);
    }
    if !unsupported.is_empty() {
        warnings.push(ImportWarning::UnsupportedBuildings(
            unsupported.into_iter().collect(),
        ));
    }
    if blocked > 0 {
        warnings.push(ImportWarning::Overlapping(blocked));
    }
    items += dump
        .get("beltPaths")
        .and_then(Value::as_array)
        .map_or(0, |paths| {
            paths
                .iter()
                .filter_map(|p| p.get("items").and_then(Value::as_array))
                .map(Vec::len)
                .sum()
        });
    if items > 0 {
        warnings.push(ImportWarning::ItemsInTransit(items));
    }

    // --- Progression
    let hub_goals = dump
        .get("hubGoals")
        .ok_or_else(|| invalid("dump.hubGoals is missing"))?;
    let level = hub_goals
        .get("level")
        .and_then(Value::as_u64)
        .and_then(|l| u32::try_from(l).ok())
        .filter(|&l| l >= 1)
        .ok_or_else(|| invalid("hubGoals.level is invalid"))?;
    world.hub.restore_level(level, &mut world.registry);
    let mut unknown_shapes = 0;
    if let Some(stored) = hub_goals.get("storedShapes").and_then(Value::as_object) {
        for (key, count) in stored {
            let count = count.as_f64().unwrap_or(0.0);
            match ShapeDef::from_short_key(key) {
                Ok(def) if count >= 1.0 => {
                    let id = world.registry.intern(def);
                    world.hub.add_stored(id, count.min(u64::MAX as f64) as u64);
                }
                Ok(_) => {}
                Err(_) => unknown_shapes += 1,
            }
        }
    }
    let mut unknown_upgrades = Vec::new();
    if let Some(levels) = hub_goals.get("upgradeLevels").and_then(Value::as_object) {
        for (id, tier) in levels {
            let tier = tier.as_u64().unwrap_or(0) as usize;
            match UpgradeKind::ALL.into_iter().find(|k| k.js_id() == id) {
                Some(kind) => world.hub.set_upgrade_level(kind, tier),
                None if tier > 0 => unknown_upgrades.push(id.clone()),
                None => {}
            }
        }
    }
    if !unknown_upgrades.is_empty() {
        warnings.push(ImportWarning::UnknownUpgrades(unknown_upgrades));
    }

    // --- Repères et formes épinglées
    if let Some(waypoints) = dump
        .get("waypoints")
        .and_then(|w| w.get("waypoints"))
        .and_then(Value::as_array)
    {
        for w in waypoints {
            // Le repère sans nom est celui du hub, toujours présent dans le portage.
            let Some(label) = w.get("label").and_then(Value::as_str) else {
                continue;
            };
            let center = w.get("center");
            let coord = |k: &str| {
                center
                    .and_then(|c| c.get(k))
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
            };
            let (Some(x), Some(y)) = (coord("x"), coord("y")) else {
                continue;
            };
            let zoom = w
                .get("zoomLevel")
                .and_then(Value::as_f64)
                .filter(|z| z.is_finite() && *z > 0.0)
                .unwrap_or(1.0);
            let layer = match w.get("layer").and_then(Value::as_str) {
                Some("wires") => Layer::Wires,
                _ => Layer::Regular,
            };
            world.marks.waypoints.push(Waypoint {
                label: label.to_owned(),
                x: (x / TILE_SIZE) as f32,
                y: (y / TILE_SIZE) as f32,
                zoom: zoom as f32,
                layer,
            });
        }
    }
    if let Some(pinned) = dump
        .get("pinnedShapes")
        .and_then(|p| p.get("shapes"))
        .and_then(Value::as_array)
    {
        for key in pinned.iter().filter_map(Value::as_str) {
            match ShapeDef::from_short_key(key) {
                Ok(def) => {
                    let id = world.registry.intern(def);
                    if !world.marks.is_pinned(id) {
                        world.marks.pinned.push(id);
                    }
                }
                Err(_) => unknown_shapes += 1,
            }
        }
    }
    if unknown_shapes > 0 {
        warnings.push(ImportWarning::UnknownShapes(unknown_shapes));
    }

    // Le monde est neuf pour la vue : elle le reconstruit depuis `announce_buildings`.
    world.drain_events().for_each(drop);
    world.announce_buildings();
    Ok((world, warnings))
}

/// Convertit un monde du portage en `SavegameData` du jeu d'origine (version 1010).
/// `saved_at_ms` est la date d'écriture (`lastUpdate`, en millisecondes Unix).
pub fn from_world(world: &SimWorld, saved_at_ms: u64) -> Value {
    let mut buildings: Vec<_> = world.buildings.iter().map(|(id, b)| (id, *b)).collect();
    // Ordre stable (l'arène n'en garantit pas) : couche, puis position.
    buildings.sort_by_key(|(_, b)| (b.kind.layer() == Layer::Wires, b.origin.y, b.origin.x));
    let entities: Vec<Value> = buildings
        .iter()
        .enumerate()
        .map(|(i, (id, b))| {
            let mut components = serde_json::Map::new();
            components.insert(
                "StaticMapEntity".to_owned(),
                json!({
                    "origin": { "x": b.origin.x, "y": b.origin.y },
                    "rotation": b.rotation.degrees(),
                    "originalRotation": b.original_rotation.degrees(),
                    "code": code_of_building(b.kind, b.variant, b.rotation_variant),
                }),
            );
            match b.kind {
                BuildingKind::ConstantSignal => {
                    let signal = b.config.map_or(Value::Null, |i| item_json(i, world));
                    components.insert("ConstantSignal".to_owned(), json!({ "signal": signal }));
                }
                BuildingKind::Lever => {
                    let on = matches!(b.config, Some(Item::Bool(true)));
                    components.insert("Lever".to_owned(), json!({ "toggled": on }));
                }
                BuildingKind::Storage => {
                    if let Some(storage) = world.factory.storage(*id) {
                        components.insert(
                            "Storage".to_owned(),
                            json!({
                                "storedCount": storage.count,
                                "storedItem": storage
                                    .item
                                    .map_or(Value::Null, |i| item_json(i, world)),
                            }),
                        );
                    }
                }
                _ => {}
            }
            json!({ "uid": i + 1, "components": components })
        })
        .collect();
    let next_uid = entities.len() + 1;

    let stored: serde_json::Map<String, Value> = world
        .hub
        .stored_shapes()
        .iter()
        .filter(|&(_, &n)| n > 0)
        .map(|(&id, &n)| (world.registry.get(id).short_key(), json!(n)))
        .collect();
    let upgrades: serde_json::Map<String, Value> = UpgradeKind::ALL
        .into_iter()
        .map(|k| (k.js_id().to_owned(), json!(world.hub.upgrade_level(k))))
        .collect();
    let mut waypoints = vec![json!({
        "label": null,
        "center": { "x": 0, "y": 0 },
        "zoomLevel": 3,
        "layer": "regular",
    })];
    waypoints.extend(world.marks.waypoints.iter().map(|w| {
        json!({
            "label": w.label,
            "center": { "x": f64::from(w.x) * TILE_SIZE, "y": f64::from(w.y) * TILE_SIZE },
            "zoomLevel": w.zoom,
            "layer": match w.layer {
                Layer::Regular => "regular",
                Layer::Wires => "wires",
            },
        })
    }));
    let pinned: Vec<String> = world
        .marks
        .pinned
        .iter()
        .map(|&id| world.registry.get(id).short_key())
        .collect();
    let seconds = world.time() as f64 / SECOND as f64;
    json!({
        "version": CURRENT_VERSION,
        "dump": {
            "camera": { "zoomLevel": 1, "center": { "x": 0, "y": 0 } },
            "time": {
                "timeSeconds": seconds,
                "speed": { "$": "regular", "data": {} },
                "realtimeSeconds": seconds,
            },
            "map": { "seed": world.map.seed() },
            "gameMode": { "$": "regularMode", "data": {} },
            "entityMgr": { "nextUid": next_uid },
            "hubGoals": {
                "level": world.hub.level,
                "storedShapes": stored,
                "upgradeLevels": upgrades,
            },
            "entities": entities,
            // Vides : le jeu d'origine recalcule les chemins (`recomputeAllBeltPaths`).
            "beltPaths": [],
            "pinnedShapes": { "shapes": pinned },
            "waypoints": { "waypoints": waypoints },
            "modExtraData": {},
        },
        "stats": { "failedMam": false, "trashedCount": 0, "usedInverseRotater": false },
        "lastUpdate": saved_at_ms,
        "mods": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_a_bijection_over_the_port_buildings() {
        let mut seen = std::collections::HashSet::new();
        for code in 1..=64 {
            if let Some((kind, variant, rv)) = building_of_code(code) {
                assert!(kind.has_variant(variant), "{code}");
                assert!(seen.insert((kind, variant, rv)), "doublon {code}");
                assert_eq!(code_of_building(kind, variant, rv), code);
            }
        }
        for kind in BuildingKind::ALL {
            for &variant in kind.variants() {
                code_of_building(kind, variant, 0);
            }
        }
    }
}
