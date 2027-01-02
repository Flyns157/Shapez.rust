//! Informations dessinées par-dessus certains bâtiments de la couche normale : valeur
//! d'un afficheur (`systems/display.js`), contenu d'un stockage (`systems/storage.js`),
//! débit d'un lecteur et témoins « non relié » / « désactivé » des filtres et du
//! peintre quadruple (`systems/item_processor_overlays.js`), objectif du hub
//! (`systems/hub.js`), et, avec le réglage `machineUtilization` (repris d'un mod),
//! pourcentage d'utilisation des machines. Avec le réglage `displaysOnWiresLayer`
//! (repris du mod « Displays on Wire Layer »), la valeur des afficheurs passe au-dessus
//! du voile de la couche wires quand cette couche est affichée.
//!
//! Seuls les bâtiments des chunks à l'écran sont concernés, comme dans `buildings_view`,
//! et tous pendant un export.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite::Anchor,
};
use shapez_core::{Color as ShapeColor, Item, TilePos};
use shapez_sim::{
    building::{Building, BuildingKind, Layer, Variant},
    map::{CHUNK_SIZE, ChunkPos},
    placement::BuildingId,
    units::SECOND,
    wires::is_truthy,
};

use crate::{
    AppState,
    hud::wires_ui::ActiveLayer,
    i18n::{decimal, format_big_number, reward_name, t, tf},
    input::camera::{MainCamera, TILE_SIZE, Zoom, tile_to_world},
    input::placement_ui::PlacementSet,
    persistence::settings::Settings,
    render::buildings_view::WIRES_Z,
    render::map_render::visible_range,
    render::screenshot::{Exporting, map_layers},
    render::shape_textures::{COLOR_ITEM_SCALE, ShapeTextures},
    sim::Sim,
};

/// Au-dessus des bâtiments, sous le voile de la couche wires.
const OVERLAY_Z: f32 = 8.0;

/// Valeur d'un afficheur sur la couche wires (réglage `displaysOnWiresLayer`) : au-dessus
/// du voile, des câbles et du connecteur de l'afficheur (moins de `WIRES_Z + 1,3`), sous
/// les marqueurs de valeur des pins (`WIRES_Z + 3`).
const DISPLAY_ON_WIRES_Z: f32 = WIRES_Z + 2.0;

/// Ce qu'affiche un élément ; il est recréé quand cela change.
#[derive(Debug, Clone, PartialEq)]
enum Look {
    Item(Item),
    Image(&'static str, Vec2),
    /// Texte : taille en unités monde, ancrage (gauche ou centre) et graisse (le
    /// `bold` du `context.font` JS).
    Label(String, [u8; 3], f32, Align, bool),
    /// Forme ou couleur à un diamètre donné, en unités monde.
    Shape(Item, f32),
    /// Pastille blanche aux bords arrondis, de cette taille en unités monde.
    Pill(Vec2),
}

/// Alignement horizontal d'un [`Look::Label`] (`textAlign` du canvas JS).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
}

/// Texte d'overlay, rastérisé à la taille qu'il a à l'écran : sa police suit le zoom (par
/// pas de 0,5) et son échelle l'inverse, pour rester net à tous les zooms.
#[derive(Component, Debug)]
pub struct ZoomedLabel {
    /// Taille en unités monde.
    pub size: f32,
}

/// Facteur de rastérisation des [`ZoomedLabel`] pour un zoom : sans lui, un texte de
/// 10 px rastérisé une fois puis agrandi par la caméra devient flou.
fn label_factor(zoom: f32) -> f32 {
    ((zoom * 2.0).ceil() / 2.0).max(0.5)
}

/// Élément posé sur un bâtiment, en coordonnées monde.
#[derive(Debug, Clone, PartialEq)]
struct Part {
    look: Look,
    pos: Vec2,
    z: f32,
    /// Témoin qui pulse (`smoothPulse`), de taille `TILE_SIZE × (0.7 + 0.2 × pulse)`.
    pulse: bool,
}

