//! Icon textures.
//!
//! NBTExplorer uses the Fugue icon set (p.yusukekamiyamane.com) embedded in its
//! resources.  The same PNG files are embedded here so the tree and toolbar look
//! familiar.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// Loads the application icon used by the native window and taskbar.
pub fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/NBTExplorer.png"))
        .expect("bundled NBTExplorer application icon must be valid")
        .to_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

macro_rules! icon_files {
    ($($name:literal),* $(,)?) => {
        pub const ICON_FILES: &[&str] = &[$($name),*];

        fn icon_bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../assets/", $name, ".png"))),)*
                _ => None,
            }
        }
    };
}

icon_files!(
    "document-attribute-b",
    "document-attribute-s",
    "document-attribute-i",
    "document-attribute-l",
    "document-attribute-f",
    "document-attribute-d",
    "edit-code",
    "edit-code-i",
    "edit-code-s",
    "edit-code-l",
    "edit-small-caps",
    "edit-list",
    "box",
    "folder-open",
    "folder-open-document",
    "block",
    "wooden-box",
    "question-white",
    "arrow-315",
    "asterisk-yellow",
    "sql-join-inner",
    "sql-join-outer",
    "disk",
    "arrow-circle-double-135",
    "scissors",
    "document-copy",
    "clipboard-paste",
    "pencil",
    "cross",
    "binocular",
    "information-frame",
    "question-frame",
    "edit-replace",
);

pub struct Icons {
    textures: HashMap<&'static str, TextureHandle>,
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Icons {
        let mut textures = HashMap::new();
        for name in ICON_FILES {
            let Some(bytes) = icon_bytes(name) else {
                continue;
            };
            let Ok(image) = image::load_from_memory(bytes) else {
                continue;
            };
            let rgba = image.to_rgba8();
            let width = rgba.width() as usize;
            let height = rgba.height() as usize;
            let pixels = rgba
                .pixels()
                .map(|pixel| {
                    egui::Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3])
                })
                .collect();
            let color_image = ColorImage {
                size: [width, height],
                source_size: egui::vec2(width as f32, height as f32),
                pixels,
            };
            let handle = ctx.load_texture(*name, color_image, TextureOptions::LINEAR);
            textures.insert(*name, handle);
        }
        Icons { textures }
    }

    pub fn get(&self, name: &str) -> Option<&TextureHandle> {
        self.textures.get(name)
    }

    /// The 16x16 image source used by tree rows and toolbar buttons.
    pub fn image(&self, name: &str, size: f32) -> Option<egui::Image<'static>> {
        let texture = self.get(name)?;
        Some(egui::Image::new(egui::load::SizedTexture::new(
            texture.id(),
            egui::vec2(size, size),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::app_icon;

    #[test]
    fn bundled_application_icon_has_rgba_pixels() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(
            icon.rgba.len(),
            icon.width as usize * icon.height as usize * 4
        );
    }
}
