//! Formes épinglées à gauche (`hud/parts/pinned_shapes.js`) : objectif courant, forme
//! des plans et formes choisies dans le shop. Chaque ligne a son bouton « i » qui ouvre
//! le dialogue des couches de la forme.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
};
use shapez_core::ShapeId;
use shapez_sim::{
    analytics::{DataSource, SLICE_SECONDS},
    editing::blueprint_shape,
    unlocks::blueprints_unlocked,
    upgrades::UpgradeKind,
};

use crate::{
    hud::hud_scale::ScaledNode,
    i18n::{format_big_number as big_number, tf},
    persistence::settings::Settings,
    render::shape_textures::ShapeTextures,
    sim::Sim,
    theme::ThemeId,
    ui_kit::{DarkThemeInvert, HoverFade},
};

use super::{PinInfoButton, PinnedPanel, Shown, UnpinButton, hud_text, label};

/// Formes épinglées : forme de 25 px, quantité en gras (10 px) et objectif « /N » en
/// 7 px ; à gauche, repère d'objectif ou bouton de retrait, puis bouton « i », de 8 px.
pub(super) fn update_pinned(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    panel: Single<(Entity, &mut Shown), With<PinnedPanel>>,
) {
    let rows = pinned_rows(&sim);
    let color = hud_text(&settings);
    let mut model: Vec<String> = rows
        .iter()
        .map(|(s, _, a, g, _)| format!("{s:?}:{a}:{g:?}"))
        .collect();
    model.push(format!("{color:?}"));
    let (entity, mut shown) = panel.into_inner();
    if shown.0 == model {
        return;
    }
    shown.0 = model;

    // Thème sombre : repères `*_inverted.png` ; les boutons sont inversés à la volée
    // (`DarkThemeInvert`).
    let dark = settings.theme == ThemeId::Dark;
    let suffix = if dark { "_inverted" } else { "" };
    let goal_marker: Handle<Image> =
        assets.load(format!("ui/icons/current_goal_marker{suffix}.png"));
    let blueprint_marker: Handle<Image> =
        assets.load(format!("ui/icons/blueprint_marker{suffix}.png"));
    let unpin: Handle<Image> = assets.load("ui/icons/unpin_shape.png");
    let info: Handle<Image> = assets.load("ui/icons/info_button.png");
    commands
        .entity(entity)
        .despawn_children()
        .with_children(|p| {
            for (id, amount, amount_text, need, kind) in rows {
                let handle = textures.get_or_render(*sim.registry.get(id), &mut images);
                // `.completed` : objectif atteint, ligne à demi transparente.
                let completed =
                    kind == Kind::Pinned && upgrade_need(&sim, id).is_some_and(|n| amount >= n);
                let alpha = if completed { 0.5 } else { 1.0 };
                p.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ScaledNode::new(|n, s| {
                        n.margin = UiRect::bottom(s.px(4.0));
                    }),
                ))
                .with_children(|row| {
                    // Marqueur de 8 px, 7 px à gauche de la ligne.
                    let marker = match kind {
                        Kind::Goal => Some((goal_marker.clone(), 4.0, None)),
                        Kind::Blueprint => Some((blueprint_marker.clone(), 4.0, None)),
                        Kind::Pinned => Some((unpin.clone(), 3.0, Some(UnpinButton(id)))),
                    };
                    if let Some((image, top, button)) = marker {
                        let mut m = row.spawn((
                            ImageNode::new(image).with_color(Color::WHITE.with_alpha(0.7 * alpha)),
                            Node {
                                position_type: PositionType::Absolute,
                                ..default()
                            },
                            ScaledNode::new(move |n, s| {
                                n.width = s.px(8.0);
                                n.height = s.px(8.0);
                                n.left = s.px(-7.0);
                                n.top = s.px(top);
                            }),
                        ));
                        if let Some(button) = button {
                            m.insert((
                                button,
                                Button,
                                ActivateOnPress,
                                Hovered::default(),
                                HoverFade {
                                    rest: 0.7 * alpha,
                                    hover: 0.8 * alpha,
                                },
                                DarkThemeInvert,
                            ));
                        }
                    }
                    // `.infoButton` : 13 px sous le haut de la ligne, sous le repère.
                    row.spawn((
                        PinInfoButton(*sim.registry.get(id)),
                        Button,
                        ActivateOnPress,
                        Hovered::default(),
                        HoverFade {
                            rest: 0.7 * alpha,
                            hover: 0.8 * alpha,
                        },
                        DarkThemeInvert,
                        ImageNode::new(info.clone())
                            .with_color(Color::WHITE.with_alpha(0.7 * alpha)),
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ScaledNode::new(|n, s| {
                            n.width = s.px(8.0);
                            n.height = s.px(8.0);
                            n.left = s.px(-7.0);
                            n.top = s.px(13.0);
                        }),
                    ));
                    row.spawn((
                        ImageNode::new(handle).with_color(Color::WHITE.with_alpha(alpha)),
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.width = s.px(25.0);
                            n.height = s.px(25.0);
                        }),
                    ));
                    row.spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        ScaledNode::new(|n, s| n.margin = UiRect::left(s.px(5.0))),
                    ))
                    .with_children(|col| {
                        col.spawn(label(amount_text, 10.0, color.with_alpha(alpha), true));
                        if let Some(need) = need {
                            col.spawn(label(need, 7.0, color.with_alpha(0.9 * alpha), false));
                        }
                    });
                });
            }
        });
}

