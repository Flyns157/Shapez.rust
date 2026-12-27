//! Échelle de l'interface en partie, comme `--ui-scale` du JS
//! (`platform/browser/wrapper.js` : `clamp(min(largeur, hauteur) / 1000 * 1.9, 0.1, 10)`).
//! Les tailles des feuilles de style (`@include S(width, 30px)`) sont multipliées par
//! cette échelle : l'interface garde la même proportion de l'écran quelle que soit la
//! taille de la fenêtre. Le réglage « Taille de l'interface » (`uiScale`) multiplie le
//! tout, comme `getEffectiveUiScale` de `application.js`.

use std::sync::Arc;

use bevy::{prelude::*, ui::UiSystems, window::PrimaryWindow};

use crate::persistence::settings::Settings;

/// Facteur courant ; 1 avant la première mesure de la fenêtre.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct HudScale(pub f32);

impl Default for HudScale {
    fn default() -> Self {
        Self(1.0)
    }
}

impl HudScale {
    /// Valeur du JS pour une fenêtre de `width` × `height` pixels logiques.
    pub fn for_window(width: f32, height: f32) -> f32 {
        (width.min(height) / 1000.0 * 1.9).clamp(0.1, 10.0)
    }

    /// Échelle effective : celle de la fenêtre multipliée par le réglage `uiScale`.
    pub fn effective(
        width: f32,
        height: f32,
        setting: crate::persistence::settings::UiScale,
    ) -> f32 {
        Self::for_window(width, height) * setting.value()
    }

    /// `D(v)` des feuilles de style.
    pub fn px(self, v: f32) -> Val {
        Val::Px(v * self.0)
    }
}

type NodeLayout = dyn Fn(&mut Node, HudScale) + Send + Sync;

/// Disposition d'un nœud, recalculée quand l'échelle change.
#[derive(Component, Clone)]
pub struct ScaledNode(Arc<NodeLayout>);

impl std::fmt::Debug for ScaledNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScaledNode")
    }
}

impl ScaledNode {
    pub fn new(layout: impl Fn(&mut Node, HudScale) + Send + Sync + 'static) -> Self {
        Self(Arc::new(layout))
    }
}

/// Taille de police en pixels avant mise à l'échelle.
#[derive(Component, Debug, Clone, Copy)]
pub struct ScaledFont(pub f32);

#[derive(Debug, Default)]
pub struct HudScalePlugin;

impl Plugin for HudScalePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudScale>().add_systems(
            PostUpdate,
            (measure, apply).chain().before(UiSystems::Prepare),
        );
    }
}

fn measure(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    settings: Option<Res<Settings>>,
    mut scale: ResMut<HudScale>,
) {
    let Some(window) = window else {
        return;
    };
    let setting = settings.map(|s| s.ui_scale).unwrap_or_default();
    let wanted = HudScale(HudScale::effective(
        window.width(),
        window.height(),
        setting,
    ));
    scale.set_if_neq(wanted);
}

fn apply(
    scale: Res<HudScale>,
    mut nodes: Query<(Ref<ScaledNode>, &mut Node)>,
    mut fonts: Query<(Ref<ScaledFont>, &mut TextFont)>,
) {
    let all = scale.is_changed();
    for (layout, mut node) in &mut nodes {
        if all || layout.is_changed() {
            (layout.0)(&mut node, *scale);
        }
    }
    for (size, mut font) in &mut fonts {
        if all || size.is_added() {
            let wanted = FontSize::Px(size.0 * scale.0);
            if font.font_size != wanted {
                font.font_size = wanted;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_follows_the_smaller_side_like_the_js() {
        assert!((HudScale::for_window(1920.0, 1080.0) - 2.052).abs() < 1e-4);
        assert!((HudScale::for_window(800.0, 1200.0) - 1.52).abs() < 1e-4);
        assert_eq!(HudScale::for_window(10.0, 10.0), 0.1);
    }

    #[test]
    fn ui_scale_setting_multiplies_the_window_scale() {
        use crate::persistence::settings::UiScale;
        let base = HudScale::for_window(1920.0, 1080.0);
        assert_eq!(HudScale::effective(1920.0, 1080.0, UiScale::Regular), base);
        assert!(
            (HudScale::effective(1920.0, 1080.0, UiScale::SuperSmall) - base * 0.6).abs() < 1e-5
        );
        assert!((HudScale::effective(1920.0, 1080.0, UiScale::Huge) - base * 1.1).abs() < 1e-5);
    }

    /// Une carte reconstruite remplace son `Node` : la mise en page doit être refaite.
    #[test]
    fn a_replaced_layout_is_applied_again() {
        let mut app = App::new();
        app.init_resource::<HudScale>().add_systems(Update, apply);
        let card = || {
            (
                Node::default(),
                ScaledNode::new(|n, _| n.height = Val::Px(95.0)),
            )
        };
        let entity = app.world_mut().spawn(card()).id();
        app.update();
        app.world_mut().entity_mut(entity).insert(card());
        app.update();
        let height = app.world().get::<Node>(entity).map(|n| n.height);
        assert_eq!(height, Some(Val::Px(95.0)));
    }
}
