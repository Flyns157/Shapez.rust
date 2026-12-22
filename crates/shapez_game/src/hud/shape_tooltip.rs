//! Infobulle de forme (port de `hud/parts/shape_tooltip.js`) : touche maintenue (Alt
//! par défaut) ou réglage « toujours visible », le bâtiment de traitement survolé
//! montre sur chaque sortie le dernier item qu'elle a éjecté.
//!
//! Rien ne s'affiche pendant la pose d'un bâtiment, une sélection ou la pose d'un plan.

use bevy::prelude::*;
use shapez_core::{Item, TilePos};

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    input::camera::{TILE_SIZE, tile_to_world},
    input::editing_ui::Editor,
    input::keybindings::{self, Action},
    input::placement_ui::{PlacementSet, PlacementState},
    persistence::settings::Settings,
    render::shape_textures::{COLOR_ITEM_SCALE, ShapeTextures},
    sim::Sim,
};

/// Diamètre de l'item dessiné (`drawItemCenteredClipped(…, 25)` pour une tuile de 32).
const TOOLTIP_DIAMETER: f32 = TILE_SIZE * 25.0 / 32.0;

/// Au-dessus des bâtiments et de la couche wires, sous la sélection.
const TOOLTIP_Z: f32 = 15.0;

#[derive(Component, Debug)]
struct TooltipSprite;

#[derive(Resource, Debug, Default)]
struct TooltipPool(Vec<Entity>);

#[derive(Debug, Default)]
pub struct ShapeTooltipPlugin;

impl Plugin for ShapeTooltipPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TooltipPool>()
            .add_systems(OnExit(AppState::InGame), clear_pool)
            .add_systems(
                Update,
                draw_tooltip
                    .after(PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// `isActive` : réglage ou touche, et aucun placement, sélection ou plan en cours.
fn is_active(always_on: bool, key_held: bool, placing_building: bool, editor_busy: bool) -> bool {
    (always_on || key_held) && !placing_building && !editor_busy
}

/// Items à dessiner : un bâtiment d'une seule tuile ne montre que sa première sortie
/// qui a déjà servi (`maxSlots`), les autres toutes.
fn slots_to_draw(last: Vec<(TilePos, Item)>, tile_area: i32) -> Vec<(TilePos, Item)> {
    let max = if tile_area < 2 { 1 } else { usize::MAX };
    last.into_iter().take(max).collect()
}

fn draw_tooltip(
    mut commands: Commands,
    settings: Res<Settings>,
    keys: Res<ButtonInput<KeyCode>>,
    placement: Res<PlacementState>,
    editor: Res<Editor>,
    layer: Res<ActiveLayer>,
    sim: Res<Sim>,
    mut pool: ResMut<TooltipPool>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<TooltipSprite>>,
) {
    let active = is_active(
        settings.shape_tooltip_always_on,
        keybindings::pressed(&keys, Action::ShowShapeTooltip),
        placement.selected.is_some(),
        editor.is_busy(),
    );
    let mut shown: Vec<(Handle<Image>, f32, Vec3)> = Vec::new();
    if active
        && let Some(tile) = placement.cursor_tile
        && let Some((id, building)) = sim.buildings.building_at_layer(tile, layer.0)
    {
        let (_, (w, h)) = building.bounds();
        for (pos, item) in slots_to_draw(sim.factory.last_ejected_items(id), w * h) {
            let (image, size) = match item {
                Item::Shape(shape) => (
                    textures.get_or_render(*sim.registry.get(shape), &mut images),
                    TOOLTIP_DIAMETER,
                ),
                Item::Color(c) => (
                    textures.get_or_render_color(c, &mut images),
                    TOOLTIP_DIAMETER * COLOR_ITEM_SCALE,
                ),
                Item::Bool(_) => continue,
            };
            let at = tile_to_world(pos.x as f32 + 0.5, pos.y as f32 + 0.5).extend(TOOLTIP_Z);
            shown.push((image, size, at));
        }
    }
    for (i, (image, diameter, translation)) in shown.iter().cloned().enumerate() {
        let size = Some(Vec2::splat(diameter));
        if let Some(&entity) = pool.0.get(i)
            && let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(entity)
        {
            if sprite.image != image {
                sprite.image = image;
            }
            if sprite.custom_size != size {
                sprite.custom_size = size;
            }
            transform.translation = translation;
            *visibility = Visibility::Inherited;
        } else {
            let entity = commands
                .spawn((
                    TooltipSprite,
                    Sprite {
                        image,
                        custom_size: size,
                        ..default()
                    },
                    Transform::from_translation(translation),
                    Visibility::Inherited,
                ))
                .id();
            if i < pool.0.len() {
                pool.0[i] = entity;
            } else {
                pool.0.push(entity);
            }
        }
    }
    for &entity in pool.0.iter().skip(shown.len()) {
        if let Ok((_, _, mut visibility)) = sprites.get_mut(entity)
            && *visibility != Visibility::Hidden
        {
            *visibility = Visibility::Hidden;
        }
    }
}

fn clear_pool(mut commands: Commands, mut pool: ResMut<TooltipPool>) {
    for entity in pool.0.drain(..) {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::Color as ShapeColor;

    use super::*;

    #[test]
    fn key_or_setting_turns_it_on_unless_something_else_is_going_on() {
        assert!(!is_active(false, false, false, false));
        assert!(is_active(false, true, false, false));
        assert!(is_active(true, false, false, false));
        assert!(!is_active(true, true, true, false), "pose d'un bâtiment");
        assert!(!is_active(true, true, false, true), "sélection ou plan");
    }

    #[test]
    fn single_tile_buildings_show_one_output() {
        let last = vec![
            (TilePos::new(0, 0), Item::Color(ShapeColor::Red)),
            (TilePos::new(1, 0), Item::Color(ShapeColor::Blue)),
        ];
        assert_eq!(slots_to_draw(last.clone(), 1).len(), 1);
        assert_eq!(slots_to_draw(last.clone(), 1)[0], last[0]);
        assert_eq!(slots_to_draw(last, 2).len(), 2);
    }
}
