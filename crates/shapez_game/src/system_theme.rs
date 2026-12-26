//! Réglage « Thème du système » (propre au portage, le jeu d'origine n'en a pas) : tant
//! qu'il est actif, [`Settings::theme`] suit le thème clair ou sombre du système, y
//! compris quand celui-ci change en cours de partie.
//!
//! Sous Windows, macOS et dans le navigateur, winit donne le thème et ses changements.
//! Il ne sait pas le faire sous Linux, où le jeu interroge le portail XDG ([`portal`]).
//! Si le système ne dit rien, le dernier thème connu reste en place.

use bevy::{
    prelude::*,
    window::{PrimaryWindow, WindowTheme, WindowThemeChanged},
};

use crate::{persistence::settings::Settings, theme::ThemeId};

/// Thème du système, `None` tant qu'il est inconnu.
#[derive(Resource, Debug, Default, PartialEq)]
struct SystemTheme(Option<ThemeId>);

#[derive(Debug, Default)]
pub struct SystemThemePlugin;

impl Plugin for SystemThemePlugin {
    fn build(&self, app: &mut App) {
        // Avant `Update` : tout le jeu voit le même thème pendant une image.
        app.init_resource::<SystemTheme>()
            .add_systems(PreUpdate, (read_window_theme, follow_system_theme).chain());
        #[cfg(target_os = "linux")]
        app.add_systems(
            PreUpdate,
            portal::read_portal_theme
                .before(follow_system_theme)
                .run_if(|settings: Res<Settings>| settings.follow_system_theme),
        );
    }
}

fn theme_id(theme: WindowTheme) -> ThemeId {
    match theme {
        WindowTheme::Light => ThemeId::Light,
        WindowTheme::Dark => ThemeId::Dark,
    }
}

/// Retient le thème donné par la fenêtre : `Window::window_theme`, rempli une seule fois
/// à la création de la fenêtre, puis les changements annoncés par le système.
fn read_window_theme(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut changes: MessageReader<WindowThemeChanged>,
    mut system: ResMut<SystemTheme>,
) {
    if system.0.is_none()
        && let Some(theme) = window.and_then(|window| window.window_theme)
    {
        system.0 = Some(theme_id(theme));
    }
    if let Some(change) = changes.read().last() {
        system.0 = Some(theme_id(change.theme));
    }
}

/// Applique le thème du système aux paramètres, sans les marquer changés pour rien.
fn follow_system_theme(system: Res<SystemTheme>, mut settings: ResMut<Settings>) {
    if settings.follow_system_theme
        && let Some(theme) = system.0
        && settings.theme != theme
    {
        settings.theme = theme;
    }
}

/// Préférence `color-scheme` du portail XDG (GNOME, KDE…), lue avec `dbus-send` comme le
/// fait déjà winit pour les bordures de fenêtre sous Wayland : pas de client D-Bus à
/// embarquer pour une seule valeur.
#[cfg(target_os = "linux")]
mod portal {
    use std::{process::Command, time::Duration};

    use bevy::{
        prelude::*,
        tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
        window::WindowFocused,
    };

    use super::SystemTheme;
    use crate::theme::ThemeId;

    /// Délai entre deux lectures, en plus de celles faites au retour dans le jeu.
    const INTERVAL: Duration = Duration::from_secs(30);

    /// Relit le portail en tâche de fond : tout de suite, quand la fenêtre reprend le
    /// focus (le joueur revient des réglages du système), puis toutes les 30 secondes
    /// pour les bascules automatiques jour / nuit.
    pub(super) fn read_portal_theme(
        time: Res<Time<Real>>,
        mut focus: MessageReader<WindowFocused>,
        mut task: Local<Option<Task<Option<ThemeId>>>>,
        mut next: Local<Duration>,
        mut system: ResMut<SystemTheme>,
    ) {
        if focus.read().any(|event| event.focused) {
            *next = Duration::ZERO;
        }
        if let Some(running) = task.as_mut() {
            if let Some(theme) = check_ready(running) {
                *task = None;
                if theme.is_some() {
                    system.set_if_neq(SystemTheme(theme));
                }
            }
        } else if time.elapsed() >= *next {
            *next = time.elapsed() + INTERVAL;
            *task = Some(AsyncComputeTaskPool::get().spawn(async { query() }));
        }
    }

