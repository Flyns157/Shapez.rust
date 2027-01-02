//! Balises (`hud/parts/waypoints.js`) : liste en haut à droite (clic pour y aller,
//! crayon pour renommer ou supprimer), étiquettes sur la carte en vue d'ensemble (clic
//! pour y aller, clic droit pour modifier, clic droit ailleurs pour en créer une) et
//! dialogue de saisie du nom (M par défaut). Formes épinglées à gauche (objectif
//! courant, formes de plan, formes choisies dans le shop) : `hud/parts/pinned_shapes.js`.

mod list;
mod map_labels;
mod pinned;
mod previous_view;

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, TextCursorStyle, TextEdit},
    ui_widgets::{Activate, ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb, TextInput},
};
use shapez_core::{ShapeDef, ShapeId};
use shapez_sim::{
    building::Layer,
    marks::{Waypoint, is_valid_label},
};

use crate::{
    AppState,
    audio::{PlaySfx, Sfx},
    hud::click_through::ClickThrough,
    hud::hud_scale::{ScaledFont, ScaledNode},
    hud::hud_ui::HUD_TEXT,
    hud::notifications::{NotificationKind, Notify},
    hud::shape_viewer::ViewShapeDetails,
    hud::wires_ui::ActiveLayer,
    i18n::{t, tf},
    input::camera::{CameraSet, CameraView, MainCamera, Zoom, tile_to_world, world_to_tile},
    input::keybindings::{self, Action},
    input::player_input::PlayerInput,
    persistence::settings::Settings,
    render::screenshot::Exporting,
    sim::Sim,
    theme::{ThemeId, ThemedPanel},
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, InGameDialog, RADIUS, UiPalette,
        colors, font, game_input_allowed,
    },
};

use self::{
    list::hover_waypoints, list::show_scrollbar, list::update_waypoints,
    map_labels::update_compass, map_labels::update_map_labels, pinned::update_pinned,
    previous_view::PreviousView, previous_view::forget_view, previous_view::return_to_view,
};

#[derive(Debug, Default)]
pub struct MarksUiPlugin;

