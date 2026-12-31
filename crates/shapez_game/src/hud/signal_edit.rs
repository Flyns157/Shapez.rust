//! Dialogue « Définir l'objet » des émetteurs constants (port de
//! `hud/parts/constant_signal_edit.js`, mis en forme comme `DialogWithForm`).
//!
//! Il s'ouvre dès qu'on pose un émetteur (`entityManuallyPlaced`) : ANNULER (Échap)
//! retire alors l'émetteur, qu'on ne peut pas laisser sans valeur. Il s'ouvre aussi
//! quand on clique sur un émetteur de la couche câbles ; ANNULER n'y change rien. Le mode
//! créatif s'en sert aussi pour choisir de quoi remplir un stockage vide.
//!
//! Contenu, dans l'ordre du JS : « Choisissez un objet prédéfini : », la grille des
//! objets (0, 1, les huit couleurs, la forme des plans, la forme du niveau et les formes
//! épinglées) qu'un clic choisit aussitôt, puis le champ du raccourci (`1`, `false`,
//! `red`, `CuCuCuCu`…), rouge tant que le code est invalide, validé par OK (Entrée).
//!
//! Avec le réglage `recentCodes`, repris du mod « Recent Codes », les dernières formes
//! choisies sont proposées aussi : en tête de la grille ou dans une grille à part. Le mod
//! retient aussi les objets prédéfinis ; ici, ceux qui sont toujours là ne le sont pas.

use bevy::{
    input_focus::tab_navigation::TabIndex,
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, FontSize, TextCursorStyle, TextEdit},
    ui_widgets::{Activate, ActivateOnPress, Button, TextInput},
};
use shapez_core::{Color as ShapeColor, Item, ShapeDef, TilePos};
use shapez_save::recent_codes::{FILE_NAME, RecentCodes};
use shapez_sim::{
    building::{BuildingKind, Layer},
    editing::blueprint_shape,
    placement::SimCommand,
    wires::{parse_signal, signal_code},
};

use crate::{
    AppState,
    hud::hud_scale::{ScaledFont, ScaledNode},
    i18n::{t, t_raw},
    input::editing_ui::Editor,
    input::placement_ui::{PlacementSet, PlacementState},
    persistence::{
        saves::Saves,
        settings::{RecentCodesPosition, Settings},
    },
    render::shape_textures::ShapeTextures,
    screens::about::{SpanKind, rich_spans},
    sim::Sim,
    ui_kit::{
        self, ButtonStyle, DialogClose, DialogDismissed, DialogSpec, FocusOnOpen, HoverFade,
        InGameDialog, RADIUS, UiPalette, colors, font,
    },
};

/// Fond du champ quand le code est invalide (`input.errored`).
const ERRORED_BG: Color = Color::srgb_u8(250, 206, 206);

/// Bâtiment à régler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    tile: TilePos,
    /// Stockage vide à remplir (mode créatif), au lieu d'un émetteur.
    storage: bool,
    /// Émetteur tout juste posé : ANNULER le retire (`deleteOnCancel`).
    delete_on_cancel: bool,
}

/// Demande d'ouverture du dialogue, traitée à l'image suivante.
#[derive(Resource, Debug, Default)]
pub struct SignalEdit {
    request: Option<Target>,
}

impl SignalEdit {
    /// Ouvre le dialogue pour l'émetteur posé en `tile`.
    pub fn open(&mut self, tile: TilePos, delete_on_cancel: bool) {
        // Le clic qui pose l'émetteur peut aussi passer pour un clic d'édition : la
        // pose garde la main, sinon ANNULER laisserait un émetteur sans valeur.
        let delete_on_cancel = delete_on_cancel
            || self
                .request
                .is_some_and(|r| r.tile == tile && r.delete_on_cancel);
        self.request = Some(Target {
            tile,
            storage: false,
            delete_on_cancel,
        });
    }

    /// Ouvre le dialogue pour choisir de quoi remplir le stockage posé en `tile`.
    pub fn open_storage(&mut self, tile: TilePos) {
        self.request = Some(Target {
            tile,
            storage: true,
            delete_on_cancel: false,
        });
    }
}