#[derive(Component, Debug)]
struct Pulse;

/// Élément d'overlay : masqué en vue d'ensemble, comme dans le JS où ces systèmes ne
/// dessinent que dans la vue normale.
#[derive(Component, Debug)]
struct OverlayPart;

#[derive(Debug, Default)]
pub struct OverlaysPlugin;

impl Plugin for OverlaysPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            // Dans `Update`, pas `PostUpdate` : Bevy y ajoute un `Mesh2d` à chaque `Sprite`
            // apparu, par une commande qui échoue (et plante le jeu) si l'entité a été
            // supprimée entre-temps par un autre système de `PostUpdate`.
            Update,
            (sync_overlays, animate_pulses, zoom_labels, hide_in_overview)
                .chain()
                .after(PlacementSet)
                .run_if(in_state(AppState::InGame)),
        );
    }
}

/// `smoothPulse`.
pub fn smooth_pulse(seconds: f32) -> f32 {
    (seconds * 4.0).sin() * 0.5 + 0.5
}

fn center_of(building: &Building) -> Vec2 {
    let (min, (w, h)) = building.bounds();
    tile_to_world(min.x as f32 + w as f32 / 2.0, min.y as f32 + h as f32 / 2.0)
}

/// Pixel du JS (tuile de 32) vers l'unité monde.
fn px(v: f32) -> f32 {
    v / 32.0 * TILE_SIZE
}

/// Couleur du pourcentage d'utilisation : rouge à 0 %, vert à 100 %.
fn utilization_color(percent: u8) -> [u8; 3] {
    const IDLE: [f32; 3] = [214.0, 48.0, 64.0];
    const BUSY: [f32; 3] = [52.0, 164.0, 74.0];
    let t = f32::from(percent.min(100)) / 100.0;
    std::array::from_fn(|k| (IDLE[k] + (BUSY[k] - IDLE[k]) * t).round() as u8)
}

/// Position de l'étiquette d'utilisation d'une machine : au bas du bâtiment.
fn utilization_pos(building: &Building) -> Vec2 {
    let (_, (_, h)) = building.bounds();
    center_of(building) - Vec2::new(0.0, h as f32 * TILE_SIZE / 2.0 - px(4.0))
}

