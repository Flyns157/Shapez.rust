//! Codes courts du visualiseur : lecture de la saisie, messages d'erreur, lien de partage
//! et forme au hasard (`index.js` de `shapez.io-viewer`).

use shapez_core::{
    Color as ShapeColor, ShapeDef, SubShape,
    rng::Alea,
    shape::{Layer, MAX_LAYERS, ParseShapeError, Quadrant},
};

use crate::i18n::{t, tf};

/// Visualiseur en ligne du jeu d'origine, destination des liens de partage.
const VIEWER_URL: &str = "https://viewer.shapez.io";

/// Lien de partage : les `:` deviennent des `.`, comme dans `shareShape`.
pub fn share_url(def: &ShapeDef) -> String {
    format!("{VIEWER_URL}?{}", def.short_key().replace(':', "."))
}

/// Forme saisie : un code court, ou un lien de partage collé tel quel.
pub fn parse_input(input: &str) -> Result<ShapeDef, ParseShapeError> {
    let input = input.trim();
    match input.split_once('?') {
        Some((_, key)) => ShapeDef::from_short_key(&key.replace('.', ":")),
        None => ShapeDef::from_short_key(input),
    }
}

/// Explication d'un code refusé, dans la langue du jeu. Les couches et les quarts se
/// comptent à partir de 1.
pub fn describe_error(error: &ParseShapeError) -> String {
    match *error {
        ParseShapeError::LayerCount(_) => tf(
            "port.viewer.errors.layerCount",
            &[("max", &MAX_LAYERS.to_string())],
        ),
        ParseShapeError::LayerLength { layer } => tf(
            "port.viewer.errors.layerLength",
            &[("layer", &(layer + 1).to_string())],
        ),
        ParseShapeError::InvalidQuadrant { layer, quadrant } => tf(
            "port.viewer.errors.invalidQuadrant",
            &[
                ("layer", &(layer + 1).to_string()),
                ("quadrant", &(quadrant + 1).to_string()),
            ],
        ),
        ParseShapeError::EmptyLayer { layer } => tf(
            "port.viewer.errors.emptyLayer",
            &[("layer", &(layer + 1).to_string())],
        ),
    }
}

/// Nom traduit d'une sous-forme.
pub fn sub_shape_name(sub: SubShape) -> String {
    t(match sub {
        SubShape::Circle => "port.viewer.shapes.circle",
        SubShape::Rect => "port.viewer.shapes.rect",
        SubShape::Windmill => "port.viewer.shapes.windmill",
        SubShape::Star => "port.viewer.shapes.star",
    })
}

/// Forme au hasard (`randomShape`) : de une à quatre couches, sans couche vide ; chaque
/// quart est vide une fois sur cinq.
pub fn random_shape(rng: &mut Alea) -> ShapeDef {
    let mut subs = SubShape::ALL.map(Some).to_vec();
    subs.push(None);
    let count = rng.next_int_range(1.0, MAX_LAYERS as f64 + 1.0);
    let layers: Vec<Layer> = (0..count)
        .map(|_| {
            loop {
                let layer: Layer = std::array::from_fn(|_| {
                    let sub = *rng.choice(&subs);
                    let color = *rng.choice(&ShapeColor::ALL);
                    sub.map(|sub| Quadrant::new(sub, color))
                });
                if layer.iter().any(Option::is_some) {
                    break layer;
                }
            }
        })
        .collect();
    ShapeDef::from_layers(&layers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_links_can_be_pasted_back() {
        let def: ShapeDef = "RuCw--Cw:----Ru--".parse().unwrap();
        let url = share_url(&def);
        assert_eq!(url, "https://viewer.shapez.io?RuCw--Cw.----Ru--");
        assert_eq!(parse_input(&url), Ok(def));
        assert_eq!(parse_input("  RuCw--Cw:----Ru-- "), Ok(def));
    }

    #[test]
    fn errors_name_the_layer_and_quadrant() {
        crate::i18n::tests::use_test_translations();
        let message = |input| describe_error(&parse_input(input).unwrap_err());
        let messages = [
            message("CuCuCuCu:CuCuCuCu:CuCuCuCu:CuCuCuCu:CuCuCuCu"),
            message("CuCuCuCu:Cu"),
            message("CuCuXuCu"),
            message("CuCuCuCu:--------"),
        ];
        for (text, numbers) in
            messages
                .iter()
                .zip([vec!["4"], vec!["2"], vec!["1", "3"], vec!["2"]])
        {
            assert!(!text.contains("port.viewer"), "{text}");
            for number in numbers {
                assert!(text.contains(number), "{text}");
            }
        }
    }

    #[test]
    fn random_shapes_are_valid() {
        let mut rng = Alea::new("visualiseur");
        let mut heights = [0; MAX_LAYERS + 1];
        for _ in 0..500 {
            let def = random_shape(&mut rng);
            assert_eq!(ShapeDef::from_short_key(&def.short_key()), Ok(def));
            heights[def.layer_count()] += 1;
        }
        assert_eq!(heights[0], 0);
        assert!(heights[1..].iter().all(|&n| n > 0), "{heights:?}");
    }
}
