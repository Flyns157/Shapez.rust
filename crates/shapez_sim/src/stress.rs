//! Usines de charge pour les benchmarks et le profilage du jeu (`SHAPEZ_STRESS`) :
//! des anneaux de convoyeurs chargés d'items, des lignes saturées, des chaînes de
//! production avec leurs machines et des circuits logiques, construits
//! uniquement par des [`SimCommand`], comme le ferait le joueur.

use shapez_core::{Color, Item, Rotation, ShapeDef, TilePos};

use crate::{
    SimWorld,
    building::{BuildingKind, Variant},
    factory::Storage,
    placement::{Placement, SimCommand},
};

/// Côté d'un anneau : 4 × 24 = 96 tuiles.
pub const RING_SIDE: i32 = 25;
/// Longueur d'une ligne bloquée.
pub const LINE_LENGTH: i32 = 50;
/// Items visés par tuile d'anneau : 300 000 items pour 500 000 tuiles (plan §5.4).
pub const ITEMS_PER_TILE: f32 = 0.6;

fn belt(world: &mut SimWorld, x: i32, y: i32, rot: Rotation) {
    let tile = TilePos::new(x, y);
    let mut p = Placement::new(BuildingKind::Belt, tile, rot).with_variant(Variant::Default);
    (p.rotation, p.rotation_variant) = world.buildings.optimal_belt(tile, rot);
    // Une tuile déjà prise (gisement couvert par le hub…) est simplement sautée.
    let _ = world.apply(SimCommand::Place(p));
}

/// Anneau dans le sens horaire dont le coin haut-gauche est (x0, y0).
fn ring(world: &mut SimWorld, x0: i32, y0: i32) {
    let n = RING_SIDE - 1;
    for i in 0..n {
        belt(world, x0 + i, y0, Rotation::R90);
        belt(world, x0 + n, y0 + i, Rotation::R180);
        belt(world, x0 + n - i, y0 + n, Rotation::R270);
        belt(world, x0, y0 + n - i, Rotation::R0);
    }
}

/// Dépose des items aux `starts` jusqu'à `per_start` chacun, ou jusqu'à ce que plus rien
/// ne rentre pendant une seconde de jeu. Le monde avance pendant ce temps.
fn fill(world: &mut SimWorld, starts: &[TilePos], per_start: usize) {
    let mut counts = vec![0; starts.len()];
    let mut idle = 0;
    while idle < 60 && counts.iter().any(|&c| c < per_start) {
        let mut any = false;
        for (start, count) in starts.iter().zip(&mut counts) {
            if *count < per_start && world.inject_item(*start, Item::Color(Color::Red)) {
                *count += 1;
                any = true;
            }
        }
        idle = if any { 0 } else { idle + 1 };
        world.tick();
    }
}

/// Grille d'anneaux d'environ `tiles` tuiles à partir de `origin`, remplie à
/// [`ITEMS_PER_TILE`].
#[expect(
    clippy::float_arithmetic,
    reason = "remplissage des scènes de bench, hors simulation"
)]
pub fn add_rings(world: &mut SimWorld, origin: TilePos, tiles: usize) {
    let per_ring = (4 * (RING_SIDE - 1)) as usize;
    let count = tiles / per_ring;
    let columns = (count as f32).sqrt().ceil() as i32;
    let step = RING_SIDE + 1;
    let mut starts = Vec::with_capacity(count);
    for i in 0..count as i32 {
        let (x0, y0) = (
            origin.x + (i % columns) * step,
            origin.y + (i / columns) * step,
        );
        ring(world, x0, y0);
        starts.push(TilePos::new(x0 + 1, y0));
    }
    fill(world, &starts, (per_ring as f32 * ITEMS_PER_TILE) as usize);
}

/// Lignes parallèles d'environ `tiles` tuiles qui débouchent sur le vide, remplies
/// jusqu'à saturation.
pub fn add_blocked_lines(world: &mut SimWorld, origin: TilePos, tiles: usize) {
    let count = tiles / LINE_LENGTH as usize;
    let rows_per_block = 1000;
    let mut starts = Vec::with_capacity(count);
    for i in 0..count as i32 {
        let x0 = origin.x + (i / rows_per_block) * (LINE_LENGTH + 1);
        let y0 = origin.y + i % rows_per_block;
        for x in 0..LINE_LENGTH {
            belt(world, x0 + x, y0, Rotation::R90);
        }
        starts.push(TilePos::new(x0, y0));
    }
    fill(world, &starts, usize::MAX);
}