/// Position de l'étiquette d'un groupe d'extracteurs chaînés : au centre du rectangle
/// qui l'englobe.
fn group_center<'a>(members: impl IntoIterator<Item = &'a Building>) -> Option<Vec2> {
    let mut bounds: Option<(IVec2, IVec2)> = None;
    for b in members {
        let (min, (w, h)) = b.bounds();
        let (lo, hi) = (IVec2::new(min.x, min.y), IVec2::new(min.x + w, min.y + h));
        bounds = Some(bounds.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
    }
    let (lo, hi) = bounds?;
    let c = (lo + hi).as_vec2() / 2.0;
    Some(tile_to_world(c.x, c.y))
}

/// Étiquette d'utilisation : une pastille blanche portant le pourcentage.
fn utilization_parts(
    id: BuildingId,
    pos: Vec2,
    percent: u8,
    out: &mut HashMap<(BuildingId, u8), Part>,
) {
    let part = |look, z| Part {
        look,
        pos,
        z,
        pulse: false,
    };
    out.insert(
        (id, UTILIZATION_KEY),
        part(Look::Pill(Vec2::new(px(30.0), px(13.0))), OVERLAY_Z + 0.3),
    );
    out.insert(
        (id, UTILIZATION_KEY + 1),
        part(
            Look::Label(
                format!("{percent}%"),
                utilization_color(percent),
                px(9.0),
                Align::Center,
                true,
            ),
            OVERLAY_Z + 0.4,
        ),
    );
}

/// Clés des éléments d'utilisation, après celles des autres overlays d'un bâtiment.
const UTILIZATION_KEY: u8 = 10;

/// Utilisation des groupes d'au moins deux extracteurs chaînés : une seule étiquette,
/// rangée sous le premier extracteur du groupe, pour l'utilisation de la capacité
/// d'extraction de tout le groupe.
fn miner_group_parts(sim: &mut Sim, out: &mut HashMap<(BuildingId, u8), Part>) {
    let world = &mut sim.0;
    for group in world
        .factory
        .miner_groups(&world.buildings, &mut world.map)
        .into_iter()
        .filter(|g| g.len() > 1)
    {
        let center = group_center(group.iter().filter_map(|&id| world.buildings.get(id)));
        if let (Some(pos), Some(percent)) = (center, world.factory.miners_utilization(&group)) {
            for &id in &group {
                out.remove(&(id, UTILIZATION_KEY));
                out.remove(&(id, UTILIZATION_KEY + 1));
            }
            utilization_parts(group[0], pos, percent, out);
        }
    }
}

/// Rectangle de tuiles, bornes comprises.
#[derive(Debug, Clone, Copy)]
struct TileArea {
    min: TilePos,
    max: TilePos,
}

impl TileArea {
    /// Tuiles des chunks de `min` à `max` compris.
    fn of_chunks(min: ChunkPos, max: ChunkPos) -> Self {
        let end = max.origin();
        Self {
            min: min.origin(),
            max: TilePos::new(end.x + CHUNK_SIZE - 1, end.y + CHUNK_SIZE - 1),
        }
    }

    fn touches(&self, building: &Building) -> bool {
        let (min, (w, h)) = building.bounds();
        min.x <= self.max.x
            && min.y <= self.max.y
            && min.x + w > self.min.x
            && min.y + h > self.min.y
    }
}

/// Éléments voulus pour chaque bâtiment.
///
/// `layer` est la couche affichée : elle décide de la profondeur des afficheurs. `area`
/// limite les bâtiments à ceux qui la touchent.
fn wanted_parts(
    sim: &Sim,
    settings: &Settings,
    layer: Layer,
    area: Option<TileArea>,
) -> HashMap<(BuildingId, u8), Part> {
    let mut out = HashMap::new();
    let display_z = if settings.displays_on_wires_layer && layer == Layer::Wires {
        DISPLAY_ON_WIRES_Z
    } else {
        OVERLAY_Z
    };
    let part = |look, pos, z| Part {
        look,
        pos,
        z,
        pulse: false,
    };
    for (id, building) in sim.buildings.iter() {
        if area.is_some_and(|area| !area.touches(building)) {
            continue;
        }
        if settings.machine_utilization
            && let Some(u) = sim.factory.utilization(id)
        {
            utilization_parts(id, utilization_pos(building), u.percent(), &mut out);
        }
        let origin = tile_to_world(
            building.origin.x as f32 + 0.5,
            building.origin.y as f32 + 0.5,
        );
        match building.kind {
            BuildingKind::Display => {
                let value = sim.wiring.input_value(id, 0);
                // `getDisplayItem` : vrai → blanc, faux et « sans couleur » → rien.
                let shown = match value {
                    Some(Item::Bool(true)) => Some(Item::Color(ShapeColor::White)),
                    Some(Item::Color(ShapeColor::Uncolored)) | Some(Item::Bool(false)) => None,
                    other => other,
                };
                if let Some(item) = shown {
                    out.insert((id, 0), part(Look::Item(item), origin, display_z));
                }
            }
            BuildingKind::Storage => {
                let Some(storage) = sim.factory.storage(id) else {
                    continue;
                };
                let Some(item) = storage.item else {
                    continue;
                };
                let center = center_of(building);
                let below = center - Vec2::new(0.0, px(22.5));
                // `drawItemCenteredClipped` : l'item lui-même, pas l'image des afficheurs.
                let diameter = match item {
                    Item::Color(_) => px(30.0) * COLOR_ITEM_SCALE,
                    _ => px(30.0),
                };
                out.insert(
                    (id, 0),
                    part(Look::Shape(item, diameter), center, OVERLAY_Z),
                );
                out.insert(
                    (id, 1),
                    part(
                        Look::Image(
                            "sprites/misc/storage_overlay.png",
                            Vec2::new(px(30.0), px(15.0)),
                        ),
                        below,
                        OVERLAY_Z + 0.1,
                    ),
                );
                out.insert(
                    (id, 2),
                    part(
                        Look::Label(
                            format_big_number(storage.count),
                            [0x64, 0x66, 0x6e],
                            px(10.0),
                            Align::Center,
                            true,
                        ),
                        below,
                        OVERLAY_Z + 0.2,
                    ),
                );
            }
            BuildingKind::Reader => {
                out.insert(
                    (id, 0),
                    part(
                        Look::Image("sprites/misc/reader_overlay.png", Vec2::splat(TILE_SIZE)),
                        origin,
                        OVERLAY_Z,
                    ),
                );
                let throughput = sim.factory.reader(id).map_or(0.0, |r| r.throughput());
                let text = decimal(f64::from(throughput), 1);
                out.insert(
                    (id, 1),
                    part(
                        Look::Label(text, [0x33, 0x34, 0x39], px(10.0), Align::Center, true),
                        origin - Vec2::new(0.0, px(0.12 * 32.0 - 3.0)),
                        OVERLAY_Z + 0.1,
                    ),
                );
            }
            BuildingKind::Filter => {
                // `drawConnectedSlotRequirement`, `drawIfFalse: false`.
                if sim.wiring.input_value(id, 0).is_none() {
                    out.insert((id, 0), indicator(false, origin));
                }
            }
            BuildingKind::Painter if building.variant == Variant::Quad => {
                // `drawIfFalse: true` : témoin tant qu'aucun quart n'est activé.
                let values: Vec<_> = (0..4).map(|k| sim.wiring.input_value(id, k)).collect();
                let connected = values.iter().any(Option::is_some);
                if !values.iter().any(|v| is_truthy(*v)) {
                    out.insert((id, 0), indicator(connected, origin));
                }
            }
            BuildingKind::Hub => hub_parts(sim, id, building, &mut out),
            _ => {}
        }
    }
    out
}

/// Objectif dessiné sur le hub (`HubSystem.redrawHubBaseTexture`). Le JS dessine dans
/// une texture de 128 × 128 (4 tuiles) puis l'étire sur 144 × 144 avec un débord de 8 :
/// on reprend ses coordonnées, avec la ligne de base des textes. En mode créatif, où tout
/// est débloqué, les boutons du niveau remplacent la récompense (`hud/creative.rs`).
fn hub_parts(
    sim: &Sim,
    id: BuildingId,
    building: &Building,
    out: &mut HashMap<(BuildingId, u8), Part>,
) {
    const SCALE: f32 = 144.0 / 128.0;
    const GRAY: [u8; 3] = [0x64, 0x66, 0x6e];
    const LIGHT_GRAY: [u8; 3] = [0xa4, 0xa6, 0xb0];
    const RED: [u8; 3] = [0xfd, 0x07, 0x52];
    const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
    let origin = Vec2::new(building.origin.x as f32, building.origin.y as f32) * 32.0 - 8.0;
    // Point du canvas du hub vers le monde.
    let at = |x: f32, y: f32| {
        let p = origin + Vec2::new(x, y) * SCALE;
        tile_to_world(p.x / 32.0, p.y / 32.0)
    };
    let mut label =
        |slot: u8, text: String, color, size: f32, bold: bool, align, x: f32, baseline: f32| {
            // Ancré au milieu de la hauteur : le centre d'une ligne de Barlow est environ
            // 0,3 em au-dessus de la ligne de base.
            let pos = at(x, baseline - 0.3 * size);
            out.insert(
                (id, slot),
                Part {
                    look: Look::Label(text, color, px(size * SCALE), align, bold),
                    pos,
                    z: OVERLAY_Z + 0.1,
                    pulse: false,
                },
            );
        };

    let goal = sim.hub.goal();
    if goal.throughput_only {
        // `<shapes>` est un paramètre : `t` le retirerait comme une balise.
        let text = tf(
            "ingame.statistics.shapesDisplayUnits.second",
            &[("shapes", &big(goal.required))],
        );
        label(1, text, GRAY, 12.0, false, Align::Left, 70.0, 61.0);
    } else {
        let delivered = sim.hub.goal_delivered();
        let size = match delivered {
            0..=999 => 25.0,
            1000..=9999 => 20.0,
            _ => 16.0,
        };
        label(
            1,
            big(delivered),
            GRAY,
            size,
            false,
            Align::Left,
            70.0,
            61.0,
        );
        let required = format!("/ {}", big(goal.required));
        label(
            2,
            required,
            LIGHT_GRAY,
            13.0,
            false,
            Align::Left,
            70.0,
            74.0,
        );
    }
    label(
        4,
        sim.hub.level.to_string(),
        WHITE,
        10.0,
        false,
        Align::Center,
        27.0,
        32.0,
    );
    label(
        5,
        t("buildings.hub.levelShortcut"),
        WHITE,
        6.0,
        false,
        Align::Center,
        27.0,
        22.0,
    );
    let deliver = t("buildings.hub.deliver").to_uppercase();
    label(6, deliver, GRAY, 10.0, false, Align::Center, 64.0, 30.0);
    if !sim.mode().is_creative() {
        let unlock = t("buildings.hub.toUnlock").to_uppercase();
        let size = if unlock.chars().count() > 15 {
            8.0
        } else {
            10.0
        };
        label(7, unlock, GRAY, size, false, Align::Center, 64.0, 92.0);
        let reward = reward_name(goal.reward).to_uppercase();
        let size = if reward.chars().count() > 12 {
            8.0
        } else {
            10.0
        };
        label(3, reward, RED, size, false, Align::Center, 64.0, 105.0);
    }

    out.insert(
        (id, 0),
        Part {
            look: Look::Shape(Item::Shape(goal.shape), px(36.0 * SCALE)),
            pos: at(45.0, 58.0),
            z: OVERLAY_Z + 0.1,
            pulse: false,
        },
    );
}

/// `formatBigNumber` pour les compteurs du hub.
fn big(n: u64) -> String {
    format_big_number(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Témoin `processor_disabled` (relié, mais signal faux) ou `processor_disconnected`.
fn indicator(connected: bool, pos: Vec2) -> Part {
    let image = if connected {
        "sprites/misc/processor_disabled.png"
    } else {
        "sprites/misc/processor_disconnected.png"
    };
    Part {
        look: Look::Image(image, Vec2::splat(TILE_SIZE)),
        pos,
        z: OVERLAY_Z + 0.3,
        pulse: true,
    }
}

fn sync_overlays(
    mut commands: Commands,
    mut sim: ResMut<Sim>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    layer: Res<ActiveLayer>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    exporting: Option<Res<Exporting>>,
    mut shown: Local<HashMap<(BuildingId, u8), (Entity, Part)>>,
    mut pill: Local<Option<Handle<Image>>>,
    alive: Query<(), With<OverlayPart>>,
) {
    // En vue carte, tout est masqué : inutile de parcourir l'usine. Le premier passage au
    // retour en vue normale rattrape les changements.
    if zoom.is_overview() && exporting.is_none() {
        return;
    }
    let area = exporting.is_none().then(|| {
        let half = Vec2::new(window.width(), window.height()) / (2.0 * zoom.0);
        let (min, max) = visible_range(camera.translation.truncate(), half);
        TileArea::of_chunks(min, max)
    });
    let mut wanted = wanted_parts(&sim, &settings, layer.0, area);
    if settings.machine_utilization {
        miner_group_parts(&mut sim, &mut wanted);
    }
    shown.retain(|key, (entity, part)| {
        // Parties supprimées en quittant la partie : à recréer au retour.
        if !alive.contains(*entity) {
            return false;
        }
        let keep = wanted.get(key) == Some(part);
        if keep {
            wanted.remove(key);
        } else {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    for (key, part) in wanted {
        let transform = Transform::from_translation(part.pos.extend(part.z));
        let mut entity = match &part.look {
            Look::Label(text, [r, g, b], size, align, bold) => {
                let factor = label_factor(zoom.0);
                commands.spawn((
                    Text2d::new(text.clone()),
                    TextFont {
                        font_size: FontSize::Px(size * factor),
                        weight: if *bold {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        },
                        ..default()
                    },
                    TextColor(Color::srgb_u8(*r, *g, *b)),
                    match align {
                        Align::Left => Anchor::CENTER_LEFT,
                        Align::Center => Anchor::CENTER,
                    },
                    transform.with_scale(Vec3::splat(1.0 / factor)),
                    ZoomedLabel { size: *size },
                ))
            }
            Look::Shape(item, size) => {
                let image = match *item {
                    Item::Shape(shape) => {
                        textures.get_or_render(*sim.registry.get(shape), &mut images)
                    }
                    Item::Color(c) => textures.get_or_render_color(c, &mut images),
                    Item::Bool(_) => Handle::default(),
                };
                commands.spawn((
                    Sprite {
                        image,
                        custom_size: Some(Vec2::splat(*size)),
                        ..default()
                    },
                    transform,
                ))
            }
            Look::Pill(size) => commands.spawn((
                Sprite {
                    image: pill.get_or_insert_with(|| images.add(pill_image())).clone(),
                    custom_size: Some(*size),
                    ..default()
                },
                transform,
            )),
            Look::Image(path, size) => commands.spawn((
                Sprite {
                    image: assets.load(*path),
                    custom_size: Some(*size),
                    ..default()
                },
                transform,
            )),
            Look::Item(item) => {
                let (image, size) = match *item {
                    Item::Shape(shape) => (
                        textures.get_or_render(*sim.registry.get(shape), &mut images),
                        px(30.0),
                    ),
                    Item::Color(c) => (
                        assets.load(format!("sprites/wires/display/{}.png", c.js_name())),
                        TILE_SIZE,
                    ),
                    Item::Bool(b) => (
                        assets.load(if b {
                            "sprites/wires/boolean_true.png"
                        } else {
                            "sprites/wires/boolean_false.png"
                        }),
                        px(20.0),
                    ),
                };
                commands.spawn((
                    Sprite {
                        image,
                        custom_size: Some(Vec2::splat(size)),
                        ..default()
                    },
                    transform,
                ))
            }
        };
        let visibility = if zoom.is_overview() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        entity.insert((DespawnOnExit(AppState::InGame), OverlayPart, visibility));
        if part.pulse {
            entity.insert(Pulse);
        }
        // Les étiquettes d'utilisation, venues d'un mod, sont une aide de jeu : pas dans
        // l'export de la base.
        if key.1 < UTILIZATION_KEY {
            entity.insert(map_layers());
        }
        let id = entity.id();
        shown.insert(key, (id, part));
    }
}

/// Image de [`Look::Pill`] : rectangle blanc aux extrémités arrondies, bordé d'un
/// liseré gris clair, lissé sur un pixel.
fn pill_image() -> Image {
    const W: usize = 120;
    const H: usize = 52;
    const BORDER: f32 = 3.0;
    let radius = H as f32 / 2.0;
    let mut data = Vec::with_capacity(W * H * 4);
    for y in 0..H {
        for x in 0..W {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // Distance au bord de la pastille (négative à l'intérieur).
            let cx = px.clamp(radius, W as f32 - radius);
            let d = Vec2::new(px - cx, py - radius).length() - radius;
            let alpha = (0.5 - d).clamp(0.0, 1.0);
            let shade = if d > -BORDER { 214 } else { 255 };
            data.extend_from_slice(&[shade, shade, shade, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: W as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Masque les éléments en vue d'ensemble, sauf pendant un export (qui dessine la vue
/// normale).
fn hide_in_overview(
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
    mut parts: Query<&mut Visibility, With<OverlayPart>>,
) {
    let shown = if zoom.is_overview() && exporting.is_none() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut parts {
        visibility.set_if_neq(shown);
    }
}

fn zoom_labels(zoom: Res<Zoom>, mut labels: Query<(&ZoomedLabel, &mut TextFont, &mut Transform)>) {
    let factor = label_factor(zoom.0);
    for (label, mut font, mut transform) in &mut labels {
        let size = FontSize::Px(label.size * factor);
        if font.font_size != size {
            font.font_size = size;
            transform.scale = Vec3::splat(1.0 / factor);
        }
    }
}

fn animate_pulses(sim: Res<Sim>, mut query: Query<&mut Sprite, With<Pulse>>) {
    let pulse = smooth_pulse(sim.time() as f32 / SECOND as f32);
    for mut sprite in &mut query {
        sprite.color = Color::WHITE.with_alpha(0.6 + 0.4 * pulse);
        sprite.custom_size = Some(Vec2::splat(TILE_SIZE * (0.7 + 0.2 * pulse)));
    }
}

#[cfg(test)]
mod tests {
    use shapez_core::{Rotation, TilePos};
    use shapez_sim::mode::GameMode;
    use shapez_sim::placement::{Placement, SimCommand};

    use super::*;
    use crate::render::buildings_view::{PIN_Z, WIRES_OVERLAY_Z};

    /// Le hub ne montre la récompense du niveau qu'en survie.
    #[test]
    fn creative_hub_has_no_reward_text() {
        let mut sim = Sim(shapez_sim::SimWorld::new_game(1));
        let texts = |sim: &Sim| {
            wanted_parts(sim, &Settings::default(), Layer::Regular, None)
                .values()
                .filter(|part| matches!(part.look, Look::Label(..)))
                .count()
        };
        let survival = texts(&sim);
        sim.set_mode(GameMode::Creative);
        assert_eq!(texts(&sim), survival - 2);
    }

    /// Application avec un lecteur de convoyeur en (10, 10), deux éléments, et la caméra
    /// sur le hub.
    fn app_with_reader() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<ShapeTextures>()
            .init_resource::<Settings>()
            .init_resource::<ActiveLayer>()
            .init_resource::<Zoom>()
            .insert_resource(Sim::default())
            .add_systems(Update, sync_overlays);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn((MainCamera, Transform::default()));
        let reader = Placement::new(BuildingKind::Reader, TilePos::new(10, 10), Rotation::R0);
        app.world_mut()
            .resource_mut::<Sim>()
            .apply(SimCommand::Place(reader))
            .expect("pose possible");
        app
    }

    fn reader_parts(app: &mut App) -> usize {
        let sim = app.world().resource::<Sim>();
        let (id, _) = sim
            .buildings
            .building_at(TilePos::new(10, 10))
            .expect("lecteur posé");
        let here = center_of(sim.buildings.get(id).expect("lecteur posé"));
        let world = app.world_mut();
        let mut parts = world.query_filtered::<&Transform, With<OverlayPart>>();
        parts
            .iter(world)
            .filter(|at| at.translation.truncate().distance(here) < TILE_SIZE)
            .count()
    }

    /// En vue carte, rien n'est calculé ; le retour en vue normale rattrape les
    /// bâtiments posés entre-temps.
    #[test]
    fn overlays_wait_for_the_normal_view() {
        let mut app = app_with_reader();
        app.world_mut().resource_mut::<Zoom>().0 = 0.1;
        app.update();
        assert_eq!(reader_parts(&mut app), 0);
        app.world_mut().resource_mut::<Zoom>().0 = 1.0;
        app.update();
        assert_eq!(reader_parts(&mut app), 2);
    }

    /// Les éléments d'un bâtiment disparaissent quand il quitte l'écran et reviennent
    /// avec lui.
    #[test]
    fn overlays_follow_the_screen() {
        let mut app = app_with_reader();
        app.world_mut().resource_mut::<Zoom>().0 = 1.0;
        let look_at = |app: &mut App, x: f32| {
            let world = app.world_mut();
            let mut camera = world.query_filtered::<&mut Transform, With<MainCamera>>();
            camera.single_mut(world).expect("une caméra").translation.x = x * TILE_SIZE;
            app.update();
            reader_parts(app)
        };
        assert_eq!(look_at(&mut app, 0.0), 2);
        assert_eq!(look_at(&mut app, 500.0), 0);
        assert_eq!(look_at(&mut app, 0.0), 2);
    }

    /// Un stockage montre l'item couleur, gris compris, et non l'image des afficheurs.
    #[test]
    fn storages_show_the_color_item() {
        use shapez_sim::mode::GameOptions;
        let mut sim = Sim(shapez_sim::SimWorld::new_game_with(GameOptions::creative(
            1,
        )));
        let tile = TilePos::new(10, 10);
        let id = sim
            .apply(SimCommand::Place(Placement::new(
                BuildingKind::Storage,
                tile,
                Rotation::R0,
            )))
            .expect("pose possible")
            .expect("bâtiment posé");
        let gray = Item::Color(ShapeColor::Uncolored);
        sim.apply(SimCommand::FillStorage {
            tile,
            item: Some(gray),
        })
        .expect("stockage vide");
        let parts = wanted_parts(&sim, &Settings::default(), Layer::Regular, None);
        assert_eq!(parts[&(id, 0)].look, Look::Shape(gray, px(18.0)));
    }

    /// La valeur d'un afficheur ne passe au-dessus du voile et du connecteur qu'avec le
    /// réglage et sur la couche wires. Les autres overlays ne bougent pas.
    #[test]
    fn display_values_rise_above_the_wires_overlay_only_with_the_setting() {
        let mut sim = Sim::default();
        let mut place = |kind, y, config| {
            let placement = Placement::new(kind, TilePos::new(10, y), Rotation::R0);
            sim.apply(SimCommand::Place(placement.with_config(config)))
                .expect("pose possible")
                .expect("bâtiment posé")
        };
        // L'émetteur, sous l'afficheur, envoie sa valeur vers le haut.
        let display = place(BuildingKind::Display, 10, None);
        let red = Item::Color(ShapeColor::Red);
        place(BuildingKind::ConstantSignal, 11, Some(red));
        let filter = place(BuildingKind::Filter, 20, None);
        sim.advance(2);

        let depths = |enabled, layer| {
            let settings = Settings {
                displays_on_wires_layer: enabled,
                ..Settings::default()
            };
            let parts = wanted_parts(&sim, &settings, layer, None);
            assert_eq!(parts[&(display, 0)].look, Look::Item(red));
            (parts[&(display, 0)].z, parts[&(filter, 0)].z)
        };
        let normal = depths(false, Layer::Regular);
        assert!(normal.0 < WIRES_OVERLAY_Z && normal.1 < WIRES_OVERLAY_Z);
        assert_eq!(depths(false, Layer::Wires), normal);
        assert_eq!(depths(true, Layer::Regular), normal);

        let (display_z, filter_z) = depths(true, Layer::Wires);
        // `depth_bias` ajoute moins de 0,8 à la profondeur du connecteur.
        assert!(display_z > WIRES_Z + PIN_Z + 0.8);
        assert_eq!(filter_z, normal.1);
    }
}
