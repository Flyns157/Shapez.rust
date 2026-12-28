//! Couche wires côté jeu : bascule de couche (E), voile vert, état des câbles,
//! valeurs des pins, levier (clic) et émetteur constant (clic pour ouvrir sa boîte de
//! dialogue, voir [`crate::hud::signal_edit`]).
//! Port de `hud/parts/layer_preview.js`, `lever_toggle.js`, `constant_signal_edit.js`
//! et du rendu de `systems/wire.js` et `systems/wired_pins.js`.

use std::collections::HashMap;

use bevy::{
    image::{
        ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler,
        ImageSamplerDescriptor,
    },
    math::Affine2,
    prelude::*,
    sprite_render::{MeshMaterial2d, SpriteMeshMaterial},
};
use shapez_core::Item;
use shapez_sim::{
    building::{BuildingKind, Layer},
    placement::{BuildingId, SimCommand},
    unlocks::wires_unlocked,
    wires::{WireState, is_truthy},
};

use crate::{
    AppState,
    hud::creative::SelectedStorage,
    hud::shop::OpenPanel,
    hud::signal_edit::SignalEdit,
    input::camera::{CameraSet, MainCamera, TILE_SIZE, Zoom, tile_to_world},
    input::editing_ui::{EditingSet, Editor},
    input::keybindings::{Action, just_pressed},
    input::placement_ui::{PlacementSet, PlacementState, is_reachable_from_wires},
    input::player_input::PlayerInput,
    persistence::settings::Settings,
    render::buildings_view::{BuildingView, WIRES_OVERLAY_Z, WIRES_Z, wire_sprite_path},
    render::screenshot::Exporting,
    render::shape_textures::ShapeTextures,
    sim::Sim,
    theme::{ThemeId, active},
};

/// Couche affichée et éditée (`root.currentLayer`).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ActiveLayer(pub Layer);

/// Les câbles se voient : sur leur couche, et sur la couche normale pendant une
/// sélection sur les deux couches ou tant que la sélection ou le plan en main en
/// contient (le voile vert, lui, reste propre à la couche wires).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WiresShown(bool);

impl WiresShown {
    /// Visibilité des éléments de la couche wires.
    pub fn visibility(self) -> Visibility {
        if self.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    }
}

/// Élément de la couche wires, visible selon [`WiresShown`].
#[derive(Component, Debug)]
pub struct WiresLayer;

/// Systèmes d'entrée de la couche wires (avant la pose des bâtiments).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WiresUiSet;

/// Voile de la couche wires (`HUDWiresOverlay.draw`), en deux calques : la teinte
/// verte posée sur la carte, puis le motif `overlay_tile.png` d'une tuile.
#[derive(Component, Debug)]
struct Overlay;

/// Teinte du voile (premier calque).
#[derive(Component, Debug)]
struct OverlayTint;

/// Motif du voile (second calque).
#[derive(Component, Debug)]
struct OverlayPattern;

/// Côté du voile, en tuiles : de quoi couvrir un écran 8K au zoom le plus faible de
/// la vue normale, comme la grille des tuiles. Pair, pour que le motif reste calé.
const OVERLAY_TILES: f32 = 512.0;

/// Couleur posée en mode `overlay` par `HUDWiresOverlay.draw`.
const OVERLAY_BLEND: [u8; 3] = [50, 200, 150];
/// Opacité de la teinte qui approche ce mode de fusion (Bevy n'a que le mélange
/// alpha) : assez pour le vert du jeu d'origine, en laissant voir la carte dessous.
const TINT_ALPHA: f32 = 0.6;
/// Part de lumière (linéaire) que le motif garde en thème OLED.
const OLED_PATTERN_LIGHT: f32 = 0.05;
/// Remplaçant du motif quand la grille est désactivée (`disableTileGrid`).
const PATTERN_FLAT: Color = Color::srgba(78.0 / 255.0, 137.0 / 255.0, 125.0 / 255.0, 0.75);

