//! Icônes sombres blanchies dans le thème sombre (`@include DarkThemeInvert`,
//! `filter: invert(1)`) : cartes du menu principal, boutons des formes épinglées…

use bevy::{platform::collections::HashMap, prelude::*, render::render_resource::TextureFormat};

use crate::{persistence::settings::Settings, theme::ThemeId};

/// Icône à inverser dans le thème sombre. Le changement de thème reconstruit les
/// interfaces qui en portent : la copie inversée n'est jamais remise à l'originale.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct DarkThemeInvert;

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, invert_dark_icons);
}

/// Remplace l'image des icônes [`DarkThemeInvert`] par une copie inversée, faite une
/// fois par image source dès qu'elle est chargée.
fn invert_dark_icons(
    settings: Res<Settings>,
    mut icons: Query<&mut ImageNode, With<DarkThemeInvert>>,
    mut images: ResMut<Assets<Image>>,
    mut inverted: Local<HashMap<AssetId<Image>, Handle<Image>>>,
) {
    if settings.theme != ThemeId::Dark {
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

/// Copie de `image` aux couleurs inversées (alpha conservé) ; `None` si le format
/// n'est pas du RGBA 8 bits.
fn invert_image(image: &Image) -> Option<Image> {
    if !matches!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) {
        return None;
    }
    let mut out = image.clone();
    for pixel in out.data.as_mut()?.chunks_exact_mut(4) {
        for c in &mut pixel[..3] {
            *c = 255 - *c;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverting_keeps_alpha() {
        let image = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[10, 20, 30, 40],
            TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        let out = invert_image(&image).unwrap();
        assert_eq!(out.data.unwrap(), vec![245, 235, 225, 40]);
    }
}
