//! Repères du tutoriel sur la carte (`draw` de `interactive_tutorial.js`), une fois le
//! bâtiment demandé en main : la tuile où le poser, ou le trajet des convoyeurs.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite::Anchor,
};
use shapez_core::{Rotation, TilePos};
use shapez_sim::{building::Building, units::SECOND};

use super::{CurrentStep, TutorialSet, TutorialStep, steps};
use crate::{
    AppState,
    i18n::t,
    input::camera::{TILE_SIZE, tile_to_world},
    input::placement_ui::{GHOST_Z, PlacementSet, PlacementState},
    persistence::settings::Settings,
    render::overlays::{ZoomedLabel, smooth_pulse},
    sim::Sim,
    theme::ThemeId,
};

/// Vert des repères (`rgb(74, 237, 134)`).
const GREEN: Color = Color::srgb_u8(74, 237, 134);
/// Au-dessus du fantôme et de ses flèches : le JS dessine le tutoriel en dernier.
const GUIDE_Z: f32 = GHOST_Z + 2.0;
/// Rayon des coins et épaisseur du trait d'une tuile à remplir.
const CORNER: f32 = 3.0;
const STROKE: f32 = 2.0;
/// Côté d'une flèche du trajet.
const ARROW: f32 = 12.0;
/// Pixels des images par unité monde.
const RESOLUTION: f32 = 4.0;
/// Taille du texte (`15px GameFont`).
const FONT_SIZE: f32 = 15.0;

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        draw_guides
            .after(PlacementSet)
            .after(TutorialSet)
            .run_if(in_state(AppState::InGame)),
    );
}

/// Forme d'un repère.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Fond d'une tuile, aux coins arrondis.
    TileFill,
    /// Son contour.
    TileStroke,
    /// Morceau droit du trajet.
    Band,
    /// Triangle qui pointe vers le haut.
    Arrow,
}

/// Repère à dessiner, en unités monde.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Guide {
    shape: Shape,
    center: Vec2,
    size: Vec2,
    /// Angle dans le sens horaire, en degrés.
    degrees: f32,
    alpha: f32,
}

/// Tuile à remplir, qui gonfle avec `pulse` (0 à 1).
fn tile_guides(tile: TilePos, pulse: f32) -> [Guide; 2] {
    let guide = |shape, size, alpha| Guide {
        shape,
        center: tile_to_world(tile.x as f32 + 0.5, tile.y as f32 + 0.5),
        size: Vec2::splat(size + 4.0 * pulse),
        degrees: 0.0,
        alpha,
    };
    [
        guide(Shape::TileFill, TILE_SIZE, 0.5 - 0.2 * pulse),
        guide(Shape::TileStroke, TILE_SIZE + STROKE, 1.0),
    ]
}

/// Trajet de l'extracteur au hub : une bande en L et une flèche par tuile, qui avance
/// d'une tuile à chaque tour de `progress` (0 à 1).
fn belt_guides(miner: &Building, pulse: f32, progress: f32) -> Vec<Guide> {
    let origin = Vec2::new(miner.origin.x as f32, miner.origin.y as f32);
    // En tuiles : sortie de l'extracteur, coude, puis bord du hub.
    let upward = miner.rotation == Rotation::R0;
    let (start, corner, end) = if upward {
        (
            origin + Vec2::new(0.5, 0.0),
            Vec2::new(origin.x + 0.5, 0.5),
            Vec2::new(-2.1, 0.5),
        )
    } else {
        (
            origin + Vec2::new(1.0, 0.5),
            Vec2::new(-0.5, origin.y + 0.5),
            Vec2::new(-0.5, 2.1),
        )
    };
    let mut guides = Vec::new();
    // La bande fait une demi-tuile de large ; seul le premier morceau couvre le coude,
    // pour ne pas doubler l'opacité.
    let quarter = 0.25;
    let first = (corner - start).normalize_or_zero();
    let second = (end - corner).normalize_or_zero();
    for (from, to) in [
        (start, corner + first * quarter),
        (corner + second * quarter, end),
    ] {
        let along = (to - from).abs();
        let size = if along.x > along.y {
            Vec2::new(along.x, 2.0 * quarter)
        } else {
            Vec2::new(2.0 * quarter, along.y)
        };
        let center = (from + to) / 2.0;
        guides.push(Guide {
            shape: Shape::Band,
            center: tile_to_world(center.x, center.y),
            size: size * TILE_SIZE,
            degrees: 0.0,
            alpha: 0.1 + 0.1 * pulse,
        });
    }
    // Comme dans le JS, les sens sont fixes : vers le haut puis vers la droite, ou
    // l'inverse.
    let (up, right) = ((0.0, Vec2::NEG_Y), (90.0, Vec2::X));
    let (before, after) = if upward { (up, right) } else { (right, up) };
    // Recul jusqu'au départ de la première flèche : le milieu de la tuile, dont `start`
    // est au bord, ou le coude.
    for (from, to, step, back, (degrees, forward)) in [
        (start, corner, first, 0.5, before),
        (corner, end, second, 1.0, after),
    ] {
        let count = ((to - from).length().ceil() - 1.0).max(0.0) as u32;
        for i in 1..=count {
            let center = from + step * i as f32 + forward * (progress - back);
            guides.push(Guide {
                shape: Shape::Arrow,
                center: tile_to_world(center.x, center.y),
                size: Vec2::splat(ARROW),
                degrees,
                alpha: 1.0,
            });
        }
    }
    guides
}