/// Apparence actuelle d'un câble : (conflit, allumé, forme).
#[derive(Component, Debug, PartialEq, Eq)]
struct WireLook(bool, bool, u8);

/// Valeur affichée sur un pin.
#[derive(Component, Debug)]
struct PinMarker;

/// Sprite qui change souvent d'aspect (câble, marqueur de pin) : les matériaux de rendu
/// qu'il reçoit sont gardés dans [`KeptSpriteMaterials`].
#[derive(Component, Debug)]
struct KeepSpriteMaterial;

/// Matériaux de rendu des câbles et des marqueurs de pins, gardés en vie toute la
/// partie.
///
/// Bevy dessine chaque `Sprite` avec un `SpriteMeshMaterial` qu'il partage entre les
/// sprites identiques, et le détruit dès que plus aucun sprite ne l'utilise. Un câble
/// qui passe d'un signal à un conflit à chaque tick créait et détruisait ainsi des
/// matériaux sans arrêt (environ 160 par seconde mesurés sur 12 câbles qui clignotent),
/// dont les places (« slots ») dans les tables de textures partagées du moteur de rendu
/// sont aussitôt reprises par d'autres sprites ; sur certaines machines, le câble finissait
/// dessiné avec la texture d'un autre sprite (porte XOR, marqueur de forme…). En gardant une poignée sur chaque matériau, Bevy réutilise toujours le
/// même pour un aspect donné : plus rien n'est créé ni libéré quand un câble clignote.
///
/// Les aspects possibles sont en nombre fini (couleur, forme et état d'un câble ;
/// image et taille d'un marqueur, les formes étant déjà gardées par `ShapeTextures`).
#[derive(Resource, Debug, Default)]
struct KeptSpriteMaterials(HashMap<AssetId<SpriteMeshMaterial>, Handle<SpriteMeshMaterial>>);

#[derive(Debug, Default)]
pub struct WiresUiPlugin;

