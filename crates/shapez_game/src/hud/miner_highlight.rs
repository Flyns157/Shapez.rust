//! Groupe d'extracteurs survolé, port de `hud/parts/miner_highlight.js` : quand le
//! curseur passe sur un extracteur chaînable posé sur une ressource, chaque extracteur
//! de son groupe est assombri (`map.connectedMiners.overlay`), et une infobulle à côté
//! du curseur donne le débit du groupe, son nombre d'extracteurs et, si ce débit dépasse
//! celui d'un convoyeur, la limite qu'il ne peut franchir.
//!
//! Rien ne s'affiche sur la couche wires ni en vue d'ensemble.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    window::PrimaryWindow,
};
use shapez_sim::{building::Layer, placement::BuildingId, units::Upgrades};

use crate::{
    AppState,
    hud::{
        building_info::{belt_speed, format_items_per_second, per_second},
        hud_scale::{HudScale, ScaledFont, ScaledNode},
        hud_toggle::KeepWithHiddenHud,
        wires_ui::ActiveLayer,
    },
    i18n::{t, tf},
    input::camera::{TILE_SIZE, Zoom, tile_to_world},
    input::placement_ui::{PlacementSet, PlacementState},
    sim::Sim,
};

/// Au-dessus des bâtiments et de leurs items, sous leurs overlays (pourcentage
/// d'utilisation compris).
const HIGHLIGHT_Z: f32 = 7.5;

/// Pixel du JS (tuile de 32) vers l'unité monde.
fn px(v: f32) -> f32 {
    v / 32.0 * TILE_SIZE
}

/// `map.connectedMiners` (identique dans les deux thèmes).
const OVERLAY: Color = Color::srgba(40.0 / 255.0, 50.0 / 255.0, 60.0 / 255.0, 0.5);
const BACKGROUND: Color = Color::srgba(40.0 / 255.0, 50.0 / 255.0, 60.0 / 255.0, 0.8);
const TEXT: Color = Color::WHITE;
const TEXT_SECONDARY: Color = Color::srgba(1.0, 1.0, 1.0, 0.6);
const TEXT_CAPPED: Color = Color::srgb(239.0 / 255.0, 80.0 / 255.0, 114.0 / 255.0);

/// Case assombrie d'un extracteur du groupe.
#[derive(Component, Debug)]
struct HighlightCell;

/// Infobulle du groupe et ses trois lignes.
#[derive(Component, Debug)]
struct Tooltip;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum TooltipLine {
    Throughput,
    Count,
    Limit,
}

#[derive(Debug, Default)]
pub struct MinerHighlightPlugin;

impl Plugin for MinerHighlightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_tooltip)
            .add_systems(
                Update,
                update_highlight
                    .after(PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Ce que dit l'infobulle d'un groupe de `count` extracteurs.
#[derive(Debug, Clone, PartialEq)]
struct Summary {
    throughput: String,
    count: String,
    /// Limite du convoyeur, quand le groupe extrait plus qu'il ne peut emporter.
    limit: Option<String>,
}

fn summary(count: usize, upgrades: &Upgrades) -> Summary {
    let throughput = count as f64 * per_second(upgrades.miner_duration());
    let throughput = (throughput * 100.0).round() / 100.0;
    let max = belt_speed(upgrades);
    Summary {
        throughput: format_items_per_second(throughput, false),
        count: if count == 1 {
            t("ingame.connectedMiners.one_miner")
        } else {
            tf(
                "ingame.connectedMiners.n_miners",
                &[("amount", &count.to_string())],
            )
        },
        limit: (throughput > max).then(|| {
            tf(
                "ingame.connectedMiners.limited_items",
                &[("max_throughput", &format_items_per_second(max, false))],
            )
        }),
    }
}

fn spawn_tooltip(mut commands: Commands) {
    let line = |kind, size, color| {
        (
            kind,
            Text::new(""),
            TextFont {
                weight: FontWeight::BOLD,
                ..default()
            },
            ScaledFont(size),
            TextColor(color),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )
    };
    commands.spawn((
        Tooltip,
        DespawnOnExit(AppState::InGame),
        // Dessinée sur la carte dans le JS : elle reste quand le HUD est masqué.
        KeepWithHiddenHud,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::new(s.px(5.0), s.px(6.0), s.px(3.0), s.px(4.0));
            n.border_radius = BorderRadius::all(s.px(2.0));
        }),
        BackgroundColor(BACKGROUND),
        GlobalZIndex(5),
        Pickable::IGNORE,
        children![
            line(TooltipLine::Throughput, 10.0, TEXT),
            line(TooltipLine::Count, 8.0, TEXT_SECONDARY),
            line(TooltipLine::Limit, 8.0, TEXT_CAPPED),
        ],
    ));
}

