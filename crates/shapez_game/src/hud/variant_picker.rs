//! Liste des variantes du bâtiment en main (port de `rerenderVariants` dans
//! `hud/parts/building_placer.js`, style `#ingame_HUD_PlacerVariants` de
//! `ingame_hud/building_placer.scss`).
//!
//! Sous le panneau d'information ([`crate::hud::building_info`]) : « Appuyez sur T pour
//! alterner entre les variantes. », puis une vignette par variante débloquée, à la taille
//! de son bâtiment. Celle en main est bleue ; un clic en choisit une autre. Rien ne
//! s'affiche pour un bâtiment qui n'a qu'une variante.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, ActivateOnPress, Button},
};
use shapez_sim::{
    building::{BuildingKind, Variant, dimensions},
    unlocks::available_variants,
};

use crate::{
    AppState,
    hud::building_info::{BuildingInfoPanel, key_badge},
    hud::click_through::ClickThrough,
    hud::hud_scale::{HudScale, ScaledNode},
    hud::hud_ui::HUD_TEXT,
    i18n::t_raw,
    input::keybindings::{self, Action},
    input::placement_ui::{PlacementSet, PlacementState},
    persistence::settings::Settings,
    render::buildings_view::sprite_path,
    sim::Sim,
    ui_kit::{RADIUS, UiPalette, colors, font, text, upper},
};

/// Côté d'une tuile dans une vignette (`$iconSize`).
const ICON_TILE: f32 = 25.0;
/// Haut de la liste, sous le panneau d'information normal ou compact.
const TOP: f32 = 200.0;
const TOP_COMPACT: f32 = 150.0;
/// Écart entre les éléments, et avec un panneau d'information plus haut que prévu.
const GAP: f32 = 5.0;

/// Ce que montre la liste ; elle est reconstruite quand ce contenu change, mais pas quand
/// une autre variante est choisie : la vignette sous la souris doit rester en place.
#[derive(Debug, Clone, PartialEq)]
struct PickerContent {
    kind: BuildingKind,
    variants: Vec<Variant>,
    /// Phrase traduite, avec `<key>` à la place de la touche.
    explanation: String,
    key: String,
}

impl PickerContent {
    /// Contenu pour le bâtiment en main, `None` s'il n'y a pas de choix à faire.
    fn new(selected: Option<BuildingKind>, sim: &Sim) -> Option<Self> {
        let kind = selected?;
        let variants = available_variants(kind, sim);
        (variants.len() > 1).then(|| Self {
            kind,
            variants,
            explanation: t_raw("ingame.buildingPlacement.cycleBuildingVariants"),
            key: keybindings::label(Action::CycleBuildingVariants),
        })
    }
}

/// Racine de la liste.
#[derive(Component, Debug)]
pub(super) struct VariantPicker;

/// Texte de l'explication, dont la couleur suit le thème.
#[derive(Component, Debug)]
struct Explanation;

/// Vignette d'une variante.
#[derive(Component, Debug)]
struct VariantSlot(Variant);

#[derive(Debug, Default)]
pub struct VariantPickerPlugin;

impl Plugin for VariantPickerPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_activate).add_systems(
            Update,
            (update_picker, place_below_info, paint_slots, paint_text)
                .chain()
                .after(PlacementSet)
                .run_if(in_state(AppState::InGame)),
        );
    }
}

fn update_picker(
    mut commands: Commands,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    assets: Res<AssetServer>,
    pickers: Query<Entity, With<VariantPicker>>,
    mut shown: Local<Option<PickerContent>>,
) {
    let wanted = PickerContent::new(state.selected, &sim);
    // La liste a pu disparaître avec la partie : on la reconstruit alors.
    if *shown == wanted && pickers.iter().len() == usize::from(wanted.is_some()) {
        return;
    }
    for entity in &pickers {
        commands.entity(entity).despawn();
    }
    if let Some(content) = &wanted {
        spawn_picker(&mut commands, &assets, content);
    }
    *shown = wanted;
}