impl Plugin for WiresUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveLayer>()
            .init_resource::<WiresShown>()
            .add_systems(OnEnter(AppState::InGame), spawn_overlay)
            .init_resource::<KeptSpriteMaterials>()
            .add_systems(
                OnExit(AppState::InGame),
                |mut layer: ResMut<ActiveLayer>,
                 mut shown: ResMut<WiresShown>,
                 mut kept: ResMut<KeptSpriteMaterials>| {
                    *layer = ActiveLayer::default();
                    *shown = WiresShown::default();
                    kept.0.clear();
                },
            )
            // Dans `Last` : Bevy pose le matériau d'un sprite modifié dans `PostUpdate`.
            .add_systems(
                Last,
                keep_sprite_materials.run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                (switch_layer, click_interactions)
                    .chain()
                    .in_set(WiresUiSet)
                    .after(CameraSet)
                    .after(EditingSet)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                // Dans `Update`, pas `PostUpdate` : Bevy y ajoute un `Mesh2d` à chaque `Sprite`
                // apparu, par une commande qui échoue (et plante le jeu) si l'entité a été
                // supprimée entre-temps par un autre système de `PostUpdate`.
                Update,
                (
                    (update_wires_shown, apply_visibility).chain(),
                    overlay_visibility,
                    follow_camera,
                    update_overlay_look,
                    update_wires,
                    update_pin_markers,
                )
                    .after(PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Résultat du mode de fusion `overlay` du canevas pour une composante.
fn blend_overlay(base: f32, top: f32) -> f32 {
    if base < 0.5 {
        2.0 * base * top
    } else {
        1.0 - 2.0 * (1.0 - base) * (1.0 - top)
    }
}

/// Teinte qui, posée à `TINT_ALPHA` sur le fond du thème, donne la même couleur que
/// `rgba(50, 200, 150)` en mode `overlay` sur ce fond.
fn tint_color(background: Color) -> Color {
    let base = background.to_srgba();
    let channel = |b: f32, top: u8| {
        let target = blend_overlay(b, f32::from(top) / 255.0);
        (b + (target - b) / TINT_ALPHA).clamp(0.0, 1.0)
    };
    Color::srgba(
        channel(base.red, OVERLAY_BLEND[0]),
        channel(base.green, OVERLAY_BLEND[1]),
        channel(base.blue, OVERLAY_BLEND[2]),
        TINT_ALPHA,
    )
}

/// Couleur et texture du motif selon le réglage de la grille.
fn pattern_look(settings: &Settings, tile: &Handle<Image>) -> (Color, Option<Handle<Image>>) {
    let (color, texture) = if settings.disable_tile_grid {
        (PATTERN_FLAT, None)
    } else {
        (Color::WHITE, Some(tile.clone()))
    };
    if settings.theme != ThemeId::Oled {
        return (color, texture);
    }
    // Le voile couvre tout l'écran : il garde sa teinte, presque éteinte.
    let c = color.to_linear();
    let dimmed = LinearRgba::new(
        c.red * OLED_PATTERN_LIGHT,
        c.green * OLED_PATTERN_LIGHT,
        c.blue * OLED_PATTERN_LIGHT,
        c.alpha,
    );
    (dimmed.into(), texture)
}

/// Texture du motif, répétée sur tout le voile.
#[derive(Resource, Debug)]
struct OverlayTile(Handle<Image>);

fn spawn_overlay(
    mut commands: Commands,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let tile: Handle<Image> = assets
        .load_builder()
        .with_settings(|s: &mut ImageLoaderSettings| {
            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                ..default()
            });
        })
        .load("sprites/wires/overlay_tile.png");
    let size = OVERLAY_TILES * TILE_SIZE;
    let quad = meshes.add(Rectangle::new(size, size));
    let (pattern_color, texture) = pattern_look(&settings, &tile);
    commands
        .spawn((
            Overlay,
            // `overlay_visibility` l'affiche.
            Visibility::Hidden,
            DespawnOnExit(AppState::InGame),
            Transform::from_xyz(0.0, 0.0, WIRES_OVERLAY_Z),
        ))
        .with_children(|overlay| {
            overlay.spawn((
                OverlayTint,
                Mesh2d(quad.clone()),
                MeshMaterial2d(materials.add(ColorMaterial::from(tint_color(
                    active(&settings).background,
                )))),
            ));
            overlay.spawn((
                OverlayPattern,
                Mesh2d(quad),
                MeshMaterial2d(materials.add(ColorMaterial {
                    color: pattern_color,
                    texture,
                    uv_transform: Affine2::from_scale(Vec2::splat(OVERLAY_TILES)),
                    ..default()
                })),
                Transform::from_xyz(0.0, 0.0, 0.5),
            ));
        });
    commands.insert_resource(OverlayTile(tile));
}

/// Suit le thème et le réglage `disableTileGrid` quand ils changent en partie.
fn update_overlay_look(
    settings: Res<Settings>,
    tile: Res<OverlayTile>,
    tint: Single<&MeshMaterial2d<ColorMaterial>, With<OverlayTint>>,
    pattern: Single<&MeshMaterial2d<ColorMaterial>, With<OverlayPattern>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    if !settings.is_changed() {
        return;
    }
    let tint_wanted = tint_color(active(&settings).background);
    if let Some(mut m) = materials.get_mut(&tint.0)
        && m.color != tint_wanted
    {
        m.color = tint_wanted;
    }
    let (color, texture) = pattern_look(&settings, &tile.0);
    if let Some(mut m) = materials.get_mut(&pattern.0)
        && (m.color != color || m.texture != texture)
    {
        m.color = color;
        m.texture = texture;
    }
}