/// Image d'une case assombrie : carré blanc aux coins arrondis (3 px du JS sur 22),
/// teinté par la couleur du sprite.
fn cell_image() -> Image {
    const SIDE: usize = 88;
    const RADIUS: f32 = 12.0;
    let mut data = Vec::with_capacity(SIDE * SIDE * 4);
    let half = SIDE as f32 / 2.0;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let p = Vec2::new(x as f32 + 0.5 - half, y as f32 + 0.5 - half).abs();
            let q = (p - Vec2::splat(half - RADIUS)).max(Vec2::ZERO);
            let d = q.length() - RADIUS;
            let alpha = (0.5 - d).clamp(0.0, 1.0);
            data.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Extracteurs du groupe sous le curseur, vide s'il n'y en a pas.
fn hovered_group(
    sim: &mut Sim,
    state: &PlacementState,
    layer: Layer,
    zoom: Zoom,
) -> Vec<BuildingId> {
    if layer != Layer::Regular || zoom.is_overview() || state.over_ui {
        return Vec::new();
    }
    let Some(tile) = state.cursor_tile else {
        return Vec::new();
    };
    let world = &mut sim.0;
    let Some((id, _)) = world.buildings.building_at(tile) else {
        return Vec::new();
    };
    world
        .factory
        .connected_miners(id, &world.buildings, &mut world.map)
}

type CellSprite = (
    &'static mut Sprite,
    &'static mut Transform,
    &'static mut Visibility,
);

fn update_highlight(
    mut commands: Commands,
    mut sim: ResMut<Sim>,
    state: Res<PlacementState>,
    layer: Res<ActiveLayer>,
    zoom: Res<Zoom>,
    scale: Res<HudScale>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut image: Local<Option<Handle<Image>>>,
    mut shown: Local<Vec<BuildingId>>,
    mut cells: Query<CellSprite, (With<HighlightCell>, Without<Tooltip>)>,
    mut tooltip: Query<(&mut Node, &mut Visibility), (With<Tooltip>, Without<HighlightCell>)>,
    mut lines: Query<(&TooltipLine, &mut Text, &mut Node), Without<Tooltip>>,
) {
    let group = hovered_group(&mut sim, &state, layer.0, *zoom);

    // Cases assombries, recalculées quand le groupe change.
    if *shown != group {
        let image = image
            .get_or_insert_with(|| images.add(cell_image()))
            .clone();
        let size = Some(Vec2::splat(px(22.0)));
        let mut pool = cells.iter_mut();
        for &id in &group {
            let Some(building) = sim.buildings.get(id) else {
                continue;
            };
            let center = tile_to_world(
                building.origin.x as f32 + 0.5,
                building.origin.y as f32 + 0.5,
            );
            let transform = Transform::from_translation(center.extend(HIGHLIGHT_Z));
            match pool.next() {
                Some((mut sprite, mut t, mut v)) => {
                    sprite.custom_size = size;
                    *t = transform;
                    *v = Visibility::Inherited;
                }
                None => {
                    commands.spawn((
                        HighlightCell,
                        DespawnOnExit(AppState::InGame),
                        Sprite {
                            image: image.clone(),
                            color: OVERLAY,
                            custom_size: size,
                            ..default()
                        },
                        transform,
                    ));
                }
            }
        }
        for (_, _, mut v) in pool {
            *v = Visibility::Hidden;
        }
        shown.clone_from(&group);
    }

    // Infobulle à côté du curseur (`mouse + (5, -3)` à l'échelle de l'interface).
    let cursor = window.single().ok().and_then(Window::cursor_position);
    let Ok((mut node, mut visibility)) = tooltip.single_mut() else {
        return;
    };
    let (Some(cursor), false) = (cursor, group.is_empty()) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let summary = summary(group.len(), &sim.hub.upgrades());
    for (line, mut text, mut line_node) in &mut lines {
        let (value, display) = match line {
            TooltipLine::Throughput => (summary.throughput.as_str(), Display::Flex),
            TooltipLine::Count => (summary.count.as_str(), Display::Flex),
            TooltipLine::Limit => match &summary.limit {
                Some(limit) => (limit.as_str(), Display::Flex),
                None => ("", Display::None),
            },
        };
        if text.0 != value {
            value.clone_into(&mut text.0);
        }
        if line_node.display != display {
            line_node.display = display;
        }
    }
    let left = Val::Px(cursor.x + 5.0 * scale.0);
    let top = Val::Px(cursor.y - 3.0 * scale.0);
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    visibility.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use shapez_sim::units::IMPROVEMENT_ONE;

    use super::*;

    #[test]
    fn nine_miners_overflow_a_belt_only_once_upgraded() {
        // ×1 : 0,4 objet/s par extracteur, 2 objets/s par convoyeur.
        let base = summary(9, &Upgrades::default());
        assert!(base.limit.is_some(), "3,6 > 2");
        let four = summary(4, &Upgrades::default());
        assert!(four.limit.is_none(), "1,6 ≤ 2");
        // Convoyeurs ×12, extracteurs ×12 : 9 × 4,8 = 43,2 objets/s, limités à 24.
        let upgraded = Upgrades {
            belt: 12 * IMPROVEMENT_ONE,
            miner: 12 * IMPROVEMENT_ONE,
            ..Upgrades::default()
        };
        let s = summary(9, &upgraded);
        assert!(s.limit.is_some());
        assert!(
            summary(5, &upgraded).limit.is_none(),
            "24 n'est pas au-delà de 24"
        );
    }
}