/// Point de départ (ligne de base) et angle du texte « Maintenez et faites glisser ».
fn drag_text_transform(miner: &Building) -> Transform {
    let origin = tile_to_world(miner.origin.x as f32, miner.origin.y as f32);
    let (offset, degrees) = if miner.rotation == Rotation::R0 {
        (Vec2::new(-2.0, 10.0), 90.0_f32)
    } else {
        (Vec2::new(40.0, -50.0), 0.0)
    };
    Transform::from_translation((origin + offset).extend(GUIDE_Z + 0.1))
        .with_rotation(Quat::from_rotation_z(degrees.to_radians()))
}

/// Images des formes, blanches : la couleur vient du sprite.
struct GuideImages {
    fill: Handle<Image>,
    stroke: Handle<Image>,
    arrow: Handle<Image>,
}

impl GuideImages {
    fn new(images: &mut Assets<Image>) -> Self {
        // Distance au bord d'un carré arrondi de la taille d'une tuile.
        let border = |p: Vec2| {
            let q = p.abs() - Vec2::splat(TILE_SIZE / 2.0 - CORNER);
            q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - CORNER
        };
        // Triangle de `makeLockIndicatorSprite`, contour compris.
        let arrow = |p: Vec2| p.y >= -3.25 && p.y <= 3.5 - p.x.abs() * 6.75 / 5.0;
        Self {
            fill: images.add(mask(TILE_SIZE, |p| border(p) <= 0.0)),
            stroke: images.add(mask(TILE_SIZE + STROKE, |p| {
                border(p).abs() <= STROKE / 2.0
            })),
            arrow: images.add(mask(ARROW, arrow)),
        }
    }

    fn get(&self, shape: Shape) -> Handle<Image> {
        match shape {
            Shape::TileFill => self.fill.clone(),
            Shape::TileStroke => self.stroke.clone(),
            Shape::Arrow => self.arrow.clone(),
            Shape::Band => Handle::default(),
        }
    }
}

