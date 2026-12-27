//! Liste des balises en haut à droite : entrées, barre de défilement, survol.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
};
use shapez_sim::{building::Layer, marks::LabelPart};

use crate::{
    hud::hud_scale::ScaledNode, i18n::t, persistence::settings::Settings,
    render::shape_textures::ShapeTextures, sim::Sim, ui_kit::OledLighten,
};

use super::{
    EditButton, HubCompass, Shown, WaypointButton, WaypointsPanel, WaypointsScrollbar, hud_text,
    label,
};

/// Morceau d'un libellé prêt à afficher : texte, ou image de la forme.
pub(super) enum Part {
    Text(String),
    Shape(Handle<Image>),
}

/// Libellés du hub puis des balises : (indice, morceaux, couche). Avec l'option
/// `waypointShapes`, les codes entre accolades deviennent des formes.
pub(super) fn label_entries(
    sim: &Sim,
    inline_shapes: bool,
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
) -> Vec<(Option<usize>, Vec<Part>, Layer)> {
    let mut entries = vec![(
        None,
        vec![Part::Text(t("ingame.waypoints.hub"))],
        Layer::Regular,
    )];
    entries.extend(sim.marks.waypoints.iter().enumerate().map(|(i, w)| {
        let parts = w
            .parts(inline_shapes)
            .into_iter()
            .map(|p| match p {
                LabelPart::Text(text) => Part::Text(text),
                LabelPart::Shape(d) => Part::Shape(textures.get_or_render(d, images)),
            })
            .collect();
        (Some(i), parts, w.layer)
    }));
    entries
}

/// Icône d'une balise selon sa couche (`waypointSprites`, `.layer--wires`).
pub(super) fn waypoint_icon(dir: &str, layer: Layer) -> String {
    match layer {
        Layer::Regular => format!("{dir}/waypoint.png"),
        Layer::Wires => format!("{dir}/waypoint_wires.png"),
    }
}

