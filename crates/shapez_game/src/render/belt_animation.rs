//! Animation des convoyeurs : les flèches défilent dans le sens des items (port de
//! `BeltSystem.drawChunk` et `BeltUnderlaysSystem.drawChunk`).
//!
//! Le JS choisit l'une des 14 images de `sprites/belt/built/` selon le temps réel
//! (`realtimeNow`, qui avance aussi en pause et ne suit pas la vitesse de jeu) et la
//! vitesse des convoyeurs (amélioration comprise, plafonnée à 10 items/s). Une image
//! fait avancer les flèches d'un quatorzième de leur écart : elles suivent les items.
//!
//! Avec « convoyeurs simplifiés », seul le chemin survolé est animé ; les autres
//! restent sur la première image. Les sous-couches des équilibreurs et lecteurs sont
//! toujours animées.

use bevy::prelude::*;
use shapez_sim::{
    building::{Layer, belt_variant},
    placement::BuildingId,
    units::IMPROVEMENT_ONE,
};

use crate::{
    AppState, hud::wires_ui::ActiveLayer, input::placement_ui::PlacementState,
    persistence::settings::Settings, sim::Sim,
};

/// `BELT_ANIM_COUNT`.
pub const FRAME_COUNT: usize = 14;
/// `globalConfig.beltSpeedItemsPerSecond`.
const BELT_ITEMS_PER_SECOND: f64 = 2.0;
/// `globalConfig.itemSpacingOnBelts`.
const ITEM_SPACING: f64 = 0.63;
/// « 126 / 42 is the exact animation speed of the png animation ».
const PNG_SPEED: f64 = 126.0 / 42.0;
/// Au-delà, les flèches sembleraient reculer (« Limit speed to avoid belts going
/// backwards »).
const MAX_SPEED: f64 = 10.0;

/// Image de l'animation à montrer après `seconds` de temps réel, pour une amélioration
/// des convoyeurs `belt` en dix-millièmes (`animationIndex % BELT_ANIM_COUNT`).
pub fn belt_frame(seconds: f64, belt: u64) -> usize {
    let speed = (BELT_ITEMS_PER_SECOND * belt as f64 / IMPROVEMENT_ONE as f64).min(MAX_SPEED);
    let index = (seconds * speed * FRAME_COUNT as f64 * PNG_SPEED * ITEM_SPACING).floor();
    (index.max(0.0) as u64 % FRAME_COUNT as u64) as usize
}

/// Chemin d'une image de l'animation, pour une forme de convoyeur (`belt_variant`).
pub fn frame_path(rotation_variant: u8, frame: usize) -> String {
    let shape = match rotation_variant {
        belt_variant::LEFT => "left",
        belt_variant::RIGHT => "right",
        _ => "forward",
    };
    format!("sprites/belt/built/{shape}_{frame}.png")
}

/// Sprite de convoyeur animé : un convoyeur (`belt`) ou la sous-couche d'un bâtiment
/// (`None`, toujours droite et toujours animée).
#[derive(Component, Debug, Clone, Copy)]
pub struct AnimatedBelt {
    pub belt: Option<BuildingId>,
    pub rotation_variant: u8,
}

/// Images chargées une fois : `[forme][image]`, formes droite, gauche, droite-virage.
#[derive(Resource, Debug)]
struct Frames([[Handle<Image>; FRAME_COUNT]; 3]);

fn shape_index(rotation_variant: u8) -> usize {
    match rotation_variant {
        belt_variant::LEFT => 1,
        belt_variant::RIGHT => 2,
        _ => 0,
    }
}

#[derive(Debug, Default)]
pub struct BeltAnimationPlugin;

impl Plugin for BeltAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_frames)
            .add_systems(PostUpdate, animate.run_if(in_state(AppState::InGame)));
    }
}

fn load_frames(mut commands: Commands, assets: Res<AssetServer>) {
    let shape = |variant: u8| std::array::from_fn(|i| assets.load(frame_path(variant, i)));
    commands.insert_resource(Frames([
        shape(belt_variant::STRAIGHT),
        shape(belt_variant::LEFT),
        shape(belt_variant::RIGHT),
    ]));
}

fn animate(
    time: Res<Time<Real>>,
    sim: Res<Sim>,
    frames: Option<Res<Frames>>,
    settings: Option<Res<Settings>>,
    placement: Option<Res<PlacementState>>,
    layer: Option<Res<ActiveLayer>>,
    mut belts: Query<(&AnimatedBelt, &mut Sprite)>,
) {
    let Some(frames) = frames else {
        return;
    };
    let frame = belt_frame(time.elapsed_secs_f64(), sim.hub.upgrades().belt);
    // Convoyeurs simplifiés : chemin survolé, sur la couche normale seulement.
    let simplified = settings.is_some_and(|s| s.simplified_belts);
    let hovered = simplified
        .then(|| {
            placement
                .and_then(|p| p.cursor_tile)
                .filter(|_| layer.is_none_or(|l| l.0 == Layer::Regular))
                .and_then(|tile| sim.buildings.at(tile))
                .and_then(|id| sim.factory.path_of(id))
        })
        .flatten();
    for (belt, mut sprite) in &mut belts {
        let moving = match belt.belt {
            Some(id) if simplified => hovered.is_some_and(|path| {
                sim.factory
                    .path_of(id)
                    .is_some_and(|own| std::ptr::eq(own, path))
            }),
            _ => true,
        };
        let image = &frames.0[shape_index(belt.rotation_variant)][if moving { frame } else { 0 }];
        if sprite.image != *image {
            sprite.image = image.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_the_js_formula() {
        // Vitesse de base (2 items/s) : 14 × 3 × 0,63 × 2 = 52,92 images par seconde.
        assert_eq!(belt_frame(0.0, IMPROVEMENT_ONE), 0);
        assert_eq!(belt_frame(1.0 / 52.92 + 1e-6, IMPROVEMENT_ONE), 1);
        assert_eq!(belt_frame(1.0, IMPROVEMENT_ONE), 52 % FRAME_COUNT);
        // Deux fois plus rapide avec l'amélioration ×2.
        assert_eq!(belt_frame(0.5, 2 * IMPROVEMENT_ONE), 52 % FRAME_COUNT);
        // Plafonnée à 10 items/s.
        assert_eq!(
            belt_frame(1.0, 100 * IMPROVEMENT_ONE),
            belt_frame(1.0, 5 * IMPROVEMENT_ONE)
        );
    }

    #[test]
    fn arrows_advance_one_frame_at_a_time() {
        // Les images se suivent dans l'ordre (les flèches avancent, ne reculent pas).
        let mut last = belt_frame(0.0, IMPROVEMENT_ONE);
        for step in 1..2000 {
            let now = belt_frame(f64::from(step) / 1000.0, IMPROVEMENT_ONE);
            assert!(
                now == last || now == (last + 1) % FRAME_COUNT,
                "{last} → {now}"
            );
            last = now;
        }
    }

    #[test]
    fn frame_paths_match_res_raw() {
        assert_eq!(
            frame_path(belt_variant::STRAIGHT, 0),
            "sprites/belt/built/forward_0.png"
        );
        assert_eq!(
            frame_path(belt_variant::LEFT, 13),
            "sprites/belt/built/left_13.png"
        );
        assert_eq!(
            frame_path(belt_variant::RIGHT, 7),
            "sprites/belt/built/right_7.png"
        );
    }
}