fn spawn_picker(commands: &mut Commands, assets: &AssetServer, content: &PickerContent) {
    commands
        .spawn((
            VariantPicker,
            DespawnOnExit(AppState::InGame),
            ClickThrough,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            // `place_below_info` pose `top`.
            ScaledNode::new(|n, s| {
                n.right = s.px(10.0);
                n.row_gap = s.px(GAP);
            }),
        ))
        .with_children(|root| {
            root.spawn(Node {
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|line| {
                let (before, after) = content
                    .explanation
                    .split_once("<key>")
                    .unwrap_or((&content.explanation, ""));
                spawn_words(line, before, 0.0);
                line.spawn(key_badge(content.key.clone()));
                // Même écart qu'avant la touche (marge de `key_badge`).
                spawn_words(line, after, 5.0);
            });
            root.spawn((
                Node::default(),
                ScaledNode::new(|n, s| n.column_gap = s.px(GAP)),
            ))
            .with_children(|row| {
                for &variant in &content.variants {
                    spawn_slot(row, assets, content.kind, variant);
                }
            });
        });
}

/// Morceau de l'explication, en capitales et en gras, s'il n'est pas vide ; `margin` à
/// sa gauche.
fn spawn_words(line: &mut ChildSpawnerCommands, words: &str, margin: f32) {
    let words = words.trim();
    if !words.is_empty() {
        line.spawn((
            Explanation,
            text(upper(words), font::SMALL, HUD_TEXT),
            TextLayout::no_wrap(),
            ScaledNode::new(move |n, s| n.margin = UiRect::left(s.px(margin))),
        ))
        .entry::<TextFont>()
        .and_modify(|mut font| font.weight = FontWeight::BOLD);
    }
}

fn spawn_slot(
    row: &mut ChildSpawnerCommands,
    assets: &AssetServer,
    kind: BuildingKind,
    variant: Variant,
) {
    let (width, height) = dimensions(kind, variant);
    row.spawn((
        VariantSlot(variant),
        Button,
        ActivateOnPress,
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::all(s.px(3.0));
            n.border_radius = BorderRadius::all(s.px(RADIUS));
        }),
        BackgroundColor(Color::NONE),
    ))
    .with_child((
        ImageNode::new(assets.load(sprite_path(kind, variant, 0))),
        Node::default(),
        ScaledNode::new(move |n, s| {
            n.width = s.px(width as f32 * ICON_TILE);
            n.height = s.px(height as f32 * ICON_TILE);
        }),
    ));
}

/// Place la liste à la hauteur du JS, ou plus bas si une longue description fait
/// descendre le panneau d'information jusque-là.
fn place_below_info(
    settings: Res<Settings>,
    scale: Res<HudScale>,
    panels: Query<(&ComputedNode, &UiGlobalTransform), With<BuildingInfoPanel>>,
    mut pickers: Query<&mut Node, With<VariantPicker>>,
) {
    let default_top = if settings.compact_building_info {
        TOP_COMPACT
    } else {
        TOP
    } * scale.0;
    let panel_bottom = panels
        .iter()
        .map(|(node, at)| (at.translation.y + node.size().y / 2.0) * node.inverse_scale_factor())
        .fold(0.0, f32::max);
    let top = px(default_top.max(panel_bottom + GAP * scale.0));
    for mut node in &mut pickers {
        if node.top != top {
            node.top = top;
        }
    }
}

/// Fond et opacité d'une vignette : bleue et pleine si elle est en main ou survolée,
/// sinon à moitié effacée (`.variant`).
fn slot_colors(highlighted: bool, hud_bg: Color) -> (Color, Color) {
    if highlighted {
        (colors::BLUE.with_alpha(0.8), Color::WHITE)
    } else {
        // `rgba($ingameHudBg, 0.5)`, sous `opacity: 0.5`.
        (hud_bg.with_alpha(0.25), Color::WHITE.with_alpha(0.5))
    }
}

fn paint_slots(
    palette: UiPalette,
    state: Res<PlacementState>,
    sim: Res<Sim>,
    mut slots: Query<(&VariantSlot, &Hovered, &mut BackgroundColor, &Children)>,
    mut images: Query<&mut ImageNode>,
) {
    let Some(kind) = state.selected else {
        return;
    };
    let active = state.current_variant(kind, &sim);
    for (slot, hovered, mut background, children) in &mut slots {
        let highlighted = slot.0 == active || hovered.get();
        let (fill, tint) = slot_colors(highlighted, palette.get().hud_bg);
        background.set_if_neq(BackgroundColor(fill));
        for &child in children {
            if let Ok(mut image) = images.get_mut(child)
                && image.color != tint
            {
                image.color = tint;
            }
        }
    }
}

