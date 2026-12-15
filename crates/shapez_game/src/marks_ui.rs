//! Balises (`hud/parts/waypoints.js`) : liste en haut à droite (clic pour y aller,
//! crayon pour renommer ou supprimer), étiquettes sur la carte en vue d'ensemble (clic
//! pour y aller, clic droit pour modifier, clic droit ailleurs pour en créer une) et
//! dialogue de saisie du nom (M par défaut). Formes épinglées à gauche (objectif
//! courant, formes de plan, formes choisies dans le shop) : `hud/parts/pinned_shapes.js`.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, TextCursorStyle, TextEdit},
    ui_widgets::{
        Activate, ActivateOnPress, Button, ControlOrientation, ScrollArea, Scrollbar,
        ScrollbarThumb, TextInput,
    },
};
use shapez_core::{ShapeDef, ShapeId};
use shapez_sim::{
    analytics::{DataSource, SLICE_SECONDS},
    building::Layer,
    editing::{BLUEPRINT_SHAPE, blueprints_unlocked},
    marks::{LabelPart, Waypoint, is_valid_label},
    upgrades::UpgradeKind,
};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    camera::{MainCamera, TILE_SIZE, Zoom, tile_to_world, world_to_tile},
    hud_scale::{HudScale, ScaledFont, ScaledNode},
    hud_ui::HUD_TEXT,
    i18n::{format_big_number as big_number, t, tf},
    keybindings::{Action, just_pressed},
    menu::{NotificationKind, Notify},
    screenshot::Exporting,
    settings::Settings,
    shape_textures::ShapeTextures,
    sim::Sim,
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, InGameDialog, RADIUS, UiPalette,
        colors, font, game_input_allowed,
    },
    wires_ui::ActiveLayer,
};

#[derive(Debug, Default)]
pub struct MarksUiPlugin;

impl Plugin for MarksUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::InGame), spawn_panels)
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    (request_marker, map_label_clicks).run_if(game_input_allowed),
                    update_waypoints,
                    (show_scrollbar, hover_waypoints),
                    update_map_labels,
                    update_pinned,
                    update_compass,
                )
                    .chain()
                    .before(crate::placement_ui::PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

#[derive(Component, Debug)]
struct WaypointsPanel;

/// Barre de défilement de la liste des balises, visible seulement quand elle déborde.
#[derive(Component, Debug)]
struct WaypointsScrollbar;

#[derive(Component, Debug)]
struct PinnedPanel;

#[derive(Component, Debug, Default, PartialEq)]
struct Shown(Vec<String>);

/// `None` : le hub.
#[derive(Component, Debug, Clone, Copy)]
struct WaypointButton(Option<usize>);

/// Crayon d'une balise de la liste (`.editButton`).
#[derive(Component, Debug, Clone, Copy)]
struct EditButton(usize);

/// Calque des étiquettes de balises sur la carte (vue d'ensemble seulement).
#[derive(Component, Debug)]
struct MapLabels;

/// Étiquette d'une balise sur la carte ; `None` : le hub.
#[derive(Component, Debug, Clone, Copy)]
struct MapLabel(Option<usize>);

/// Ce que valide le dialogue d'une balise.
#[derive(Debug, Clone, Copy)]
enum MarkerTarget {
    /// Nouvelle balise centrée sur ce point (en tuiles).
    Create(Vec2),
    /// Balise existante, par son indice.
    Edit(usize),
}

/// Boutons du dialogue d'une balise.
#[derive(Component, Debug, Clone, Copy)]
enum MarkerButton {
    Ok {
        dialog: Entity,
        input: Entity,
        target: MarkerTarget,
    },
    Delete {
        dialog: Entity,
        index: usize,
    },
}

/// Bouton de retrait d'une forme épinglée.
#[derive(Component, Debug, Clone, Copy)]
struct UnpinButton(ShapeId);

/// Icône du hub : flèche vers le hub quand il est loin, sinon le repère.
#[derive(Component, Debug)]
struct HubCompass;

/// Couleur des textes : `#333438`, ou blanc en thème sombre (`DarkThemeInvert`).
fn hud_text(settings: &Settings) -> Color {
    if settings.theme == ThemeId::Dark {
        Color::srgb(0.93, 0.93, 0.93)
    } else {
        HUD_TEXT
    }
}

fn spawn_panels(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        MapLabels,
        Shown::default(),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            display: Display::None,
            ..default()
        },
        // Sous les autres éléments du HUD, comme le canvas de la carte du JS.
        GlobalZIndex(-1),
    ));
    // `#ingame_HUD_Waypoints` : sous les boutons du coin, au plus une demi-hauteur
    // d'écran (`max-height: 50vh`), avec défilement et barre fine de 2 px à droite.
    let frame = commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.top = s.px(45.0);
                n.right = s.px(10.0);
            }),
        ))
        .id();
    let list = commands
        .spawn((
            WaypointsPanel,
            Shown::default(),
            ScrollArea,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                // Les lignes prennent toute la largeur : nom à gauche, crayon au bord
                // droit (`display: grid; grid-template-columns: 1fr auto`).
                align_items: AlignItems::Stretch,
                max_height: Val::Vh(50.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::new(px(0), s.px(5.0), s.px(5.0), s.px(5.0));
            }),
            ChildOf(frame),
        ))
        .id();
    commands.spawn((
        WaypointsScrollbar,
        Scrollbar {
            target: list,
            orientation: ControlOrientation::Vertical,
            min_thumb_length: 20.0,
        },
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            top: px(0),
            bottom: px(0),
            display: Display::None,
            ..default()
        },
        ScaledNode::new(|n, s| n.width = s.px(2.0)),
        BackgroundColor(Color::srgba(0.5, 0.5, 0.5, 0.15)),
        children![(
            ScrollbarThumb::default(),
            BackgroundColor(Color::srgba(0.5, 0.5, 0.5, 0.6)),
        )],
        ChildOf(frame),
    ));
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        PinnedPanel,
        Shown::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.top = s.px(150.0);
            n.left = s.px(9.0);
        }),
    ));
}