/// Tuiles occupées en largeur et en hauteur par une chaîne de [`add_factory`].
const LINE_PITCH: (i32, i32) = (10, 56);
/// Bâtiments d'une chaîne de [`add_factory`].
pub const BUILDINGS_PER_LINE: usize = 72;

fn place(world: &mut SimWorld, kind: BuildingKind, variant: Variant, at: TilePos, rot: Rotation) {
    let p = Placement::new(kind, at, rot).with_variant(variant);
    world.apply(SimCommand::Place(p)).expect("tuile libre");
}

/// Stockage plein, qui sert de source.
fn source(world: &mut SimWorld, at: TilePos, rot: Rotation, item: Item) {
    place(world, BuildingKind::Storage, Variant::Default, at, rot);
    let id = world.buildings.at(at).expect("stockage posé");
    let full = Storage {
        item: Some(item),
        count: u32::MAX,
    };
    world.factory.set_storage(id, full);
}

/// Colonne de convoyeurs vers le haut, de `y = from` à `y = to`.
fn column(world: &mut SimWorld, x: i32, from: i32, to: i32) {
    for y in (to..=from).rev() {
        belt(world, x, y, Rotation::R0);
    }
}

/// Usine d'environ `buildings` bâtiments à partir de `origin` : des chaînes de
/// production identiques (découpe, rotation, empilage, peinture, poubelle) nourries par
/// des stockages. Contrairement aux anneaux et aux lignes, elle contient des machines, et
/// des convoyeurs qui refoulent devant les plus lentes.
pub fn add_factory(world: &mut SimWorld, origin: TilePos, buildings: usize) {
    let count = (buildings / BUILDINGS_PER_LINE).max(1) as i32;
    let columns = 2 * count.isqrt().max(1);
    let shape = ShapeDef::from_short_key("CuRuSuWu").expect("forme valide");
    let shape = Item::Shape(world.registry.intern(shape));
    for i in 0..count {
        let x = origin.x + (i % columns) * LINE_PITCH.0;
        let y = origin.y + (i / columns) * LINE_PITCH.1;
        production_line(world, x, y, shape);
    }
}

fn production_line(world: &mut SimWorld, x: i32, y: i32, shape: Item) {
    use BuildingKind::{Cutter, Painter, Rotater, Stacker, Trash};
    let up = Rotation::R0;
    let at = |dy| TilePos::new(x, y + dy);
    source(world, at(20), up, shape);
    column(world, x, y + 19, y + 12);
    column(world, x + 1, y + 19, y + 12);
    place(world, Cutter, Variant::Default, at(11), up);
    column(world, x, y + 10, y + 8);
    column(world, x + 1, y + 10, y + 8);
    place(world, Rotater, Variant::Default, at(7), up);
    place(world, Rotater, Variant::Ccw, TilePos::new(x + 1, y + 7), up);
    column(world, x, y + 6, y + 4);
    column(world, x + 1, y + 6, y + 4);
    place(world, Stacker, Variant::Default, at(3), up);
    column(world, x, y + 2, y - 10);
    // Le peintre, tourné vers le haut, reçoit la couleur par la gauche.
    place(world, Painter, Variant::Default, at(-11), Rotation::R270);
    let paint = TilePos::new(x - 6, y - 12);
    source(world, paint, Rotation::R90, Item::Color(Color::Red));
    for dx in 1..6 {
        belt(world, paint.x + dx, paint.y, Rotation::R90);
    }
    column(world, x, y - 13, y - 30);
    place(world, Trash, Variant::Default, at(-31), up);
}

/// `rows` circuits de 20 portes en série, alternativement des portes NON et des
/// processeurs virtuels de rotation, chacun alimenté par un émetteur constant.
pub fn add_circuits(world: &mut SimWorld, origin: TilePos, rows: i32) {
    let shape = ShapeDef::from_short_key("CuRuSuWu").expect("forme valide");
    let shape = Item::Shape(world.registry.intern(shape));
    for row in 0..rows {
        let (signal, kind, variant) = if row % 2 == 0 {
            (Item::Bool(true), BuildingKind::LogicGate, Variant::Not)
        } else {
            (shape, BuildingKind::VirtualProcessor, Variant::Rotate)
        };
        let start = TilePos::new(origin.x, origin.y + 2 * row);
        let emitter = Placement::new(BuildingKind::ConstantSignal, start, Rotation::R90)
            .with_config(Some(signal));
        world
            .apply(SimCommand::Place(emitter))
            .expect("tuile libre");
        for x in 1..=20 {
            let tile = TilePos::new(start.x + x, start.y);
            place(world, kind, variant, tile, Rotation::R90);
        }
    }
}
