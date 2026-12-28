//! « Besoin d'aide ? » en bas à gauche, aux niveaux qui ont une vidéo d'aide (port de
//! `hud/parts/tutorial_hints.js` et `tutorial_hints.scss`). Le jeu d'origine joue la vidéo
//! sur place ; ici, le bouton l'ouvre dans le navigateur.

use bevy::{prelude::*, ui_widgets::Activate};

use super::BottomLeft;
use crate::{
    AppState,
    hud::click_through::ClickThrough,
    hud::hud_scale::ScaledNode,
    hud::hud_ui::HUD_TEXT,
    i18n::t,
    links::open_link,
    persistence::settings::Settings,
    sim::Sim,
    theme::ThemeId,
    ui_kit::{ButtonStyle, DarkThemeInvert, font, styled_button, text},
};

/// Niveaux qui ont une vidéo (`tutorialVideos`).
const LEVELS: [u32; 8] = [3, 4, 5, 6, 7, 9, 10, 11];

/// `#333438` inversé (`DarkThemeInvert`).
const HUD_TEXT_INVERTED: Color = Color::srgb_u8(0xcc, 0xcb, 0xc7);

/// Encadré du niveau, refait quand le niveau ou le thème change.
#[derive(Component, Debug)]
struct VideoHint {
    level: u32,
    theme: ThemeId,
}

#[derive(Component, Debug)]
struct ShowVideoButton {
    level: u32,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, update_hint.run_if(in_state(AppState::InGame)))
        .add_observer(on_show);
}

/// Niveau dont la vidéo est proposée.
fn offered_level(settings: &Settings, sim: &Sim) -> Option<u32> {
    let level = sim.hub.level;
    (super::is_offered(settings, sim) && LEVELS.contains(&level)).then_some(level)
}

fn video_url(level: u32) -> String {
    format!("https://static.shapez.io/tutorial_videos/level_{level}.webm")
}

fn update_hint(
    mut commands: Commands,
    sim: Res<Sim>,
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    shown: Query<(Entity, &VideoHint)>,
) {
    let wanted = offered_level(&settings, &sim).map(|level| (level, settings.theme));
    if let Ok((entity, hint)) = shown.single() {
        if wanted == Some((hint.level, hint.theme)) {
            return;
        }
        commands.entity(entity).despawn();
    }
    let Some((level, theme)) = wanted else {
        return;
    };
    commands
        .spawn((
            DespawnOnExit(AppState::InGame),
            VideoHint { level, theme },
            BottomLeft,
            ClickThrough,
            // Sous le panneau du tutoriel, qui occupe la même place au niveau 3.
            ZIndex(-1),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.left = s.px(10.0);
                n.padding = UiRect::new(s.px(5.0), s.px(5.0), s.px(5.0), s.px(8.0));
                n.row_gap = s.px(2.0);
            }),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    align_items: AlignItems::Center,
                    ..default()
                },
                ScaledNode::new(|n, s| n.column_gap = s.px(4.0)),
            ))
            .with_children(|title| {
                title.spawn((
                    ImageNode::new(assets.load("ui/icons/help.png")),
                    DarkThemeInvert,
                    Node::default(),
                    ScaledNode::new(|n, s| {
                        n.width = s.px(12.0);
                        n.height = s.px(12.0);
                    }),
                ));
                let color = match theme {
                    ThemeId::Dark | ThemeId::Oled => HUD_TEXT_INVERTED,
                    ThemeId::Light => HUD_TEXT,
                };
                title.spawn(text(t("ingame.tutorialHints.title"), font::SMALL, color));
            });
            root.spawn((
                ShowVideoButton { level },
                styled_button(
                    ButtonStyle::Blue,
                    t("ingame.tutorialHints.showHint"),
                    font::PLAIN,
                ),
            ));
        });
}

fn on_show(activate: On<Activate>, buttons: Query<&ShowVideoButton>) {
    if let Ok(button) = buttons.get(activate.event_target()) {
        open_link(&video_url(button.level));
    }
}

#[cfg(test)]
mod tests {
    use shapez_sim::mode::GameMode;

    use super::*;

    #[test]
    fn only_levels_with_a_video_offer_it() {
        let mut settings = Settings::default();
        let mut sim = Sim::default();
        let offered: Vec<u32> = (1..=30)
            .filter_map(|level| {
                sim.hub.level = level;
                offered_level(&settings, &sim)
            })
            .collect();
        assert_eq!(offered, LEVELS);
        sim.hub.level = 3;
        sim.set_mode(GameMode::Creative);
        assert_eq!(offered_level(&settings, &sim), None);
        sim.set_mode(GameMode::Survival);
        settings.offer_hints = false;
        assert_eq!(offered_level(&settings, &sim), None);
    }
}