/// Racine du dialogue ouvert.
#[derive(Component, Debug, Clone, Copy)]
struct SignalDialog {
    target: Target,
    input: Entity,
}

/// Objet prédéfini cliquable (`FormElementItemChooser`).
#[derive(Component, Debug, Clone, Copy)]
struct Choice {
    dialog: Entity,
    item: Item,
}

/// Bouton OK.
#[derive(Component, Debug, Clone, Copy)]
struct OkButton {
    dialog: Entity,
}

/// Dernières formes choisies, chargées au lancement.
#[derive(Resource, Debug, Default)]
struct Recent(RecentCodes);

fn load_recent(mut recent: ResMut<Recent>, saves: Res<Saves>) {
    if let Some(dir) = &saves.0 {
        let (codes, problem) = RecentCodes::load(&dir.root().join(FILE_NAME));
        if let Some(problem) = problem {
            warn!("formes récentes illisibles : {problem}");
        }
        recent.0 = codes;
    }
}

#[derive(Debug, Default)]
pub struct SignalEditPlugin;

impl Plugin for SignalEditPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SignalEdit>()
            .init_resource::<Recent>()
            .add_systems(Startup, load_recent)
            .add_systems(OnExit(AppState::InGame), |mut edit: ResMut<SignalEdit>| {
                edit.request = None;
            })
            .add_systems(
                Update,
                (
                    open_on_placement.after(PlacementSet),
                    spawn_requested,
                    close_if_gone,
                    show_validity,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            )
            .add_observer(on_activate);
    }
}

/// Un émetteur posé à la main ouvre le dialogue (`entityManuallyPlaced`). Le bâtiment
/// en main est déjà reposé à ce moment (l'émetteur ne reste pas en placement), d'où la
/// liste tenue par le placement plutôt que la sélection.
fn open_on_placement(mut placement: ResMut<PlacementState>, mut edit: ResMut<SignalEdit>) {
    for building in std::mem::take(&mut placement.manually_placed) {
        if building.kind == BuildingKind::ConstantSignal {
            edit.open(building.origin, true);
        }
    }
}

/// L'émetteur à `tile`, s'il est toujours là.
fn emitter_config(sim: &Sim, tile: TilePos) -> Option<Option<Item>> {
    sim.buildings
        .building_at_layer(tile, Layer::Wires)
        .filter(|(_, b)| b.kind == BuildingKind::ConstantSignal)
        .map(|(_, b)| b.config)
}

/// Valeur actuelle du bâtiment à régler, s'il est toujours là.
fn target_config(sim: &Sim, target: Target) -> Option<Option<Item>> {
    if !target.storage {
        return emitter_config(sim, target.tile);
    }
    sim.buildings
        .building_at(target.tile)
        .filter(|(_, b)| b.kind == BuildingKind::Storage)
        .map(|_| None)
}

/// Un booléen n'est qu'un signal : il ne remplit pas un stockage.
fn is_allowed(item: Item, target: Target) -> bool {
    !target.storage || !matches!(item, Item::Bool(_))
}

/// Objets prédéfinis, dans l'ordre du JS : faux, vrai, les couleurs, la forme des plans,
/// la forme du niveau et les formes épinglées.
fn choices(sim: &mut Sim) -> Vec<Item> {
    let mut items = vec![Item::Bool(false), Item::Bool(true)];
    items.extend(ShapeColor::ALL.map(Item::Color));
    items.push(Item::Shape(sim.registry.intern(blueprint_shape())));
    items.push(Item::Shape(sim.hub.goal().shape));
    items.extend(sim.marks.pinned.iter().map(|&id| Item::Shape(id)));
    let mut seen = Vec::new();
    items.retain(|item| {
        let fresh = !seen.contains(item);
        seen.push(*item);
        fresh
    });
    items
}

/// Grilles du dialogue : les objets prédéfinis, et les formes récentes si elles sont à
/// part (sinon vide).
#[derive(Debug, PartialEq, Eq)]
struct Grids {
    predefined: Vec<Item>,
    recent: Vec<Item>,
}

