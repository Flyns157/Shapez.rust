//! Menu principal (`states/main_menu.js`, `css/states/main_menu.scss`) : logo, panneau
//! blanc avec CONTINUER / IMPORTER / NOUVELLE PARTIE / MODS, liste des sauvegardes
//! (renommer, exporter, supprimer, reprendre), icônes langue / paramètres / quitter et
//! lien vers l'historique.
//!
//! Écarts assumés avec l'original :
//! - le fond est uni (`#bbc2cf`, comme le CSS sous la vidéo) avec la vignette forte de
//!   l'original ; l'usine floutée animée n'est pas reprise ;
//! - pas de liens sociaux ni de bannières (shapez 2, puzzlez, DLC), ni de logo tobspr ;
//! - IMPORTER accepte aussi les `.shapezsave` du portage, et exporter propose les deux
//!   formats (voir [`crate::persistence::save_files`]) ;
//! - le nom d'une sauvegarde est son nom de fichier : renommer renomme le fichier ;
//! - la galerie des formes du portage a un lien en bas à gauche, à côté de l'historique.

mod dialogs;
mod layout;
mod save_list;

use bevy::{input_focus::InputFocus, prelude::*, text::EditableText, ui_widgets::Activate};
use shapez_save::{decode, legacy::SaveFormat, storage::SaveDir};
use shapez_sim::SimWorld;

use crate::{
    AppState,
    i18n::{LANGUAGES, current_language, language_by_id, t, tf},
    persistence::save_files::{self, FileTask},
    persistence::saves::Saves,
    persistence::settings::{LaunchLanguage, Settings},
    sim::NextGame,
    theme::ThemeId,
    ui_kit::{self, ButtonStyle, DialogClose, DialogSpec, Palette},
};

use self::{
    dialogs::{
        NameFonts, RenameError, finish_file_dialog, load_name_fonts, rename_save, show_info,
        spawn_language_dialog, spawn_rename_dialog,
    },
    layout::spawn_menu,
    save_list::{invert_dark_icons, refresh_saves, saves_level, scroll_saves},
};

/// Fond du menu (`#state_MainMenuState { background: #bbc2cf }`).
const MENU_BG: Color = Color::srgb_u8(0xbb, 0xc2, 0xcf);
/// Fond du thème sombre (`rgba($darkModeGameBackground, 0.5)` sur le fond sombre).
const MENU_BG_DARK: Color = Color::srgb_u8(0x45, 0x48, 0x52);
/// `$darkModeControlsBackground` = `darken($darkModeGameBackground, 5)`.
const DARK_CONTROLS: Color = Color::srgb_u8(0x47, 0x4b, 0x57);
/// Carte de sauvegarde sombre : `darken($darkModeControlsBackground, 5)`.
const DARK_CARD: Color = Color::srgb_u8(0x3c, 0x3f, 0x4a);
/// Bouton « reprendre » (`#44484a`).
const RESUME_BG: Color = Color::srgb_u8(0x44, 0x48, 0x4a);
/// Rangée des gros boutons : `rgba(0, 20, 40, 0.05)`.
const BUTTONS_BG: Color = Color::srgba(0.0, 20.0 / 255.0, 40.0 / 255.0, 0.05);
/// Bouton « reprendre » sombre : `lighten($darkModeControlsBackground, 10)`.
const RESUME_BG_DARK: Color = Color::srgb_u8(0x5e, 0x63, 0x73);
/// Fond du drapeau de langue (`#222428`).
const FLAG_BG: Color = Color::srgb_u8(0x22, 0x24, 0x28);

/// Logo du portage, embarqué (`branding/logo.png`, hors du dossier des assets).
const LOGO_PNG: &[u8] = include_bytes!("../../../../../branding/logo.png");

/// Défilement de la liste des sauvegardes, par cran de molette.
const LINE_PIXELS: f32 = 24.0;

/// Longueur maximale d'un nom (regex `^[a-zA-Z0-9_\- ]{1,20}$` du JS).
const MAX_NAME_LEN: usize = 20;

#[derive(Debug, Default)]
pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuState>()
            .init_resource::<FileTask>()
            .add_systems(Startup, (load_logo, load_name_fonts))
            .add_systems(OnEnter(AppState::MainMenu), (reset_menu_state, spawn_menu))
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    refresh_saves,
                    finish_file_dialog,
                    scroll_saves,
                    invert_dark_icons,
                    refresh_flag,
                )
                    .run_if(in_state(AppState::MainMenu)),
            );
    }
}

