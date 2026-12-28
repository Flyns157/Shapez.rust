//! Dialogue « Nouvelle partie » du portage : mode de jeu, seed et gisements. Le jeu
//! d'origine lance la partie aussitôt, avec une carte au hasard.

use bevy::{
    input_focus::{InputFocus, tab_navigation::TabIndex},
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, EditableTextFilter, TextCursorStyle},
    ui::Checked,
    ui_widgets::{Activate, ActivateOnPress, Button, TextInput},
};
use shapez_sim::mode::{GameMode, GameOptions};

use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::t,
    sim::{NextGame, new_game_seed},
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogSpec, FocusOnOpen, HoverFade, Palette, RADIUS,
        UiPalette, colors, font, text,
    },
};

/// Chiffres de la plus grande seed (`u32::MAX`).
const SEED_DIGITS: usize = 10;

/// Dialogue ouvert, avec le mode choisi et ses champs.
#[derive(Component, Debug, Clone, Copy)]
struct NewGameDialog {
    mode: GameMode,
    seed: Entity,
    resources: Entity,
}

/// Bouton d'un mode de jeu.
#[derive(Component, Debug, Clone, Copy)]
struct ModeButton {
    dialog: Entity,
    mode: GameMode,
}

/// Description du mode choisi.
#[derive(Component, Debug)]
struct ModeDescription;

/// Avertissement d'une partie de survie sans gisements.
#[derive(Component, Debug)]
struct NoResourcesWarning;

/// Bouton qui lance la partie.
#[derive(Component, Debug, Clone, Copy)]
struct StartButton {
    dialog: Entity,
}

/// Systèmes du dialogue, ajoutés par le menu principal.
pub(super) fn build(app: &mut App) {
    app.add_observer(on_activate)
        .add_systems(Update, update_dialog.run_if(in_state(AppState::MainMenu)));
}

/// Seed tapée ; vide, elle est tirée au hasard. Une valeur trop grande est ramenée au
/// maximum.
fn parse_seed(typed: &str) -> Option<u32> {
    let seed: u64 = typed.trim().parse().ok()?;
    Some(u32::try_from(seed).unwrap_or(u32::MAX))
}

/// Ouvre le dialogue.
pub(super) fn spawn_new_game_dialog(commands: &mut Commands, palette: &Palette) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("port.newGame.title")).width(420.0),
    );
    let heading = |commands: &mut Commands, key: &str| {
        commands.spawn((
            text(t(key), font::PLAIN, palette.heading),
            Node {
                margin: UiRect::top(px(8)),
                ..default()
            },
            ChildOf(parts.content),
        ));
    };

    heading(commands, "port.newGame.mode");
    let modes = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(6.0);
                n.margin = UiRect::vertical(s.px(5.0));
            }),
            ChildOf(parts.content),
        ))
        .id();
    for mode in GameMode::ALL {
        commands
            .spawn((
                ModeButton {
                    dialog: parts.root,
                    mode,
                },
                Button,
                ActivateOnPress,
                Hovered::default(),
                HoverFade::default(),
                Node {
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| {
                    n.padding = UiRect::axes(s.px(8.0), s.px(7.0));
                    n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
                }),
                BackgroundColor(palette.choice_bg),
                ChildOf(modes),
            ))
            .with_child(text(mode_name(mode), font::TEXT, palette.text));
    }
    commands.spawn((
        ModeDescription,
        text("", font::PLAIN, palette.text),
        ChildOf(parts.content),
    ));

    heading(commands, "port.newGame.seed");
    let seed = spawn_seed_input(commands, palette, parts.content);

    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            ScaledNode::new(|n, s| n.margin = UiRect::vertical(s.px(6.0))),
            ChildOf(parts.content),
        ))
        .id();
    commands.spawn((
        text(t("port.newGame.resources"), font::PLAIN, palette.heading),
        ChildOf(row),
    ));
    let resources = commands.spawn((ui_kit::toggle(true), ChildOf(row))).id();
    commands.spawn((
        NoResourcesWarning,
        text(t("port.newGame.noResources"), font::PLAIN, colors::RED),
        Node {
            display: Display::None,
            ..default()
        },
        ChildOf(parts.content),
    ));

    commands.entity(parts.root).insert(NewGameDialog {
        mode: GameMode::default(),
        seed,
        resources,
    });
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Red,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        StartButton { dialog: parts.root },
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("port.newGame.start"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
}

/// Nom traduit d'un mode de jeu.
pub(super) fn mode_name(mode: GameMode) -> String {
    t(&format!("port.modes.{}.name", mode.id()))
}