/// Objets à proposer pour `target`, selon les réglages des formes récentes. Une forme
/// récente qui figure déjà parmi les objets prédéfinis (niveau en cours, formes épinglées)
/// n'est pas répétée.
fn grids(sim: &mut Sim, target: Target, recent: &RecentCodes, settings: &Settings) -> Grids {
    let mut predefined = choices(sim);
    let mut recent: Vec<Item> = if settings.recent_codes {
        recent
            .codes()
            .iter()
            .filter_map(|code| parse_signal(code, &mut sim.registry))
            .filter(|item| !predefined.contains(item))
            .take(settings.recent_codes_limit as usize)
            .collect()
    } else {
        Vec::new()
    };
    predefined.retain(|&item| is_allowed(item, target));
    if settings.recent_codes_position == RecentCodesPosition::GridStart {
        recent.append(&mut predefined);
        std::mem::swap(&mut recent, &mut predefined);
    }
    Grids { predefined, recent }
}

/// Faut-il retenir ce choix ? Les booléens, les couleurs et la forme des plans sont
/// toujours proposés : les retenir ne servirait à rien.
fn is_worth_remembering(item: Item, sim: &Sim) -> bool {
    match item {
        Item::Bool(_) | Item::Color(_) => false,
        Item::Shape(id) => *sim.registry.get(id) != blueprint_shape(),
    }
}

/// `parseSignalCode` sans enregistrer la forme : le code donne-t-il une valeur ?
fn is_valid_code(code: &str) -> bool {
    let code = code.trim();
    let lower = code.to_lowercase();
    ShapeColor::from_js_name(&lower).is_some()
        || matches!(lower.as_str(), "0" | "1" | "true" | "false")
        || ShapeDef::from_short_key(code).is_ok()
}

fn spawn_requested(
    mut commands: Commands,
    mut edit: ResMut<SignalEdit>,
    mut sim: ResMut<Sim>,
    ui: UiPalette,
    assets: Res<AssetServer>,
    mut textures: ResMut<ShapeTextures>,
    mut images: ResMut<Assets<Image>>,
    open: Query<(), With<SignalDialog>>,
    recent: Res<Recent>,
    settings: Res<Settings>,
) {
    let Some(target) = edit.request.take() else {
        return;
    };
    // Un seul dialogue à la fois, et seulement pour un bâtiment qui existe.
    if !open.is_empty() {
        return;
    }
    let Some(current) = target_config(&sim, target) else {
        return;
    };
    let palette = ui.get();
    let grids = grids(&mut sim, target, &recent.0, &settings);
    let code = current.map_or_else(String::new, |v| signal_code(v, &sim.registry));

    let parts = ui_kit::spawn_dialog(
        &mut commands,
        palette,
        DialogSpec::new(t("dialogs.editConstantProducer.title"))
            .text(t("dialogs.editSignal.descItems"))
            .closable(false),
    );
    commands.entity(parts.root).insert(InGameDialog);
    spawn_item_grid(
        &mut commands,
        &assets,
        &mut textures,
        &mut images,
        &sim,
        grids.predefined,
        &parts,
    );
    if !grids.recent.is_empty() {
        commands.spawn((
            ui_kit::text(t("port.signalEdit.recent"), font::PLAIN, palette.text),
            ChildOf(parts.content),
        ));
        spawn_item_grid(
            &mut commands,
            &assets,
            &mut textures,
            &mut images,
            &sim,
            grids.recent,
            &parts,
        );
    }
    spawn_short_key_label(&mut commands, palette, parts.content);
    let input = spawn_code_input(&mut commands, palette, &code, parts.content);

    commands
        .entity(parts.root)
        .insert(SignalDialog { target, input });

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
        OkButton { dialog: parts.root },
        ui_kit::dialog_button(
            ButtonStyle::Green,
            t("dialogs.buttons.ok"),
            Some(KeyCode::Enter),
        ),
        ChildOf(parts.buttons),
    ));

    // ANNULER (ou Échap) retire l'émetteur tout juste posé.
    commands.entity(parts.root).observe(
        move |dismissed: On<DialogDismissed>,
              sim: Option<ResMut<Sim>>,
              mut editor: ResMut<Editor>| {
            let _ = dismissed;
            if !target.delete_on_cancel {
                return;
            }
            let Some(mut sim) = sim else { return };
            if emitter_config(&sim, target.tile).is_some() {
                // La pose et son abandon ne laissent rien à annuler.
                let tx = sim.apply_all([SimCommand::Remove {
                    tile: target.tile,
                    layer: Layer::Wires,
                }]);
                editor.amend(tx);
            }
        },
    );
}

