//! Dialogues modaux (`dialogs.scss`) : carte avec titre, contenu et boutons, choix
//! dans une liste, confirmation, touches Entrée et Échap.

use bevy::{
    ecs::event::EntityEvent,
    input::InputSystems,
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};

use crate::hud::hud_scale::ScaledNode;

use super::{
    ButtonStyle, HoverFade, Palette, RADIUS, colors, font, key_badge, styled_button, text, upper,
};

/// Systèmes des dialogues, ajoutés par [`UiKitPlugin`](super::UiKitPlugin).
pub(super) fn build(app: &mut App) {
    app.add_systems(PreUpdate, dialog_keys.after(InputSystems))
        .add_systems(Update, (cleanup_overlay_dialogs, focus_on_open))
        .add_observer(on_activate);
}

/// Champ de saisie qui prend le focus clavier à l'image suivante : le clic qui a ouvert
/// le dialogue retire le focus en remontant jusqu'à la fenêtre.
#[derive(Component, Debug)]
pub struct FocusOnOpen;

fn focus_on_open(
    mut commands: Commands,
    fields: Query<Entity, With<FocusOnOpen>>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
) {
    for field in &fields {
        focus.set(field, bevy::input_focus::FocusCause::Auto);
        commands.entity(field).remove::<FocusOnOpen>();
    }
}

/// Racine d'un dialogue modal : voile plein écran et carte centrée. Tant qu'il en
/// existe un, la partie ne reçoit plus d'entrées ([`game_input_allowed`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct Modal {
    /// Échap ferme le dialogue (si aucun bouton ne porte [`DialogKey`] Échap).
    pub close_on_escape: bool,
    /// Ordre d'ouverture : les touches vont au dernier ouvert.
    order: u32,
}

impl Modal {
    /// Modal ouvert maintenant, au-dessus des autres, pour une fenêtre qui ne passe pas
    /// par [`spawn_dialog`] (fenêtre plein écran de fin de niveau…).
    pub fn new(close_on_escape: bool) -> Self {
        Self {
            close_on_escape,
            order: DIALOG_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

/// Le dialogue appartient à la partie : il disparaît quand on la quitte.
#[derive(Component, Debug)]
pub struct InGameDialog;

/// Contenu de la carte d'un dialogue, sous le titre : y ajouter textes et boutons.
#[derive(Component, Debug)]
pub struct DialogContent;

/// Rangée des boutons d'un dialogue, alignée à droite.
#[derive(Component, Debug)]
pub struct DialogButtons {
    pub dialog: Entity,
}

/// La touche active ce bouton du dialogue le plus récent (Échap pour « Annuler »,
/// Entrée pour « OK »).
#[derive(Component, Debug, Clone, Copy)]
pub struct DialogKey(pub KeyCode);

/// Croix ou bouton qui ferme le dialogue `0`.
#[derive(Component, Debug, Clone, Copy)]
pub struct DialogClose(pub Entity);

/// Envoyé sur l'entité du dialogue quand il est fermé sans choix (croix, Échap).
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct DialogDismissed {
    pub entity: Entity,
}

/// Envoyé sur l'entité d'un dialogue de choix quand une option est prise.
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct ChoiceMade {
    pub entity: Entity,
    pub index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
struct ChoiceOption {
    dialog: Entity,
    index: usize,
}

/// Description d'un dialogue (`Dialog` de `core/modal_dialog_elements.js`).
#[derive(Debug, Clone)]
pub struct DialogSpec {
    pub title: String,
    /// Paragraphes sous le titre (peut être vide).
    pub text: Vec<String>,
    /// Croix en haut à droite et Échap pour fermer.
    pub closable: bool,
    /// Largeur de la carte en pixels CSS (370 : mesurée sur les captures).
    pub width: f32,
}

impl DialogSpec {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: Vec::new(),
            closable: true,
            width: 370.0,
        }
    }

    pub fn text(mut self, paragraph: impl Into<String>) -> Self {
        self.text.push(paragraph.into());
        self
    }

    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
}

/// Entités d'un dialogue ouvert.
#[derive(Debug, Clone, Copy)]
pub struct DialogParts {
    /// Racine (voile) : la despawner ferme le dialogue.
    pub root: Entity,
    /// Zone de contenu, après les paragraphes.
    pub content: Entity,
    /// Rangée des boutons.
    pub buttons: Entity,
}

static DIALOG_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Ouvre un dialogue modal. Le thème vient de `palette`.
pub fn spawn_dialog(commands: &mut Commands, palette: &Palette, spec: DialogSpec) -> DialogParts {
    let modal = Modal::new(spec.closable);
    let order = modal.order;
    let root = commands
        .spawn((
            modal,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(palette.veil),
            GlobalZIndex(1000 + order as i32),
        ))
        .id();
    let width = spec.width;
    let card = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(move |n, s| {
                n.width = s.px(width);
                n.padding = UiRect::all(s.px(12.0));
                n.row_gap = s.px(8.0);
                n.border_radius = BorderRadius::all(s.px(RADIUS));
            }),
            BackgroundColor(palette.dialog_bg),
            Outline::new(px(1), px(0), palette.outline),
            BoxShadow::new(
                Color::srgba(0.0, 0.0, 0.0, 0.15),
                px(0),
                px(2),
                px(0),
                px(8),
            ),
            ChildOf(root),
        ))
        .id();
    spawn_title_row(commands, palette, &spec, root, card);
    for paragraph in &spec.text {
        commands.spawn((
            text(paragraph.clone(), font::PLAIN, palette.text),
            ChildOf(card),
        ));
    }
    let content = commands
        .spawn((
            DialogContent,
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ScaledNode::new(|n, s| n.row_gap = s.px(4.0)),
            ChildOf(card),
        ))
        .id();
    let buttons = commands
        .spawn((
            DialogButtons { dialog: root },
            Node {
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.column_gap = s.px(5.0);
                n.margin = UiRect::top(s.px(4.0));
            }),
            ChildOf(card),
        ))
        .id();
    DialogParts {
        root,
        content,
        buttons,
    }
}

