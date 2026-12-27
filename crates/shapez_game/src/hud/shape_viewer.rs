//! Dialogue « Couches » du visualiseur de forme (port de `hud/parts/shape_viewer.js`
//! et `ingame_hud/shape_viewer.scss`).
//!
//! Ouvert par le bouton « i » d'une forme ([`ViewShapeDetails`]) : une case par
//! couche, de la plus haute à la plus basse, avec la couche seule au centre et la
//! couleur de chaque quart dans son coin ; le bouton COPIER LE RACCOURCI copie le code
//! court de la forme dans le presse-papiers, quand il y en a un, puis ferme.

use bevy::{clipboard::Clipboard, prelude::*, ui_widgets::Activate};
use shapez_core::{ShapeDef, shape::Layer};

use crate::{
    hud::hud_scale::ScaledNode,
    i18n::t,
    persistence::settings::Settings,
    render::shape_textures::ShapeTextures,
    theme::ThemeId,
    ui_kit::{
        self, ButtonStyle, DialogSpec, InGameDialog, RADIUS, UiPalette, font, spawn_dialog,
        styled_button, text, upper,
    },
};

/// Demande d'affichage des couches d'une forme (`viewShapeDetailsRequested`).
#[derive(Event, Debug, Clone, Copy)]
pub struct ViewShapeDetails(pub ShapeDef);

/// Bouton COPIER LE RACCOURCI : code court et dialogue à fermer.
#[derive(Component, Debug, Clone)]
struct CopyKeyButton {
    key: String,
    dialog: Entity,
}

#[derive(Debug, Default)]
pub struct ShapeViewerPlugin;

impl Plugin for ShapeViewerPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(open_viewer).add_observer(on_copy);
    }
}

/// `$dims` du CSS : largeur d'une colonne de couches.
const DIMS: f32 = 170.0;

/// Largeur de la carte du dialogue (bord de 12 px compris). Jusqu'à deux couches,
/// `.content` prend la largeur d'une case (150 px) ; à trois ou quatre, deux colonnes
/// de `$dims`.
pub fn dialog_width(layers: usize) -> f32 {
    if layers >= 3 {
        2.0 * DIMS + 24.0
    } else {
        150.0 + 24.0
    }
}

/// La couche `index` seule, à sa hauteur dans la pile : les couches du dessous sont
/// vides, pour qu'elle soit dessinée à sa taille réelle (`fakeLayers` du JS).
pub fn layer_only(def: &ShapeDef, index: usize) -> ShapeDef {
    let mut layers: Vec<Layer> = vec![[None; 4]; index];
    layers.push(def.layers()[index]);
    ShapeDef::from_layers(&layers)
}

/// Texte du quart : la couleur traduite, ou « Vide ».
fn quad_label(layer: &Layer, quad: usize) -> String {
    match layer[quad] {
        Some(q) => t(&format!("ingame.colors.{}", q.color.js_name())),
        None => t("ingame.shapeViewer.empty"),
    }
}

fn open_viewer(
    request: On<ViewShapeDetails>,
    mut commands: Commands,
    ui: UiPalette,
    settings: Res<Settings>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
) {
    let def = request.0;
    let count = def.layer_count();
    let parts = spawn_dialog(
        &mut commands,
        ui.get(),
        DialogSpec::new(t("ingame.shapeViewer.title")).width(dialog_width(count)),
    );
    commands.entity(parts.root).insert(InGameDialog);
    // Le bouton est dans `.infoArea`, pas dans la rangée de boutons du dialogue.
    commands.entity(parts.buttons).insert(Node {
        display: Display::None,
        ..default()
    });

    let (layer_bg, label, line) = match settings.theme {
        ThemeId::Light => (
            Color::srgb_u8(0xee, 0xee, 0xee),
            Color::srgb_u8(0x55, 0x55, 0x5a),
            Color::srgba_u8(0, 10, 20, 128),
        ),
        ThemeId::Dark => (
            Color::srgba_u8(0, 10, 20, 51),
            Color::srgb_u8(0xcc, 0xcc, 0xcc),
            Color::srgba_u8(255, 255, 255, 128),
        ),
        ThemeId::Oled => (
            ui_kit::OLED.row_bg,
            ui_kit::OLED.text,
            Color::srgba_u8(255, 255, 255, 64),
        ),
    };

    let two_columns = count >= 3;
    let area = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: if two_columns {
                    RepeatedGridTrack::flex(2, 1.0)
                } else {
                    vec![RepeatedGridTrack::flex(1, 1.0)]
                },
                justify_items: JustifyItems::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.row_gap = s.px(if two_columns { 15.0 } else { 10.0 });
            }),
            ChildOf(parts.content),
        ))
        .id();
    for index in (0..count).rev() {
        let layer = def.layers()[index];
        let image = textures.get_or_render(layer_only(&def, index), &mut images);
        let cell = commands
            .spawn((
                Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.width = s.px(150.0);
                    n.height = s.px(100.0);
                    n.border_radius = BorderRadius::all(s.px(RADIUS));
                }),
                BackgroundColor(layer_bg),
                ChildOf(area),
            ))
            .id();
        commands.spawn((
            ImageNode::new(image),
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(50.0);
                n.height = s.px(50.0);
            }),
            ChildOf(cell),
        ));
        for quad in 0..4 {
            spawn_quad(
                &mut commands,
                cell,
                quad,
                quad_label(&layer, quad),
                label,
                line,
            );
        }
    }

    // `.infoArea` : bouton aligné à droite.
    let info = commands
        .spawn((
            Node {
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            ScaledNode::new(|n, s| n.margin = UiRect::top(s.px(10.0))),
            ChildOf(parts.content),
        ))
        .id();
    commands.spawn((
        CopyKeyButton {
            key: def.short_key(),
            dialog: parts.root,
        },
        styled_button(
            ButtonStyle::Blue,
            t("ingame.shapeViewer.copyKey"),
            font::PLAIN,
        ),
        ChildOf(info),
    ));
}

