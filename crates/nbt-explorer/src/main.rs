//! NBTExplorer GUI (Rust + egui port of the WinForms application).
//!
//! Layout and flows follow the original: menu bar, icon toolbar and the NBT
//! tree.  Editing dialogs, validation messages and clipboard handling reuse the
//! strings from `NBTExplorer/Windows/*`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chunk_finder;
mod dialogs;
mod fonts;
mod hex_editor;
mod icons;
mod replace_view;
mod settings;
mod ui_text;

use app::App;
use eframe::egui;
use std::sync::Arc;

const APP_TITLE: &str = "NBTExplorer";
/// Client size of the WinForms original at 100% scale, in egui points.
const WINDOW_SIZE: [f32; 2] = [619.0, 423.0];
const MIN_WINDOW_SIZE: [f32; 2] = [320.0, 200.0];

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = settings::Settings::load();
    let ui_scale = settings.ui_scale;
    // Viewport sizes are egui points and are multiplied by the zoom factor
    // when eframe creates the window (the zoom factor is still 1.0 at that
    // point), so the initial size is pre-multiplied to keep the same amount of
    // content visible after the larger scale is applied.
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_icon(Arc::new(icons::app_icon()))
            .with_inner_size([WINDOW_SIZE[0] * ui_scale, WINDOW_SIZE[1] * ui_scale])
            .with_min_inner_size([MIN_WINDOW_SIZE[0] * ui_scale, MIN_WINDOW_SIZE[1] * ui_scale]),
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |creation_context| {
            let ctx = &creation_context.egui_ctx;
            // Applied from the first pass on, so fonts, icons, paddings and
            // hit targets all start out at the saved size.
            fonts::install(ctx);
            ctx.set_zoom_factor(ui_scale);
            // The port persists the scale itself (see `App::set_ui_scale`), so
            // `Ctrl +`/`Ctrl -`/`Ctrl 0` are handled by the app instead of
            // egui's built-in zoom shortcuts, which would forget the value.
            ctx.options_mut(|options| options.zoom_with_keyboard = false);
            let icons = icons::Icons::load(ctx);
            let mut app = App::new(icons, settings);
            if args.is_empty() {
                app.open_minecraft_directory();
            } else {
                app.open_paths(args);
            }
            Ok(Box::new(app))
        }),
    )
}