/// Liste des balises : `.waypoint` (texte gras de 10 px, opacité 0.7, icône de 8 px à
/// gauche selon la couche, crayon de 10 px à droite) ; le hub en premier, avec sa
/// boussole de 12 px. Un libellé qui est un code de forme s'affiche en forme de 15 px.
pub(super) fn update_waypoints(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    panel: Single<(Entity, &mut Shown), With<WaypointsPanel>>,
) {
    let color = hud_text(&settings).with_alpha(0.7);
    let mut model: Vec<String> = sim
        .marks
        .waypoints
        .iter()
        .map(|w| format!("{}:{:?}", w.label, w.layer))
        .collect();
    model.push(format!("{color:?}:{}", settings.waypoint_shapes));
    let (entity, mut shown) = panel.into_inner();
    if shown.0 == model {
        return;
    }
    shown.0 = model;
    let compass: Handle<Image> = assets.load("sprites/misc/waypoint.png");
    let edit: Handle<Image> = assets.load("ui/icons/edit_key.png");
    let entries = label_entries(&sim, settings.waypoint_shapes, &mut textures, &mut images);
    commands
        .entity(entity)
        .despawn_children()
        .with_children(|p| {
            for (index, parts, layer) in entries {
                let hub = index.is_none();
                p.spawn((
                    WaypointButton(index),
                    Button,
                    ActivateOnPress,
                    Hovered::default(),
                    Node {
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    // `.hub` : `margin-left: -2px`, pour que son nom, après la boussole de
                    // 12 px, s'aligne sur ceux des balises (icône de 8 px dans 11 px).
                    ScaledNode::new(move |n, s| {
                        n.margin = UiRect::new(
                            s.px(if hub { -2.0 } else { 0.0 }),
                            px(0),
                            px(0),
                            s.px(1.0),
                        );
                        n.column_gap = s.px(if hub { 1.0 } else { 3.0 });
                    }),
                ))
                .with_children(|row| {
                    let (image, side) = if hub {
                        (compass.clone(), 12.0)
                    } else {
                        (assets.load(waypoint_icon("ui/icons", layer)), 8.0)
                    };
                    let mut icon = row.spawn((
                        ImageNode::new(image).with_color(Color::WHITE.with_alpha(0.7)),
                        OledLighten,
                        Node::default(),
                        ScaledNode::new(move |n, s| {
                            n.width = s.px(side);
                            n.height = s.px(side);
                        }),
                        Pickable::IGNORE,
                    ));
                    if hub {
                        icon.insert(HubCompass);
                    }
                    // Colonne `1fr` : le nom (ou la forme) occupe la place libre, calé à
                    // gauche, et pousse le crayon au bord droit.
                    row.spawn((
                        Node {
                            flex_grow: 1.0,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|cell| spawn_name_parts(cell, parts, color));
                    if let Some(i) = index {
                        spawn_edit_button(row, i, edit.clone());
                    }
                });
            }
        });
}

/// `overflow-y: auto` : la barre n'apparaît que si la liste dépasse sa hauteur maximale.
pub(super) fn show_scrollbar(
    list: Single<&ComputedNode, With<WaypointsPanel>>,
    mut bar: Single<&mut Node, With<WaypointsScrollbar>>,
) {
    let overflowing = list.content_size().y > list.size().y + 0.5;
    let display = if overflowing {
        Display::Flex
    } else {
        Display::None
    };
    if bar.display != display {
        bar.display = display;
    }
}

/// Survol : la ligne passe de 0.7 à 0.8 d'opacité (`.waypoint:hover`) et le crayon
/// grossit de moitié (`.editButton:hover { transform: scale(1.5) }`).
pub(super) fn hover_waypoints(
    rows: Query<(Entity, &Hovered), (With<WaypointButton>, Changed<Hovered>)>,
    mut edits: Query<(&Hovered, &mut UiTransform), (With<EditButton>, Changed<Hovered>)>,
    children: Query<&Children>,
    mut parts: Query<(Option<&mut TextColor>, Option<&mut ImageNode>)>,
) {
    for (row, hovered) in &rows {
        let alpha = if hovered.get() { 0.8 } else { 0.7 };
        for child in children.iter_descendants(row) {
            if let Ok((text, image)) = parts.get_mut(child) {
                if let Some(mut text) = text {
                    text.0.set_alpha(alpha);
                }
                if let Some(mut image) = image {
                    image.color.set_alpha(alpha);
                }
            }
        }
    }
    for (hovered, mut transform) in &mut edits {
        let scale = if hovered.get() { 1.5 } else { 1.0 };
        transform.scale = Vec2::splat(scale);
    }
}

/// Nom d'une balise : formes de 15 px et textes en gras, à 70 % d'opacité.
fn spawn_name_parts(cell: &mut ChildSpawnerCommands, parts: Vec<Part>, color: Color) {
    for part in parts {
        match part {
            Part::Shape(shape) => {
                cell.spawn((
                    ImageNode::new(shape).with_color(Color::WHITE.with_alpha(0.7)),
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.width = s.px(15.0);
                        n.height = s.px(15.0);
                    }),
                    Pickable::IGNORE,
                ));
            }
            Part::Text(text) => {
                cell.spawn((label(text, 10.0, color, true), Pickable::IGNORE));
            }
        }
    }
}

/// Crayon de 10 px au bout d'une balise : renommer ou supprimer.
fn spawn_edit_button(row: &mut ChildSpawnerCommands, index: usize, edit: Handle<Image>) {
    row.spawn((
        EditButton(index),
        Button,
        ActivateOnPress,
        Hovered::default(),
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.width = s.px(10.0);
            n.height = s.px(10.0);
            n.margin = UiRect::left(s.px(1.0));
        }),
    ))
    .with_children(|b| {
        // `background-size: 70%`.
        b.spawn((
            ImageNode::new(edit).with_color(Color::WHITE.with_alpha(0.7)),
            OledLighten,
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(7.0);
                n.height = s.px(7.0);
            }),
            Pickable::IGNORE,
        ));
    });
}
