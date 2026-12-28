//! Caméra de jeu : déplacement (clavier, glisser, bord de l'écran), zoom vers le
//! curseur (port simplifié de `src/js/game/camera.js`). Réglages appliqués :
//! `scrollWheelSensitivity`, `zoomToCursor`, `movementSpeed`, `enableMousePan`, `minZoom`.
//!
//! Touches de navigation : déplacement (plus rapide avec `mapMoveFaster`), zoom au
//! clavier (`mapZoomIn`, `mapZoomOut`) et retour au hub (`centerMap`), ces deux derniers
//! animés comme `desiredZoom` et `desiredCenter` du JS.

use bevy::{
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{MouseScrollUnit, MouseWheel},
    },
    picking::{
        hover::{HoverMap, Hovered},
        pointer::PointerId,
    },
    prelude::*,
    ui_widgets::ScrollArea,
};

use crate::{
    AppState,
    hud::shop::OpenPanel,
    input::editing_ui::Editor,
    input::keybindings::{Action, is_key_of, just_pressed, pressed, shortcut_modifier},
    input::placement_ui::PlacementState,
    input::player_input::PlayerInput,
    persistence::settings::Settings,
    ui_kit::{Modal, game_input_allowed},
};

/// Taille d'une tuile en unités monde (`globalConfig.tileSize`).
pub const TILE_SIZE: f32 = 32.0;
/// Bornes du zoom (`minZoomLevel`, `maxZoomLevel`). La borne basse est la valeur par
/// défaut du réglage `minZoom`.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 3.0;
/// Bornes du réglage `minZoom`, en pourcentage. À 1 %, des dizaines de milliers de chunks
/// sont à l'écran : `render/overview.rs` les regroupe en régions.
pub const MIN_ZOOM_PERCENT: (u32, u32) = (1, 50);
/// Sous ce zoom, on passe en vue d'ensemble (`mapChunkOverviewMinZoom`) : valeur par
/// défaut du réglage `mapViewZoom`.
pub const OVERVIEW_ZOOM: f32 = 0.9;
/// Bornes du réglage `mapViewZoom`, en pourcentage.
pub const OVERVIEW_ZOOM_PERCENT: (u32, u32) = (20, 100);
/// Vitesse du déplacement au clavier, en pixels d'écran par seconde.
const KEYBOARD_SPEED: f32 = 800.0;
/// Bande du bord de l'écran qui déplace la carte (`panAreaPixels`).
const EDGE_PAN_PIXELS: f32 = 2.0;
/// Vitesse du déplacement au bord, en pixels d'écran par seconde (`0.5 * dt` en ms).
const EDGE_PAN_SPEED: f32 = 500.0;
/// Facteur d'un cran de molette à la sensibilité normale.
const WHEEL_STEP: f32 = 0.2;
/// Facteur d'un appui sur `mapZoomIn` ou `mapZoomOut` (`zoomLevel * 1.2`).
const KEY_ZOOM_STEP: f32 = 1.2;
/// Multiplicateur de vitesse avec `mapMoveFaster` maintenue.
const FASTER_FACTOR: f32 = 4.0;
/// Pas de la physique de la caméra du JS, en millisecondes (4 pas par image à 60 i/s).
const PHYSICS_STEP_MS: f32 = 1000.0 / 240.0;

/// Zoom et centre vers lesquels la caméra glisse (`desiredZoom`, `desiredCenter`).
/// Un geste de l'utilisateur (molette, glisser) annule la cible concernée.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct CameraTarget {
    pub zoom: Option<f32>,
    /// Centre visé, en unités monde.
    pub center: Option<Vec2>,
}

/// Rapproche `zoom` de `target` pour `dt_ms` millisecondes, comme
/// `internalUpdateZooming` : à chaque pas, `zoom = zoom × fondu + cible × (1 − fondu)`,
/// avec un fondu de 0,94 en rapprochant et de 0,9 en éloignant. `None` une fois la
/// cible atteinte.
pub fn approach_zoom(zoom: f32, target: f32, dt_ms: f32) -> (f32, Option<f32>) {
    if (zoom - target).abs() <= 0.0001 {
        return (target, None);
    }
    let fade: f32 = if zoom > target { 0.9 } else { 0.94 };
    let keep = fade.powf(dt_ms / PHYSICS_STEP_MS);
    (zoom * keep + target * (1.0 - keep), Some(target))
}