/// Croix de fermeture : image chargée à l'ajout (pas d'`AssetServer` dans `Commands`).
#[derive(Component, Debug)]
#[component(on_add = close_icon_on_add)]
struct CloseIcon;

fn close_icon_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let image = world.resource::<AssetServer>().load("ui/icons/close.png");
    world
        .commands()
        .entity(ctx.entity)
        .insert((ImageNode::new(image), super::OledLighten));
}

/// Bouton de dialogue (`.styledButton` dans `.buttons`), avec la pastille de touche si
/// `key` est donnée (Échap → « ESC », Entrée → « ⏎ »).
pub fn dialog_button(
    style: ButtonStyle,
    label: impl Into<String>,
    key: Option<KeyCode>,
) -> impl Bundle {
    let badge = key.map(|k| match k {
        KeyCode::Escape => "ESC".to_string(),
        KeyCode::Enter => "⏎".to_string(),
        other => format!("{other:?}"),
    });
    (
        styled_button(style, label, font::BUTTON * 1.15),
        DialogKeyOpt(key),
        BadgeOpt(badge),
    )
}

#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = dialog_key_on_add)]
struct DialogKeyOpt(Option<KeyCode>);

fn dialog_key_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    if let Some(key) = world.get::<DialogKeyOpt>(ctx.entity).and_then(|k| k.0) {
        world.commands().entity(ctx.entity).insert(DialogKey(key));
    }
}

#[derive(Component, Debug, Clone)]
#[component(on_add = badge_on_add)]
struct BadgeOpt(Option<String>);

fn badge_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    if let Some(label) = world.get::<BadgeOpt>(ctx.entity).and_then(|b| b.0.clone()) {
        world
            .commands()
            .spawn((key_badge(label), ChildOf(ctx.entity)));
    }
}

/// Dialogue de choix en grille de deux colonnes (`EnumSetting.modify`, choix de la
/// langue) : l'option courante est en bleu. Le choix arrive en [`ChoiceMade`] sur
/// l'entité renvoyée ; le dialogue se ferme ensuite tout seul.
pub fn spawn_choice_dialog(
    commands: &mut Commands,
    palette: &Palette,
    title: impl Into<String>,
    options: Vec<String>,
    selected: Option<usize>,
) -> Entity {
    let parts = spawn_dialog(commands, palette, DialogSpec::new(title));
    let grid = commands
        .spawn((
            // Une longue liste (langues) défile au lieu de sortir de l'écran.
            bevy::ui_widgets::ScrollArea,
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                max_height: vh(70),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.row_gap = s.px(5.0);
                n.column_gap = s.px(5.0);
            }),
            ChildOf(parts.content),
        ))
        .id();
    for (index, label) in options.into_iter().enumerate() {
        let active = selected == Some(index);
        let (bg, fg) = if active {
            (colors::BLUE, Color::WHITE)
        } else {
            (palette.choice_bg, palette.text)
        };
        commands.spawn((
            ChoiceOption {
                dialog: parts.root,
                index,
            },
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade::default(),
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.padding = UiRect::axes(s.px(9.0), s.px(9.0));
                n.border_radius = BorderRadius::all(s.px(RADIUS * 0.6));
            }),
            BackgroundColor(bg),
            children![text(label, font::TEXT * 0.85, fg)],
            ChildOf(grid),
        ));
    }
    parts.root
}