    fn query() -> Option<ThemeId> {
        let output = Command::new("dbus-send")
            .args([
                "--session",
                "--reply-timeout=1000",
                "--print-reply=literal",
                "--dest=org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings.Read",
                "string:org.freedesktop.appearance",
                "string:color-scheme",
            ])
            .output()
            .ok()?;
        parse_reply(&String::from_utf8_lossy(&output.stdout))
    }

    /// Réponse `variant variant uint32 N` : 1 = sombre, 2 = clair, 0 = sans préférence,
    /// c'est-à-dire le style par défaut, clair, du bureau.
    pub(super) fn parse_reply(reply: &str) -> Option<ThemeId> {
        let (_, value) = reply.rsplit_once("uint32")?;
        match value.trim() {
            "1" => Some(ThemeId::Dark),
            "0" | "2" => Some(ThemeId::Light),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Application réduite au suivi du thème, avec une fenêtre créée par un système au
    /// thème `initial`.
    fn app(settings: Settings, initial: Option<WindowTheme>) -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<SystemTheme>()
            .add_message::<WindowThemeChanged>()
            .add_systems(Update, (read_window_theme, follow_system_theme).chain());
        let window = app
            .world_mut()
            .spawn((
                Window {
                    window_theme: initial,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        (app, window)
    }

    fn following(theme: ThemeId) -> Settings {
        Settings {
            theme,
            follow_system_theme: true,
            ..Settings::default()
        }
    }

    fn theme(app: &App) -> ThemeId {
        app.world().resource::<Settings>().theme
    }

    #[test]
    fn the_theme_follows_the_system_at_launch_and_when_it_changes() {
        let (mut app, window) = app(following(ThemeId::Light), Some(WindowTheme::Dark));
        assert_eq!(theme(&app), ThemeId::Dark);
        for (system, expected) in [
            (WindowTheme::Light, ThemeId::Light),
            (WindowTheme::Dark, ThemeId::Dark),
        ] {
            app.world_mut().write_message(WindowThemeChanged {
                window,
                theme: system,
            });
            app.update();
            assert_eq!(theme(&app), expected);
        }
    }

    #[test]
    fn a_chosen_theme_ignores_the_system_until_the_setting_is_enabled() {
        let (mut app, window) = app(Settings::default(), Some(WindowTheme::Light));
        app.world_mut().write_message(WindowThemeChanged {
            window,
            theme: WindowTheme::Dark,
        });
        app.update();
        assert_eq!(theme(&app), ThemeId::Light);
        // Un changement vu avant l'activation compte aussi.
        app.world_mut()
            .resource_mut::<Settings>()
            .follow_system_theme = true;
        app.update();
        assert_eq!(theme(&app), ThemeId::Dark);
    }

    #[test]
    fn an_unknown_system_theme_keeps_the_last_one() {
        let (app, _) = app(following(ThemeId::Dark), None);
        assert_eq!(theme(&app), ThemeId::Dark);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portal_replies_give_the_theme() {
        let parse = portal::parse_reply;
        assert_eq!(
            parse("   variant       variant          uint32 1\n"),
            Some(ThemeId::Dark)
        );
        assert_eq!(parse("variant variant uint32 2"), Some(ThemeId::Light));
        assert_eq!(parse("variant variant uint32 0"), Some(ThemeId::Light));
        assert_eq!(parse("variant variant uint32 12"), None);
        assert_eq!(parse(""), None);
    }
}