/// M (`createMarker`) : nouvelle balise au centre de la vue ; en vue d'ensemble, clic
/// droit hors d'une étiquette : nouvelle balise sous le curseur.
#[allow(clippy::too_many_arguments)]
fn request_marker(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
    ui: UiPalette,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform, &Transform), With<MainCamera>>,
    labels: Query<&Hovered, With<MapLabel>>,
    other_ui: Query<&Hovered, Without<MapLabel>>,
) {
    let (camera, global, transform) = *camera;
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let at = if !ctrl && just_pressed(&keys, Action::CreateMarker) {
        world_to_tile(transform.translation.truncate())
    } else if mouse.just_pressed(MouseButton::Right)
        && zoom.is_overview()
        && exporting.is_none()
        && !labels.iter().chain(&other_ui).any(Hovered::get)
        && let Some(world) = window
            .cursor_position()
            .and_then(|c| camera.viewport_to_world_2d(global, c).ok())
    {
        world_to_tile(world)
    } else {
        return;
    };
    open_marker_dialog(&mut commands, ui.get(), MarkerTarget::Create(at), "");
}

/// Clic sur une étiquette de la carte : gauche pour y aller, droit pour la modifier (le
/// hub ne se modifie pas).
#[allow(clippy::too_many_arguments)]
fn map_label_clicks(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    labels: Query<(&MapLabel, &Hovered)>,
    ui: UiPalette,
    mut sim: ResMut<Sim>,
    mut zoom: ResMut<Zoom>,
    mut layer: ResMut<ActiveLayer>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    let left = mouse.just_pressed(MouseButton::Left);
    let right = mouse.just_pressed(MouseButton::Right);
    if !left && !right {
        return;
    }
    let Some(&MapLabel(index)) = labels.iter().find(|(_, h)| h.get()).map(|(l, _)| l) else {
        return;
    };
    if left {
        sfx.write(PlaySfx(Sfx::UiClick));
        move_to(&mut sim, index, &mut zoom, &mut layer, &mut camera);
    } else if let Some(i) = index {
        sfx.write(PlaySfx(Sfx::UiClick));
        let label = sim.marks.waypoints.get(i).map(|w| w.label.clone());
        if let Some(label) = label {
            open_marker_dialog(&mut commands, ui.get(), MarkerTarget::Edit(i), &label);
        }
    } else {
        sfx.write(PlaySfx(Sfx::UiError));
    }
}

