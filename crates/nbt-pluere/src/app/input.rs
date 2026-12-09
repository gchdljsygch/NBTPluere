use super::{Action, App};
use crate::settings;
use eframe::egui::{self, Key};

impl App {
    /// `Ctrl +`, `Ctrl -` and `Ctrl 0` resize the whole interface, like in a
    /// browser.  They are handled here instead of through egui's built-in
    /// keyboard zoom (`Options::zoom_with_keyboard`, disabled in `main`) so the
    /// value can be persisted and `Ctrl 0` restores the app's default scale
    /// rather than 100%.
    pub(super) fn handle_zoom_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let zoom_in = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Plus);
        let zoom_in_equals = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Equals);
        let zoom_out = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Minus);
        let zoom_reset = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Num0);
        let (zoom_in_pressed, zoom_out_pressed, reset_pressed) = ctx.input_mut(|input| {
            let zoom_in_pressed =
                input.consume_shortcut(&zoom_in) || input.consume_shortcut(&zoom_in_equals);
            (
                zoom_in_pressed,
                input.consume_shortcut(&zoom_out),
                input.consume_shortcut(&zoom_reset),
            )
        });
        if reset_pressed {
            self.set_ui_scale(settings::DEFAULT_UI_SCALE, ctx);
        } else if zoom_in_pressed {
            let scale = settings::step_ui_scale(self.ui_scale, 1);
            self.set_ui_scale(scale, ctx);
        } else if zoom_out_pressed {
            let scale = settings::step_ui_scale(self.ui_scale, -1);
            self.set_ui_scale(scale, ctx);
        }
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.message.is_some() || self.replace_window.is_some() {
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut action = None;
        ctx.input(|input| {
            let command = input.modifiers.command;
            let shift = input.modifiers.shift;
            if command && input.key_pressed(Key::O) && !shift {
                action = Some(Action::OpenFile);
            } else if command && input.key_pressed(Key::O) && shift {
                action = Some(Action::OpenFolder);
            } else if command && shift && input.key_pressed(Key::E) {
                action = Some(Action::OpenInExplorer);
            } else if command && input.key_pressed(Key::S) {
                action = Some(Action::Save);
            } else if input.key_pressed(Key::F5) {
                action = Some(Action::Refresh);
            } else if command && input.key_pressed(Key::X) {
                action = Some(Action::Cut);
            } else if command && input.key_pressed(Key::C) {
                action = Some(Action::Copy);
            } else if command && input.key_pressed(Key::V) {
                action = Some(Action::Paste);
            } else if command && input.key_pressed(Key::R) {
                action = Some(Action::Rename);
            } else if command && input.key_pressed(Key::E) {
                action = Some(Action::EditValue);
            } else if input.key_pressed(Key::Delete) {
                action = Some(Action::Delete);
            } else if command && input.key_pressed(Key::ArrowUp) {
                action = Some(Action::MoveUp);
            } else if command && input.key_pressed(Key::ArrowDown) {
                action = Some(Action::MoveDown);
            } else if command && input.key_pressed(Key::F) {
                action = Some(Action::Find);
            } else if input.key_pressed(Key::F3) {
                action = Some(Action::FindNext);
            } else if command && input.key_pressed(Key::H) {
                action = Some(Action::Replace);
            } else if input.key_pressed(Key::F1) {
                action = Some(Action::About);
            }
        });
        if let Some(action) = action {
            self.pending.push(action);
        }
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        if self.message.is_some() || self.dialog.is_some() {
            return;
        }
        let files = ctx.input(|input| input.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let paths: Vec<String> = files
            .into_iter()
            .map(|file| file.path().to_path_buf())
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if !paths.is_empty() {
            self.handle(Action::OpenPath(paths), ctx);
        }
    }
}
