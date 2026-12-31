//! Collection de plans (réglage `blueprintLibrary`), commune à toutes les sauvegardes. Elle
//! s'ouvre depuis la barre en haut à droite de la partie, avec sa touche, ou depuis le menu
//! principal. On y range la sélection, le plan ou le bâtiment en main, avec un nom et des
//! tags ; on y cherche un plan, on le prend en main, on le copie en chaîne de caractères ou
//! on en importe une (format du mod « Blueprint Strings », voir
//! [`shapez_save::blueprints::share`]).
//!
//! Idée reprise du mod « Blueprint Book » de shapez ; l'interface et l'icône sont propres au
//! portage. Les données et la recherche sont dans [`shapez_save::blueprints::library`], la
//! fenêtre dans `view.rs`, la saisie du nom et des tags dans `form.rs`, la barre des plans
//! épinglés (réglage `blueprintHotbar`) dans `hotbar.rs`, et les aperçus dans
//! `thumbnail.rs`.

mod form;
mod hotbar;
mod thumbnail;
mod view;

use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    ecs::system::SystemParam,
    prelude::*,
    text::EditableText,
    ui_widgets::Activate,
};
use shapez_core::TilePos;
use shapez_save::blueprints::{
    SavedBlueprint,
    library::{BlueprintLibrary, Entry, FILE_NAME, Filter, MAX_PINS, SortBy, same_tag},
    share::{self, ShareError},
};
use shapez_sim::{
    SimWorld,
    building::{BuildingKind, Variant},
    editing::Blueprint,
    placement::Placement,
    unlocks::{blueprints_unlocked, is_variant_unlocked},
};

use crate::{
    AppState,
    hud::shop::OpenPanel,
    i18n::{t, tf},
    input::editing_ui::Editor,
    input::placement_ui::PlacementState,
    persistence::saves::Saves,
    sim::Sim,
    ui_kit::{self, ButtonStyle, DialogClose, DialogSpec, Palette, UiPalette, colors},
};

pub use self::{hotbar::row as hotbar_row, view::menu_strip};

/// Icône du bouton, embarquée (`branding/`, hors du dossier des assets importés).
const ICON_PNG: &[u8] = include_bytes!("../../../../../branding/blueprint-library.png");
/// Plans affichés d'abord, puis ajoutés par chaque clic sur « Afficher plus ».
const PAGE: usize = 60;

#[derive(Debug, Default)]
pub struct BlueprintLibraryPlugin;

impl Plugin for BlueprintLibraryPlugin {
    fn build(&self, app: &mut App) {
        hotbar::build(app);
        app.init_resource::<View>()
            .init_resource::<PendingImport>()
            .init_resource::<thumbnail::Thumbnails>()
            .add_systems(Startup, (load_icon, load_library))
            // Une partie ferme ses panneaux en se quittant (`ShopPlugin`) ; le menu aussi.
            .add_systems(OnExit(AppState::MainMenu), |mut open: ResMut<OpenPanel>| {
                *open = OpenPanel::None;
            })
            .add_observer(on_activate)
            .add_systems(
                Update,
                (
                    view::sync_panel,
                    finish_import,
                    view::read_search,
                    view::refresh,
                    form::switch_field,
                    form::show_tag_choices,
                    hotbar::refresh,
                    thumbnail::fill,
                    hotbar::paint,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame).or_else(in_state(AppState::MainMenu))),
            );
    }
}

/// Collection chargée au lancement.
#[derive(Resource, Debug)]
struct Library(BlueprintLibrary);

/// Image du bouton de la collection.
#[derive(Resource, Debug)]
pub struct LibraryIcon(pub Handle<Image>);

fn load_icon(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = Image::from_buffer(
        ICON_PNG,
        bevy::image::ImageType::Extension("png"),
        default(),
        true,
        default(),
        default(),
    )
    .unwrap_or_default();
    commands.insert_resource(LibraryIcon(images.add(image)));
}

fn load_library(mut commands: Commands, saves: Res<Saves>, mut view: ResMut<View>) {
    let library = match &saves.0 {
        Some(dir) => {
            let (library, problem) = BlueprintLibrary::load(&dir.root().join(FILE_NAME));
            if let Some(problem) = problem {
                warn!("collection de plans : {problem}");
                view.status = Some(Status::error(t("port.blueprintLibrary.loadFailed")));
            }
            library
        }
        None => BlueprintLibrary::default(),
    };
    commands.insert_resource(Library(library));
}

/// Message en bas de la fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    text: String,
    error: bool,
}