/// Rapproche `center` de `target` pour `dt_ms` millisecondes, comme
/// `internalUpdateCentering` : chaque pas parcourt `min(1, pas × 0,008)` de l'écart, et
/// on s'arrête à moins d'un pixel d'écran. `None` une fois la cible atteinte.
pub fn approach_center(center: Vec2, target: Vec2, zoom: f32, dt_ms: f32) -> (Vec2, Option<Vec2>) {
    if center.distance(target) <= 1.0 / zoom {
        return (center, None);
    }
    let per_step = (PHYSICS_STEP_MS * 0.008).min(1.0);
    let keep = (1.0 - per_step).powf(dt_ms / PHYSICS_STEP_MS);
    (target + (center - target) * keep, Some(target))
}

/// Facteur de zoom pour `steps` crans de molette (positif = rapprocher) : chaque cran
/// multiplie par `1 + 0,2 × sensibilité`, comme `1 + 0.15 * sensibilité` du JS mais
/// avec le pas qu'avait déjà le portage à la sensibilité normale.
pub fn wheel_factor(sensitivity: f32, steps: f32) -> f32 {
    (1.0 + WHEEL_STEP * sensitivity).powf(steps)
}

/// Direction du déplacement au bord de l'écran (Y vers le haut, comme le monde), pour
/// un curseur en coordonnées de fenêtre (Y vers le bas). Nulle hors de la fenêtre.
pub fn edge_pan_direction(cursor: Vec2, size: Vec2) -> Vec2 {
    if cursor.x < 0.0 || cursor.y < 0.0 || cursor.x > size.x || cursor.y > size.y {
        return Vec2::ZERO;
    }
    let mut dir = Vec2::ZERO;
    if cursor.x < EDGE_PAN_PIXELS {
        dir.x -= 1.0;
    }
    if cursor.x > size.x - EDGE_PAN_PIXELS {
        dir.x += 1.0;
    }
    if cursor.y < EDGE_PAN_PIXELS {
        dir.y += 1.0;
    }
    if cursor.y > size.y - EDGE_PAN_PIXELS {
        dir.y -= 1.0;
    }
    dir
}

/// Niveau de zoom au sens du JS : 1 = une tuile fait 32 pixels. Le second champ est le
/// zoom sous lequel on passe en vue d'ensemble, tenu à jour depuis le réglage
/// `mapViewZoom` ([`Zoom::set_overview_below`]).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Zoom(pub f32, f32);

impl Default for Zoom {
    fn default() -> Self {
        Self(1.0, OVERVIEW_ZOOM)
    }
}

impl Zoom {
    pub fn is_overview(self) -> bool {
        self.0 < self.1
    }

    /// Zoom sous lequel la vue d'ensemble (vue carte) remplace la vue normale.
    pub fn overview_below(self) -> f32 {
        self.1
    }

    pub fn set_overview_below(&mut self, threshold: f32) {
        self.1 = threshold;
    }
}

/// Applique le réglage `mapViewZoom` au seuil de la vue d'ensemble ; ne touche la
/// ressource que s'il a changé, pour ne pas la marquer modifiée à chaque image.
fn sync_overview_threshold(settings: Res<Settings>, mut zoom: ResMut<Zoom>) {
    if zoom.overview_below() != settings.map_view_zoom {
        zoom.set_overview_below(settings.map_view_zoom);
    }
}

/// Convertit une tuile (Y vers le bas) en position monde Bevy (Y vers le haut).
pub fn tile_to_world(x: f32, y: f32) -> Vec2 {
    Vec2::new(x * TILE_SIZE, -y * TILE_SIZE)
}

/// Inverse de [`tile_to_world`], en tuiles fractionnaires.
pub fn world_to_tile(world: Vec2) -> Vec2 {
    Vec2::new(world.x / TILE_SIZE, -world.y / TILE_SIZE)
}