/// État du menu : liste à reconstruire.
#[derive(Resource, Debug, Default)]
struct MenuState {
    dirty: bool,
}

#[derive(Resource, Debug)]
struct MenuLogo(Handle<Image>);

fn load_logo(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = Image::from_buffer(
        LOGO_PNG,
        bevy::image::ImageType::Extension("png"),
        default(),
        true,
        default(),
        default(),
    )
    .unwrap_or_default();
    commands.insert_resource(MenuLogo(images.add(image)));
}

#[derive(Component, Debug, Clone)]
enum MenuButton {
    Continue(String),
    NewGame,
    Import,
    Mods,
    Language,
    Settings,
    Quit,
    Changelog,
    Gallery,
    Resume(String),
    Rename(String),
    Export(String),
    Delete(String),
    /// « OK » du dialogue de renommage.
    ConfirmRename {
        old: String,
        dialog: Entity,
        input: Entity,
    },
    /// Une langue du dialogue de langue.
    PickLanguage {
        id: &'static str,
        dialog: Entity,
    },
    /// « Supprimer » du dialogue de confirmation.
    ConfirmDelete {
        name: String,
        dialog: Entity,
    },
}

/// Conteneur du panneau : reconstruit quand la liste change.
#[derive(Component, Debug)]
struct MainPanel;

/// Liste défilante des sauvegardes.
#[derive(Component, Debug)]
struct SaveList;

/// Drapeau de la langue choisie.
#[derive(Component, Debug)]
struct LanguageFlag;

/// Icône sombre à inverser dans le thème sombre (`@include DarkThemeInvert`).
#[derive(Component, Debug)]
struct DarkInvert;

fn reset_menu_state(mut state: ResMut<MenuState>) {
    *state = MenuState { dirty: true };
}

fn is_dark(settings: &Settings) -> bool {
    settings.theme == ThemeId::Dark
}

/// Langue affichée par le drapeau : celle des paramètres, sinon celle détectée.
fn shown_language(settings: &Settings) -> &'static str {
    settings
        .language
        .as_deref()
        .and_then(language_by_id)
        .or_else(current_language)
        .unwrap_or(LANGUAGES[0])
        .id
}

fn flag_path(id: &str) -> String {
    format!("ui/languages/{id}.png")
}

/// Le drapeau suit la langue choisie.
fn refresh_flag(
    settings: Res<Settings>,
    assets: Res<AssetServer>,
    mut flags: Query<&mut ImageNode, With<LanguageFlag>>,
) {
    if !settings.is_changed() {
        return;
    }
    for mut flag in &mut flags {
        flag.image = assets.load(flag_path(shown_language(&settings)));
    }
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&MenuButton>,
    inputs: Query<&EditableText>,
    saves: Res<Saves>,
    name_fonts: Res<NameFonts>,
    mut settings: ResMut<Settings>,
    launch: Res<LaunchLanguage>,
    mut focus: ResMut<InputFocus>,
    mut state: ResMut<MenuState>,
    mut next_game: ResMut<NextGame>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
    mut files: ResMut<FileTask>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(activate.event_target()) else {
        return;
    };
    let palette = ui_kit::palette(settings.theme);
    let dir = saves.0.as_ref();
    match action {
        MenuButton::NewGame => {
            *next_game = NextGame::New;
            next.set(AppState::InGame);
        }
        MenuButton::Mods => next.set(AppState::Mods),
        MenuButton::Settings => next.set(AppState::Settings),
        MenuButton::Changelog => next.set(AppState::Changelog),
        MenuButton::Gallery => next.set(AppState::ShapeGallery),
        MenuButton::Quit => {
            exit.write(AppExit::Success);
        }
        MenuButton::Import => {
            save_files::start_import(&mut files);
        }
        MenuButton::Language => {
            spawn_language_dialog(
                &mut commands,
                palette,
                &name_fonts,
                shown_language(&settings),
            );
        }
        MenuButton::PickLanguage { id, dialog } => {
            commands.entity(*dialog).try_despawn();
            pick_language(id, &mut settings, &launch, &mut commands, palette);
        }
        MenuButton::Continue(name) | MenuButton::Resume(name) => match load_game(dir, name) {
            Ok(world) => {
                *next_game = NextGame::Load {
                    name: name.clone(),
                    world: Box::new(world),
                };
                next.set(AppState::InGame);
            }
            Err(e) => show_info(
                &mut commands,
                palette,
                t("dialogs.gameLoadFailure.title"),
                format!("{}\n\n{e}", t("dialogs.gameLoadFailure.text")),
            ),
        },
        MenuButton::Rename(name) => {
            spawn_rename_dialog(&mut commands, palette, name);
        }
        MenuButton::ConfirmRename { old, dialog, input } => {
            let Ok(editable) = inputs.get(*input) else {
                return;
            };
            if confirm_rename(
                dir,
                old,
                &editable.value().to_string(),
                &mut commands,
                palette,
            ) {
                commands.entity(*dialog).try_despawn();
                focus.clear();
                state.dirty = true;
            }
        }
        MenuButton::Export(name) => {
            if !files.is_busy() {
                export_save(dir, name, &mut commands, palette);
            }
        }
        MenuButton::Delete(name) => spawn_delete_dialog(dir, name, &mut commands, palette),
        MenuButton::ConfirmDelete { name, dialog } => {
            commands.entity(*dialog).try_despawn();
            if let Some(Err(e)) = dir.map(|d| d.delete(name)) {
                show_info(
                    &mut commands,
                    palette,
                    t("dialogs.savegameDeletionError.title"),
                    format!("{}\n\n{e}", t("dialogs.savegameDeletionError.text")),
                );
            }
            state.dirty = true;
        }
    }
}

