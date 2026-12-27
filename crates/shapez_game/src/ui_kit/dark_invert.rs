//! Icônes sombres blanchies dans les thèmes sombres (`@include DarkThemeInvert`,
//! `filter: invert(1)`) : cartes du menu principal, boutons des formes épinglées…

use bevy::{
    platform::collections::HashMap, prelude::*, render::render_resource::TextureFormat,
    ui::UiSystems,
};

use crate::{persistence::settings::Settings, theme::ThemeId};

/// Icône à inverser dans le thème sombre. Le changement de thème reconstruit les
/// interfaces qui en portent : la copie inversée n'est jamais remise à l'originale.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct DarkThemeInvert;

/// Icône sombre laissée telle quelle par le jeu d'origine dans son thème sombre, mais
/// invisible sur du noir : éclaircie dans le thème OLED seulement. L'originale revient
/// quand on quitte ce thème.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct OledLighten;

pub(super) fn build(app: &mut App) {
    // Les icônes OLED passent après les systèmes qui choisissent leur image.
    app.add_systems(Update, invert_dark_icons)
        .add_systems(PostUpdate, lighten_oled_icons.before(UiSystems::Prepare));
}

/// Remplace l'image des icônes [`DarkThemeInvert`] par une copie inversée, faite une
/// fois par image source dès qu'elle est chargée.
fn invert_dark_icons(
    settings: Res<Settings>,
    mut icons: Query<&mut ImageNode, With<DarkThemeInvert>>,
    mut images: ResMut<Assets<Image>>,
    mut inverted: Local<HashMap<AssetId<Image>, Handle<Image>>>,
) {
    if !settings.theme.is_dark() {
        return;
    }
    for mut icon in &mut icons {
        let id = icon.image.id();
        if inverted.values().any(|h| h.id() == id) {
            continue;
        }
        let handle = if let Some(handle) = inverted.get(&id) {
            handle.clone()
        } else {
            let Some(source) = images.get(id) else {
                continue;
            };
            let Some(image) = invert_image(source) else {
                continue;
            };
            let handle = images.add(image);
            inverted.insert(id, handle.clone());
            handle
        };
        icon.image = handle;
    }
}

/// Copie de `image` aux couleurs inversées (alpha conservé).
fn invert_image(image: &Image) -> Option<Image> {
    map_pixels(image, |rgb| rgb.map(|c| 255 - c))
}

/// Copie de `image` avec `f` appliquée à chaque couleur ; `None` si le format n'est pas
/// du RGBA 8 bits.
fn map_pixels(image: &Image, f: impl Fn([u8; 3]) -> [u8; 3]) -> Option<Image> {
    if !matches!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) {
        return None;
    }
    let mut out = image.clone();
    for pixel in out.data.as_mut()?.chunks_exact_mut(4) {
        let rgb = f([pixel[0], pixel[1], pixel[2]]);
        pixel[..3].copy_from_slice(&rgb);
    }
    Some(out)
}

/// Pose sur les icônes [`OledLighten`] leur copie claire, ou l'originale hors du thème
/// OLED.
fn lighten_oled_icons(
    settings: Res<Settings>,
    mut icons: Query<&mut ImageNode, With<OledLighten>>,
    mut images: ResMut<Assets<Image>>,
    mut copies: Local<Vec<(Handle<Image>, Handle<Image>)>>,
) {
    let oled = settings.theme == ThemeId::Oled;
    for mut icon in &mut icons {
        if !oled {
            if let Some((source, _)) = copies.iter().find(|(_, light)| *light == icon.image) {
                icon.image = source.clone();
            }
            continue;
        }
        if copies.iter().any(|(_, light)| *light == icon.image) {
            continue;
        }
        let known = copies.iter().find(|(source, _)| *source == icon.image);
        let light = if let Some((_, light)) = known {
            light.clone()
        } else {
            let Some(copy) = images.get(&icon.image).and_then(lighten_image) else {
                continue;
            };
            let light = images.add(copy);
            copies.push((icon.image.clone(), light.clone()));
            light
        };
        icon.image = light;
    }
}

/// Copie de `image` à la luminosité inversée ; la teinte et l'alpha sont conservés.
fn lighten_image(image: &Image) -> Option<Image> {
    map_pixels(image, |[r, g, b]| {
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        // Ajouter `255 - max - min` à chaque canal inverse la luminosité HSL.
        [r, g, b].map(|c| (255 + i16::from(c) - i16::from(max) - i16::from(min)) as u8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: [u8; 4]) -> Image {
        Image::new_fill(
            default(),
            bevy::render::render_resource::TextureDimension::D2,
            &rgba,
            TextureFormat::Rgba8UnormSrgb,
            default(),
        )
    }

    #[test]
    fn inverting_keeps_alpha() {
        let out = invert_image(&pixel([10, 20, 30, 40])).unwrap();
        assert_eq!(out.data.unwrap(), vec![245, 235, 225, 40]);
    }

    #[test]
    fn lightening_keeps_hue_and_alpha() {
        let lighten = |rgba| lighten_image(&pixel(rgba)).unwrap().data.unwrap();
        assert_eq!(lighten([0, 0, 0, 40]), vec![255, 255, 255, 40]);
        // Un vert reste le même vert à mi-luminosité, un vert foncé devient clair.
        assert_eq!(lighten([0, 255, 0, 255]), vec![0, 255, 0, 255]);
        assert_eq!(lighten([0, 100, 0, 255]), vec![155, 255, 155, 255]);
    }

    #[test]
    fn oled_icons_are_lightened_then_restored() {
        let mut app = App::new();
        let mut images = Assets::<Image>::default();
        let source = images.add(pixel([0, 0, 0, 255]));
        app.insert_resource(images)
            .init_resource::<Settings>()
            .add_systems(Update, lighten_oled_icons);
        let icon = app
            .world_mut()
            .spawn((OledLighten, ImageNode::new(source.clone())))
            .id();
        for (theme, lightened) in [
            (ThemeId::Dark, false),
            (ThemeId::Oled, true),
            (ThemeId::Oled, true),
            (ThemeId::Light, false),
        ] {
            app.world_mut().resource_mut::<Settings>().theme = theme;
            app.update();
            let shown = &app.world().get::<ImageNode>(icon).unwrap().image;
            assert_eq!(*shown != source, lightened, "{theme:?}");
        }
    }
}
