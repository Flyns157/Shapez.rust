//! Écran des mods (port de `states/mods.js` et `css/states/mods.scss`), état
//! `AppState::Mods`, ouvert depuis le menu principal ou les paramètres. Le portage ne
//! charge pas les mods de shapez (des scripts JavaScript) : l'écran reprend la
//! disposition « aucun mod » de l'original, avec un texte du portage à la place de
//! `mods.modsInfo` et les boutons CHERCHER LES MODS et OUVRIR LE DOSSIER DES MODS grisés.

use bevy::prelude::*;

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::t,
    screens::about::{InfoBack, back_on_escape},
    ui_kit::{self, ButtonStyle, UiPalette, font},
};

/// Texte de `.modsStats.noMods` : `lighten($accentColorDark, 15)`.
const NO_MODS_TEXT: Color = Color::srgb_u8(0xa2, 0xa5, 0xad);

#[derive(Debug, Default)]
pub struct ModsScreenPlugin;

impl Plugin for ModsScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Mods), spawn_screen)
            .add_systems(Update, back_on_escape.run_if(in_state(AppState::Mods)));
    }
}

fn spawn_screen(mut commands: Commands, ui: UiPalette, assets: Res<AssetServer>) {
    let palette = ui.get();
    let icon: Handle<Image> = assets.load("ui/icons/mods.png");
    commands
        .spawn((ui_kit::screen_root(palette), DespawnOnExit(AppState::Mods)))
        .with_children(|root| {
            // `.headerBar` : « ← MODS » à gauche, le bouton du dossier à droite.
            root.spawn(ui_kit::screen_header()).with_children(|header| {
                header.spawn((InfoBack, ui_kit::back_button()));
                header.spawn(ui_kit::screen_title(t("mods.title"), palette));
                header.spawn(Node {
                    flex_grow: 1.0,
                    ..default()
                });
                header.spawn(ui_kit::styled_button(
                    ButtonStyle::Disabled,
                    t("mods.openFolder"),
                    font::BUTTON,
                ));
            });
            // Le `Node` de `screen_panel` est remplacé : colonne centrée.
            root.spawn(ui_kit::screen_panel(palette))
                .insert(Node {
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|panel| {
                    // `.modsStats.noMods` : icône pâle, texte centré, bouton.
                    panel
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            ScaledNode::new(|n, s| {
                                n.width = s.px(400.0);
                                n.margin = UiRect::top(s.px(100.0));
                            }),
                        ))
                        .with_children(|stats| {
                            stats.spawn((
                                ImageNode::new(icon).with_color(Color::WHITE.with_alpha(0.2)),
                                Node::default(),
                                ScaledNode::new(|n, s| {
                                    n.width = s.px(50.0);
                                    n.height = s.px(50.0);
                                    n.margin = UiRect::bottom(s.px(15.0));
                                }),
                            ));
                            stats.spawn((
                                ui_kit::text(
                                    t("port.infoScreens.modsUnsupported"),
                                    font::TEXT,
                                    NO_MODS_TEXT,
                                ),
                                TextLayout::justify(Justify::Center),
                            ));
                            // Bouton plus gros que `.styledButton` (`padding: 10px 20px`).
                            stats
                                .spawn(ui_kit::styled_button(
                                    ButtonStyle::Disabled,
                                    t("mods.browseMods"),
                                    font::BUTTON,
                                ))
                                .insert(ScaledNode::new(|n, s| {
                                    n.margin = UiRect::top(s.px(10.0));
                                    n.padding = UiRect::axes(s.px(20.0), s.px(10.0));
                                    n.border_radius = BorderRadius::all(s.px(0.8 * ui_kit::RADIUS));
                                }));
                        });
                });
        });
}
