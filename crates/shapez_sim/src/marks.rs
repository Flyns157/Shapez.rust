//! Repères de la carte et formes épinglées : de l'état du joueur, sauvegardé avec la
//! partie (`HUDWaypoints` et `HUDPinnedShapes` du jeu d'origine).

use shapez_core::{ShapeDef, ShapeId};

use crate::building::Layer;

/// `MAX_LABEL_LENGTH` : longueur limite d'un libellé qui n'est pas une forme.
pub const MAX_LABEL_LENGTH: usize = 71;

/// Repère nommé (`Waypoint` : libellé, centre, zoom et couche où il a été posé).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Waypoint {
    pub label: String,
    /// Centre, en tuiles.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    /// Couche affichée en y allant ; absente des sauvegardes plus anciennes.
    #[serde(default)]
    pub layer: Layer,
}

impl Waypoint {
    /// Forme dessinée à la place du texte quand le libellé est un code de forme
    /// (`ShapeDefinition.isValidShortKey`).
    pub fn shape(&self) -> Option<ShapeDef> {
        ShapeDef::from_short_key(&self.label).ok()
    }

    /// Morceaux du libellé à afficher, voir [`label_parts`].
    pub fn parts(&self, inline_shapes: bool) -> Vec<LabelPart> {
        label_parts(&self.label, inline_shapes)
    }
}

/// Morceau d'un libellé de balise : texte ou forme dessinée.
#[derive(Debug, Clone, PartialEq)]
pub enum LabelPart {
    Text(String),
    Shape(ShapeDef),
}

/// Découpe un libellé pour l'affichage. Un libellé qui est entièrement un code de forme
/// donne la forme (jeu d'origine). Avec `inline_shapes` (option reprise du mod
/// « Waypoint shapes »), chaque code de forme entre accolades (`{CuCuCuCu} usine`)
/// devient aussi une forme ; des accolades qui n'entourent pas un code valide restent
/// du texte.
pub fn label_parts(label: &str, inline_shapes: bool) -> Vec<LabelPart> {
    if let Ok(shape) = ShapeDef::from_short_key(label) {
        return vec![LabelPart::Shape(shape)];
    }
    if !inline_shapes {
        return vec![LabelPart::Text(label.to_owned())];
    }
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = label;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let shape = after
            .find('}')
            .and_then(|close| Some((close, ShapeDef::from_short_key(&after[..close]).ok()?)));
        match shape {
            Some((close, shape)) => {
                text.push_str(&rest[..open]);
                if !text.is_empty() {
                    parts.push(LabelPart::Text(std::mem::take(&mut text)));
                }
                parts.push(LabelPart::Shape(shape));
                rest = &after[close + 1..];
            }
            None => {
                text.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        parts.push(LabelPart::Text(text));
    }
    parts
}

/// Libellé acceptable (`validator` de `requestSaveMarker`) : non vide et court, ou code
/// de forme valide.
pub fn is_valid_label(label: &str) -> bool {
    !label.is_empty()
        && (label.chars().count() < MAX_LABEL_LENGTH || ShapeDef::from_short_key(label).is_ok())
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Marks {
    pub waypoints: Vec<Waypoint>,
    /// Formes épinglées, dans l'ordre d'ajout (l'objectif courant s'affiche à part).
    pub pinned: Vec<ShapeId>,
}

impl Marks {
    /// Épingle ou désépingle une forme ; renvoie `true` si elle est maintenant épinglée.
    pub fn toggle_pin(&mut self, shape: ShapeId) -> bool {
        match self.pinned.iter().position(|&s| s == shape) {
            Some(i) => {
                self.pinned.remove(i);
                false
            }
            None => {
                self.pinned.push(shape);
                true
            }
        }
    }

    pub fn is_pinned(&self, shape: ShapeId) -> bool {
        self.pinned.contains(&shape)
    }

    /// Tri par nom (`sortWaypoints`), les libellés complétés par des « 0 » jusqu'à
    /// [`MAX_LABEL_LENGTH`] comme dans le JS.
    pub fn sort_waypoints(&mut self) {
        let key = |w: &Waypoint| {
            let n = w.label.chars().count();
            let mut k = w.label.to_lowercase();
            k.extend(std::iter::repeat_n('0', MAX_LABEL_LENGTH.saturating_sub(n)));
            k
        };
        self.waypoints.sort_by_cached_key(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waypoint(label: &str) -> Waypoint {
        Waypoint {
            label: label.into(),
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
            layer: Layer::Regular,
        }
    }

    #[test]
    fn labels_follow_the_js_validator() {
        assert!(!is_valid_label(""));
        assert!(is_valid_label("Usine"));
        let long = "a".repeat(MAX_LABEL_LENGTH);
        assert!(!is_valid_label(&long));
        assert!(is_valid_label("CuCuCuCu"));
        assert!(waypoint("CuCuCuCu").shape().is_some());
        assert!(waypoint("Usine").shape().is_none());
    }

    #[test]
    fn inline_shape_codes_need_the_option() {
        let cu = || LabelPart::Shape(ShapeDef::from_short_key("CuCuCuCu").unwrap());
        let text = |t: &str| LabelPart::Text(t.into());
        assert_eq!(label_parts("CuCuCuCu", false), [cu()]);
        assert_eq!(label_parts("CuCuCuCu", true), [cu()]);
        assert_eq!(
            label_parts("{CuCuCuCu} usine", false),
            [text("{CuCuCuCu} usine")]
        );
        assert_eq!(
            label_parts("{CuCuCuCu} usine", true),
            [cu(), text(" usine")]
        );
        assert_eq!(
            label_parts("a {CuCuCuCu}{CuCuCuCu} b", true),
            [text("a "), cu(), cu(), text(" b")]
        );
        assert_eq!(label_parts("{oops} {Cu", true), [text("{oops} {Cu")]);
        assert_eq!(label_parts("{{CuCuCuCu}", true), [text("{"), cu()]);
    }

    #[test]
    fn waypoints_sort_by_name() {
        let mut marks = Marks {
            waypoints: vec![
                waypoint("logic"),
                waypoint("Building 2"),
                waypoint("building 1"),
            ],
            pinned: Vec::new(),
        };
        marks.sort_waypoints();
        let labels: Vec<_> = marks.waypoints.iter().map(|w| w.label.as_str()).collect();
        assert_eq!(labels, ["building 1", "Building 2", "logic"]);
    }

    #[test]
    fn old_saves_default_to_the_regular_layer() {
        let w: Waypoint =
            serde_json::from_str(r#"{"label":"a","x":1.0,"y":2.0,"zoom":1.0}"#).unwrap();
        assert_eq!(w.layer, Layer::Regular);
    }
}
