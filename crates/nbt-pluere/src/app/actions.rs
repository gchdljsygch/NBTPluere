use super::{App, Dialog, Pending};
use crate::ui_text::TextKey;
use crate::{chunk_finder::ChunkFinderState, replace_view::ReplaceWindow, settings};
use eframe::egui;
use nbt_model::{NodeKind, TagType};

pub(super) enum Action {
    OpenFile,
    OpenFolder,
    OpenMinecraft,
    OpenPath(Vec<String>),
    OpenInExplorer,
    Save,
    Refresh,
    Cut,
    Copy,
    Paste,
    Rename,
    EditValue,
    Delete,
    MoveUp,
    MoveDown,
    CreateTag(TagType),
    Find,
    FindNext,
    Replace,
    ChunkFinder,
    About,
    Settings,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetUiScale(f32),
    Exit,
}

impl App {
    pub(super) fn handle(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::OpenFile => self.confirm(TextKey::ConfirmOpenFile, Pending::OpenFileDialog),
            Action::OpenFolder => {
                self.confirm(TextKey::ConfirmOpenFolder, Pending::OpenFolderDialog)
            }
            Action::OpenMinecraft => {
                self.confirm(TextKey::ConfirmOpenMinecraft, Pending::OpenMinecraft)
            }
            Action::OpenPath(paths) => {
                self.confirm(TextKey::ConfirmOpenPaths, Pending::OpenPaths(paths))
            }
            Action::OpenInExplorer => {
                if let Some(node) = self.primary {
                    if let NodeKind::Directory { path } = self.store.kind(node) {
                        let path = path.clone();
                        self.open_in_explorer(&path);
                    }
                }
            }
            Action::Save => self.save_all(),
            Action::Refresh => {
                if let Some(node) = self.primary {
                    if self.store.can_refresh_node(node) {
                        self.confirm(TextKey::ConfirmRefresh, Pending::Refresh(node));
                    }
                }
            }
            Action::Cut => {
                if let Some(node) = self.primary {
                    if let Some(data) = self.store.cut_node(node) {
                        self.set_clipboard(data);
                        self.selected.clear();
                        self.primary = None;
                    }
                }
            }
            Action::Copy => {
                if let Some(node) = self.primary {
                    if let Some(data) = self.store.copy_node(node) {
                        self.set_clipboard(data);
                    }
                }
            }
            Action::Paste => {
                if let Some(node) = self.primary {
                    self.read_clipboard();
                    if let Some(data) = self.clipboard_data.clone() {
                        let _ = self.store.paste_into(node, &data);
                    }
                }
            }
            Action::Rename => self.begin_rename(),
            Action::EditValue => self.begin_edit(),
            Action::Delete => self.delete_selection(),
            Action::MoveUp => self.move_selection(-1),
            Action::MoveDown => self.move_selection(1),
            Action::CreateTag(tag_type) => self.begin_create_tag(tag_type),
            Action::Find => self.begin_find(),
            Action::FindNext => self.find_next(),
            Action::Replace => {
                if self.primary.is_some() {
                    self.replace_window = Some(ReplaceWindow::new(self.primary));
                }
            }
            Action::ChunkFinder => {
                self.dialog = Some(Dialog::ChunkFinder(Box::new(ChunkFinderState::new(
                    self.primary,
                ))));
            }
            Action::Settings => {
                self.dialog = Some(Dialog::Settings(crate::dialogs::SettingsDialog::new(
                    &self.settings,
                )))
            }
            Action::About => self.dialog = Some(Dialog::About),
            Action::ZoomIn => {
                let scale = settings::step_ui_scale(self.ui_scale, 1);
                self.set_ui_scale(scale, ctx);
            }
            Action::ZoomOut => {
                let scale = settings::step_ui_scale(self.ui_scale, -1);
                self.set_ui_scale(scale, ctx);
            }
            Action::ZoomReset => self.set_ui_scale(settings::DEFAULT_UI_SCALE, ctx),
            Action::SetUiScale(scale) => self.set_ui_scale(scale, ctx),
            Action::Exit => self.confirm(TextKey::ConfirmClose, Pending::Exit),
        }
        if self.close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Applies a new interface scale (egui zoom factor) and stores it, so the
    /// size survives a restart.  Everything the app draws - fonts, icons,
    /// paddings and hit targets - is in egui points and scales with it.
    pub(super) fn set_ui_scale(&mut self, scale: f32, ctx: &egui::Context) {
        let scale = settings::clamp_ui_scale(scale);

        self.ui_scale = scale;
        ctx.set_zoom_factor(scale);
        self.settings.ui_scale = scale;
        self.settings.save();
    }
}