/// Ce que montre la caméra à l'image en cours, d'après son `Transform` et le [`Zoom`].
///
/// À utiliser dans `Update` à la place de `Camera::world_to_viewport` et de ses
/// inverses : ils lisent le `GlobalTransform` et la projection, que Bevy ne recalcule que
/// dans `PostUpdate`, donc ceux de l'image précédente.
#[derive(Debug, Clone, Copy)]
pub struct CameraView {
    center: Vec2,
    zoom: f32,
    window: Vec2,
}

impl CameraView {
    pub fn new(window: &Window, camera: &Transform, zoom: Zoom) -> Self {
        Self {
            center: camera.translation.truncate(),
            zoom: zoom.0,
            window: Vec2::new(window.width(), window.height()),
        }
    }

    /// Position dans la fenêtre (pixels logiques, Y vers le bas) d'un point du monde.
    pub fn world_to_screen(self, world: Vec2) -> Vec2 {
        let from_center = (world - self.center) * self.zoom;
        self.window / 2.0 + Vec2::new(from_center.x, -from_center.y)
    }

    /// Inverse de [`CameraView::world_to_screen`].
    pub fn screen_to_world(self, screen: Vec2) -> Vec2 {
        let from_center = (screen - self.window / 2.0) / self.zoom;
        self.center + Vec2::new(from_center.x, -from_center.y)
    }
}

/// La caméra de jeu, qui suit le joueur ; l'export de la base en a une autre.
#[derive(Component, Debug, Default)]
pub struct MainCamera;

/// Systèmes de la caméra ; le rendu de la carte passe après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraSet;

/// Rôle du clic droit maintenu, décidé à l'appui par la pose de bâtiments
/// (`HUDBuildingPlacerLogic.onMouseDown`) : sur un bâtiment il supprime, et tout ce
/// que le curseur survole ensuite ; sur une case vide il déplace la carte.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RightDrag {
    /// Bouton relâché.
    #[default]
    Released,
    /// Déplace la carte.
    Pan,
    /// Supprime ce que le curseur survole.
    Delete,
    /// L'appui a seulement désélectionné le bâtiment en main : rien d'autre.
    Idle,
}

/// Le clic gauche maintenu déplace la carte (`Camera.combinedSingleTouchStartHandler`) :
/// décidé à l'appui, quand rien d'autre ne prend le clic (bâtiment ou plan en main,
/// Ctrl pour la sélection, interface sous le curseur), puis abandonné si un levier ou
/// un émetteur de signal l'a pris (`Editor::swallow`).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LeftDrag(pub bool);

#[derive(Debug, Default)]
pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Zoom>()
            .init_resource::<RightDrag>()
            .init_resource::<LeftDrag>()
            .init_resource::<CameraTarget>()
            .add_systems(OnEnter(AppState::InGame), reset_camera)
            .add_systems(OnExit(AppState::InGame), reset_camera)
            .add_systems(Update, sync_overview_threshold.before(CameraSet))
            .add_systems(
                Update,
                (
                    navigation_keys,
                    keyboard_pan,
                    left_drag,
                    edge_pan,
                    drag_pan,
                    wheel_zoom,
                    follow_target,
                    limit_zoom,
                    apply_zoom,
                )
                    .chain()
                    .in_set(CameraSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Au départ, la caméra est centrée sur la tuile (-5, 2) comme dans `core.js`.
fn reset_camera(
    mut zoom: ResMut<Zoom>,
    mut target: ResMut<CameraTarget>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
) {
    zoom.0 = 1.0;
    *target = CameraTarget::default();
    for mut t in &mut camera {
        t.translation = tile_to_world(-5.0, 2.0).extend(0.0);
    }
}

/// `centerMap`, `mapZoomIn` et `mapZoomOut` (`Camera.bindKeys`). Le zoom suit la
/// répétition du clavier (`repeated: true`) ; il part du zoom courant, pas de la cible.
/// Rien pendant un menu ou un dialogue ([`game_input_allowed`]), ni avec Ctrl.
fn navigation_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    mut target: ResMut<CameraTarget>,
    modals: Query<(), With<Modal>>,
    overlay: Option<Res<crate::state::MenuOverlay>>,
) {
    if !game_input_allowed(overlay, modals) || shortcut_modifier(&keys) {
        typed.clear();
        return;
    }
    for event in typed.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        let factor = if is_key_of(Action::MapZoomIn, event.key_code) {
            KEY_ZOOM_STEP
        } else if is_key_of(Action::MapZoomOut, event.key_code) {
            1.0 / KEY_ZOOM_STEP
        } else {
            continue;
        };
        target.zoom = Some(settings.clamp_zoom(zoom.0 * factor));
    }
    if just_pressed(&keys, Action::CenterMap) {
        // Le hub est centré sur l'origine du monde (`centerOnMap`).
        target.center = Some(Vec2::ZERO);
    }
}