/// `moveToWaypoint` : couche, centre et zoom de la balise ; le hub est à l'origine.
fn move_to(
    sim: &mut Sim,
    index: Option<usize>,
    zoom: &mut Zoom,
    layer: &mut ActiveLayer,
    camera: &mut Transform,
) {
    let (x, y, z, l) = match index {
        Some(i) => match sim.marks.waypoints.get(i) {
            Some(w) => (w.x, w.y, w.zoom, w.layer),
            None => return,
        },
        None => (0.0, 0.0, 3.0, Layer::Regular),
    };
    camera.translation = tile_to_world(x, y).extend(camera.translation.z);
    zoom.0 = z;
    if layer.0 != l {
        layer.0 = l;
    }
}

/// `requestSaveMarker` : champ du nom, puis SUPPRIMER (édition), ANNULER et OK. OK reste
/// sans effet tant que le nom est invalide, comme le bouton désactivé du JS.
fn open_marker_dialog(
    commands: &mut Commands,
    palette: &ui_kit::Palette,
    target: MarkerTarget,
    label: &str,
) {
    let title = match target {
        MarkerTarget::Create(_) => t("dialogs.createMarker.title"),
        MarkerTarget::Edit(_) => t("dialogs.createMarker.titleEdit"),
    };
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(title).text(strip_markup(&t("dialogs.createMarker.desc"))),
    );
    commands.entity(parts.root).insert(InGameDialog);
    let mut editable = EditableText::new(label);
    editable.queue_edit(TextEdit::SelectAll);
    let input = commands
        .spawn((
            TextInput,
            editable,
            TextLayout::no_wrap(),
            TextFont {
                font_size: bevy::text::FontSize::Px(font::TEXT),
                ..default()
            },
            ScaledFont(font::TEXT),
            TextColor(palette.text),
            TextCursorStyle {
                color: palette.text,
                selection_color: colors::GREEN,
                ..default()
            },
            Node {
                width: percent(100),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(10.0), s.px(8.0));
                n.margin = UiRect::vertical(s.px(6.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(palette.choice_bg),
            bevy::input_focus::tab_navigation::TabIndex(0),
            FocusOnOpen,
            ChildOf(parts.content),
        ))
        .id();
    if let MarkerTarget::Edit(index) = target {
        commands.spawn((
            MarkerButton::Delete {
                dialog: parts.root,
                index,
            },
            ui_kit::dialog_button(ButtonStyle::Red, t("dialogs.buttons.delete"), None),
            ChildOf(parts.buttons),
        ));
    }
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Blue,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        MarkerButton::Ok {
            dialog: parts.root,
            input,
            target,
        },
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

/// Texte d'une traduction sans ses balises HTML (`<strong>`, `<link>`…).
fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn on_activate(
    activate: On<Activate>,
    waypoints: Query<&WaypointButton>,
    edits: Query<&EditButton>,
    markers: Query<&MarkerButton>,
    inputs: Query<&EditableText>,
    unpin: Query<&UnpinButton>,
    ui: UiPalette,
    sim: Option<ResMut<Sim>>,
    mut zoom: ResMut<Zoom>,
    layer: Option<ResMut<ActiveLayer>>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
    mut notify: MessageWriter<Notify>,
    mut commands: Commands,
) {
    let (Some(mut sim), Some(mut layer)) = (sim, layer) else {
        return;
    };
    let target = activate.event_target();
    if let Ok(&WaypointButton(index)) = waypoints.get(target) {
        for mut transform in &mut camera {
            move_to(&mut sim, index, &mut zoom, &mut layer, &mut transform);
        }
    } else if let Ok(&EditButton(index)) = edits.get(target) {
        if let Some(label) = sim.marks.waypoints.get(index).map(|w| w.label.clone()) {
            open_marker_dialog(&mut commands, ui.get(), MarkerTarget::Edit(index), &label);
        }
    } else if let Ok(&button) = markers.get(target) {
        match button {
            MarkerButton::Ok {
                dialog,
                input,
                target,
            } => {
                let Ok(editable) = inputs.get(input) else {
                    return;
                };
                let label = editable.value().to_string();
                if !is_valid_label(&label) {
                    return;
                }
                match target {
                    MarkerTarget::Create(at) => {
                        let zoom = zoom.0;
                        sim.marks.waypoints.push(Waypoint {
                            label,
                            x: at.x,
                            y: at.y,
                            zoom,
                            layer: layer.0,
                        });
                    }
                    MarkerTarget::Edit(i) => {
                        let Some(w) = sim.marks.waypoints.get_mut(i) else {
                            return;
                        };
                        w.label = label;
                    }
                }
                sim.marks.sort_waypoints();
                notify.write(Notify(
                    t("ingame.waypoints.creationSuccessNotification"),
                    NotificationKind::Success,
                ));
                commands.entity(dialog).try_despawn();
            }
            MarkerButton::Delete { dialog, index } => {
                if index < sim.marks.waypoints.len() {
                    sim.marks.waypoints.remove(index);
                }
                commands.entity(dialog).try_despawn();
            }
        }
    } else if let Ok(&UnpinButton(shape)) = unpin.get(target) {
        sim.marks.toggle_pin(shape);
    }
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

fn label(text: impl Into<String>, size: f32, color: Color, bold: bool) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            ..default()
        },
        ScaledFont(size),
        TextColor(color),
        TextLayout::no_wrap(),
    )
}

