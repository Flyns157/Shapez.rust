//! Interrupteurs et curseurs des réglages.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::Checked,
    ui_widgets::{
        Checkbox, Slider, SliderPrecision, SliderRange, SliderStep, SliderThumb, SliderValue,
        checkbox_self_update, slider_self_update,
    },
};

use crate::hud::hud_scale::{HudScale, ScaledNode};

use super::{LIGHT, UiPalette, colors};

/// Systèmes des interrupteurs et curseurs, ajoutés par [`UiKitPlugin`](super::UiKitPlugin).
pub(super) fn build(app: &mut App) {
    app.add_systems(Update, (sync_toggles, sync_sliders));
}

/// Interrupteur des paramètres (`.value.checkbox`) : un clic envoie
/// `ValueChange<bool>` sur l'entité, et l'état visuel suit le composant `Checked`.
#[derive(Component, Debug)]
pub struct Toggle;

#[derive(Component, Debug)]
struct ToggleKnob;

pub fn toggle(on: bool) -> impl Bundle {
    (
        Toggle,
        Checkbox,
        CheckedIf(on),
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(32.0);
            n.height = s.px(17.0);
            n.padding = UiRect::all(s.px(2.5));
            n.border_radius = BorderRadius::all(s.px(9.0));
        }),
        BackgroundColor(LIGHT.toggle_off),
        children![(
            ToggleKnob,
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(12.0);
                n.height = s.px(12.0);
                n.border_radius = BorderRadius::all(s.px(6.0));
            }),
            BackgroundColor(Color::WHITE),
        )],
    )
}

/// Pose `Checked` à l'ajout si vrai, et branche la mise à jour automatique de la case.
#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = checked_if_on_add)]
pub struct CheckedIf(pub bool);

fn checked_if_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let on = world.get::<CheckedIf>(ctx.entity).is_some_and(|c| c.0);
    let mut commands = world.commands();
    let mut entity = commands.entity(ctx.entity);
    entity.observe(checkbox_self_update);
    if on {
        entity.insert(Checked);
    }
}

fn sync_toggles(
    ui: UiPalette,
    toggles: Query<(Entity, Has<Checked>, &Children), With<Toggle>>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut knobs: Query<&mut Node, With<ToggleKnob>>,
    scale: Res<HudScale>,
) {
    let palette = ui.get();
    for (toggle, on, children) in &toggles {
        let wanted = if on {
            palette.toggle_on
        } else {
            palette.toggle_off
        };
        if let Ok(mut background) = backgrounds.get_mut(toggle)
            && background.0 != wanted
        {
            background.0 = wanted;
        }
        for child in children.iter() {
            if let Ok(mut knob) = knobs.get_mut(child) {
                let margin = if on {
                    UiRect::left(scale.px(15.0))
                } else {
                    UiRect::ZERO
                };
                if knob.margin != margin {
                    knob.margin = margin;
                }
            }
        }
    }
}

/// Curseur des paramètres (`RangeSetting` : rail fin, pastille sombre, valeur en
/// pourcentage à gauche, gérée par l'appelant).
#[derive(Component, Debug)]
pub struct RangeSlider;

/// Curseur de 0 à 1. Envoie `ValueChange<f32>`.
pub fn slider(value: f32) -> impl Bundle {
    slider_between(value, 0.0, 1.0)
}

/// Curseur de nombres entiers, de `min` à `max`. Envoie `ValueChange<f32>`, arrondi à
/// l'entier.
pub fn count_slider(value: u32, min: u32, max: u32) -> impl Bundle {
    (
        slider_between(value as f32, min as f32, max as f32),
        SliderPrecision(0),
        SliderStep(1.0),
    )
}

fn slider_between(value: f32, min: f32, max: f32) -> impl Bundle {
    (
        RangeSlider,
        Slider::default(),
        SliderValue(value.clamp(min, max)),
        SliderRange::new(min, max),
        SelfUpdatingSlider,
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(100.0);
            n.height = s.px(10.0);
        }),
        children![
            // Rail.
            (
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.height = s.px(5.0);
                    n.border_radius = BorderRadius::all(s.px(2.5));
                }),
                BackgroundColor(LIGHT.slider_track),
                SliderTrack,
            ),
            // Pastille : `left` suit la valeur.
            (
                SliderThumb,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(9.0);
                    n.height = s.px(9.0);
                    n.border_radius = BorderRadius::all(s.px(4.5));
                }),
                BackgroundColor(colors::THEME),
            ),
        ],
    )
}

#[derive(Component, Debug)]
struct SliderTrack;

#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = self_updating_slider_on_add)]
struct SelfUpdatingSlider;

fn self_updating_slider_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    world
        .commands()
        .entity(ctx.entity)
        .observe(slider_self_update);
}

type ThumbQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Node, &'static ComputedNode),
    (With<SliderThumb>, Without<SliderTrack>),
>;

fn sync_sliders(
    ui: UiPalette,
    sliders: Query<(&SliderValue, &SliderRange, &ComputedNode, &Children), With<RangeSlider>>,
    mut thumbs: ThumbQuery,
    mut tracks: Query<&mut BackgroundColor, With<SliderTrack>>,
) {
    let palette = ui.get();
    for (value, range, computed, children) in &sliders {
        for child in children.iter() {
            if let Ok((mut thumb, thumb_size)) = thumbs.get_mut(child) {
                let travel = (computed.size().x - thumb_size.size().x).max(0.0)
                    * computed.inverse_scale_factor();
                let left = px(range.thumb_position(value.0) * travel);
                if thumb.left != left {
                    thumb.left = left;
                }
            } else if let Ok(mut track) = tracks.get_mut(child)
                && track.0 != palette.slider_track
            {
                track.0 = palette.slider_track;
            }
        }
    }
}