impl Status {
    fn done(text: String) -> Self {
        Self { text, error: false }
    }

    fn error(text: String) -> Self {
        Self { text, error: true }
    }
}

/// Ce que montre la fenêtre ; la recherche et les tags choisis restent d'une ouverture à
/// l'autre.
#[derive(Resource, Debug)]
struct View {
    filter: Filter,
    /// Nombre de plans affichés au plus.
    limit: usize,
    status: Option<Status>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            filter: Filter::default(),
            limit: PAGE,
            status: None,
        }
    }
}

impl View {
    /// Ajoute le tag au filtre, ou l'en retire.
    fn toggle_tag(&mut self, tag: &str) {
        let tags = &mut self.filter.tags;
        if let Some(i) = tags.iter().position(|t| same_tag(t, tag)) {
            tags.remove(i);
        } else {
            tags.push(tag.to_owned());
        }
        self.limit = PAGE;
    }

    /// Oublie les tags choisis que plus aucun plan ne porte : leur bouton a disparu.
    fn drop_missing_tags(&mut self, library: &BlueprintLibrary) {
        let known = library.tags();
        self.filter
            .tags
            .retain(|tag| known.iter().any(|(t, _)| same_tag(t, tag)));
    }
}

/// Lecture du presse-papiers en cours ; elle prend quelques images dans un navigateur.
#[derive(Resource, Debug, Default)]
struct PendingImport(Option<ClipboardRead>);

/// Boutons de la collection.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub enum LibraryButton {
    /// Ouvre la fenêtre (menu principal).
    Open,
    /// Passe à l'ordre suivant.
    Sort,
    /// Lit une chaîne dans le presse-papiers.
    Import,
    /// Enregistre ce qui est sélectionné ou en main.
    SaveHeld,
    Tag(String),
    AllTags,
    ShowMore,
    /// Prend le plan en main.
    Use(u64),
    Copy(u64),
    /// Épingle le plan à la barre d'accès rapide, ou l'en retire.
    Pin(u64),
    Edit(u64),
    Delete(u64),
    ConfirmDelete {
        id: u64,
        dialog: Entity,
    },
    /// OK de la saisie du nom et des tags.
    ConfirmForm(Entity),
    /// Tag existant proposé dans la saisie.
    FormTag {
        dialog: Entity,
        tag: String,
    },
}

/// Ce que le joueur enregistrerait maintenant : le plan en main, la sélection, le bâtiment
/// en main, ou à défaut le dernier plan copié.
fn held_blueprint(
    editor: &Editor,
    placement: &PlacementState,
    sim: &SimWorld,
) -> Option<Blueprint> {
    if let Some(blueprint) = &editor.blueprint {
        return Some(blueprint.clone());
    }
    if !editor.selection.is_empty() {
        return Blueprint::from_buildings(sim, &editor.selection);
    }
    if let Some(kind) = placement.selected {
        let building = Placement::new(kind, TilePos::new(0, 0), placement.rotation)
            .with_variant(placement.current_variant(kind, sim));
        return Blueprint::from_placements(vec![building]);
    }
    editor.last_blueprint().cloned()
}

/// Pourquoi un plan ne peut pas être pris en main dans cette partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Locked {
    /// Les plans se débloquent plus tard.
    Blueprints,
    /// Il contient un bâtiment pas encore débloqué.
    Building,
}

impl Locked {
    fn message(self) -> String {
        t(match self {
            Self::Blueprints => "port.editing.blueprintsLocked",
            Self::Building => "port.blueprintLibrary.lockedBuilding",
        })
    }
}

fn locked(blueprint: &SavedBlueprint, sim: &SimWorld) -> Option<Locked> {
    let kinds = blueprint.buildings().iter().map(|b| {
        let p = b.placement();
        (p.kind, p.variant)
    });
    locked_kinds(kinds, sim)
}

/// [`locked`] pour un plan fait de ces bâtiments.
fn locked_kinds(
    mut kinds: impl Iterator<Item = (BuildingKind, Variant)>,
    sim: &SimWorld,
) -> Option<Locked> {
    if !blueprints_unlocked(sim) {
        return Some(Locked::Blueprints);
    }
    let available = kinds.all(|(kind, variant)| is_variant_unlocked(kind, variant, sim));
    (!available).then_some(Locked::Building)
}

/// Partie en cours, absente dans le menu principal.
#[derive(SystemParam)]
struct Game<'w> {
    sim: Option<ResMut<'w, Sim>>,
    editor: ResMut<'w, Editor>,
    placement: ResMut<'w, PlacementState>,
}