/// L'émetteur a disparu entre-temps (annulation d'une action, suppression…) : le JS
/// ignore alors la réponse ; ici, le dialogue se ferme.
fn close_if_gone(mut commands: Commands, sim: Res<Sim>, dialogs: Query<(Entity, &SignalDialog)>) {
    for (entity, dialog) in &dialogs {
        if target_config(&sim, dialog.target).is_none() {
            commands.entity(entity).try_despawn();
        }
    }
}

/// Fond rouge tant que le code tapé est invalide (`updateErrorState`).
fn show_validity(
    ui: UiPalette,
    dialogs: Query<&SignalDialog>,
    mut inputs: Query<(&EditableText, &mut BackgroundColor)>,
) {
    for dialog in &dialogs {
        let Ok((editable, mut background)) = inputs.get_mut(dialog.input) else {
            continue;
        };
        let wanted = if is_valid_code(&editable.value().to_string()) {
            ui.get().choice_bg
        } else {
            ERRORED_BG
        };
        if background.0 != wanted {
            background.0 = wanted;
        }
    }
}

/// Règle l'émetteur, ou remplit le stockage. Le premier réglage fait partie de la pose : Ctrl+Z retire alors
/// l'émetteur d'un coup.
fn configure(sim: &mut Sim, editor: &mut Editor, target: Target, value: Item) {
    if target.storage {
        editor.record(sim.apply_all([SimCommand::FillStorage {
            tile: target.tile,
            item: Some(value),
        }]));
        return;
    }
    let tx = sim.apply_all([SimCommand::Configure {
        tile: target.tile,
        layer: Layer::Wires,
        config: Some(value),
    }]);
    if target.delete_on_cancel {
        editor.amend(tx);
    } else {
        editor.record(tx);
    }
}

/// Un objet prédéfini choisit aussitôt (`valueChosen`) ; OK prend le code tapé s'il
/// est valide, sinon le dialogue reste ouvert (`hasAnyInvalid`).
fn on_activate(
    activate: On<Activate>,
    choices: Query<&Choice>,
    oks: Query<&OkButton>,
    dialogs: Query<&SignalDialog>,
    inputs: Query<&EditableText>,
    sim: Option<ResMut<Sim>>,
    mut editor: ResMut<Editor>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut recent: ResMut<Recent>,
    settings: Res<Settings>,
    mut commands: Commands,
) {
    let entity = activate.event_target();
    let Some(mut sim) = sim else { return };
    let (dialog, item) = if let Ok(choice) = choices.get(entity) {
        (choice.dialog, Some(choice.item))
    } else if let Ok(ok) = oks.get(entity) {
        let code = dialogs
            .get(ok.dialog)
            .ok()
            .and_then(|d| inputs.get(d.input).ok())
            .map(|e| e.value().to_string());
        (
            ok.dialog,
            code.and_then(|c| parse_signal(&c, &mut sim.registry)),
        )
    } else {
        return;
    };
    let Ok(state) = dialogs.get(dialog) else {
        return;
    };
    let Some(item) = item.filter(|&item| is_allowed(item, state.target)) else {
        return;
    };
    if target_config(&sim, state.target).is_some() {
        configure(&mut sim, &mut editor, state.target, item);
        if settings.recent_codes
            && is_worth_remembering(item, &sim)
            && let Err(e) = recent.0.record(signal_code(item, &sim.registry))
        {
            warn!("formes récentes non enregistrées : {e}");
        }
    }
    commands.entity(dialog).try_despawn();
    // Le clic ne passe pas à la carte une fois le dialogue fermé.
    mouse.clear_just_pressed(MouseButton::Left);
}