/// Glisse vers le zoom et le centre visés ([`CameraTarget`]).
fn follow_target(
    time: Res<Time>,
    mut zoom: ResMut<Zoom>,
    mut target: ResMut<CameraTarget>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    if *target == CameraTarget::default() {
        return;
    }
    let dt_ms = time.delta_secs() * 1000.0;
    if let Some(wanted) = target.zoom {
        let (new, rest) = approach_zoom(zoom.0, wanted, dt_ms);
        zoom.0 = new;
        target.zoom = rest;
    }
    if let Some(wanted) = target.center {
        let (new, rest) = approach_center(camera.translation.truncate(), wanted, zoom.0, dt_ms);
        camera.translation = new.extend(camera.translation.z);
        target.center = rest;
    }
}

fn keyboard_pan(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    target: Res<CameraTarget>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    // Ctrl+lettre est un raccourci (annuler, copier…), pas un déplacement. Le clavier
    // ne déplace pas la carte pendant le retour au hub (`internalUpdateKeyboardForce`).
    if shortcut_modifier(&keys) || target.center.is_some() {
        return;
    }
    let mut dir = Vec2::ZERO;
    if pressed(&keys, Action::MapMoveUp) {
        dir.y += 1.0;
    }
    if pressed(&keys, Action::MapMoveDown) {
        dir.y -= 1.0;
    }
    if pressed(&keys, Action::MapMoveLeft) {
        dir.x -= 1.0;
    }
    if pressed(&keys, Action::MapMoveRight) {
        dir.x += 1.0;
    }
    if dir != Vec2::ZERO {
        // Vitesse constante à l'écran, quel que soit le zoom.
        let faster = if pressed(&keys, Action::MapMoveFaster) {
            FASTER_FACTOR
        } else {
            1.0
        };
        let speed = KEYBOARD_SPEED * settings.movement_speed.value() * faster / zoom.0;
        camera.translation += (dir.normalize() * speed * time.delta_secs()).extend(0.0);
    }
}