impl Game<'_> {
    fn held(&self) -> Option<Blueprint> {
        held_blueprint(&self.editor, &self.placement, self.sim.as_ref()?)
    }

    /// Prend un plan de la collection en main, si la partie l'a débloqué.
    fn hold(&mut self, entry: &Entry) -> Result<(), Locked> {
        let Some(sim) = self.sim.as_mut() else {
            return Ok(());
        };
        if let Some(reason) = locked(&entry.blueprint, sim) {
            return Err(reason);
        }
        let blueprint = entry.blueprint.to_blueprint(&mut sim.registry);
        self.editor.hold_blueprint(entry.id, blueprint);
        self.placement.selected = None;
        Ok(())
    }
}

/// Fenêtre et collection.
#[derive(SystemParam)]
struct LibraryState<'w> {
    library: ResMut<'w, Library>,
    view: ResMut<'w, View>,
    open: ResMut<'w, OpenPanel>,
    import: ResMut<'w, PendingImport>,
    clipboard: Option<ResMut<'w, Clipboard>>,
}

impl LibraryState<'_> {
    fn name_of(&self, id: u64) -> String {
        self.library
            .0
            .get(id)
            .map(|entry| entry.name.clone())
            .unwrap_or_default()
    }

    /// Affiche `done`, ou l'erreur d'écriture. Vrai si l'écriture a réussi.
    fn report(&mut self, result: std::io::Result<()>, done: String) -> bool {
        let written = result.is_ok();
        self.view.status = Some(match result {
            Ok(()) => Status::done(done),
            Err(e) => Status::error(tf(
                "port.blueprintLibrary.writeFailed",
                &[("error", &e.to_string())],
            )),
        });
        written
    }

    fn copy(&mut self, id: u64) {
        let Some(entry) = self.library.0.get(id) else {
            return;
        };
        let text = share::format(&entry.blueprint);
        let done = tf("port.blueprintLibrary.copied", &[("name", &entry.name)]);
        let copied = self
            .clipboard
            .as_mut()
            .is_some_and(|clipboard| clipboard.set_text(text).is_ok());
        self.view.status = Some(if copied {
            Status::done(done)
        } else {
            Status::error(t("port.blueprintLibrary.clipboardUnavailable"))
        });
    }

    /// Prend le plan en main et ferme la fenêtre.
    fn take(&mut self, id: u64, game: &mut Game) {
        let Some(entry) = self.library.0.get(id) else {
            return;
        };
        match game.hold(entry) {
            Ok(()) => *self.open = OpenPanel::None,
            Err(reason) => self.view.status = Some(Status::error(reason.message())),
        }
    }

    /// Épingle le plan à la barre d'accès rapide, ou l'en retire.
    fn toggle_pin(&mut self, id: u64) {
        let name = self.name_of(id);
        if self.library.0.get(id).is_some_and(|e| e.pin.is_some()) {
            let result = self.library.0.unpin(id);
            self.report(
                result,
                tf("port.blueprintLibrary.unpinned", &[("name", &name)]),
            );
            return;
        }
        match self.library.0.pin(id) {
            Ok(None) => {
                self.view.status = Some(Status::error(tf(
                    "port.blueprintLibrary.pinsFull",
                    &[("max", &MAX_PINS.to_string())],
                )));
            }
            Ok(Some(pin)) => {
                let done = tf(
                    "port.blueprintLibrary.pinned",
                    &[("name", &name), ("key", &hotbar::pin_key(pin))],
                );
                self.report(Ok(()), done);
            }
            Err(e) => {
                self.report(Err(e), String::new());
            }
        }
    }
}