/// Touche E (`switchLayers`), une fois les câbles débloqués.
fn switch_layer(
    keys: Res<ButtonInput<KeyCode>>,
    sim: Res<Sim>,
    panel: Res<OpenPanel>,
    settings: Res<Settings>,
    mut layer: ResMut<ActiveLayer>,
    mut placement: ResMut<PlacementState>,
) {
    if !just_pressed(&keys, Action::SwitchLayers) || panel.is_open() || !wires_unlocked(&sim) {
        return;
    }
    layer.0 = match layer.0 {
        Layer::Regular => Layer::Wires,
        Layer::Wires => Layer::Regular,
    };
    // Avec le réglage, un bâtiment présent dans les deux barres reste en main.
    if !(settings.wires_layer_pick_and_delete
        && placement.selected.is_some_and(is_reachable_from_wires))
    {
        placement.selected = None;
    }
}

/// Clic sur un levier (`HUDLeverToggle`) ou, sur la couche wires, sur un émetteur
/// constant (`HUDConstantSignalEdit`), ou en mode créatif sur un stockage : ils passent avant la pose de bâtiments.
fn click_interactions(
    input: PlayerInput,
    panel: Res<OpenPanel>,
    layer: Res<ActiveLayer>,
    placement: Res<PlacementState>,
    mut editor: ResMut<Editor>,
    mut signal_edit: ResMut<SignalEdit>,
    mut storage: ResMut<SelectedStorage>,
    mut sim: ResMut<Sim>,
) {
    let selecting = input.pressed(Action::MassSelectStart);
    if !input.mouse.just_pressed(MouseButton::Left)
        || panel.is_open()
        || editor.is_busy()
        || selecting
    {
        return;
    }
    let Some(tile) = placement.cursor_tile else {
        return;
    };
    if let Some((_, lever)) = sim.buildings.building_at(tile)
        && lever.kind == BuildingKind::Lever
    {
        let on = lever.config == Some(Item::Bool(true));
        let tx = sim.apply_all([SimCommand::Configure {
            tile,
            layer: Layer::Regular,
            config: (!on).then_some(Item::Bool(true)),
        }]);
        editor.record(tx);
        editor.swallow = true;
        return;
    }
    if layer.0 != Layer::Wires {
        // Mode créatif : les boutons du stockage visé.
        if sim.mode().is_creative() && placement.selected.is_none() && !placement.over_ui {
            let building = sim.buildings.building_at(tile).map(|(_, b)| b);
            editor.swallow |= storage.click(building);
        }
        return;
    }
    if let Some((_, signal)) = sim.buildings.building_at_layer(tile, Layer::Wires)
        && signal.kind == BuildingKind::ConstantSignal
    {
        signal_edit.open(tile, false);
        editor.swallow = true;
    }
}

fn update_wires_shown(
    input: PlayerInput,
    layer: Res<ActiveLayer>,
    placement: Res<PlacementState>,
    editor: Res<Editor>,
    sim: Res<Sim>,
    mut shown: ResMut<WiresShown>,
) {
    // Dès Ctrl+Alt, avant le clic : on voit ce qu'on va sélectionner.
    let can_start = placement.selected.is_none()
        && editor.blueprint.is_none()
        && input.pressed(Action::MassSelectStart);
    let selecting_all =
        input.pressed(Action::MassSelectAllLayers) && (editor.is_selecting() || can_start);
    let wanted = layer.0 == Layer::Wires || selecting_all || editor.holds_wires(&sim);
    shown.set_if_neq(WiresShown(wanted));
}

fn apply_visibility(shown: Res<WiresShown>, mut query: Query<&mut Visibility, With<WiresLayer>>) {
    if !shown.is_changed() {
        return;
    }
    for mut visibility in &mut query {
        *visibility = shown.visibility();
    }
}