/// Grille d'objets à choisir : 10 colonnes, icônes de 25 px (`.ingameItemChooser`).
fn spawn_item_grid(
    commands: &mut Commands,
    assets: &AssetServer,
    textures: &mut ShapeTextures,
    images: &mut Assets<Image>,
    sim: &Sim,
    items: Vec<Item>,
    parts: &ui_kit::DialogParts,
) {
    let grid = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(10, 1.0),
                align_items: AlignItems::Center,
                justify_items: JustifyItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(3.0);
                n.row_gap = s.px(5.0);
                n.margin = UiRect::vertical(s.px(6.0));
            }),
            ChildOf(parts.content),
        ))
        .id();
    for item in items {
        let image = match item {
            Item::Bool(b) => assets.load(if b {
                "sprites/wires/boolean_true.png"
            } else {
                "sprites/wires/boolean_false.png"
            }),
            Item::Color(c) => assets.load(format!("sprites/colors/{}.png", c.js_name())),
            Item::Shape(id) => textures.get_or_render(*sim.registry.get(id), images),
        };
        commands.spawn((
            Choice {
                dialog: parts.root,
                item,
            },
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade::default(),
            ImageNode::new(image),
            Node::default(),
            ScaledNode::new(|n, s| {
                n.width = s.px(25.0);
                n.height = s.px(25.0);
            }),
            ChildOf(grid),
        ));
    }
}

/// Texte « …ou entrez le raccourci d'une forme », avec son lien.
fn spawn_short_key_label(commands: &mut Commands, palette: &ui_kit::Palette, content: Entity) {
    // « …ou entrez le <strong>raccourci</strong> d'une forme (… <link>ici</link>) ».
    let label = t_raw("dialogs.editSignal.descShortKey")
        .replace("<link>", "<a>")
        .replace("</link>", "</a>");
    commands
        .spawn((
            ui_kit::text("", font::PLAIN, palette.text),
            Node {
                margin: UiRect::top(px(2)),
                ..default()
            },
            ChildOf(content),
        ))
        .with_children(|text| {
            for (piece, kind) in rich_spans(&label) {
                let (color, weight) = match kind {
                    SpanKind::Plain => (palette.text, FontWeight::NORMAL),
                    SpanKind::Strong => (palette.text, FontWeight::BOLD),
                    SpanKind::Link(_) => (colors::BLUE, FontWeight::NORMAL),
                };
                text.spawn((
                    TextSpan::new(piece),
                    TextFont {
                        font_size: FontSize::Px(font::PLAIN),
                        weight,
                        ..default()
                    },
                    ScaledFont(font::PLAIN),
                    TextColor(color),
                ));
            }
        });
}

