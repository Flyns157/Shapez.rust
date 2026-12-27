//! Retour à la vue d'avant la dernière balise utilisée (`returnFromMarker`, Retour
//! arrière par défaut), en mode créatif ; absent du jeu d'origine.

use bevy::prelude::*;

use crate::{
    hud::wires_ui::ActiveLayer,
    input::camera::{CameraTarget, MainCamera, Zoom},
    input::keybindings::Action,
    input::player_input::PlayerInput,
    sim::Sim,
};

/// Ce que montrait l'écran avant le dernier saut vers une balise ou le hub ; `None` tant
/// qu'aucune balise n'a servi dans la partie.
#[derive(Resource, Debug, Default)]
pub(super) struct PreviousView(Option<View>);

#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    /// Centre de la vue, en unités monde.
    center: Vec2,
    zoom: f32,
    layer: ActiveLayer,
}

impl PreviousView {
    /// Retient la vue actuelle ; à appeler juste avant un saut vers `destination`.
    /// Cliquer sur la balise où l'on est déjà ne remplace pas la vue retenue.
    pub(super) fn remember(
        &mut self,
        camera: &Transform,
        zoom: Zoom,
        layer: ActiveLayer,
        destination: Vec2,
    ) {
        let center = camera.translation.truncate();
        if center != destination {
            self.0 = Some(View {
                center,
                zoom: zoom.0,
                layer,
            });
        }
    }
}

/// Une nouvelle partie n'a pas de vue où revenir.
pub(super) fn forget_view(mut previous: ResMut<PreviousView>) {
    previous.0 = None;
}

/// `returnFromMarker` : position, zoom et couche d'avant la dernière balise utilisée. La
/// vue reste retenue : la touche y ramène autant de fois qu'on veut.
pub(super) fn return_to_view(
    input: PlayerInput,
    sim: Res<Sim>,
    previous: Res<PreviousView>,
    mut zoom: ResMut<Zoom>,
    mut target: ResMut<CameraTarget>,
    mut layer: ResMut<ActiveLayer>,
    mut camera: Single<&mut Transform, With<MainCamera>>,
) {
    if !sim.mode().is_creative()
        || input.shortcut_modifier()
        || !input.just_pressed(Action::ReturnFromMarker)
    {
        return;
    }
    let Some(view) = previous.0 else {
        return;
    };
    // Un glissement en cours (retour au hub, zoom au clavier) écarterait de la vue.
    *target = CameraTarget::default();
    camera.translation = view.center.extend(camera.translation.z);
    zoom.0 = view.zoom;
    layer.set_if_neq(view.layer);
}

#[cfg(test)]
mod tests {
    use bevy::{input::keyboard::Key, picking::hover::Hovered};
    use shapez_sim::{SimWorld, building::Layer, marks::Waypoint, mode::GameOptions};

    use super::*;
    use crate::{
        audio::PlaySfx,
        hud::marks_ui::{MapLabel, map_label_clicks},
        input::camera::tile_to_world,
        persistence::settings::Settings,
    };

    type Shown = (Vec2, f32, Layer);

    /// Partie avec une balise sur la couche des câbles, en (100, 50) au zoom 2.
    fn app(options: GameOptions) -> App {
        let mut sim = Sim(SimWorld::new_game_with(options));
        sim.marks.waypoints.push(Waypoint {
            label: "Usine".to_owned(),
            x: 100.0,
            y: 50.0,
            zoom: 2.0,
            layer: Layer::Wires,
        });
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Settings>()
            .init_resource::<PreviousView>()
            .init_resource::<Zoom>()
            .init_resource::<CameraTarget>()
            .init_resource::<ActiveLayer>()
            .insert_resource(sim)
            .add_message::<PlaySfx>()
            .add_systems(Update, (map_label_clicks, return_to_view).chain());
        app.world_mut().spawn((MainCamera, Transform::default()));
        app
    }

    fn shown(app: &mut App) -> Shown {
        let mut cameras = app
            .world_mut()
            .query_filtered::<&Transform, With<MainCamera>>();
        let center = cameras.single(app.world()).unwrap().translation.truncate();
        let world = app.world();
        (
            center,
            world.resource::<Zoom>().0,
            world.resource::<ActiveLayer>().0,
        )
    }

    fn look_at(app: &mut App, (center, zoom, layer): Shown) {
        let mut cameras = app
            .world_mut()
            .query_filtered::<&mut Transform, With<MainCamera>>();
        cameras.single_mut(app.world_mut()).unwrap().translation = center.extend(0.0);
        app.world_mut().resource_mut::<Zoom>().0 = zoom;
        app.world_mut().resource_mut::<ActiveLayer>().0 = layer;
    }

    /// Clique sur l'étiquette d'une balise (`None` : le hub).
    fn use_marker(app: &mut App, index: Option<usize>) -> Shown {
        let label = app.world_mut().spawn((MapLabel(index), Hovered(true))).id();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        app.world_mut().despawn(label);
        shown(app)
    }

    fn press(app: &mut App, keys: &[KeyCode]) -> Shown {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        for &key in keys {
            input.press(key);
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        shown(app)
    }

    fn marker() -> Shown {
        (tile_to_world(100.0, 50.0), 2.0, Layer::Wires)
    }

    const START: Shown = (Vec2::new(320.0, -640.0), 0.5, Layer::Regular);

    #[test]
    fn backspace_returns_to_the_view_before_the_marker() {
        let mut app = app(GameOptions::creative(1));
        look_at(&mut app, START);
        assert_eq!(press(&mut app, &[KeyCode::Backspace]), START, "rien retenu");

        assert_eq!(use_marker(&mut app, Some(0)), marker());
        assert_eq!(use_marker(&mut app, Some(0)), marker(), "déjà sur place");
        let ctrl = [KeyCode::ControlLeft, KeyCode::Backspace];
        assert_eq!(press(&mut app, &ctrl), marker());
        assert_eq!(press(&mut app, &[KeyCode::Delete]), marker());
        app.world_mut().resource_mut::<CameraTarget>().center = Some(Vec2::ZERO);
        assert_eq!(press(&mut app, &[KeyCode::Backspace]), START);
        assert_eq!(
            *app.world().resource::<CameraTarget>(),
            CameraTarget::default()
        );

        // Seul le dernier saut compte, vers le hub aussi.
        use_marker(&mut app, Some(0));
        use_marker(&mut app, None);
        assert_eq!(press(&mut app, &[KeyCode::Backspace]), marker());
    }

    #[test]
    fn survival_games_ignore_the_key() {
        let mut app = app(GameOptions::new(1));
        look_at(&mut app, START);
        use_marker(&mut app, Some(0));
        assert_eq!(press(&mut app, &[KeyCode::Backspace]), marker());
    }

    #[test]
    fn a_new_game_forgets_the_view() {
        let mut app = app(GameOptions::creative(1));
        look_at(&mut app, START);
        use_marker(&mut app, Some(0));
        app.add_systems(Update, forget_view.before(return_to_view));
        assert_eq!(press(&mut app, &[KeyCode::Backspace]), marker());
    }
}
