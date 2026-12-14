//! Caméra de jeu : déplacement (clavier, glisser, bord de l'écran), zoom vers le
//! curseur (port simplifié de `src/js/game/camera.js`). Réglages appliqués :
//! `scrollWheelSensitivity`, `zoomToCursor`, `movementSpeed`, `enableMousePan`.

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    picking::{
        hover::{HoverMap, Hovered},
        pointer::PointerId,
    },
    prelude::*,
    ui_widgets::ScrollArea,
};

use crate::{
    AppState,
    editing_ui::Editor,
    keybindings::{Action, pressed},
    placement_ui::PlacementState,
    settings::Settings,
    shop::OpenPanel,
};

/// Taille d'une tuile en unités monde (`globalConfig.tileSize`).
pub const TILE_SIZE: f32 = 32.0;
/// Bornes du zoom (`minZoomLevel`, `maxZoomLevel`).
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 3.0;
/// Sous ce zoom, on passe en vue d'ensemble (`mapChunkOverviewMinZoom`) : valeur par
/// défaut du réglage `mapViewZoom`.
pub const OVERVIEW_ZOOM: f32 = 0.9;
/// Vitesse du déplacement au clavier, en pixels d'écran par seconde.
const KEYBOARD_SPEED: f32 = 800.0;
/// Bande du bord de l'écran qui déplace la carte (`panAreaPixels`).
const EDGE_PAN_PIXELS: f32 = 2.0;
/// Vitesse du déplacement au bord, en pixels d'écran par seconde (`0.5 * dt` en ms).
const EDGE_PAN_SPEED: f32 = 500.0;
/// Facteur d'un cran de molette à la sensibilité normale.
const WHEEL_STEP: f32 = 0.2;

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
            .add_systems(OnEnter(AppState::InGame), reset_camera)
            .add_systems(OnExit(AppState::InGame), reset_camera)
            .add_systems(Update, sync_overview_threshold.before(CameraSet))
            .add_systems(
                Update,
                (
                    keyboard_pan,
                    left_drag,
                    edge_pan,
                    drag_pan,
                    wheel_zoom,
                    apply_zoom,
                )
                    .chain()
                    .in_set(CameraSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// Au départ, la caméra est centrée sur la tuile (-5, 2) comme dans `core.js`.
fn reset_camera(mut zoom: ResMut<Zoom>, mut camera: Query<&mut Transform, With<MainCamera>>) {
    zoom.0 = 1.0;
    for mut t in &mut camera {
        t.translation = tile_to_world(-5.0, 2.0).extend(0.0);
    }
}

fn keyboard_pan(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    // Ctrl+lettre est un raccourci (annuler, copier…), pas un déplacement.
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        return;
    }
    let mut dir = Vec2::ZERO;
    if pressed(&keys, Action::MapMoveUp) || keys.pressed(KeyCode::ArrowUp) {
        dir.y += 1.0;
    }
    if pressed(&keys, Action::MapMoveDown) || keys.pressed(KeyCode::ArrowDown) {
        dir.y -= 1.0;
    }
    if pressed(&keys, Action::MapMoveLeft) || keys.pressed(KeyCode::ArrowLeft) {
        dir.x -= 1.0;
    }
    if pressed(&keys, Action::MapMoveRight) || keys.pressed(KeyCode::ArrowRight) {
        dir.x += 1.0;
    }
    if dir != Vec2::ZERO {
        // Vitesse constante à l'écran, quel que soit le zoom.
        let speed = KEYBOARD_SPEED * settings.movement_speed.value() / zoom.0;
        camera.translation += (dir.normalize() * speed * time.delta_secs()).extend(0.0);
    }
}

/// Déplacement quand le curseur touche le bord de la fenêtre (`enableMousePan`), à la
/// vitesse du réglage `movementSpeed`, pas pendant un glisser ni sous un panneau.
#[allow(clippy::too_many_arguments)]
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
    /// Ctrl : le clic commence une sélection (`HUDMassSelector`).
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
#[allow(clippy::too_many_arguments)]
fn left_drag(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    panel: Option<Res<OpenPanel>>,
    placement: Option<Res<PlacementState>>,
    editor: Option<Res<Editor>>,
    hover: Option<Res<HoverMap>>,
    ui_nodes: Query<(), With<Node>>,
    mut left: ResMut<LeftDrag>,
) {
    if buttons.just_pressed(MouseButton::Left) {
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
            ctrl: keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
        };
        left.0 = press.pans();
    } else if !buttons.pressed(MouseButton::Left) || editor.is_some_and(|e| e.swallow) {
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
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    let panning = (buttons.pressed(MouseButton::Left) && left.0)
        || buttons.pressed(MouseButton::Middle)
        || (buttons.pressed(MouseButton::Right) && *right == RightDrag::Pan);
    let cursor = window.cursor_position();
    if panning && let (Some(previous), Some(current)) = (*last, cursor) {
        let delta = (current - previous) / zoom.0;
        camera.translation.x -= delta.x;
        camera.translation.y += delta.y;
    }
    *last = if panning { cursor } else { None };
}

fn wheel_zoom(
    mut wheel: MessageReader<MouseWheel>,
    scroll_areas: Query<&Hovered, With<ScrollArea>>,
    mut zoom: ResMut<Zoom>,
    settings: Res<Settings>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform, &mut Transform), With<MainCamera>>,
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
    let old = zoom.0;
    let sensitivity = settings.scroll_wheel_sensitivity.value();
    let new = (old * wheel_factor(sensitivity, steps)).clamp(MIN_ZOOM, MAX_ZOOM);
    if new == old {
        return;
    }
    zoom.0 = new;

    // Garde le point sous le curseur fixe à l'écran ; sans `zoomToCursor`, le zoom se
    // fait autour du centre de l'écran, qui ne bouge donc pas.
    if !settings.zoom_to_cursor {
        return;
    }
    let (camera, global, mut transform) = camera.into_inner();
    if let Some(cursor) = window.cursor_position()
        && let Ok(world) = camera.viewport_to_world_2d(global, cursor)
    {
        let center = transform.translation.truncate();
        let new_center = world + (center - world) * (old / new);
        transform.translation = new_center.extend(transform.translation.z);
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
    fn tile_world_roundtrip() {
        let w = tile_to_world(3.0, -2.0);
        assert_eq!(w, Vec2::new(96.0, 64.0));
        assert_eq!(world_to_tile(w), Vec2::new(3.0, -2.0));
    }

    #[test]
    fn wheel_sensitivity_scales_each_notch() {
        use crate::settings::ScrollWheelSensitivity as S;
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