/// Morceau d'un libellé prêt à afficher : texte, ou image de la forme.
enum Part {
    Text(String),
    Shape(Handle<Image>),
}

/// Libellés du hub puis des balises : (indice, morceaux, couche). Avec l'option
/// `waypointShapes`, les codes entre accolades deviennent des formes.
fn label_entries(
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
fn waypoint_icon(dir: &str, layer: Layer) -> String {
    match layer {
        Layer::Regular => format!("{dir}/waypoint.png"),
        Layer::Wires => format!("{dir}/waypoint_wires.png"),
    }
}

/// Liste des balises : `.waypoint` (texte gras de 10 px, opacité 0.7, icône de 8 px à
/// gauche selon la couche, crayon de 10 px à droite) ; le hub en premier, avec sa
/// boussole de 12 px. Un libellé qui est un code de forme s'affiche en forme de 15 px.
fn update_waypoints(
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
                    .with_children(|cell| {
                        for part in parts {
                            match part {
                                Part::Shape(shape) => {
                                    cell.spawn((
                                        ImageNode::new(shape)
                                            .with_color(Color::WHITE.with_alpha(0.7)),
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
                    });
                    if let Some(i) = index {
                        row.spawn((
                            EditButton(i),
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
                                ImageNode::new(edit.clone())
                                    .with_color(Color::WHITE.with_alpha(0.7)),
                                Node::default(),
                                ScaledNode::new(|n, s| {
                                    n.width = s.px(7.0);
                                    n.height = s.px(7.0);
                                }),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            }
        });
}

/// `overflow-y: auto` : la barre n'apparaît que si la liste dépasse sa hauteur maximale.
fn show_scrollbar(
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
#[allow(clippy::type_complexity)]
fn hover_waypoints(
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

/// Étiquettes des balises sur la carte (`drawOverlays`), en vue d'ensemble : cadre
/// blanc à 70 % arrondi de 15 px de haut, texte noir gras de 12 px (ou la forme), icône
/// de la couche à gauche ; opacité 0.7, pleine au survol. Les étiquettes suivent la
/// caméra à chaque image.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_map_labels(
    mut commands: Commands,
    sim: Res<Sim>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    exporting: Option<Res<Exporting>>,
    scale: Res<HudScale>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    root: Single<(Entity, &mut Node, &mut Shown), With<MapLabels>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut labels: Query<
        (
            &MapLabel,
            &Hovered,
            &mut Node,
            &mut BackgroundColor,
            &Children,
        ),
        Without<MapLabels>,
    >,
    mut parts: Query<(Option<&mut TextColor>, Option<&mut ImageNode>)>,
) {
    let (root, mut root_node, mut shown) = root.into_inner();
    let overview = zoom.is_overview() && exporting.is_none();
    let display = if overview {
        Display::Flex
    } else {
        Display::None
    };
    if root_node.display != display {
        root_node.display = display;
    }
    if !overview {
        return;
    }
    let s = scale.0;
    let model: Vec<String> = sim
        .marks
        .waypoints
        .iter()
        .map(|w| format!("{}:{:?}", w.label, w.layer))
        .chain(std::iter::once(format!("{s}:{}", settings.waypoint_shapes)))
        .collect();
    if shown.0 != model {
        shown.0 = model;
        let entries = label_entries(&sim, settings.waypoint_shapes, &mut textures, &mut images);
        commands.entity(root).despawn_children().with_children(|p| {
            for (index, parts, layer) in entries {
                let only_shape = matches!(parts.as_slice(), [Part::Shape(_)]);
                p.spawn((
                    MapLabel(index),
                    Hovered::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        align_items: AlignItems::Center,
                        height: Val::Px(15.0 * s),
                        // 7 px de marge, l'icône, puis 6 px jusqu'au texte.
                        padding: UiRect::new(
                            Val::Px(13.0 * s),
                            Val::Px(2.0 * s),
                            Val::ZERO,
                            Val::ZERO,
                        ),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(Color::WHITE.with_alpha(0.7 * 0.7)),
                ))
                .with_children(|l| {
                    l.spawn((
                        ImageNode::new(assets.load(waypoint_icon("sprites/misc", layer))),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(7.0 * s - 4.5 * s),
                            top: Val::Px(7.5 * s - 4.5 * s),
                            width: Val::Px(9.0 * s),
                            height: Val::Px(9.0 * s),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ));
                    for part in parts {
                        match part {
                            Part::Shape(shape) => {
                                // Forme seule : `textWidth = 40`, la forme de 14 px et
                                // du vide.
                                let margin = if only_shape {
                                    (40.0 - 14.0 * s).max(0.0)
                                } else {
                                    0.0
                                };
                                l.spawn((
                                    ImageNode::new(shape),
                                    Node {
                                        width: Val::Px(14.0 * s),
                                        height: Val::Px(14.0 * s),
                                        margin: UiRect::right(Val::Px(margin)),
                                        ..default()
                                    },
                                    Pickable::IGNORE,
                                ));
                            }
                            Part::Text(text) => {
                                l.spawn((
                                    Text::new(text),
                                    TextFont {
                                        font_size: bevy::text::FontSize::Px(12.0 * s),
                                        weight: FontWeight::BOLD,
                                        ..default()
                                    },
                                    TextColor(Color::BLACK),
                                    TextLayout::no_wrap(),
                                    Pickable::IGNORE,
                                ));
                            }
                        }
                    }
                });
            }
        });
        return;
    }
    let (camera, global) = *camera;
    for (&MapLabel(index), hovered, mut node, mut background, children) in &mut labels {
        let (x, y) = match index {
            Some(i) => match sim.marks.waypoints.get(i) {
                Some(w) => (w.x, w.y),
                None => continue,
            },
            None => (0.0, 0.0),
        };
        let at = tile_to_world(x, y).extend(0.0);
        let Ok(screen) = camera.world_to_viewport(global, at) else {
            node.display = Display::None;
            continue;
        };
        let (left, top) = (Val::Px(screen.x - 7.0 * s), Val::Px(screen.y - 12.0 * s));
        if node.left != left || node.top != top || node.display != Display::Flex {
            node.left = left;
            node.top = top;
            node.display = Display::Flex;
        }
        let alpha = if hovered.get() { 1.0 } else { 0.7 };
        let wanted = BackgroundColor(Color::WHITE.with_alpha(0.7 * alpha));
        if *background != wanted {
            *background = wanted;
        }
        for &child in children {
            if let Ok((text, image)) = parts.get_mut(child) {
                if let Some(mut text) = text {
                    text.0 = Color::BLACK.with_alpha(alpha);
                }
                if let Some(mut image) = image {
                    image.color = Color::WHITE.with_alpha(alpha);
                }
            }
        }
    }
}

/// Boussole du hub (`rerenderWaypointsCompass`) : au-delà de 10 tuiles à l'écran, une
/// flèche tournée vers le hub remplace l'icône du repère.
fn update_compass(
    zoom: Res<Zoom>,
    assets: Res<AssetServer>,
    camera: Single<&Transform, With<MainCamera>>,
    mut compass: Query<(&mut ImageNode, &mut UiTransform), With<HubCompass>>,
) {
    let center = camera.translation.truncate();
    let far = center.length() > 10.0 * TILE_SIZE / zoom.0;
    for (mut image, mut transform) in &mut compass {
        let (path, wanted) = if far {
            // Direction du hub à l'écran (y vers le bas) : `-centre`, y inversé. Dans le
            // repère de `UiTransform` (sens horaire à l'écran), le sprite tel qu'affiché
            // pointe à -45° : on le tourne de `direction + 45°` (mesuré en captures).
            let direction = center.y.atan2(-center.x);
            let angle = direction + 45f32.to_radians();
            (
                "sprites/misc/hub_direction_indicator.png",
                UiTransform {
                    rotation: Rot2::radians(angle),
                    // La flèche occupe 30 px du tampon de 48 px, le repère 70 %.
                    scale: Vec2::splat(30.0 / 48.0 / 0.7),
                    ..default()
                },
            )
        } else {
            ("sprites/misc/waypoint.png", UiTransform::default())
        };
        let handle = assets.load(path);
        if image.image != handle {
            image.image = handle;
        }
        if *transform != wanted {
            *transform = wanted;
        }
    }
}

/// Formes épinglées : forme de 25 px, quantité en gras (10 px) et objectif « /N » en
/// 7 px ; repère d'objectif ou bouton de retrait de 8 px à gauche.
fn update_pinned(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    panel: Single<(Entity, &mut Shown), With<PinnedPanel>>,
) {
    #[derive(PartialEq)]
    enum Kind {
        Goal,
        Blueprint,
        Pinned,
    }
    // (forme, quantité, quantité affichée, objectif, genre).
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
    let mut rows: Vec<(ShapeId, u64, String, Option<String>, Kind)> = vec![(
        goal.shape,
        stored,
        shown_amount,
        Some(format!("/{}", format_big_number(goal.required))),
        Kind::Goal,
    )];
    if blueprints_unlocked(&sim)
        && let Some(id) = sim
            .registry
            .find(&ShapeDef::from_short_key(BLUEPRINT_SHAPE).expect("forme de plan valide"))
    {
        let amount = sim.hub.stored(id);
        rows.push((id, amount, format_big_number(amount), None, Kind::Blueprint));
    }
    for &shape in &sim.marks.pinned {
        let need = upgrade_need(&sim, shape).map(|n| format!("/{}", format_big_number(n)));
        let amount = sim.hub.stored(shape);
        rows.push((shape, amount, format_big_number(amount), need, Kind::Pinned));
    }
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

    let goal_marker: Handle<Image> = assets.load("ui/icons/current_goal_marker.png");
    let blueprint_marker: Handle<Image> = assets.load("ui/icons/blueprint_marker.png");
    let unpin: Handle<Image> = assets.load("ui/icons/unpin_shape.png");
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
                            m.insert((button, Button, ActivateOnPress, Hovered::default()));
                        }
                    }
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

/// [`i18n::format_big_number`] pour les quantités du hub (`u64`).
fn format_big_number(n: u64) -> String {
    big_number(u32::try_from(n).unwrap_or(u32::MAX))
}