/// Image blanche de `side` unités de côté, opaque là où `inside` est vrai (coordonnées
/// depuis le centre, y vers le haut), au bord lissé.
fn mask(side: f32, inside: impl Fn(Vec2) -> bool) -> Image {
    const SAMPLES: u32 = 4;
    let pixels = (side * RESOLUTION) as u32;
    let step = 1.0 / (RESOLUTION * SAMPLES as f32);
    let at = |i: u32| (i as f32 + 0.5) * step - side / 2.0;
    let mut data = Vec::with_capacity(4 * (pixels * pixels) as usize);
    for y in 0..pixels {
        for x in 0..pixels {
            let covered = (0..SAMPLES * SAMPLES)
                .filter(|i| {
                    let (sx, sy) = (i % SAMPLES, i / SAMPLES);
                    inside(Vec2::new(at(x * SAMPLES + sx), -at(y * SAMPLES + sy)))
                })
                .count() as u32;
            data.extend([255, 255, 255, (255 * covered / (SAMPLES * SAMPLES)) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: pixels,
            height: pixels,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Sprite d'un repère, réutilisé d'une image à l'autre.
#[derive(Component, Debug)]
struct GuideSprite;

#[derive(Component, Debug)]
struct DragText;

fn draw_guides(
    mut commands: Commands,
    time: Res<Time<Real>>,
    step: Res<CurrentStep>,
    state: Res<PlacementState>,
    settings: Res<Settings>,
    mut sim: ResMut<Sim>,
    mut images: ResMut<Assets<Image>>,
    mut guide_images: Local<Option<GuideImages>>,
    mut sprites: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (With<GuideSprite>, Without<DragText>),
    >,
    mut texts: Query<(Entity, &mut Transform, &mut TextColor), With<DragText>>,
) {
    let pulse = smooth_pulse(sim.time() as f32 / SECOND as f32);
    let step = step
        .0
        .filter(|s| state.selected.is_some() && s.highlighted_building() == state.selected);
    let mut guides = Vec::new();
    let mut miner = None;
    match step {
        Some(TutorialStep::Extractor) => {
            // Lire la carte peut générer des chunks, ce qui ne change pas la partie.
            let circle = steps::closest_circle(&mut sim.bypass_change_detection().0);
            guides.extend(circle.into_iter().flat_map(|t| tile_guides(t, pulse)));
        }
        Some(TutorialStep::Conveyor) => {
            miner = steps::miner_to_connect(&sim);
            if let Some(miner) = &miner {
                let progress = (time.elapsed_secs() * 1.5).fract();
                guides = belt_guides(miner, pulse, progress);
            }
        }
        Some(TutorialStep::PlaceTrash) => {
            guides.extend(steps::cutter_waste_tiles(&sim).flat_map(|t| tile_guides(t, pulse)));
        }
        _ => {}
    }

    let mut pool = sprites.iter_mut();
    for (i, guide) in guides.iter().enumerate() {
        let guide_images = guide_images.get_or_insert_with(|| GuideImages::new(&mut images));
        let sprite = Sprite {
            image: guide_images.get(guide.shape),
            color: GREEN.with_alpha(guide.alpha),
            custom_size: Some(guide.size),
            ..default()
        };
        // Dans l'ordre de dessin du JS.
        let z = GUIDE_Z + i as f32 * 1e-4;
        let transform = Transform::from_translation(guide.center.extend(z))
            .with_rotation(Quat::from_rotation_z(-guide.degrees.to_radians()));
        if let Some((mut s, mut t, mut visibility)) = pool.next() {
            *s = sprite;
            *t = transform;
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            commands.spawn((
                GuideSprite,
                DespawnOnExit(AppState::InGame),
                sprite,
                transform,
            ));
        }
    }
    for (_, _, mut visibility) in pool {
        visibility.set_if_neq(Visibility::Hidden);
    }

    let Some(miner) = miner else {
        for (text, ..) in &texts {
            commands.entity(text).despawn();
        }
        return;
    };
    let transform = drag_text_transform(&miner);
    // `map.tutorialDragText`.
    let color = TextColor(match settings.theme {
        ThemeId::Dark | ThemeId::Oled => GREEN,
        ThemeId::Light => Color::srgb_u8(30, 40, 60),
    });
    if let Ok((_, mut t, mut c)) = texts.single_mut() {
        (t.translation, t.rotation) = (transform.translation, transform.rotation);
        c.set_if_neq(color);
    } else {
        commands.spawn((
            DragText,
            DespawnOnExit(AppState::InGame),
            Text2d::new(t("ingame.interactiveTutorial.hints.1_2_hold_and_drag")),
            ZoomedLabel { size: FONT_SIZE },
            TextFont::default(),
            color,
            // Bord gauche de la ligne de base : la ligne fait 1,2 fois la police, et la
            // base est à une police de son sommet.
            Anchor(Vec2::new(-0.5, 0.5 - 1.0 / 1.2)),
            transform,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapez_sim::{building::BuildingKind, placement::Placement};

    fn miner(x: i32, y: i32, rotation: Rotation) -> Building {
        Placement::new(BuildingKind::Miner, TilePos::new(x, y), rotation).building()
    }

    fn arrows(guides: &[Guide]) -> Vec<(Vec2, f32)> {
        let arrows = guides.iter().filter(|g| g.shape == Shape::Arrow);
        arrows.map(|g| (g.center / TILE_SIZE, g.degrees)).collect()
    }

    #[test]
    fn an_upward_miner_is_joined_from_the_left_of_the_hub() {
        let guides = belt_guides(&miner(-5, 3, Rotation::R0), 0.0, 0.0);
        // Monte de (-5, 3) jusqu'à la rangée 0, puis part à droite vers le hub.
        assert_eq!(
            arrows(&guides),
            [
                (Vec2::new(-4.5, -2.5), 0.0),
                (Vec2::new(-4.5, -1.5), 0.0),
                (Vec2::new(-4.5, -0.5), 90.0),
                (Vec2::new(-3.5, -0.5), 90.0),
            ]
        );
    }

    #[test]
    fn the_two_bands_do_not_overlap() {
        let guides = belt_guides(&miner(-6, 6, Rotation::R90), 1.0, 0.0);
        let bands: Vec<Rect> = guides
            .iter()
            .filter(|g| g.shape == Shape::Band)
            .map(|g| Rect::from_center_size(g.center, g.size))
            .collect();
        assert_eq!(bands.len(), 2);
        assert!(bands[0].intersect(bands[1]).is_empty());
    }

    #[test]
    fn a_tile_guide_swells_and_fades_with_the_pulse() {
        let [fill, stroke] = tile_guides(TilePos::new(-3, 4), 1.0);
        assert_eq!(fill.center, tile_to_world(-2.5, 4.5));
        assert_eq!(fill.size, Vec2::splat(TILE_SIZE + 4.0));
        assert!((fill.alpha - 0.3).abs() < 1e-6);
        assert_eq!(stroke.alpha, 1.0);
    }
}
