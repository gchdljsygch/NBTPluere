//! Keep egui's normal Latin fonts first. System faces also cover CJK tag names
//! and values when the application language is English.
use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;

fn candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let directory = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        ["msyh.ttc", "msjh.ttc", "msgothic.ttc", "malgun.ttf"]
            .iter()
            .map(|f| directory.join(f))
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
}
pub(super) fn install(ctx: &Context) {
    let mut fonts = bundled_fonts();
    for path in candidates() {
        if let Ok(bytes) = std::fs::read(&path) {
            add_fallback(
                &mut fonts,
                &path.to_string_lossy(),
                FontData::from_owned(bytes),
            );
        }
    }
    ctx.set_fonts(fonts);
}
// A Noto Sans SC subset (assets/ui-fallback-LICENSE.txt) covers every
// catalog glyph even on machines without an installed East Asian font.
fn bundled_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    add_fallback(
        &mut fonts,
        "Explorer UI Fallback",
        FontData::from_static(include_bytes!("../assets/ui-fallback.ttf")),
    );
    fonts
}
fn add_fallback(fonts: &mut FontDefinitions, name: &str, font: FontData) {
    fonts.font_data.insert(name.into(), font.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push(name.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontId, RawInput};
    use nbt_text::{I18n, Key, Lang};
    #[test]
    fn bundled_fonts_cover_all_interface_text_in_both_families() {
        let ctx = Context::default();
        ctx.set_fonts(bundled_fonts());
        let mut frame = ctx.run_ui(RawInput::default(), |ui| {
            ui.fonts_mut(|fonts| {
                for font in [FontId::proportional(14.), FontId::monospace(14.)] {
                    for &lang in Lang::ALL {
                        for &key in Key::ALL {
                            for ch in I18n::new(lang).text(key).chars().filter(|c| !c.is_ascii()) {
                                assert!(fonts.has_glyph(&font, ch), "{key:?} is missing {ch}");
                            }
                        }
                    }
                }
            });
        });
        frame.textures_delta.clear();
    }
}