/// Déplacement quand le curseur touche le bord de la fenêtre (`enableMousePan`), à la
/// vitesse du réglage `movementSpeed`, pas pendant un glisser ni sous un panneau.
fn edge_pan(
    settings: Res<Settings>,
    time: Res<Time>,
    zoom: Res<Zoom>,
    buttons: Res<ButtonInput<MouseButton>>,
    left: Res<LeftDrag>,
    panel: Option<Res<OpenPanel>>,
    window: Single<&Window>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    if !settings.enable_mouse_pan
        || !window.focused
        || panel.is_some_and(|p| p.is_open())
        || left.0
        || buttons.any_pressed([MouseButton::Middle, MouseButton::Right])
    {
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let dir = edge_pan_direction(cursor, Vec2::new(window.width(), window.height()));
    if dir != Vec2::ZERO {
        let speed = EDGE_PAN_SPEED * settings.movement_speed.value() / zoom.0;
        camera.translation += (dir * speed * time.delta_secs()).extend(0.0);
    }
}

/// Ce qui, à l'appui du clic gauche, le prend avant la caméra.
#[derive(Debug, Default, Clone, Copy)]
pub struct LeftPress {
    /// Un panneau (améliorations, statistiques…) est ouvert.
    pub panel_open: bool,
    /// Le curseur est sur l'interface (barre, boutons, liste des balises, dialogue).
    pub over_ui: bool,
    /// Un bâtiment est en main : le clic le pose (`HUDBuildingPlacerLogic`).
    pub building_in_hand: bool,
    /// Un plan est en main : le clic le colle (`HUDBlueprintPlacer`).
    pub blueprint_in_hand: bool,
    /// Touche de sélection de masse (Ctrl par défaut) : le clic commence une sélection
    /// (`HUDMassSelector`).
    pub ctrl: bool,
}

impl LeftPress {
    /// Le clic gauche déplace la carte quand personne d'autre ne le prend.
    pub fn pans(self) -> bool {
        !(self.panel_open
            || self.over_ui
            || self.building_in_hand
            || self.blueprint_in_hand
            || self.ctrl)
    }
}

/// Décide à l'appui du clic gauche s'il déplace la carte, et l'arrête au relâchement ou
/// dès qu'un levier ou un émetteur de signal a pris le clic.
fn left_drag(
    input: PlayerInput,
    panel: Option<Res<OpenPanel>>,
    placement: Option<Res<PlacementState>>,
    editor: Option<Res<Editor>>,
    hover: Option<Res<HoverMap>>,
    ui_nodes: Query<(), With<Node>>,
    mut left: ResMut<LeftDrag>,
) {
    if input.mouse.just_pressed(MouseButton::Left) {
        // Tout nœud d'interface sous la souris (les fonds transparents qui couvrent
        // l'écran sont `Pickable::IGNORE` et n'y figurent pas).
        let over_node = hover
            .as_ref()
            .and_then(|h| h.get(&PointerId::Mouse))
            .is_some_and(|hits| hits.keys().any(|&e| ui_nodes.contains(e)));
        let press = LeftPress {
            panel_open: panel.is_some_and(|p| p.is_open()),
            over_ui: over_node || placement.as_ref().is_some_and(|p| p.over_ui),
            building_in_hand: placement.as_ref().is_some_and(|p| p.selected.is_some()),
            blueprint_in_hand: editor.as_ref().is_some_and(|e| e.blueprint.is_some()),
            ctrl: input.pressed(Action::MassSelectStart),
        };
        left.0 = press.pans();
    } else if !input.mouse.pressed(MouseButton::Left) || editor.is_some_and(|e| e.swallow) {
        left.0 = false;
    }
}

/// Glisser la carte au clic gauche ou au bouton du milieu, ou au clic droit commencé
/// sur une case vide. La carte suit le curseur (position dans la fenêtre), comme dans
/// le JS.
fn drag_pan(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    zoom: Res<Zoom>,
    left: Res<LeftDrag>,
    right: Res<RightDrag>,
    mut last: Local<Option<Vec2>>,
    mut target: ResMut<CameraTarget>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    let panning = (buttons.pressed(MouseButton::Left) && left.0)
        || buttons.pressed(MouseButton::Middle)
        || (buttons.pressed(MouseButton::Right) && *right == RightDrag::Pan);
    let cursor = window.cursor_position();
    if panning && let (Some(previous), Some(current)) = (*last, cursor) {
        let delta = (current - previous) / zoom.0;
        if delta != Vec2::ZERO {
            camera.translation.x -= delta.x;
            camera.translation.y += delta.y;
            // Glisser la carte annule le retour au hub.
            if target.center.is_some() {
                target.center = None;
            }
        }
    }
    *last = if panning { cursor } else { None };
}

fn wheel_zoom(
    mut wheel: MessageReader<MouseWheel>,
    scroll_areas: Query<&Hovered, With<ScrollArea>>,
    mut zoom: ResMut<Zoom>,
    mut target: ResMut<CameraTarget>,
    settings: Res<Settings>,
    window: Single<&Window>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    // La molette sur une liste qui défile (balises…) la fait défiler sans zoomer.
    if scroll_areas.iter().any(Hovered::get) {
        wheel.clear();
        return;
    }
    let steps: f32 = wheel
        .read()
        .map(|ev| match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 100.0,
        })
        .sum();
    if steps == 0.0 {
        return;
    }
    // La molette prend la main sur un zoom au clavier en cours.
    target.zoom = None;
    let old = zoom.0;
    let sensitivity = settings.scroll_wheel_sensitivity.value();
    let new = settings.clamp_zoom(old * wheel_factor(sensitivity, steps));
    if new == old {
        return;
    }
    let view = CameraView::new(&window, &camera, *zoom);
    zoom.0 = new;

    // Garde le point sous le curseur fixe à l'écran ; sans `zoomToCursor`, le zoom se
    // fait autour du centre de l'écran, qui ne bouge donc pas.
    if !settings.zoom_to_cursor {
        return;
    }
    if let Some(cursor) = window.cursor_position() {
        let world = view.screen_to_world(cursor);
        let center = camera.translation.truncate();
        let new_center = world + (center - world) * (old / new);
        camera.translation = new_center.extend(camera.translation.z);
        target.center = None;
    }
}

