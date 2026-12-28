//! Boutons IMPORTER et EXPORTER des écrans des options et des contrôles, propres au
//! portage : chaque écran a son fichier (voir [`crate::persistence::config_files`]).

use bevy::{prelude::*, ui_widgets::Activate};

use crate::{
    AppState,
    hud::hud_scale::ScaledNode,
    i18n::{t, tf},
    persistence::{
        config_files::{self, ConfigError, ConfigKind, ConfigOutcome},
        save_files::FileTask,
        settings::{LaunchLanguage, Settings},
    },
    ui_kit::{self, ButtonStyle, DialogClose, DialogSpec, InGameDialog, font},
};

use super::settings_ui::View;

#[derive(Debug, Default)]
pub struct ConfigTransferPlugin;

impl Plugin for ConfigTransferPlugin {
    fn build(&self, app: &mut App) {
        // Le résultat est relevé partout : le joueur peut avoir quitté l'écran pendant
        // que le sélecteur de fichiers était ouvert.
        app.init_resource::<FileTask<ConfigOutcome>>()
            .add_systems(Update, finish_dialog)
            .add_observer(on_activate);
    }
}

#[derive(Component, Debug, Clone, Copy)]
enum TransferButton {
    Import(ConfigKind),
    Export(ConfigKind),
}

/// Ajoute les deux boutons à droite d'un en-tête d'écran.
pub(super) fn spawn_transfer_buttons(header: &mut ChildSpawnerCommands, kind: ConfigKind) {
    header
        .spawn((
            Node {
                margin: UiRect::left(auto()),
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(5.0)),
        ))
        .with_children(|buttons| {
            for (button, label) in [
                (TransferButton::Import(kind), "port.configFiles.import"),
                (TransferButton::Export(kind), "port.configFiles.export"),
            ] {
                buttons.spawn((
                    button,
                    ui_kit::styled_button(ButtonStyle::Blue, t(label), font::BUTTON),
                ));
            }
        });
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&TransferButton>,
    settings: Option<Res<Settings>>,
    mut task: ResMut<FileTask<ConfigOutcome>>,
) {
    let (Ok(&button), Some(settings)) = (buttons.get(activate.event_target()), settings) else {
        return;
    };
    match button {
        TransferButton::Import(kind) => config_files::start_import(&mut task, kind),
        TransferButton::Export(kind) => config_files::start_export(&mut task, kind, &settings),
    }
}

/// Relève le résultat du sélecteur de fichiers, applique un import et l'annonce.
fn finish_dialog(
    mut task: ResMut<FileTask<ConfigOutcome>>,
    mut settings: ResMut<Settings>,
    launch: Res<LaunchLanguage>,
    mut view: ResMut<View>,
    state: Res<State<AppState>>,
    mut commands: Commands,
) {
    // Sans marquer la ressource changée à chaque image.
    let Some(outcome) = task.bypass_change_detection().poll() else {
        return;
    };
    let (title, body) = match outcome {
        ConfigOutcome::Cancelled => return,
        ConfigOutcome::Picked(kind, bytes) => {
            // Un fichier refusé ne doit pas marquer les paramètres comme changés.
            let mut imported = settings.clone();
            match config_files::import(kind, &mut imported, &bytes) {
                Ok(ignored) => {
                    let restart =
                        imported.language != settings.language && imported.language != launch.0;
                    settings.set_if_neq(imported);
                    // Les listes et les curseurs affichés montrent les nouvelles valeurs.
                    view.dirty = true;
                    import_report(kind, &ignored, restart)
                }
                Err(e) => (t("port.configFiles.importFailedTitle"), describe_error(e)),
            }
        }
        ConfigOutcome::Exported(kind, Ok(path)) => (
            kind.text("exportedTitle"),
            format!(
                "{}\n\n{}",
                tf("port.configFiles.exportedText", &[("path", &path)]),
                kind.text("exportedNote")
            ),
        ),
        ConfigOutcome::Exported(_, Err(e)) => (
            t("port.configFiles.exportFailedTitle"),
            tf("port.configFiles.exportFailedText", &[("error", &e)]),
        ),
    };
    let parts = ui_kit::spawn_dialog(
        &mut commands,
        ui_kit::palette(settings.theme),
        DialogSpec::new(title).text(body),
    );
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));
    if *state.get() == AppState::InGame {
        commands.entity(parts.root).insert(InGameDialog);
    }
}