fn paint_text(settings: Res<Settings>, mut texts: Query<&mut TextColor, With<Explanation>>) {
    let color = if settings.theme.is_dark() {
        Color::WHITE.with_alpha(0.5)
    } else {
        HUD_TEXT
    };
    for mut text in &mut texts {
        text.set_if_neq(TextColor(color));
    }
}

/// Un clic sur une vignette choisit sa variante.
fn on_activate(
    activate: On<Activate>,
    slots: Query<&VariantSlot>,
    mut state: ResMut<PlacementState>,
) {
    if let Ok(slot) = slots.get(activate.event_target()) {
        state.choose_variant(slot.0);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use shapez_sim::hub_goals::Reward;

    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<Sim>()
            .init_resource::<PlacementState>()
            .init_resource::<Settings>()
            .init_resource::<HudScale>()
            .add_observer(on_activate)
            .add_systems(
                Update,
                (update_picker, place_below_info, paint_slots, paint_text).chain(),
            );
        app
    }

    fn hold(app: &mut App, kind: Option<BuildingKind>) {
        app.world_mut()
            .resource_mut::<PlacementState>()
            .select(kind, false);
        app.update();
    }

    /// Vignettes affichées ; `true` pour celle en bleu.
    fn slots(app: &mut App) -> Vec<(Entity, Variant, bool)> {
        let blue = colors::BLUE.with_alpha(0.8);
        app.world_mut()
            .query::<(Entity, &VariantSlot, &BackgroundColor)>()
            .iter(app.world())
            .map(|(entity, slot, background)| (entity, slot.0, background.0 == blue))
            .collect()
    }

    fn looks(app: &mut App) -> Vec<(Variant, bool)> {
        slots(app).into_iter().map(|(_, v, on)| (v, on)).collect()
    }

    #[test]
    fn only_unlocked_variants_are_offered_and_a_single_one_is_hidden() {
        let mut app = app();
        hold(&mut app, Some(BuildingKind::Cutter));
        assert!(slots(&mut app).is_empty());

        // Une variante débloquée en cours de partie apparaît aussitôt.
        app.world_mut()
            .resource_mut::<Sim>()
            .hub
            .grant_reward(Reward::CutterQuad);
        app.update();
        assert_eq!(
            looks(&mut app),
            [(Variant::Default, true), (Variant::Quad, false)]
        );

        hold(&mut app, None);
        assert!(slots(&mut app).is_empty());
    }

    #[test]
    fn the_key_stands_inside_the_sentence() {
        crate::i18n::tests::use_test_translations();
        let mut app = app();
        hold(&mut app, Some(BuildingKind::Painter));
        let world = app.world_mut();
        let picker = world
            .query_filtered::<Entity, With<VariantPicker>>()
            .single(world)
            .expect("liste affichée");
        let words = world
            .run_system_once(
                move |children: Query<&Children>, texts: Query<Has<Explanation>, With<Text>>| {
                    children
                        .iter_descendants_depth_first(picker)
                        .filter_map(|e| texts.get(e).ok())
                        .collect::<Vec<bool>>()
                },
            )
            .expect("système exécuté");
        assert_eq!(words, [true, false, true]);
    }

    #[test]
    fn a_click_chooses_the_variant_and_keeps_the_slots_in_place() {
        let mut app = app();
        hold(&mut app, Some(BuildingKind::Painter));
        let before = slots(&mut app);
        let (mirrored, ..) = before[1];
        app.world_mut().trigger(Activate { entity: mirrored });
        app.update();
        let after = slots(&mut app);
        assert_eq!(after[1], (mirrored, Variant::Mirrored, true));
        assert_eq!(after[0], (before[0].0, Variant::Default, false));
        let state = app.world().resource::<PlacementState>();
        let sim = app.world().resource::<Sim>();
        assert_eq!(
            state.current_variant(BuildingKind::Painter, sim),
            Variant::Mirrored
        );
    }
}