fn on_activate(
    activate: On<Activate>,
    buttons: Query<&LibraryButton>,
    forms: Query<&form::Form>,
    mut inputs: Query<&mut EditableText>,
    mut state: LibraryState,
    mut game: Game,
    ui: UiPalette,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: Commands,
) {
    let Ok(button) = buttons.get(activate.event_target()) else {
        return;
    };
    let palette = ui.get();
    match button {
        LibraryButton::Open => *state.open = OpenPanel::Blueprints,
        LibraryButton::Sort => {
            state.view.filter.sort = match state.view.filter.sort {
                SortBy::Newest => SortBy::Name,
                SortBy::Name => SortBy::Size,
                SortBy::Size => SortBy::Newest,
            };
        }
        LibraryButton::Import => {
            state.import.0 = state.clipboard.as_mut().map(|c| c.fetch_text());
            if state.import.0.is_none() {
                state.view.status = Some(Status::error(t(
                    "port.blueprintLibrary.clipboardUnavailable",
                )));
            }
        }
        LibraryButton::SaveHeld => {
            if let (Some(blueprint), Some(sim)) = (game.held(), &game.sim) {
                match SavedBlueprint::of_blueprint(&blueprint, &sim.registry) {
                    Ok(blueprint) => form::spawn(
                        &mut commands,
                        palette,
                        &state.library.0,
                        form::Target::Add(blueprint),
                    ),
                    Err(_) => {
                        state.view.status =
                            Some(Status::error(t("port.blueprintLibrary.tooLarge")));
                    }
                }
            }
        }
        LibraryButton::Tag(tag) => state.view.toggle_tag(tag),
        LibraryButton::AllTags => {
            state.view.filter.tags.clear();
            state.view.limit = PAGE;
        }
        LibraryButton::ShowMore => state.view.limit += PAGE,
        &LibraryButton::Use(id) => state.take(id, &mut game),
        &LibraryButton::Copy(id) => state.copy(id),
        &LibraryButton::Pin(id) => state.toggle_pin(id),
        &LibraryButton::Edit(id) => form::spawn(
            &mut commands,
            palette,
            &state.library.0,
            form::Target::Edit(id),
        ),
        &LibraryButton::Delete(id) => {
            spawn_delete_dialog(&mut commands, palette, id, &state.name_of(id));
        }
        &LibraryButton::ConfirmDelete { id, dialog } => {
            let done = tf(
                "port.blueprintLibrary.deleted",
                &[("name", &state.name_of(id))],
            );
            let result = state.library.0.remove(id);
            state.report(result, done);
            let LibraryState { library, view, .. } = &mut state;
            view.drop_missing_tags(&library.0);
            commands.entity(dialog).try_despawn();
        }
        &LibraryButton::ConfirmForm(dialog) => {
            if let Ok(form) = forms.get(dialog)
                && form::confirm(form, &inputs, &mut state)
            {
                commands.entity(dialog).try_despawn();
            }
        }
        LibraryButton::FormTag { dialog, tag } => {
            if let Ok(form) = forms.get(*dialog) {
                form::toggle_tag(form, &mut inputs, tag);
            }
        }
    }
    // Le clic s'arrête à la fenêtre : la partie ne doit ni poser ni sélectionner avec.
    mouse.clear_just_pressed(MouseButton::Left);
}

/// Le presse-papiers est lu : ouvre la saisie du nom si son texte contient un plan.
fn finish_import(
    mut commands: Commands,
    mut import: ResMut<PendingImport>,
    library: Res<Library>,
    open: Res<OpenPanel>,
    ui: UiPalette,
    mut view: ResMut<View>,
) {
    if import.0.is_none() {
        return;
    }
    // La fenêtre a été fermée entre-temps.
    if *open != OpenPanel::Blueprints {
        import.0 = None;
        return;
    }
    let Some(result) = import.0.as_mut().and_then(ClipboardRead::poll_result) else {
        return;
    };
    import.0 = None;
    let text = result.unwrap_or_default();
    match share::parse(&text) {
        Ok(blueprint) => {
            view.status = None;
            form::spawn(
                &mut commands,
                ui.get(),
                &library.0,
                form::Target::Add(blueprint),
            );
        }
        Err(e) => {
            view.status = Some(Status::error(match e {
                ShareError::NotABlueprint => t("port.blueprintLibrary.notABlueprint"),
                ShareError::Damaged => t("port.blueprintLibrary.damaged"),
                ShareError::UnknownBuilding(code) => {
                    tf("port.blueprintLibrary.unknownBuilding", &[("code", &code)])
                }
            }));
        }
    }
}

fn spawn_delete_dialog(commands: &mut Commands, palette: &Palette, id: u64, name: &str) {
    let parts = ui_kit::spawn_dialog(
        commands,
        palette,
        DialogSpec::new(t("port.blueprintLibrary.deleteTitle"))
            .text(tf("port.blueprintLibrary.deleteText", &[("name", name)]))
            .closable(false),
    );
    commands.entity(parts.root).insert(view::PanelPart);
    commands.spawn((
        DialogClose(parts.root),
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.cancel"),
            Some(KeyCode::Escape),
        ),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        LibraryButton::ConfirmDelete {
            id,
            dialog: parts.root,
        },
        ui_kit::dialog_button(ButtonStyle::Red, t("dialogs.buttons.delete"), None),
        ChildOf(parts.buttons),
    ));
}