/// Quantité demandée pour une forme par le prochain palier d'une amélioration.
fn upgrade_need(sim: &Sim, shape: ShapeId) -> Option<u64> {
    let key = sim.registry.get(shape).short_key();
    UpgradeKind::ALL.into_iter().find_map(|kind| {
        sim.hub
            .next_tier(kind)?
            .required
            .iter()
            .find(|(k, _)| *k == key)
            .map(|&(_, amount)| amount)
    })
}

/// [`crate::i18n::format_big_number`] pour les quantités du hub (`u64`).
pub(super) fn format_big_number(n: u64) -> String {
    big_number(u32::try_from(n).unwrap_or(u32::MAX))
}

#[derive(PartialEq)]
enum Kind {
    Goal,
    Blueprint,
    Pinned,
}

/// Ligne du panneau : forme, quantité, quantité affichée, objectif, genre.
type PinnedRow = (ShapeId, u64, String, Option<String>, Kind);

/// Lignes du panneau : objectif du niveau, forme des plans une fois débloqués, puis
/// formes épinglées.
fn pinned_rows(sim: &Sim) -> Vec<PinnedRow> {
    let goal = sim.hub.goal();
    let stored = sim.hub.stored(goal.shape);
    let shown_amount = if goal.throughput_only {
        // `pinned_shapes.js` : débit brut de la dernière tranche, `String(valeur)`, dans
        // `shapesDisplayUnits.second`.
        let rate = sim
            .hub
            .analytics
            .current_count(DataSource::Delivered, goal.shape) as f64
            / SLICE_SECONDS as f64;
        tf(
            "ingame.statistics.shapesDisplayUnits.second",
            &[("shapes", &rate.to_string())],
        )
    } else {
        format_big_number(stored)
    };
    let mut rows: Vec<PinnedRow> = vec![(
        goal.shape,
        stored,
        shown_amount,
        Some(format!("/{}", format_big_number(goal.required))),
        Kind::Goal,
    )];
    // En mode créatif, les plans sont gratuits : leur stock ne sert à rien.
    if !sim.mode().is_creative()
        && blueprints_unlocked(sim)
        && let Some(id) = sim.registry.find(&blueprint_shape())
    {
        let amount = sim.hub.stored(id);
        rows.push((id, amount, format_big_number(amount), None, Kind::Blueprint));
    }
    for &shape in &sim.marks.pinned {
        let need = upgrade_need(sim, shape).map(|n| format!("/{}", format_big_number(n)));
        let amount = sim.hub.stored(shape);
        rows.push((shape, amount, format_big_number(amount), need, Kind::Pinned));
    }
    rows
}
