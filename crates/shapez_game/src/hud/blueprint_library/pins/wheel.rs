//! Roue des plans épinglés : elle s'ouvre autour du curseur tant que la touche est maintenue.
//! Un secteur par plan ; la direction du curseur choisit, relâcher la touche prend le plan.
//!
//! L'interface de Bevy ne dessine pas de secteurs : l'anneau et le secteur visé sont deux
//! images blanches, teintées, et la seconde tourne vers le plan visé.

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    picking::hover::Hovered,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use shapez_save::blueprints::library::MAX_PINS;

use crate::{
    AppState,
    hud::blueprint_library::thumbnail,
    hud::hud_scale::{HudScale, ScaledNode},
    persistence::settings::{BlueprintAccess, Settings},
    ui_kit::{colors, font, text},
};

use super::{Library, PinsOpen, icon, pin_number};

/// Rayons, en pixels CSS : bord, creux et disque du nom.
const OUTER: f32 = 108.0;
const INNER: f32 = 42.0;
const HUB: f32 = 38.0;
/// Distance des aperçus au centre, et leur taille.
const ICONS: f32 = 76.0;
const ICON: f32 = 36.0;
/// Écart entre deux secteurs.
const GAP: f32 = 3.0;
/// Côté des images ; la roue en fait environ autant sur un écran de 1200 pixels de haut.
const IMAGE: u32 = 512;
/// Distance au centre en deçà de laquelle aucun plan n'est visé.
const DEAD_ZONE: f32 = 18.0;

/// Roue ouverte.
#[derive(Resource, Debug, Default)]
pub(super) struct Wheel {
    /// Centre, en pixels de la fenêtre.
    center: Vec2,
    /// Emplacements montrés, un par secteur, à partir du haut et dans le sens horaire.
    pins: Vec<u8>,
    /// Secteur visé.
    aimed: Option<usize>,
}

impl Wheel {
    pub(super) fn aimed_pin(&self) -> Option<u8> {
        self.pins.get(self.aimed?).copied()
    }

    /// Roue où le curseur vise le plan à cet emplacement.
    #[cfg(test)]
    pub(super) fn aiming_at(pin: u8) -> Self {
        Self {
            pins: vec![pin],
            aimed: Some(0),
            ..default()
        }
    }
}

/// Racine de la roue, sur tout l'écran.
#[derive(Component, Debug)]
struct WheelRoot;

/// Secteur visé.
#[derive(Component, Debug)]
struct Wedge;

/// Nom du plan visé, au centre.
#[derive(Component, Debug)]
struct AimedName;

pub(super) fn build(app: &mut App) {
    app.init_resource::<Wheel>().add_systems(
        Update,
        sync.before(thumbnail::fill)
            .run_if(in_state(AppState::InGame)),
    );
}

/// Secteur visé par un curseur à `offset` du centre, parmi `count`.
fn aimed_sector(offset: Vec2, dead_zone: f32, count: usize) -> Option<usize> {
    if count == 0 || offset.length() < dead_zone {
        return None;
    }
    // 0 vers le haut, dans le sens horaire.
    let turn = (offset.x.atan2(-offset.y) / TAU).rem_euclid(1.0);
    Some((turn * count as f32).round() as usize % count)
}

/// Centre de la roue pour qu'elle tienne dans l'écran, sans marge si celui-ci est trop petit.
fn fitting_center(cursor: Vec2, radius: f32, screen: Vec2) -> Vec2 {
    let margin = Vec2::splat(radius).min(screen / 2.0);
    cursor.clamp(margin, screen - margin)
}