#[cfg(test)]
mod tests {
    use bevy::{input_focus::InputFocus, state::app::StatesPlugin};
    use shapez_core::Rotation;
    use shapez_sim::hub_goals::Reward;

    use crate::persistence::settings::Settings;

    use super::*;

    fn blueprint(kinds: &[BuildingKind]) -> Blueprint {
        let placements = kinds
            .iter()
            .zip(0..)
            .map(|(&kind, i)| Placement::new(kind, TilePos::new(4 * i, 0), Rotation::R0))
            .collect();
        Blueprint::from_placements(placements).unwrap()
    }

    fn saved(kinds: &[BuildingKind]) -> SavedBlueprint {
        SavedBlueprint::of_blueprint(&blueprint(kinds), &SimWorld::new(0).registry).unwrap()
    }

    fn kinds(blueprint: Option<Blueprint>) -> Vec<BuildingKind> {
        blueprint
            .iter()
            .flat_map(Blueprint::placements)
            .map(|p| p.kind)
            .collect()
    }

    /// Enregistrer prend ce que le joueur voit en main, avant ce qu'il a copié plus tôt.
    #[test]
    fn saving_takes_what_the_player_holds() {
        let sim = SimWorld::new(0);
        let mut editor = Editor::default();
        let mut placement = PlacementState::default();
        let held = |editor: &Editor, placement: &PlacementState| {
            kinds(held_blueprint(editor, placement, &sim))
        };
        assert!(held(&editor, &placement).is_empty());

        editor.hold_blueprint(1, blueprint(&[BuildingKind::Cutter, BuildingKind::Trash]));
        editor.blueprint = None;
        assert_eq!(
            held(&editor, &placement),
            [BuildingKind::Cutter, BuildingKind::Trash]
        );
        placement.selected = Some(BuildingKind::Miner);
        assert_eq!(held(&editor, &placement), [BuildingKind::Miner]);
        editor.blueprint = Some(blueprint(&[BuildingKind::Rotater]));
        assert_eq!(held(&editor, &placement), [BuildingKind::Rotater]);
    }

    #[test]
    fn a_game_only_takes_what_it_has_unlocked() {
        let mut sim = SimWorld::new(0);
        let plan = saved(&[BuildingKind::Belt, BuildingKind::Cutter]);
        assert_eq!(locked(&plan, &sim), Some(Locked::Blueprints));
        sim.hub.grant_reward(Reward::Blueprints);
        assert_eq!(locked(&plan, &sim), Some(Locked::Building));
        sim.hub.grant_reward(Reward::CutterAndTrash);
        assert_eq!(locked(&plan, &sim), None);
    }

    #[test]
    fn a_tag_without_blueprint_leaves_the_filter() {
        let mut library = BlueprintLibrary::default();
        let tags = vec!["vert".into(), "compact".into()];
        let id = library
            .add("Plan".into(), tags, saved(&[BuildingKind::Belt]))
            .unwrap();
        let mut view = View::default();
        view.toggle_tag("vert");
        view.toggle_tag("compact");
        library
            .edit(id, "Plan".into(), vec!["compact".into()])
            .unwrap();
        view.drop_missing_tags(&library);
        assert_eq!(view.filter.tags, ["compact"]);
        view.toggle_tag("Compact");
        assert!(view.filter.tags.is_empty());
    }

    fn app(blueprint_library: bool) -> App {
        crate::i18n::tests::use_test_translations();
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            BlueprintLibraryPlugin,
        ))
        .init_asset::<Image>()
        .insert_resource(Saves(None))
        .insert_resource(Settings {
            blueprint_library,
            ..default()
        })
        .init_resource::<Editor>()
        .init_resource::<PlacementState>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .insert_resource(OpenPanel::Blueprints)
        .insert_state(AppState::MainMenu);
        app.update();
        app.update();
        app
    }

    fn windows(app: &mut App) -> usize {
        app.world_mut()
            .query::<&view::PanelPart>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn the_window_opens_in_the_main_menu_and_closes() {
        let mut app = app(true);
        assert_eq!(windows(&mut app), 1);
        *app.world_mut().resource_mut::<OpenPanel>() = OpenPanel::None;
        app.update();
        app.update();
        assert_eq!(windows(&mut app), 0);
    }

    #[test]
    fn the_window_stays_closed_when_the_setting_is_off() {
        let mut app = app(false);
        assert_eq!(windows(&mut app), 0);
        assert_eq!(*app.world().resource::<OpenPanel>(), OpenPanel::None);
    }
}
