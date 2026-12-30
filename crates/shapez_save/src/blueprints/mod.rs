//! Collection de plans, commune à toutes les sauvegardes : un plan indépendant de toute
//! partie ([`SavedBlueprint`]), sa forme en chaîne de caractères ([`share`]), et le fichier
//! qui les range avec leur nom et leurs tags ([`library`]).

pub mod library;
pub mod share;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use shapez_core::{Color, Item, Rotation, ShapeDef, ShapeRegistry, TilePos};
use shapez_sim::{
    building::{BuildingKind, Layer},
    editing::Blueprint,
    placement::Placement,
};

use crate::legacy::convert::{building_of_code, code_of_building};

/// Plus grande coordonnée d'un bâtiment dans un plan, bien au-delà de toute usine réelle.
const MAX_COORDINATE: u32 = 1 << 21;

/// Réglage d'un bâtiment. Une forme y est décrite en entier : l'identifiant qu'utilise
/// [`Item`] ne vaut que dans la partie qui l'a créé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Shape(ShapeDef),
    Color(Color),
    Bool(bool),
}

impl Signal {
    fn of_item(item: Item, registry: &ShapeRegistry) -> Self {
        match item {
            Item::Shape(id) => Self::Shape(*registry.get(id)),
            Item::Color(color) => Self::Color(color),
            Item::Bool(on) => Self::Bool(on),
        }
    }

    fn to_item(self, registry: &mut ShapeRegistry) -> Item {
        match self {
            Self::Shape(def) => Item::Shape(registry.intern(def)),
            Self::Color(color) => Item::Color(color),
            Self::Bool(on) => Item::Bool(on),
        }
    }

    /// Texte du fichier : `true`, `red` ou un code court de forme.
    fn to_text(self) -> String {
        match self {
            Self::Shape(def) => def.short_key(),
            Self::Color(color) => color.js_name().to_owned(),
            Self::Bool(on) => on.to_string(),
        }
    }

    fn from_text(text: &str) -> Option<Self> {
        match text {
            "true" => Some(Self::Bool(true)),
            "false" => Some(Self::Bool(false)),
            _ => Color::from_js_name(text).map(Self::Color).or_else(|| {
                ShapeDef::from_short_key(text)
                    .ok()
                    .filter(|def| !def.is_empty())
                    .map(Self::Shape)
            }),
        }
    }
}

/// Bâtiment d'un plan enregistré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedBuilding {
    /// Type, variante et position ; son `config` est toujours vide, voir `signal`.
    placement: Placement,
    signal: Option<Signal>,
}

impl SavedBuilding {
    /// Bâtiment du jeu d'origine de code `code`, `None` s'il n'existe pas ou ne se pose pas.
    fn from_code(
        code: u32,
        origin: TilePos,
        rotation: Rotation,
        original_rotation: Rotation,
        signal: Option<Signal>,
    ) -> Option<Self> {
        let (kind, variant, rotation_variant) = building_of_code(code)?;
        let signal_fits = match signal {
            None => true,
            Some(Signal::Bool(_)) => kind.is_configurable(),
            Some(_) => kind == BuildingKind::ConstantSignal,
        };
        (kind.is_removable() && signal_fits).then_some(Self {
            placement: Placement {
                kind,
                variant,
                origin,
                rotation,
                rotation_variant,
                original_rotation,
                config: None,
            },
            signal,
        })
    }

    /// Code du jeu d'origine.
    fn code(&self) -> u32 {
        let p = &self.placement;
        code_of_building(p.kind, p.variant, p.rotation_variant)
    }

    /// Le bâtiment, pour le dessiner : sans son réglage, sauf l'état d'un levier.
    pub fn placement(&self) -> Placement {
        self.placement.with_config(match self.signal {
            Some(Signal::Bool(on)) => Some(Item::Bool(on)),
            _ => None,
        })
    }
}

/// Raison de refuser une liste de bâtiments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidBlueprint {
    Empty,
    /// Deux bâtiments d'une même couche se recouvrent.
    Overlap,
    /// Bâtiment à une distance démesurée.
    TooLarge,
}