/// Dialogue « Oui / Non » courant (`showWarning`, confirmation de suppression) :
/// renvoie le dialogue ; `Activate` sur les boutons marqués `marker_*` à traiter par
/// l'appelant, qui ferme ensuite le dialogue (`commands.entity(root).despawn()`).
pub fn spawn_confirm_dialog(
    commands: &mut Commands,
    palette: &Palette,
    spec: DialogSpec,
    cancel: (impl Bundle, String),
    confirm: (impl Bundle, String, ButtonStyle),
) -> DialogParts {
    let parts = spawn_dialog(commands, palette, spec.closable(false));
    commands.spawn((
        cancel.0,
        DialogClose(parts.root),
        dialog_button(ButtonStyle::Green, cancel.1, Some(KeyCode::Escape)),
        ChildOf(parts.buttons),
    ));
    commands.spawn((
        confirm.0,
        dialog_button(confirm.2, confirm.1, Some(KeyCode::Enter)),
        ChildOf(parts.buttons),
    ));
    parts
}

fn on_activate(
    activate: On<Activate>,
    closers: Query<&DialogClose>,
    options: Query<&ChoiceOption>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: Commands,
) {
    let target = activate.event_target();
    if let Ok(&DialogClose(dialog)) = closers.get(target) {
        commands.trigger(DialogDismissed { entity: dialog });
        commands.entity(dialog).try_despawn();
    } else if let Ok(&ChoiceOption { dialog, index }) = options.get(target) {
        commands.trigger(ChoiceMade {
            entity: dialog,
            index,
        });
        commands.entity(dialog).try_despawn();
    } else {
        return;
    }
    // Le clic qui ferme le dialogue s'arrête là : sans le dialogue, la partie le
    // verrait encore dans la même image (pose, glisser de la caméra, clic d'édition).
    mouse.clear_just_pressed(MouseButton::Left);
}

/// Échap et Entrée vont au dialogue le plus récent, puis sont retirées de l'entrée
/// pour que le reste du jeu (menu pause, retour d'écran) ne les voie pas.
fn dialog_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    modals: Query<(Entity, &Modal)>,
    keyed: Query<(Entity, &DialogKey)>,
    parents: Query<&ChildOf>,
    mut commands: Commands,
) {
    let Some((top, modal)) = modals.iter().max_by_key(|(_, m)| m.order) else {
        return;
    };
    for key in [KeyCode::Escape, KeyCode::Enter, KeyCode::NumpadEnter] {
        if !keys.just_pressed(key) {
            continue;
        }
        let wanted = if key == KeyCode::NumpadEnter {
            KeyCode::Enter
        } else {
            key
        };
        let button = keyed
            .iter()
            .find(|(e, k)| k.0 == wanted && parents.iter_ancestors(*e).any(|a| a == top));
        if let Some((button, _)) = button {
            commands.trigger(Activate { entity: button });
        } else if key == KeyCode::Escape && modal.close_on_escape {
            commands.trigger(DialogDismissed { entity: top });
            commands.entity(top).try_despawn();
        }
        keys.clear_just_pressed(key);
    }
}

/// Les dialogues de la partie se ferment avec elle.
fn cleanup_overlay_dialogs(
    state: Res<State<crate::AppState>>,
    dialogs: Query<Entity, With<InGameDialog>>,
    mut commands: Commands,
) {
    if *state.get() != crate::AppState::InGame {
        for dialog in &dialogs {
            commands.entity(dialog).try_despawn();
        }
    }
}

/// Titre en capitales et, si le dialogue se ferme, la croix.
fn spawn_title_row(
    commands: &mut Commands,
    palette: &Palette,
    spec: &DialogSpec,
    root: Entity,
    card: Entity,
) {
    // Titre et croix.
    let title_row = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ScaledNode::new(|n, s| n.column_gap = s.px(10.0)),
            ChildOf(card),
        ))
        .id();
    commands.spawn((
        text(upper(&spec.title), font::HEADING, palette.heading),
        Node {
            flex_shrink: 1.0,
            ..default()
        },
        ChildOf(title_row),
    ));
    if spec.closable {
        commands.spawn((
            DialogClose(root),
            ChildOf(title_row),
            CloseIcon,
            Button,
            ActivateOnPress,
            Hovered::default(),
            HoverFade {
                rest: 1.0,
                hover: 0.7,
            },
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ScaledNode::new(|n, s| {
                n.width = s.px(18.0);
                n.height = s.px(18.0);
            }),
        ));
    }
}