impl Plugin for MarksUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PreviousView>()
            .add_systems(
                OnEnter(AppState::InGame),
                (spawn_panels, spawn_hint, forget_view),
            )
            .add_observer(on_activate)
            .add_systems(
                Update,
                // Avant la caméra : un clic sur une étiquette change son centre et son zoom.
                (request_marker, map_label_clicks, return_to_view)
                    .run_if(game_input_allowed)
                    .before(CameraSet)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                (
                    update_waypoints,
                    (show_scrollbar, hover_waypoints),
                    update_map_labels,
                    update_pinned,
                    update_compass,
                    update_hint,
                )
                    .chain()
                    // Étiquettes et boussole suivent la caméra de cette image.
                    .after(CameraSet)
                    .before(crate::input::placement_ui::PlacementSet)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

#[derive(Component, Debug)]
pub(super) struct WaypointsPanel;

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

/// Bouton « i » d'une forme épinglée : ouvre le dialogue des couches.
#[derive(Component, Debug, Clone, Copy)]
struct PinInfoButton(ShapeDef);

/// Icône du hub : flèche vers le hub quand il est loin, sinon le repère.
#[derive(Component, Debug)]
struct HubCompass;

/// Encadré d'aide en bas à droite, en vue d'ensemble (`ingame_HUD_Waypoints_Hint`),
/// avec le réglage `offerHints`.
#[derive(Component, Debug)]
struct WaypointsHint;

/// Texte de l'encadré d'aide, refait quand la touche de `createMarker` change.
#[derive(Component, Debug)]
struct WaypointsHintText;

/// Description de l'encadré d'aide, avec la touche courante de `createMarker`. Les
/// espaces en début de ligne (« <br><br> Appuyez » en français) disparaissaient en HTML.
fn hint_text() -> String {
    tf(
        "ingame.waypoints.description",
        &[("keybinding", &keybindings::label(Action::CreateMarker))],
    )
    .lines()
    .map(str::trim_start)
    .collect::<Vec<_>>()
    .join("\n")
}

/// Couleur des textes : `#333438`, ou blanc en thème sombre (`DarkThemeInvert`).
fn hud_text(settings: &Settings) -> Color {
    match settings.theme {
        ThemeId::Dark => Color::srgb(0.93, 0.93, 0.93),
        ThemeId::Light => HUD_TEXT,
        ThemeId::Oled => crate::theme::OLED.hud_text,
    }
}

fn spawn_panels(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::InGame),
        MapLabels,
        // Dessinées sur la carte dans le JS, elles restent quand le HUD est masqué.
        crate::hud::hud_toggle::KeepWithHiddenHud,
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
        ClickThrough,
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

/// `#ingame_HUD_Waypoints_Hint` : 150 px de large, à 10 px du coin, fond `$ingameHudBg`,
/// titre `#eee` en gras et texte `#babcbf` (`waypoints.scss`).
fn spawn_hint(mut commands: Commands) {
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            WaypointsHint,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                display: Display::None,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.right = s.px(10.0);
                n.bottom = s.px(10.0);
                n.width = s.px(150.0);
                n.padding = UiRect::all(s.px(7.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            ThemedPanel,
        ))
        .with_children(|hint| {
            hint.spawn((
                Text::new(t("ingame.waypoints.waypoints")),
                TextFont {
                    weight: FontWeight::BOLD,
                    ..default()
                },
                ScaledFont(font::PLAIN),
                TextColor(Color::srgb_u8(0xee, 0xee, 0xee)),
                Pickable::IGNORE,
            ));
            hint.spawn((
                WaypointsHintText,
                ui_kit::text(hint_text(), font::SMALL, Color::srgb_u8(0xba, 0xbc, 0xbf)),
                Pickable::IGNORE,
            ));
        });
}

/// L'encadré d'aide ne s'affiche qu'en vue d'ensemble, si `offerHints` est actif.
fn update_hint(
    zoom: Res<Zoom>,
    settings: Res<Settings>,
    exporting: Option<Res<Exporting>>,
    mut hints: Query<&mut Node, With<WaypointsHint>>,
    mut texts: Query<&mut Text, With<WaypointsHintText>>,
) {
    let shown = settings.offer_hints && zoom.is_overview() && exporting.is_none();
    let display = if shown { Display::Flex } else { Display::None };
    for mut node in &mut hints {
        if node.display != display {
            node.display = display;
        }
    }
    if settings.is_changed() {
        let wanted = hint_text();
        for mut text in &mut texts {
            if text.0 != wanted {
                text.0.clone_from(&wanted);
            }
        }
    }
}

/// M (`createMarker`) : nouvelle balise au centre de la vue ; en vue d'ensemble, clic
/// droit hors d'une étiquette : nouvelle balise sous le curseur.
fn request_marker(
    mut commands: Commands,
    input: PlayerInput,
    zoom: Res<Zoom>,
    exporting: Option<Res<Exporting>>,
    ui: UiPalette,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    labels: Query<&Hovered, With<MapLabel>>,
    other_ui: Query<&Hovered, Without<MapLabel>>,
) {
    let at = if !input.shortcut_modifier() && input.just_pressed(Action::CreateMarker) {
        world_to_tile(camera.translation.truncate())
    } else if input.mouse.just_pressed(MouseButton::Right)
        && zoom.is_overview()
        && exporting.is_none()
        && !labels.iter().chain(&other_ui).any(Hovered::get)
        && let Some(cursor) = window.cursor_position()
    {
        world_to_tile(CameraView::new(&window, &camera, *zoom).screen_to_world(cursor))
    } else {
        return;
    };
    open_marker_dialog(&mut commands, ui.get(), MarkerTarget::Create(at), "");
}

/// Clic sur une étiquette de la carte : gauche pour y aller, droit pour la modifier (le
/// hub ne se modifie pas).
fn map_label_clicks(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    labels: Query<(&MapLabel, &Hovered)>,
    ui: UiPalette,
    sim: Res<Sim>,
    mut zoom: ResMut<Zoom>,
    mut layer: ResMut<ActiveLayer>,
    mut previous: ResMut<PreviousView>,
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
        move_to(
            &sim,
            index,
            &mut previous,
            &mut zoom,
            &mut layer,
            &mut camera,
        );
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

/// `moveToWaypoint` : couche, centre et zoom de la balise ; le hub est à l'origine. La
/// vue quittée est retenue pour `returnFromMarker`.
fn move_to(
    sim: &Sim,
    index: Option<usize>,
    previous: &mut PreviousView,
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
    let center = tile_to_world(x, y);
    previous.remember(camera, *zoom, *layer, center);
    camera.translation = center.extend(camera.translation.z);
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

fn on_activate(
    activate: On<Activate>,
    waypoints: Query<&WaypointButton>,
    edits: Query<&EditButton>,
    markers: Query<&MarkerButton>,
    inputs: Query<&EditableText>,
    unpin: Query<&UnpinButton>,
    infos: Query<&PinInfoButton>,
    ui: UiPalette,
    sim: Option<ResMut<Sim>>,
    mut zoom: ResMut<Zoom>,
    layer: Option<ResMut<ActiveLayer>>,
    mut previous: ResMut<PreviousView>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
    mut notify: MessageWriter<Notify>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    if let Ok(&PinInfoButton(def)) = infos.get(target) {
        commands.trigger(ViewShapeDetails(def));
        return;
    }
    let (Some(mut sim), Some(mut layer)) = (sim, layer) else {
        return;
    };
    if let Ok(&WaypointButton(index)) = waypoints.get(target) {
        for mut transform in &mut camera {
            move_to(
                &sim,
                index,
                &mut previous,
                &mut zoom,
                &mut layer,
                &mut transform,
            );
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