/// Plan indépendant de toute partie. Il a au moins un bâtiment, sans recouvrement, et ses
/// tuiles commencent en (0, 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<BuildingRecord>", into = "Vec<BuildingRecord>")]
pub struct SavedBlueprint {
    buildings: Vec<SavedBuilding>,
    size: (i32, i32),
}

impl SavedBlueprint {
    pub fn new(mut buildings: Vec<SavedBuilding>) -> Result<Self, InvalidBlueprint> {
        if buildings.is_empty() {
            return Err(InvalidBlueprint::Empty);
        }
        let mut min = TilePos::new(i32::MAX, i32::MAX);
        let mut max = TilePos::new(i32::MIN, i32::MIN);
        let mut taken: HashSet<(Layer, TilePos)> = HashSet::new();
        for building in &buildings {
            let TilePos { x, y } = building.placement.origin;
            if x.unsigned_abs().max(y.unsigned_abs()) > MAX_COORDINATE {
                return Err(InvalidBlueprint::TooLarge);
            }
            let layer = building.placement.kind.layer();
            for tile in building.placement.building().tiles() {
                if !taken.insert((layer, tile)) {
                    return Err(InvalidBlueprint::Overlap);
                }
                min = TilePos::new(min.x.min(tile.x), min.y.min(tile.y));
                max = TilePos::new(max.x.max(tile.x), max.y.max(tile.y));
            }
        }
        for building in &mut buildings {
            let origin = &mut building.placement.origin;
            *origin = TilePos::new(origin.x - min.x, origin.y - min.y);
        }
        Ok(Self {
            buildings,
            size: (max.x - min.x + 1, max.y - min.y + 1),
        })
    }

    /// Copie d'un plan de la partie dont `registry` nomme les formes.
    pub fn of_blueprint(
        blueprint: &Blueprint,
        registry: &ShapeRegistry,
    ) -> Result<Self, InvalidBlueprint> {
        let buildings = blueprint
            .placements()
            .iter()
            .map(|p| SavedBuilding {
                placement: p.with_config(None),
                signal: p.config.map(|item| Signal::of_item(item, registry)),
            })
            .collect();
        Self::new(buildings)
    }

    /// Plan à poser dans la partie dont `registry` nomme les formes.
    pub fn to_blueprint(&self, registry: &mut ShapeRegistry) -> Blueprint {
        let placements = self
            .buildings
            .iter()
            .map(|b| {
                b.placement
                    .with_config(b.signal.map(|signal| signal.to_item(registry)))
            })
            .collect();
        Blueprint::from_placements(placements).expect("un plan enregistré n'est pas vide")
    }

    pub fn buildings(&self) -> &[SavedBuilding] {
        &self.buildings
    }

    /// Largeur et hauteur, en tuiles.
    pub fn size(&self) -> (i32, i32) {
        self.size
    }
}

/// Bâtiment dans le fichier : code du jeu d'origine, x, y, rotation, rotation d'origine (en
/// degrés) et réglage.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BuildingRecord(u32, i32, i32, u16, u16, Option<String>);

impl From<SavedBlueprint> for Vec<BuildingRecord> {
    fn from(blueprint: SavedBlueprint) -> Self {
        blueprint
            .buildings
            .iter()
            .map(|b| {
                let p = &b.placement;
                BuildingRecord(
                    b.code(),
                    p.origin.x,
                    p.origin.y,
                    p.rotation.degrees(),
                    p.original_rotation.degrees(),
                    b.signal.map(Signal::to_text),
                )
            })
            .collect()
    }
}

impl TryFrom<Vec<BuildingRecord>> for SavedBlueprint {
    type Error = String;