/// Titre et texte du dialogue qui conclut un import réussi. `restart` : la langue a
/// changé, ce que seul un nouveau lancement applique.
fn import_report(kind: ConfigKind, ignored: &[String], restart: bool) -> (String, String) {
    let mut body = kind.text("importedText");
    if restart {
        body.push_str("\n\n");
        body.push_str(&t("dialogs.restartRequired.text"));
    }
    if !ignored.is_empty() {
        body.push_str("\n\n");
        body.push_str(&tf(
            "port.configFiles.ignored",
            &[("list", &ignored.join(", "))],
        ));
    }
    (kind.text("importedTitle"), body)
}

fn describe_error(e: ConfigError) -> String {
    match e {
        ConfigError::NotAConfigFile => t("port.configFiles.notAConfigFile"),
        ConfigError::WrongKind(found) => found.text("wrongFile"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::{app::TaskPoolPlugin, state::app::StatesPlugin};

    use super::*;
    use crate::ui_kit::Modal;

    /// Application avec `outcome` rendu par le sélecteur de fichiers et déjà relevé.
    fn app_after(outcome: ConfigOutcome) -> App {
        crate::i18n::tests::use_test_translations();
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            StatesPlugin,
            AssetPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_state::<AppState>()
        .insert_resource(Settings::default())
        .insert_resource(LaunchLanguage(None))
        .init_resource::<View>()
        .add_plugins(ConfigTransferPlugin);
        app.world_mut().clear_trackers();
        app.world_mut()
            .resource_mut::<FileTask<ConfigOutcome>>()
            .spawn(async move { outcome });
        for _ in 0..500 {
            app.update();
            if !app.world().resource::<FileTask<ConfigOutcome>>().is_busy() {
                return app;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("résultat jamais relevé");
    }

    fn dialogs(app: &mut App) -> usize {
        app.world_mut().query::<&Modal>().iter(app.world()).count()
    }

    #[test]
    fn a_picked_file_is_applied_and_announced() {
        let source = Settings {
            vignette: false,
            ..Settings::default()
        };
        let bytes = config_files::export(ConfigKind::Settings, &source).unwrap();
        let mut app = app_after(ConfigOutcome::Picked(ConfigKind::Settings, bytes));
        assert_eq!(*app.world().resource::<Settings>(), source);
        assert!(app.world().resource::<View>().dirty);
        assert_eq!(dialogs(&mut app), 1);
    }

    #[test]
    fn a_refused_file_changes_nothing_and_a_cancelled_dialog_is_silent() {
        let picked = ConfigOutcome::Picked(ConfigKind::Settings, b"{}".to_vec());
        let mut app = app_after(picked);
        assert_eq!(*app.world().resource::<Settings>(), Settings::default());
        assert!(!app.world().resource::<View>().dirty);
        assert_eq!(dialogs(&mut app), 1);

        let mut app = app_after(ConfigOutcome::Cancelled);
        assert_eq!(dialogs(&mut app), 0);
    }

    #[test]
    fn reports_name_ignored_entries_and_the_restart() {
        crate::i18n::tests::use_test_translations();
        let restart = t("dialogs.restartRequired.text");
        let (_, body) = import_report(ConfigKind::Settings, &["future".into()], true);
        assert!(body.contains("future") && body.contains(&restart), "{body}");
        let (_, body) = import_report(ConfigKind::Settings, &[], false);
        assert_eq!(body, ConfigKind::Settings.text("importedText"));
    }
}