/// Un quart de la case (`.quad-N`) : le libellé dans son coin et un trait en
/// diagonale vers la forme. Quart 0 en haut à droite, puis sens horaire.
fn spawn_quad(
    commands: &mut Commands,
    cell: Entity,
    quad: usize,
    label: String,
    color: Color,
    line: Color,
) {
    let right = quad <= 1;
    let bottom = quad == 1 || quad == 2;
    let quad_node = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(50),
                height: percent(50),
                left: if right { percent(50) } else { percent(0) },
                top: if bottom { percent(50) } else { percent(0) },
                justify_content: if right {
                    JustifyContent::FlexEnd
                } else {
                    JustifyContent::FlexStart
                },
                align_items: if bottom {
                    AlignItems::FlexEnd
                } else {
                    AlignItems::FlexStart
                },
                ..default()
            },
            ScaledNode::new(|n, s| n.padding = UiRect::all(s.px(6.0))),
            ChildOf(cell),
        ))
        .id();
    commands.spawn((text(upper(label), 9.0, color), ChildOf(quad_node)));

    // `&::after` : trait de 23 px sur 1, à 9 px du bord intérieur du quart.
    let (angle, spacing, arrow) = ([-45.0_f32, 45.0, 135.0, 225.0][quad], 9.0_f32, 23.0_f32);
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ScaledNode::new(move |n, s| {
            n.width = s.px(arrow);
            n.height = s.px(1.0);
            let offset = s.px(arrow / 2.0 + spacing);
            if right {
                n.left = s.px(spacing);
            } else {
                n.right = s.px(spacing);
            }
            if bottom {
                n.top = offset;
            } else {
                n.bottom = offset;
            }
        }),
        UiTransform::from_rotation(Rot2::degrees(angle)),
        BackgroundColor(line),
        ChildOf(quad_node),
    ));
}

fn on_copy(
    activate: On<Activate>,
    buttons: Query<&CopyKeyButton>,
    clipboard: Option<ResMut<Clipboard>>,
    mut commands: Commands,
) {
    let Ok(button) = buttons.get(activate.event_target()) else {
        return;
    };
    if let Some(mut clipboard) = clipboard
        && let Err(error) = clipboard.set_text(button.key.clone())
    {
        warn!("presse-papiers indisponible : {error:?}");
    }
    commands.entity(button.dialog).try_despawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_only_keeps_the_layer_height() {
        let def = ShapeDef::from_short_key("CuCuCuCu:RrRr----").unwrap();
        assert_eq!(layer_only(&def, 0).short_key(), "CuCuCuCu");
        let top = layer_only(&def, 1);
        assert_eq!(top.layer_count(), 2);
        assert_eq!(top.layers()[0], [None; 4]);
        assert_eq!(top.layers()[1], def.layers()[1]);
    }

    #[test]
    fn width_follows_layer_count() {
        assert_eq!(dialog_width(1), 174.0);
        assert_eq!(dialog_width(2), 174.0);
        assert_eq!(dialog_width(4), 364.0);
    }
}