    fn try_from(records: Vec<BuildingRecord>) -> Result<Self, String> {
        let buildings = records
            .into_iter()
            .map(|record| {
                let BuildingRecord(code, x, y, rotation, original, ref signal) = record;
                let signal = match signal {
                    Some(text) => Some(Signal::from_text(text)?),
                    None => None,
                };
                SavedBuilding::from_code(
                    code,
                    TilePos::new(x, y),
                    Rotation::from_degrees(rotation)?,
                    Rotation::from_degrees(original)?,
                    signal,
                )
            })
            .collect::<Option<_>>()
            .ok_or("bâtiment illisible")?;
        Self::new(buildings).map_err(|e| format!("plan invalide : {e:?}"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use shapez_sim::{SimWorld, mode::GameMode, placement::SimCommand};

    use super::*;

    /// Partie avec un exemple de chaque bâtiment, et son plan.
    pub(crate) fn sample() -> (SimWorld, Blueprint) {
        let mut world = SimWorld::new(1);
        world.set_mode(GameMode::Creative);
        let shape = world
            .registry
            .intern(ShapeDef::from_const_key("CuRbSgWy:--Cr----"));
        let mut ids = Vec::new();
        let mut x = 20;
        for kind in BuildingKind::ALL {
            if !kind.is_removable() {
                continue;
            }
            for &variant in kind.variants() {
                let rotation =
                    [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270][ids.len() % 4];
                let config = match kind {
                    BuildingKind::ConstantSignal => Some(Item::Shape(shape)),
                    BuildingKind::Lever => Some(Item::Bool(true)),
                    _ => None,
                };
                let placement = Placement::new(kind, TilePos::new(x, -20), rotation)
                    .with_variant(variant)
                    .with_config(config);
                ids.push(world.apply(SimCommand::Place(placement)).unwrap().unwrap());
                x += 5;
            }
        }
        let blueprint = Blueprint::from_buildings(&world, &ids).unwrap();
        (world, blueprint)
    }

    #[test]
    fn a_blueprint_moves_to_another_game_with_its_shapes() {
        let (world, blueprint) = sample();
        let saved = SavedBlueprint::of_blueprint(&blueprint, &world.registry).unwrap();
        // Les formes n'ont pas les mêmes identifiants dans l'autre partie.
        let mut other = SimWorld::new(2);
        other.registry.intern(ShapeDef::from_const_key("SrSrSrSr"));
        let back = saved.to_blueprint(&mut other.registry);
        assert_eq!(back.len(), blueprint.len());
        assert_eq!(
            SavedBlueprint::of_blueprint(&back, &other.registry).unwrap(),
            saved
        );
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(
            serde_json::from_str::<SavedBlueprint>(&text).unwrap(),
            saved
        );
    }

    #[test]
    fn the_size_counts_every_tile_and_starts_at_zero() {
        // Un découpeur tourné occupe des tuiles avant son origine.
        let cutter = |x, y| {
            SavedBuilding::from_code(9, TilePos::new(x, y), Rotation::R180, Rotation::R180, None)
                .unwrap()
        };
        let saved = SavedBlueprint::new(vec![cutter(-10, -10), cutter(-7, -9)]).unwrap();
        assert_eq!(saved.size(), (5, 2));
        let first = saved.buildings()[0].placement().building().bounds().0;
        assert_eq!(first, TilePos::new(0, 0));
    }

    #[test]
    fn invalid_lists_are_refused() {
        let belt = |x| {
            SavedBuilding::from_code(1, TilePos::new(x, 0), Rotation::R0, Rotation::R0, None)
                .unwrap()
        };
        assert_eq!(SavedBlueprint::new(vec![]), Err(InvalidBlueprint::Empty));
        assert_eq!(
            SavedBlueprint::new(vec![belt(0), belt(0)]),
            Err(InvalidBlueprint::Overlap)
        );
        assert_eq!(
            SavedBlueprint::new(vec![belt(0), belt(i32::MAX)]),
            Err(InvalidBlueprint::TooLarge)
        );
        for text in [
            "[]",
            "[[26,0,0,0,0,null]]",
            "[[1,0,0,45,0,null]]",
            "[[1,0,0,0,0,\"red\"]]",
            "[[31,0,0,0,0,\"nope\"]]",
        ] {
            assert!(
                serde_json::from_str::<SavedBlueprint>(text).is_err(),
                "{text}"
            );
        }
    }
}
