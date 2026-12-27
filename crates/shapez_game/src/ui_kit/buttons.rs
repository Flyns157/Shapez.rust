//! Boutons : styles du CSS (`.styledButton`), boutons-icônes, pastilles de touche.

use bevy::{
    picking::{hover::Hovered, pointer::PointerPressState},
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{ActivateOnPress, Button},
};

use crate::{hud::hud_scale::ScaledNode, persistence::settings::Settings, theme::ThemeId};

use super::{HoverFade, RADIUS, colors, text, upper};

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, disabled_buttons)
        .add_systems(PostUpdate, release_buttons);
}

/// Relâche les boutons restés enfoncés alors qu'aucun pointeur n'appuie plus. Un bouton
/// qui ouvre un dialogue dès l'appui ne voit pas le relâchement, qui tombe sur le
/// dialogue : Bevy ignorerait alors le clic suivant.
fn release_buttons(
    mut commands: Commands,
    pointers: Query<&PointerPressState>,
    buttons: Query<Entity, (With<Button>, With<Pressed>)>,
) {
    if pointers.iter().any(PointerPressState::is_any_pressed) {
        return;
    }
    for button in &buttons {
        commands.entity(button).try_remove::<Pressed>();
    }
}

/// Couleurs de `.styledButton` et de ses variantes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Défaut (`$colorBlueBright`).
    Blue,
    /// Confirmation, « Continuer » (`$colorGreenBright`).
    Green,
    /// Danger, « Supprimer », « Annuler » des dialogues de saisie (`$colorRedBright`).
    Red,
    /// Mods (`$modsColor`).
    Mods,
    /// Sombre (`$themeColor`).
    Dark,
    /// Grisé, sans action.
    Disabled,
}

impl ButtonStyle {
    pub fn color(self) -> Color {
        match self {
            Self::Blue => colors::BLUE,
            Self::Green => colors::GREEN,
            Self::Red => colors::RED,
            Self::Mods => colors::MODS,
            Self::Dark => colors::THEME,
            Self::Disabled => colors::DISABLED,
        }
    }
}

/// Bouton en capitales de `.styledButton` (`padding: 3px 10px`, coins de 4,8 px,
/// texte blanc). `font_size` en pixels CSS : 14 pour un bouton normal, plus pour les
/// gros boutons du menu principal. Ajouter son propre marqueur à côté et réagir à
/// [`Activate`].
pub fn styled_button(style: ButtonStyle, label: impl Into<String>, font_size: f32) -> impl Bundle {
    let disabled = style == ButtonStyle::Disabled;
    (
        style,
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade::default(),
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.padding = UiRect::axes(s.px(10.0), s.px(3.0));
            n.border_radius = BorderRadius::all(s.px(0.8 * RADIUS));
        }),
        BackgroundColor(style.color()),
        children![(
            text(upper(label.into()), font_size, Color::WHITE),
            TextLayout::no_wrap(),
        )],
        // `InteractionDisabled` empêche `Activate` sur un bouton grisé.
        DisabledIf(disabled),
    )
}

/// Boutons grisés : gris clair, ou gris sombre en thème OLED, qui évite les aplats
/// clairs.
fn disabled_buttons(
    settings: Res<Settings>,
    mut buttons: Query<(Ref<ButtonStyle>, &mut BackgroundColor)>,
) {
    let color = match settings.theme {
        ThemeId::Dark | ThemeId::Light => ButtonStyle::Disabled.color(),
        ThemeId::Oled => Color::srgb_u8(0x2a, 0x2c, 0x33),
    };
    for (style, mut background) in &mut buttons {
        if *style == ButtonStyle::Disabled && (style.is_added() || settings.is_changed()) {
            background.set_if_neq(BackgroundColor(color));
        }
    }
}

/// Ajoute `InteractionDisabled` si vrai ; à placer dans un bundle.
#[derive(Component, Debug, Clone, Copy)]
#[component(on_add = disabled_if_on_add)]
pub struct DisabledIf(pub bool);

fn disabled_if_on_add(
    mut world: bevy::ecs::world::DeferredWorld,
    ctx: bevy::ecs::lifecycle::HookContext,
) {
    let disabled = world.get::<DisabledIf>(ctx.entity).is_some_and(|d| d.0);
    if disabled {
        world
            .commands()
            .entity(ctx.entity)
            .insert(InteractionDisabled);
    }
}

/// Bouton-icône (engrenage, croix, crayon…) : l'image remplit `size` pixels CSS et
/// s'éclaircit au survol.
pub fn icon_button(image: Handle<Image>, size: f32) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        HoverFade {
            rest: 1.0,
            hover: 0.8,
        },
        ImageNode::new(image),
        Node::default(),
        ScaledNode::new(move |n, s| {
            n.width = s.px(size);
            n.height = s.px(size);
        }),
    )
}

/// Pastille de touche dans le coin d'un bouton de dialogue (`.keybinding` : « ESC »,
/// « ⏎ »). À ajouter comme enfant du bouton.
pub fn key_badge(label: impl Into<String>) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ScaledNode::new(|n, s| {
            n.right = s.px(-2.0);
            n.bottom = s.px(-2.5);
            n.padding = UiRect::axes(s.px(2.0), s.px(0.5));
            n.border_radius = BorderRadius::all(s.px(2.0));
        }),
        BackgroundColor(Color::WHITE),
        children![text(label, 7.0, Color::srgb_u8(0x55, 0x55, 0x55))],
    )
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::NormalizedRenderTarget,
        picking::{
            PickingPlugin,
            pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput},
        },
        window::WindowRef,
    };

    use super::*;

    /// Le bouton reste enfoncé tant que la souris appuie, même si le relâchement tombe
    /// ailleurs, puis redevient cliquable.
    #[test]
    fn buttons_are_released_with_the_pointer() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, PickingPlugin))
            .add_systems(PostUpdate, release_buttons);
        app.world_mut().spawn(PointerId::Mouse);
        let window = app.world_mut().spawn_empty().id();
        let target = WindowRef::Entity(window)
            .normalize(None)
            .expect("fenêtre donnée");
        let send = |app: &mut App, action| {
            app.world_mut().write_message(PointerInput::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::Window(target),
                    position: Vec2::ZERO,
                },
                action,
            ));
            app.update();
        };
        let button = app.world_mut().spawn((Button, Pressed)).id();
        send(&mut app, PointerAction::Press(PointerButton::Primary));
        assert!(app.world().entity(button).contains::<Pressed>());
        send(&mut app, PointerAction::Release(PointerButton::Primary));
        assert!(!app.world().entity(button).contains::<Pressed>());
    }
}