/// Le voile vert de la couche wires n'est dessiné qu'en vue normale : en vue
/// d'ensemble, `core.js` ne dessine que `map.drawOverlay`, qui a son propre voile.
fn overlay_visibility(
    layer: Res<ActiveLayer>,
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
    mut overlay: Single<&mut Visibility, With<Overlay>>,
) {
    let wanted = if layer.0 == Layer::Wires && !is_overview(&zoom, exporting.as_deref()) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    overlay.set_if_neq(wanted);
}

/// Vue d'ensemble affichée à la place de la vue normale (un export dessine toujours
/// la vue normale).
fn is_overview(zoom: &Zoom, exporting: Option<&Exporting>) -> bool {
    zoom.is_overview() && exporting.is_none()
}

fn follow_camera(
    camera: Single<&Transform, (With<MainCamera>, Without<Overlay>)>,
    mut overlay: Single<&mut Transform, With<Overlay>>,
) {
    // Par pas d'une tuile, pour que le motif reste calé sur la grille.
    let snapped = (camera.translation.truncate() / TILE_SIZE).round() * TILE_SIZE;
    overlay.translation.x = snapped.x;
    overlay.translation.y = snapped.y;
}

/// Sprite et opacité de chaque câble selon son réseau
/// (`getSpriteSetAndOpacityForWire`).
fn update_wires(
    mut commands: Commands,
    shown: Res<WiresShown>,
    sim: Res<Sim>,
    assets: Res<AssetServer>,
    mut wires: Query<(Entity, &BuildingView, &mut Sprite, Option<&WireLook>), With<WiresLayer>>,
) {
    if !shown.0 {
        return;
    }
    for (entity, view, mut sprite, look) in &mut wires {
        let Some(building) = sim.buildings.get(view.0) else {
            continue;
        };
        if building.kind != BuildingKind::Wire {
            continue;
        }
        let (conflict, lit) = match sim.wiring.wire_state(view.0) {
            WireState::Unconnected => (false, false),
            WireState::Conflict => (true, true),
            WireState::Value(v) => (false, is_truthy(v)),
        };
        let wanted = WireLook(conflict, lit, building.rotation_variant);
        if look == Some(&wanted) {
            continue;
        }
        sprite.image = assets.load(wire_sprite_path(
            building.variant,
            building.rotation_variant,
            conflict,
        ));
        sprite.color = Color::WHITE.with_alpha(if lit { 1.0 } else { 0.5 });
        commands
            .entity(entity)
            .try_insert((wanted, KeepSpriteMaterial));
    }
}

/// Sprites à matériau gardé qui viennent d'en recevoir un.
type KeptMaterialChanged = (
    With<KeepSpriteMaterial>,
    Changed<MeshMaterial2d<SpriteMeshMaterial>>,
);

/// Garde une poignée sur chaque matériau reçu par un câble ou un marqueur de pin (voir
/// [`KeptSpriteMaterials`]).
fn keep_sprite_materials(
    mut kept: ResMut<KeptSpriteMaterials>,
    changed: Query<&MeshMaterial2d<SpriteMeshMaterial>, KeptMaterialChanged>,
) {
    for material in &changed {
        kept.0
            .entry(material.id())
            .or_insert_with(|| material.0.clone());
    }
}