/// Champ de la seed : des chiffres seulement.
fn spawn_seed_input(commands: &mut Commands, palette: &Palette, content: Entity) -> Entity {
    let mut editable = EditableText::new("");
    editable.max_characters = Some(SEED_DIGITS);
    commands
        .spawn((
            TextInput,
            editable,
            EditableTextFilter::new(|c| c.is_ascii_digit()),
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
                n.margin = UiRect::vertical(s.px(5.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(palette.choice_bg),
            TabIndex(0),
            FocusOnOpen,
            ChildOf(content),
        ))
        .id()
}

/// Met en avant le mode choisi, avec sa description, et l'avertissement au besoin.
fn update_dialog(
    ui: UiPalette,
    dialogs: Query<&NewGameDialog>,
    toggles: Query<Has<Checked>>,
    mut buttons: Query<(&ModeButton, &Hovered, &mut BackgroundColor, &Children)>,
    mut colors_of: Query<&mut TextColor>,
    mut descriptions: Query<&mut Text, With<ModeDescription>>,
    mut warnings: Query<&mut Node, With<NoResourcesWarning>>,
) {
    let Ok(dialog) = dialogs.single() else {
        return;
    };
    let palette = ui.get();
    for (button, hovered, mut background, children) in &mut buttons {
        let (bg, fg) = if button.mode == dialog.mode {
            (colors::BLUE, Color::WHITE)
        } else {
            (palette.choice_bg, palette.text)
        };
        let alpha = if hovered.get() { 0.9 } else { 1.0 };
        background.set_if_neq(BackgroundColor(bg.with_alpha(alpha)));
        for &child in children {
            if let Ok(mut color) = colors_of.get_mut(child) {
                color.set_if_neq(TextColor(fg));
            }
        }
    }
    let description = t(&format!("port.modes.{}.description", dialog.mode.id()));
    for mut text in &mut descriptions {
        if text.0 != description {
            text.0.clone_from(&description);
        }
    }
    let resources = toggles.get(dialog.resources).unwrap_or(true);
    let display = if resources || dialog.mode.is_creative() {
        Display::None
    } else {
        Display::Flex
    };
    for mut node in &mut warnings {
        if node.display != display {
            node.display = display;
        }
    }
}

fn on_activate(
    activate: On<Activate>,
    modes: Query<&ModeButton>,
    starts: Query<&StartButton>,
    mut dialogs: Query<&mut NewGameDialog>,
    inputs: Query<&EditableText>,
    toggles: Query<Has<Checked>>,
    mut focus: ResMut<InputFocus>,
    mut next_game: ResMut<NextGame>,
    mut next: ResMut<NextState<AppState>>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    if let Ok(button) = modes.get(target) {
        if let Ok(mut dialog) = dialogs.get_mut(button.dialog) {
            dialog.mode = button.mode;
        }
        return;
    }
    let Ok(&StartButton { dialog: root }) = starts.get(target) else {
        return;
    };
    let Ok(dialog) = dialogs.get(root) else {
        return;
    };
    let typed = inputs
        .get(dialog.seed)
        .map(|input| input.value().to_string())
        .unwrap_or_default();
    *next_game = NextGame::New(GameOptions {
        seed: parse_seed(&typed).unwrap_or_else(new_game_seed),
        mode: dialog.mode,
        resources: toggles.get(dialog.resources).unwrap_or(true),
    });
    commands.entity(root).try_despawn();
    focus.clear();
    next.set(AppState::InGame);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn seeds_are_numbers() {
        assert_eq!(parse_seed("1234"), Some(1234));
        assert_eq!(parse_seed(" 0 "), Some(0));
        assert_eq!(parse_seed(""), None);
        assert_eq!(parse_seed("9999999999"), Some(u32::MAX));
    }

    /// Le dialogue lance la partie avec ce qui y est choisi.
    #[test]
    fn the_dialog_starts_the_chosen_game() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<NextGame>()
            .init_resource::<NextState<AppState>>()
            .init_resource::<InputFocus>()
            .add_observer(on_activate);
        let world = app.world_mut();
        world
            .run_system_once(|mut commands: Commands| {
                spawn_new_game_dialog(&mut commands, &ui_kit::LIGHT);
            })
            .expect("dialogue");
        let creative = world
            .query::<(Entity, &ModeButton)>()
            .iter(world)
            .find(|(_, b)| b.mode.is_creative())
            .expect("bouton du créatif")
            .0;
        let dialog = *world
            .query::<&NewGameDialog>()
            .single(world)
            .expect("dialogue");
        *world
            .get_mut::<EditableText>(dialog.seed)
            .expect("champ de la seed") = EditableText::new("77");
        world.entity_mut(dialog.resources).remove::<Checked>();
        world.trigger(Activate { entity: creative });
        let start = world
            .query_filtered::<Entity, With<StartButton>>()
            .single(world)
            .expect("bouton");
        world.trigger(Activate { entity: start });
        world.flush();

        let NextGame::New(options) = world.resource::<NextGame>() else {
            panic!("aucune partie demandée");
        };
        assert_eq!(
            *options,
            GameOptions {
                seed: 77,
                mode: GameMode::Creative,
                resources: false,
            }
        );
        assert_eq!(world.query::<&NewGameDialog>().iter(world).count(), 0);
    }
}