/// Ramène le zoom dans ses bornes (`clampZoomLevel`), d'où qu'il vienne : saut vers une
/// balise, retour à la vue précédente, ou réglage `minZoom` changé en cours de partie.
fn limit_zoom(settings: Res<Settings>, mut zoom: ResMut<Zoom>) {
    let limited = settings.clamp_zoom(zoom.0);
    if zoom.0 != limited {
        zoom.0 = limited;
    }
}

fn apply_zoom(zoom: Res<Zoom>, mut projection: Single<&mut Projection, With<MainCamera>>) {
    if let Projection::Orthographic(ortho) = projection.as_mut()
        && ortho.scale != 1.0 / zoom.0
    {
        ortho.scale = 1.0 / zoom.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::Key;

    #[test]
    fn left_click_pans_only_when_nothing_else_takes_it() {
        assert!(LeftPress::default().pans());
        let taken = [
            LeftPress {
                panel_open: true,
                ..default()
            },
            LeftPress {
                over_ui: true,
                ..default()
            },
            LeftPress {
                building_in_hand: true,
                ..default()
            },
            LeftPress {
                blueprint_in_hand: true,
                ..default()
            },
            LeftPress {
                ctrl: true,
                ..default()
            },
        ];
        for press in taken {
            assert!(!press.pans(), "{press:?}");
        }
    }

    #[test]
    fn key_zoom_glides_like_the_js() {
        // Un pas de physique : 0,94 du zoom courant, 0,06 de la cible.
        let (z, rest) = approach_zoom(1.0, 1.2, PHYSICS_STEP_MS);
        assert!((z - (0.94 + 0.06 * 1.2)).abs() < 1e-5);
        assert_eq!(rest, Some(1.2));
        // En éloignant, le fondu est plus rapide (0,9).
        let (z, _) = approach_zoom(1.0, 1.0 / 1.2, PHYSICS_STEP_MS);
        assert!((z - (0.9 + 0.1 / 1.2)).abs() < 1e-5);
        // Une seconde suffit pour arriver.
        let mut zoom = 1.0;
        let mut target = Some(1.2);
        for _ in 0..60 {
            let Some(t) = target else { break };
            (zoom, target) = approach_zoom(zoom, t, 1000.0 / 60.0);
        }
        assert_eq!(target, None);
        assert_eq!(zoom, 1.2);
    }

    #[test]
    fn center_map_glides_back_to_the_hub() {
        let (c, rest) = approach_center(Vec2::new(1000.0, 0.0), Vec2::ZERO, 1.0, PHYSICS_STEP_MS);
        assert!((c.x - 1000.0 * (1.0 - PHYSICS_STEP_MS * 0.008)).abs() < 1e-3);
        assert_eq!(rest, Some(Vec2::ZERO));
        let mut center = Vec2::new(5000.0, -3000.0);
        let mut target = Some(Vec2::ZERO);
        let mut frames = 0;
        while let Some(t) = target {
            (center, target) = approach_center(center, t, 1.0, 1000.0 / 60.0);
            frames += 1;
            assert!(frames < 600, "jamais arrivé");
        }
        assert!(center.length() <= 1.0);
    }

    #[test]
    fn tile_world_roundtrip() {
        let w = tile_to_world(3.0, -2.0);
        assert_eq!(w, Vec2::new(96.0, 64.0));
        assert_eq!(world_to_tile(w), Vec2::new(3.0, -2.0));
    }

    #[test]
    fn camera_view_maps_screen_and_world() {
        let mut window = Window::default();
        window.resolution.set(1280.0, 720.0);
        let camera = Transform::from_xyz(100.0, 50.0, 0.0);
        let zoom = Zoom(0.5, OVERVIEW_ZOOM);
        let view = CameraView::new(&window, &camera, zoom);
        // Le centre de la caméra est au milieu de la fenêtre ; Y s'inverse.
        let middle = Vec2::new(640.0, 360.0);
        assert_eq!(view.world_to_screen(Vec2::new(100.0, 50.0)), middle);
        let corner = Vec2::new(100.0 - 1280.0, 50.0 + 720.0);
        assert_eq!(view.world_to_screen(corner), Vec2::ZERO);
        assert_eq!(view.screen_to_world(Vec2::ZERO), corner);
    }

    /// Partie avec la caméra seule, sans interface, au réglage `min_zoom`.
    fn camera_app(min_zoom: f32) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(AppState::InGame)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<Key>>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseWheel>()
            .insert_resource(Settings {
                min_zoom,
                ..default()
            })
            .add_plugins(CameraPlugin);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn((
            MainCamera,
            Transform::default(),
            Projection::Orthographic(OrthographicProjection::default_2d()),
        ));
        app.update();
        app
    }

    fn scroll(app: &mut App, steps: f32) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: steps,
            window: Entity::PLACEHOLDER,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
        app.update();
    }

    #[test]
    fn wheel_stops_at_the_min_zoom_setting() {
        for min_zoom in [0.01, MIN_ZOOM, 0.3] {
            let mut app = camera_app(min_zoom);
            scroll(&mut app, -100.0);
            assert_eq!(app.world().resource::<Zoom>().0, min_zoom);
            scroll(&mut app, 100.0);
            assert_eq!(app.world().resource::<Zoom>().0, MAX_ZOOM);
        }
    }

    #[test]
    fn zoom_out_key_stops_at_the_min_zoom_setting() {
        let mut app = camera_app(0.3);
        app.world_mut().resource_mut::<Zoom>().0 = 0.31;
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Minus,
            logical_key: Key::Character("-".into()),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert_eq!(app.world().resource::<CameraTarget>().zoom, Some(0.3));
    }

    /// Une balise posée plus loin, ou un réglage relevé en cours de partie.
    #[test]
    fn a_zoom_beyond_the_limit_is_brought_back() {
        let mut app = camera_app(0.05);
        app.world_mut().resource_mut::<Zoom>().0 = 0.05;
        app.update();
        assert_eq!(app.world().resource::<Zoom>().0, 0.05);
        app.world_mut().resource_mut::<Settings>().min_zoom = 0.2;
        app.update();
        assert_eq!(app.world().resource::<Zoom>().0, 0.2);
    }

    #[test]
    fn wheel_sensitivity_scales_each_notch() {
        use crate::persistence::settings::ScrollWheelSensitivity as S;
        // Sensibilité normale : le pas d'avant les réglages.
        assert!((wheel_factor(S::Regular.value(), 1.0) - 1.2).abs() < 1e-6);
        assert!((wheel_factor(S::Regular.value(), -2.0) - 1.0 / 1.44).abs() < 1e-6);
        assert!((wheel_factor(S::SuperFast.value(), 1.0) - 1.8).abs() < 1e-6);
        assert!((wheel_factor(S::SuperSlow.value(), 1.0) - 1.05).abs() < 1e-6);
        assert_eq!(wheel_factor(S::Fast.value(), 0.0), 1.0);
    }

    #[test]
    fn edge_pan_only_within_two_pixels_of_the_border() {
        let size = Vec2::new(1280.0, 720.0);
        assert_eq!(
            edge_pan_direction(Vec2::new(640.0, 360.0), size),
            Vec2::ZERO
        );
        assert_eq!(edge_pan_direction(Vec2::new(1.0, 360.0), size), Vec2::NEG_X);
        assert_eq!(edge_pan_direction(Vec2::new(1279.0, 360.0), size), Vec2::X);
        // Haut de la fenêtre : la caméra monte (Y monde vers le haut).
        assert_eq!(edge_pan_direction(Vec2::new(640.0, 0.5), size), Vec2::Y);
        assert_eq!(
            edge_pan_direction(Vec2::new(0.0, 720.0), size),
            Vec2::new(-1.0, -1.0)
        );
        assert_eq!(edge_pan_direction(Vec2::new(-5.0, 360.0), size), Vec2::ZERO);
    }
}
