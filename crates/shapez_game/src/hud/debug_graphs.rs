//! Graphiques des informations de débogage (F4) : historique des images par seconde et
//! du temps de calcul d'un tick, une mesure par rafraîchissement du texte, dessiné dans
//! une petite image. Absents du jeu d'origine.

use std::collections::VecDeque;

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::statistics::{blend, segment_distance};

/// Nombre de mesures gardées.
pub const SAMPLES: usize = 120;

/// Taille d'un graphique, en pixels logiques.
pub const GRAPH_SIZE: Vec2 = Vec2::new(240.0, 48.0);

/// Pixels d'image par pixel logique, pour rester net sur un écran à haute densité.
const PIXEL_RATIO: f32 = 2.0;

/// Demi-épaisseur du trait, en pixels logiques.
const HALF_LINE: f32 = 0.75;

/// Fond sombre, lisible sur tous les thèmes et sous le texte blanc.
const BACKGROUND_ALPHA: f32 = 0.85;

/// Opacité de l'aire sous la courbe.
const FILL_ALPHA: f32 = 0.25;

/// Dernières mesures, de la plus ancienne à la plus récente ; `None` quand il n'y avait
/// rien à mesurer (aucun tick pendant une pause).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct History(VecDeque<Option<f64>>);

impl History {
    /// Ajoute une mesure et oublie la plus ancienne au-delà de [`SAMPLES`].
    pub fn push(&mut self, value: Option<f64>) {
        if self.0.len() == SAMPLES {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }

    /// Valeur en haut du graphique : la plus grande mesure, arrondie au-dessus.
    pub fn scale_top(&self) -> f64 {
        nice_ceil(self.0.iter().flatten().copied().fold(0.0, f64::max))
    }

    /// Moyenne des mesures affichées, sans compter les absentes ; `None` s'il n'y en a
    /// aucune.
    pub fn average(&self) -> Option<f64> {
        let (sum, count) = self
            .0
            .iter()
            .flatten()
            .fold((0.0, 0u32), |(sum, count), value| (sum + value, count + 1));
        (count > 0).then(|| sum / f64::from(count))
    }

    /// Ordonnée (vers le bas) de la mesure affichée en colonne `slot`. La plus récente
    /// touche le bord droit, même quand l'historique n'est pas plein.
    fn y(&self, slot: usize, top: f64) -> Option<f32> {
        let index = (slot + self.0.len()).checked_sub(SAMPLES)?;
        let value = (*self.0.get(index)?)?;
        let y = (1.0 - (value / top) as f32) * GRAPH_SIZE.y;
        Some(y.clamp(HALF_LINE, GRAPH_SIZE.y - HALF_LINE))
    }

    /// Dessine le graphique, de 0 en bas à [`Self::scale_top`] en haut. Une mesure
    /// absente interrompt la courbe.
    pub fn draw(&self, color: [u8; 3]) -> Image {
        let size = (GRAPH_SIZE * PIXEL_RATIO).as_uvec2();
        let top = self.scale_top();
        let step = GRAPH_SIZE.x / (SAMPLES - 1) as f32;
        let segments: Vec<Option<(Vec2, Vec2)>> = (0..SAMPLES - 1)
            .map(|i| {
                Some((
                    Vec2::new(i as f32 * step, self.y(i, top)?),
                    Vec2::new((i + 1) as f32 * step, self.y(i + 1, top)?),
                ))
            })
            .collect();
        let mut data = Vec::with_capacity((size.x * size.y * 4) as usize);
        for py in 0..size.y {
            for px in 0..size.x {
                let p = (Vec2::new(px as f32, py as f32) + 0.5) / PIXEL_RATIO;
                let current = ((p.x / step) as usize).min(segments.len() - 1);
                let mut rgba = [0.0, 0.0, 0.0, BACKGROUND_ALPHA];
                if let Some((a, b)) = segments[current] {
                    let curve = a.y + (b.y - a.y) * ((p.x - a.x) / step);
                    let inside = ((p.y - curve) * PIXEL_RATIO + 0.5).clamp(0.0, 1.0);
                    blend(&mut rgba, color, inside * FILL_ALPHA);
                }
                // Le trait déborde sur les colonnes voisines.
                let near = current.saturating_sub(1)..(current + 2).min(segments.len());
                let distance = segments[near]
                    .iter()
                    .flatten()
                    .map(|&(a, b)| segment_distance(p, a, b))
                    .fold(f32::MAX, f32::min);
                let stroke = ((HALF_LINE - distance) * PIXEL_RATIO + 0.5).clamp(0.0, 1.0);
                blend(&mut rgba, color, stroke);
                let alpha = rgba[3];
                data.extend(rgba[..3].iter().map(|c| (c / alpha * 255.0).round() as u8));
                data.push((alpha * 255.0).round() as u8);
            }
        }
        Image::new(
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        )
    }
}

/// Premier nombre rond au moins égal à `value`, pour que l'échelle change rarement.
fn nice_ceil(value: f64) -> f64 {
    if value <= 0.0 {
        return 1.0;
    }
    let exponent = value.log10().floor() as i32;
    for step in [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0] {
        // Diviser par une puissance positive garde 0,3 exact, plutôt que 3 × 0,1.
        let rounded = if exponent < 0 {
            step / 10f64.powi(-exponent)
        } else {
            step * 10f64.powi(exponent)
        };
        if rounded >= value {
            return rounded;
        }
    }
    10f64.powi(exponent + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR: [u8; 3] = [255, 0, 0];

    /// Le pixel au milieu de la colonne `x` (logique), à la hauteur `y`, est-il coloré ?
    fn colored(image: &Image, x: f32, y: f32) -> bool {
        let at = (Vec2::new(x, y) * PIXEL_RATIO).as_uvec2();
        let pixel = image.pixel_bytes(at.extend(0)).expect("pixel dans l'image");
        pixel[0] > 0
    }

    #[test]
    fn scale_rounds_up_to_a_nice_number() {
        for (value, top) in [
            (0.0, 1.0),
            (0.27, 0.3),
            (1.0, 1.0),
            (59.9, 60.0),
            (61.0, 80.0),
            (143.0, 150.0),
            (850.0, 1000.0),
        ] {
            assert_eq!(nice_ceil(value), top, "{value}");
        }
    }

    #[test]
    fn history_keeps_the_latest_samples() {
        let mut history = History::default();
        history.push(Some(500.0));
        for _ in 0..SAMPLES {
            history.push(Some(10.0));
        }
        assert_eq!(history.0.len(), SAMPLES);
        assert_eq!(history.scale_top(), 10.0);
    }

    #[test]
    fn average_ignores_missing_and_forgotten_samples() {
        let mut history = History::default();
        assert_eq!(history.average(), None);
        history.push(None);
        assert_eq!(history.average(), None);
        history.push(Some(900.0));
        for i in 0..SAMPLES {
            history.push(match i % 3 {
                0 => None,
                1 => Some(1.0),
                _ => Some(2.0),
            });
        }
        assert_eq!(history.average(), Some(1.5));
    }

    #[test]
    fn curve_grows_from_the_right_edge() {
        let mut history = History::default();
        for _ in 0..SAMPLES / 2 {
            history.push(Some(60.0));
        }
        let image = history.draw(COLOR);
        let bottom = GRAPH_SIZE.y - 1.0;
        assert!(colored(&image, GRAPH_SIZE.x - 1.0, bottom));
        assert!(!colored(&image, 1.0, bottom));
    }

    #[test]
    fn missing_samples_leave_a_gap() {
        let mut history = History::default();
        for i in 0..SAMPLES {
            let paused = (40..80).contains(&i);
            history.push((!paused).then_some(2.0));
        }
        let image = history.draw(COLOR);
        let bottom = GRAPH_SIZE.y - 1.0;
        assert!(colored(&image, 10.0, bottom));
        assert!(!colored(&image, GRAPH_SIZE.x / 2.0, bottom));
        assert!(colored(&image, GRAPH_SIZE.x - 10.0, bottom));
    }
}