/// Langue choisie dans le dialogue : prise en compte au prochain lancement
/// (`restartRequired`), comme dans les paramètres du portage.
fn pick_language(
    id: &str,
    settings: &mut Settings,
    launch: &LaunchLanguage,
    commands: &mut Commands,
    palette: &Palette,
) {
    let id = Some(id.to_owned());
    if settings.language == id {
        return;
    }
    settings.language = id;
    if settings.language != launch.0 {
        show_info(
            commands,
            palette,
            t("dialogs.restartRequired.title"),
            t("dialogs.restartRequired.text"),
        );
    }
}

/// Lit et décode la sauvegarde `name`.
fn load_game(dir: Option<&SaveDir>, name: &str) -> Result<SimWorld, String> {
    let dir = dir.ok_or_else(|| t("port.menu.noSaveFolder"))?;
    let bytes = dir.read(name).map_err(|e| e.to_string())?;
    let (_, world) = decode(&bytes).map_err(|e| e.to_string())?;
    Ok(world)
}

/// OK du dialogue de renommage : `true` si le dialogue peut se fermer.
fn confirm_rename(
    dir: Option<&SaveDir>,
    old: &str,
    new: &str,
    commands: &mut Commands,
    palette: &Palette,
) -> bool {
    let result = dir.map_or_else(
        || Err(RenameError::Io(t("port.menu.noSaveFolder"))),
        |d| rename_save(d, old, new),
    );
    let body = match result {
        Ok(()) => return true,
        // Le JS n'active pas OK tant que le nom est invalide : le dialogue reste
        // ouvert.
        Err(RenameError::Invalid) => return false,
        Err(RenameError::Exists) => tf("port.mainMenu.nameTaken", &[("name", new.trim())]),
        Err(RenameError::Io(e)) => tf("port.mainMenu.renameFailed", &[("error", &e)]),
    };
    show_info(commands, palette, t("dialogs.renameSavegame.title"), body);
    false
}

/// EXPORTER : lit la sauvegarde, puis demande le format avant d'ouvrir le sélecteur
/// de fichiers.
fn export_save(dir: Option<&SaveDir>, name: &str, commands: &mut Commands, palette: &Palette) {
    let native = match dir.map(|d| d.read(name)) {
        Some(Ok(bytes)) => bytes,
        Some(Err(e)) => {
            show_info(
                commands,
                palette,
                t("port.mainMenu.exportFailedTitle"),
                tf(
                    "port.mainMenu.exportFailedText",
                    &[("error", &e.to_string())],
                ),
            );
            return;
        }
        None => return,
    };
    let formats = [SaveFormat::Native, SaveFormat::Original];
    let dialog = ui_kit::spawn_choice_dialog(
        commands,
        palette,
        t("port.mainMenu.exportTitle"),
        vec![
            t("port.mainMenu.formatNative"),
            t("port.mainMenu.formatOriginal"),
        ],
        None,
    );
    let name = name.to_owned();
    commands.entity(dialog).observe(
        move |made: On<ui_kit::ChoiceMade>, mut files: ResMut<FileTask>| {
            if let Some(&format) = formats.get(made.index) {
                save_files::start_export(&mut files, &name, native.clone(), format);
            }
        },
    );
}