/// Champ du raccourci, texte sélectionné à l'ouverture.
fn spawn_code_input(
    commands: &mut Commands,
    palette: &ui_kit::Palette,
    code: &str,
    content: Entity,
) -> Entity {
    // Champ du raccourci, texte sélectionné à l'ouverture (`focus()` puis `select()`).
    let mut editable = EditableText::new(code);
    editable.max_characters = Some(64);
    editable.queue_edit(TextEdit::SelectAll);
    commands
        .spawn((
            TextInput,
            editable,
            TextLayout::no_wrap(),
            TextFont {
                font_size: FontSize::Px(font::TEXT),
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
                n.padding = UiRect::axes(s.px(10.0), s.px(10.0));
                n.margin = UiRect::vertical(s.px(6.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(if is_valid_code(code) {
                palette.choice_bg
            } else {
                ERRORED_BG
            }),
            TabIndex(0),
            FocusOnOpen,
            ChildOf(content),
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use shapez_core::Rotation;
    use shapez_sim::{SimWorld, placement::Placement};

    use super::*;

    const EMITTER: Target = Target {
        tile: TilePos::new(0, 8),
        storage: false,
        delete_on_cancel: false,
    };

    fn recent(codes: &[&str]) -> RecentCodes {
        let mut recent = RecentCodes::default();
        for code in codes.iter().rev() {
            recent.record((*code).into()).unwrap();
        }
        recent
    }

    fn codes(items: &[Item], sim: &Sim) -> Vec<String> {
        items
            .iter()
            .map(|&item| signal_code(item, &sim.registry))
            .collect()
    }

    /// En tête de la grille : les formes récentes d'abord, sans doublon ni code illisible,
    /// puis les objets prédéfinis dans leur ordre habituel.
    #[test]
    fn recent_shapes_come_first_in_the_grid() {
        let mut sim = Sim(SimWorld::new_game(1));
        let level = Item::Shape(sim.hub.goal().shape);
        let level = signal_code(level, &sim.registry);
        let recent = recent(&[
            "SrSrSrSr",
            "illisible",
            "red",
            &level,
            "RgRgRgRg",
            "WbWbWbWb",
        ]);
        let mut settings = Settings::default();
        let before = grids(&mut sim, EMITTER, &recent, &settings);
        assert_eq!(before.predefined, choices(&mut sim));

        settings.recent_codes = true;
        settings.recent_codes_limit = 2;
        let after = grids(&mut sim, EMITTER, &recent, &settings);
        assert!(after.recent.is_empty());
        assert_eq!(
            codes(&after.predefined[..2], &sim),
            ["SrSrSrSr", "RgRgRgRg"]
        );
        assert_eq!(after.predefined[2..], before.predefined);
    }

    /// À part : la grille habituelle ne change pas, pour un stockage non plus.
    #[test]
    fn separate_recent_shapes_leave_the_grid_alone() {
        let mut sim = Sim(SimWorld::new_game(1));
        let settings = Settings {
            recent_codes: true,
            recent_codes_position: RecentCodesPosition::Separate,
            ..default()
        };
        let recent = recent(&["1", "SrSrSrSr"]);
        let emitter = grids(&mut sim, EMITTER, &recent, &settings);
        assert_eq!(emitter.predefined, choices(&mut sim));
        assert_eq!(codes(&emitter.recent, &sim), ["SrSrSrSr"]);
        let target = Target {
            storage: true,
            ..EMITTER
        };
        let storage = grids(&mut sim, target, &recent, &settings);
        assert_eq!(storage.predefined, emitter.predefined[2..]);
        assert_eq!(storage.recent, emitter.recent);
    }

    /// Choisit une couleur dans la grille, puis tape des codes.
    fn choose_values(recent_codes: bool) -> Vec<String> {
        let mut app = App::new();
        let mut sim = Sim(SimWorld::new_game(1));
        let _ = sim.apply_all([SimCommand::Place(Placement::new(
            BuildingKind::ConstantSignal,
            EMITTER.tile,
            Rotation::R0,
        ))]);
        assert!(emitter_config(&sim, EMITTER.tile).is_some());
        app.insert_resource(sim)
            .insert_resource(Settings {
                recent_codes,
                ..default()
            })
            .init_resource::<Recent>()
            .init_resource::<Editor>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_observer(on_activate);
        let world = app.world_mut();
        let blueprint = blueprint_shape().short_key();
        for typed in [None, Some("SrSrSrSr"), Some(&*blueprint), Some(" TRUE ")] {
            let input = world
                .spawn(EditableText::new(typed.unwrap_or_default()))
                .id();
            let dialog = world
                .spawn(SignalDialog {
                    target: EMITTER,
                    input,
                })
                .id();
            let button = if typed.is_some() {
                world.spawn(OkButton { dialog }).id()
            } else {
                let item = Item::Color(ShapeColor::Red);
                world.spawn(Choice { dialog, item }).id()
            };
            world.trigger(Activate { entity: button });
            world.flush();
            assert!(world.get_entity(dialog).is_err());
        }
        assert_eq!(
            emitter_config(world.resource::<Sim>(), EMITTER.tile),
            Some(Some(Item::Bool(true)))
        );
        world.resource::<Recent>().0.codes().to_vec()
    }

    /// Ni les booléens, ni les couleurs, ni la forme des plans : ils sont toujours proposés.
    #[test]
    fn only_shapes_worth_remembering_are_kept_and_only_when_enabled() {
        assert_eq!(choose_values(true), ["SrSrSrSr"]);
        assert!(choose_values(false).is_empty());
    }

    #[test]
    fn codes_like_parse_signal_code() {
        for code in [
            "0",
            "1",
            "true",
            "FALSE",
            " red ",
            "uncolored",
            "CuCuCuCu",
            "Sr------:Cg------",
        ] {
            assert!(is_valid_code(code), "{code}");
        }
        for code in ["", "2", "rouge", "Cu", "XuXuXuXu"] {
            assert!(!is_valid_code(code), "{code}");
        }
    }
}