/// Opacité au point `p` (rayon 1 au bord) d'un anneau de `count` secteurs, le premier
/// centré en haut ; `only_first` ne dessine que lui. `pixel` est la taille d'un pixel.
fn sector_alpha(p: Vec2, count: usize, only_first: bool, pixel: f32) -> f32 {
    let r = p.length();
    let (inner, hub) = (INNER / OUTER, HUB / OUTER);
    let edge = |distance: f32| (distance / pixel + 0.5).clamp(0.0, 1.0);
    if !only_first && r < (inner + hub) / 2.0 {
        return edge(hub - r);
    }
    let step = TAU / count as f32;
    let angle = p.x.atan2(-p.y);
    let nearest = (angle / step).round();
    if only_first && (nearest as i32).rem_euclid(count as i32) != 0 {
        return 0.0;
    }
    let mut distance = (1.0 - r).min(r - inner);
    if count > 1 {
        // Distance au rayon qui sépare du secteur voisin.
        let to_side = step / 2.0 - (angle - nearest * step).abs();
        distance = distance.min(r * to_side.min(PI / 2.0).sin() - GAP / OUTER / 2.0);
    }
    edge(distance)
}

fn image(count: usize, only_first: bool) -> Image {
    let half = IMAGE as f32 / 2.0;
    let mut data = Vec::with_capacity((IMAGE * IMAGE * 4) as usize);
    for y in 0..IMAGE {
        for x in 0..IMAGE {
            let p = (Vec2::new(x as f32, y as f32) + 0.5 - half) / half;
            let alpha = sector_alpha(p, count, only_first, 1.0 / half);
            data.extend([255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: IMAGE,
            height: IMAGE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Ouvre, ferme et met à jour la roue.
fn sync(
    mut commands: Commands,
    open: Res<PinsOpen>,
    settings: Res<Settings>,
    library: Res<Library>,
    scale: Option<Res<HudScale>>,
    window: Option<Single<&Window>>,
    images: Option<ResMut<Assets<Image>>>,
    mut wheel: ResMut<Wheel>,
    roots: Query<Entity, With<WheelRoot>>,
    wedge: Option<Single<(&mut UiTransform, &mut Visibility), With<Wedge>>>,
    name: Option<Single<&mut Text, With<AimedName>>>,
) {
    let wanted = open.0 && settings.pins_access() == BlueprintAccess::Wheel;
    if !wanted {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    let (Some(window), Some(scale), Some(mut images)) = (window, scale, images) else {
        return;
    };
    let screen = Vec2::new(window.width(), window.height());
    let cursor = window.cursor_position();
    if roots.is_empty() {
        wheel.center = fitting_center(cursor.unwrap_or(screen / 2.0), OUTER * scale.0, screen);
        wheel.pins = (0..MAX_PINS)
            .filter(|&pin| library.0.pinned(pin).is_some())
            .collect();
        wheel.aimed = None;
        spawn(&mut commands, &mut images, &library, &wheel, *scale);
        return;
    }
    let count = wheel.pins.len();
    wheel.aimed = cursor.and_then(|at| aimed_sector(at - wheel.center, DEAD_ZONE * scale.0, count));
    if let Some(wedge) = wedge {
        let (mut transform, mut visibility) = wedge.into_inner();
        visibility.set_if_neq(if wheel.aimed.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some(aimed) = wheel.aimed {
            let rotation = Rot2::turn_fraction(aimed as f32 / count as f32);
            if transform.rotation != rotation {
                transform.rotation = rotation;
            }
        }
    }
    if let Some(name) = name {
        let wanted = wheel
            .aimed_pin()
            .and_then(|pin| library.0.pinned(pin))
            .map_or("", |entry| &entry.name);
        let mut name = name.into_inner();
        if name.0 != wanted {
            wanted.clone_into(&mut name.0);
        }
    }
}

fn spawn(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    library: &Library,
    wheel: &Wheel,
    scale: HudScale,
) {
    let count = wheel.pins.len();
    let layer = |image: Handle<Image>, color: Color| {
        (
            ImageNode::new(image).with_color(color),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Pickable::IGNORE,
        )
    };
    let root = commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            WheelRoot,
            // Tout l'écran prend la souris : la carte ne doit rien poser ni déplacer.
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            // Au-dessus du reste du HUD, sous les notifications.
            GlobalZIndex(400),
        ))
        .id();
    let corner = wheel.center - OUTER * scale.0;
    let disc = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(corner.x),
                top: px(corner.y),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(2.0 * OUTER);
                n.height = s.px(2.0 * OUTER);
            }),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let dark = Color::srgba_u8(0x33, 0x34, 0x38, 225);
    commands.spawn((layer(images.add(image(count, false)), dark), ChildOf(disc)));
    commands.spawn((
        Wedge,
        layer(images.add(image(count, true)), colors::BLUE),
        UiTransform::default(),
        Visibility::Hidden,
        ChildOf(disc),
    ));
    for (i, &pin) in wheel.pins.iter().enumerate() {
        let Some(entry) = library.0.pinned(pin) else {
            continue;
        };
        let direction = Rot2::turn_fraction(i as f32 / count as f32) * Vec2::NEG_Y;
        let at = Vec2::splat(OUTER) + direction * ICONS - ICON / 2.0;
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.left = s.px(at.x);
                n.top = s.px(at.y);
                n.width = s.px(ICON);
                n.height = s.px(ICON);
            }),
            Pickable::IGNORE,
            children![
                (icon(entry, ICON), Pickable::IGNORE),
                (
                    text(pin_number(pin), font::SMALL * 0.8, Color::WHITE),
                    TextLayout::no_wrap(),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.right = s.px(-7.0);
                        n.bottom = s.px(-6.0);
                    }),
                    Pickable::IGNORE,
                ),
            ],
            ChildOf(disc),
        ));
    }
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            let (offset, side) = (s.px(OUTER - 0.85 * HUB), s.px(1.7 * HUB));
            n.left = offset;
            n.top = offset;
            n.width = side;
            n.height = side;
        }),
        Pickable::IGNORE,
        children![(
            AimedName,
            text("", font::SMALL, Color::WHITE),
            TextLayout::justify(Justify::Center),
            Pickable::IGNORE,
        )],
        ChildOf(disc),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_direction_aims_at_a_sector() {
        let aim = |x, y, count| aimed_sector(Vec2::new(x, y), 10.0, count);
        // L'axe vertical de la fenêtre descend.
        assert_eq!(aim(0.0, -50.0, 4), Some(0));
        assert_eq!(aim(50.0, 0.0, 4), Some(1));
        assert_eq!(aim(0.0, 50.0, 4), Some(2));
        assert_eq!(aim(-50.0, 0.0, 4), Some(3));
        // Juste à gauche du haut, encore le premier secteur.
        assert_eq!(aim(-5.0, -50.0, 4), Some(0));
        assert_eq!(aim(-50.0, 3.0, 1), Some(0));
        assert_eq!(aim(3.0, 3.0, 4), None);
        assert_eq!(aim(50.0, 0.0, 0), None);
    }

    #[test]
    fn the_wheel_stays_on_screen() {
        let screen = Vec2::new(800.0, 600.0);
        assert_eq!(
            fitting_center(Vec2::new(5.0, 590.0), 200.0, screen),
            Vec2::new(200.0, 400.0)
        );
        // Écran plus petit que la roue : au milieu.
        assert_eq!(fitting_center(Vec2::ZERO, 900.0, screen), screen / 2.0);
    }

    #[test]
    fn sectors_are_separated_and_the_wedge_is_the_first_one() {
        let alpha = |x, y, first| sector_alpha(Vec2::new(x, y), 2, first, 0.01);
        assert_eq!(alpha(0.0, -0.7, false), 1.0);
        assert_eq!(alpha(0.0, 0.7, false), 1.0);
        assert_eq!(alpha(0.7, 0.0, false), 0.0);
        assert_eq!(alpha(0.0, -0.7, true), 1.0);
        assert_eq!(alpha(0.0, 0.7, true), 0.0);
        assert_eq!(alpha(0.0, 0.0, false), 1.0);
        assert_eq!(alpha(0.0, 0.0, true), 0.0);
        // Un seul plan : un anneau entier.
        assert_eq!(sector_alpha(Vec2::new(0.0, 0.7), 1, true, 0.01), 1.0);
    }
}