/// Petits marqueurs des valeurs portées par les pins (`WiredPinsSystem.drawChunk`).
fn update_pin_markers(
    mut commands: Commands,
    layer: Res<ActiveLayer>,
    sim: Res<Sim>,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    mut shown: Local<HashMap<(BuildingId, usize), (Entity, Item)>>,
    alive: Query<(), With<PinMarker>>,
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
) {
    let mut wanted: HashMap<(BuildingId, usize), (Item, Vec2)> = HashMap::new();
    // Pas de marqueurs en vue d'ensemble : `WiredPinsSystem.drawChunk` n'y est pas appelé.
    if layer.0 == Layer::Wires && !is_overview(&zoom, exporting.as_deref()) {
        for (id, building) in sim.buildings.iter() {
            for (k, pin) in building.world_pins().iter().enumerate() {
                let Some(value) = sim.wiring.pin_value(id, k) else {
                    continue;
                };
                let center = tile_to_world(pin.pos.x as f32 + 0.5, pin.pos.y as f32 + 0.5);
                let (dx, dy) = pin.direction.offset();
                let offset = Vec2::new(dx as f32, -(dy as f32)) * 9.1 / 32.0 * TILE_SIZE;
                wanted.insert((id, k), (value, center + offset));
            }
        }
    }
    shown.retain(|key, (entity, value)| {
        // Marqueurs supprimés en quittant la partie : à recréer au retour.
        let keep = alive.contains(*entity) && wanted.get(key).is_some_and(|(v, _)| v == value);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    for (key, (value, pos)) in wanted {
        if shown.contains_key(&key) {
            continue;
        }
        let (image, size) = match value {
            Item::Bool(b) => (
                assets.load(if b {
                    "sprites/wires/boolean_true.png"
                } else {
                    "sprites/wires/boolean_false.png"
                }),
                9.0,
            ),
            Item::Color(c) => (
                assets.load(format!("sprites/colors/{}.png", c.js_name())),
                14.0,
            ),
            Item::Shape(id) => (
                textures.get_or_render(*sim.registry.get(id), &mut images),
                9.0,
            ),
        };
        let entity = commands
            .spawn((
                PinMarker,
                KeepSpriteMaterial,
                DespawnOnExit(AppState::InGame),
                Sprite {
                    image,
                    custom_size: Some(Vec2::splat(size / 32.0 * TILE_SIZE)),
                    ..default()
                },
                Transform::from_translation(pos.extend(WIRES_Z + 3.0)),
            ))
            .id();
        shown.insert(key, (entity, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_layers_keeps_the_pinned_buildings_in_hand_with_the_setting() {
        let cases = [
            (true, BuildingKind::Reader, true),
            (true, BuildingKind::Belt, false),
            (false, BuildingKind::Reader, false),
        ];
        for (enabled, kind, kept) in cases {
            let mut sim = Sim::default();
            sim.hub
                .grant_reward(shapez_sim::hub_goals::Reward::WiresPainterAndLevers);
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::KeyE);
            let mut placement = PlacementState::default();
            placement.select(Some(kind), false);
            let mut app = App::new();
            app.insert_resource(sim)
                .insert_resource(keys)
                .insert_resource(Settings {
                    wires_layer_pick_and_delete: enabled,
                    ..default()
                })
                .insert_resource(placement)
                .init_resource::<OpenPanel>()
                .init_resource::<ActiveLayer>()
                .add_systems(Update, switch_layer);
            app.update();
            assert_eq!(app.world().resource::<ActiveLayer>().0, Layer::Wires);
            let held = app.world().resource::<PlacementState>().selected;
            assert_eq!(held, kept.then_some(kind));
        }
    }

    /// Un matériau quitté par un câble reste en vie (Bevy le réutilisera quand le câble
    /// reprendra cet aspect) ; celui d'un sprite ordinaire est libéré.
    #[test]
    fn materials_left_by_flickering_sprites_stay_alive() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<SpriteMeshMaterial>()
            .init_resource::<KeptSpriteMaterials>()
            .add_systems(Last, keep_sprite_materials);
        let add = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Assets<SpriteMeshMaterial>>()
                .add(SpriteMeshMaterial::default())
        };
        let (signal, conflict, plain) = (add(&mut app), add(&mut app), add(&mut app));
        let ids = (signal.id(), conflict.id(), plain.id());
        let wire = app
            .world_mut()
            .spawn((KeepSpriteMaterial, MeshMaterial2d(signal)))
            .id();
        let other = app.world_mut().spawn(MeshMaterial2d(plain)).id();
        app.update();

        // Le câble passe en conflit, l'autre sprite perd son matériau.
        app.world_mut()
            .entity_mut(wire)
            .insert(MeshMaterial2d(conflict));
        app.world_mut()
            .entity_mut(other)
            .remove::<MeshMaterial2d<SpriteMeshMaterial>>();
        for _ in 0..3 {
            app.update();
        }
        let materials = app.world().resource::<Assets<SpriteMeshMaterial>>();
        assert!(materials.contains(ids.0), "matériau du signal libéré");
        assert!(materials.contains(ids.1), "matériau du conflit libéré");
        assert!(!materials.contains(ids.2), "matériau ordinaire gardé");
        assert_eq!(app.world().resource::<KeptSpriteMaterials>().0.len(), 2);
    }

    /// Sur la couche normale, les câbles apparaissent avec Ctrl+Alt, sauf bâtiment en
    /// main (Ctrl et Alt y ont un autre rôle).
    #[test]
    fn wires_show_while_selecting_on_all_layers() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ActiveLayer>()
            .init_resource::<WiresShown>()
            .init_resource::<PlacementState>()
            .init_resource::<Editor>()
            .insert_resource(Sim::default())
            .add_systems(Update, (update_wires_shown, apply_visibility).chain());
        let wire = app.world_mut().spawn((WiresLayer, Visibility::Hidden)).id();
        let shown = |app: &mut App, keys: &[KeyCode]| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            for &key in keys {
                input.press(key);
            }
            app.update();
            app.world().get::<Visibility>(wire) == Some(&Visibility::Inherited)
        };
        let both = [KeyCode::ControlLeft, KeyCode::AltLeft];
        assert!(!shown(&mut app, &[]));
        assert!(!shown(&mut app, &[KeyCode::ControlLeft]));
        assert!(!shown(&mut app, &[KeyCode::AltLeft]));
        assert!(shown(&mut app, &both));
        assert!(!shown(&mut app, &[]));
        app.world_mut().resource_mut::<PlacementState>().selected = Some(BuildingKind::Belt);
        assert!(!shown(&mut app, &both));
        app.world_mut().resource_mut::<ActiveLayer>().0 = Layer::Wires;
        assert!(shown(&mut app, &[]));
    }

    fn rgb(color: Color) -> [u8; 3] {
        let c = color.to_srgba();
        [c.red, c.green, c.blue].map(|v| (v * 255.0).round() as u8)
    }

    #[test]
    fn the_oled_overlay_is_dimmed_with_and_without_the_grid() {
        for disable_tile_grid in [false, true] {
            let look = |theme| {
                let settings = Settings {
                    theme,
                    disable_tile_grid,
                    ..Settings::default()
                };
                pattern_look(&settings, &Handle::default()).0.to_linear()
            };
            let (dark, oled) = (look(ThemeId::Dark), look(ThemeId::Oled));
            assert!(oled.luminance() < 0.1 * dark.luminance());
            assert_eq!(oled.alpha, dark.alpha);
        }
    }

    /// La teinte posée sur le fond doit donner le vert du mode `overlay` du JS :
    /// (24, 99, 83) sur le fond sombre, (224, 248, 244) sur le fond clair.
    #[test]
    fn tint_matches_canvas_overlay_on_theme_background() {
        for (theme, expected) in [
            (ThemeId::Dark, [24, 99, 83]),
            (ThemeId::Light, [224, 248, 244]),
        ] {
            let background = theme.colors().background;
            let tint = tint_color(background).to_srgba();
            let base = background.to_srgba();
            let mixed = Color::srgb(
                base.red + (tint.red - base.red) * tint.alpha,
                base.green + (tint.green - base.green) * tint.alpha,
                base.blue + (tint.blue - base.blue) * tint.alpha,
            );
            for (got, want) in rgb(mixed).into_iter().zip(expected) {
                assert!(
                    got.abs_diff(want) <= 2,
                    "{theme:?}: {got} au lieu de {want}"
                );
            }
        }
    }
}