/// Dialogue de confirmation de la suppression (`confirmSavegameDelete`).
fn spawn_delete_dialog(
    dir: Option<&SaveDir>,
    name: &str,
    commands: &mut Commands,
    palette: &Palette,
) {
    let level = saves_level(dir, name);
    let body = tf(
        "dialogs.confirmSavegameDelete.text",
        &[("savegameName", name), ("savegameLevel", &level)],
    );
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("dialogs.confirmSavegameDelete.title"))
            .text(body)
            .closable(false),
    );
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(ButtonStyle::Green, t("dialogs.buttons.cancel"), None),
        ui_kit::DialogKey(KeyCode::Escape),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        MenuButton::ConfirmDelete {
            name: name.to_owned(),
            dialog: parts.root,
        },
        ui_kit::dialog_button(ButtonStyle::Red, t("dialogs.buttons.delete"), None),
        ChildOf(parts.buttons),
    ));
}

#[cfg(test)]
mod tests {
    use std::fs;

    use bevy::render::render_resource::TextureFormat;
    use shapez_save::{SaveMeta, encode, storage::SaveDir};
    use shapez_sim::SimWorld;

    use super::{
        dialogs::{RenameError, rename_save, valid_name},
        save_list::{invert_image, time_ago},
        *,
    };

    fn temp_dir(tag: &str) -> SaveDir {
        let dir = std::env::temp_dir().join(format!("shapez-menu-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        SaveDir::new(dir)
    }

    fn write_game(dir: &SaveDir, name: &str) {
        let world = SimWorld::new_game(7);
        dir.write(name, &encode(&world, &SaveMeta::of(&world)).unwrap())
            .unwrap();
    }

    #[test]
    fn time_ago_follows_the_js_thresholds() {
        crate::i18n::tests::use_test_translations();
        assert_eq!(time_ago(1), t("global.time.oneSecondAgo"));
        assert_eq!(time_ago(42), tf("global.time.xSecondsAgo", &[("x", "42")]));
        assert_eq!(time_ago(60), t("global.time.oneMinuteAgo"));
        assert_eq!(
            time_ago(3 * 3600 + 59),
            tf("global.time.xHoursAgo", &[("x", "3")])
        );
        assert_eq!(
            time_ago(17 * 86400),
            tf("global.time.xDaysAgo", &[("x", "17")])
        );
    }

    #[test]
    fn names_follow_the_js_rule() {
        assert!(valid_name("claude test"));
        assert!(valid_name("partie-1_b"));
        assert!(!valid_name(""));
        assert!(!valid_name("   "));
        assert!(!valid_name("a/b"));
        assert!(!valid_name("élan"));
        assert!(!valid_name("123456789012345678901"));
    }

    #[test]
    fn rename_moves_the_file_and_keeps_it_readable() {
        let dir = temp_dir("rename");
        write_game(&dir, "partie-1");
        write_game(&dir, "autre");
        assert_eq!(
            rename_save(&dir, "partie-1", "autre"),
            Err(RenameError::Exists)
        );
        assert_eq!(
            rename_save(&dir, "partie-1", "a/b"),
            Err(RenameError::Invalid)
        );
        assert_eq!(rename_save(&dir, "partie-1", " ma base "), Ok(()));
        let names: Vec<_> = dir.list().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"ma base".to_owned()));
        assert!(!names.contains(&"partie-1".to_owned()));
        assert!(decode(&dir.read("ma base").unwrap()).is_ok());
        assert_eq!(rename_save(&dir, "ma base", "ma base"), Ok(()));
        let _ = fs::remove_dir_all(dir.root());
    }

    #[test]
    fn inverting_keeps_alpha() {
        let image = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[10, 20, 30, 40],
            TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        let out = invert_image(&image).unwrap();
        assert_eq!(out.data.unwrap(), vec![245, 235, 225, 40]);
    }
}
