mod actions;
mod clipboard;
mod documents;
mod editing;
mod input;
mod jobs;
mod menus;
mod search;
#[cfg(test)]
mod tests;
mod tree;

use crate::dialogs::MessageBoxState;
use crate::replace_view::ReplaceWindow;
use crate::ui_text::TextKey;
use crate::{icons, settings};
use actions::Action;
use documents::Pending;
use editing::Dialog;
use eframe::egui;
use nbt_model::{ClipboardData, NodeId, NodeStore};
use search::SearchSession;
use tree::VisibleRow;

pub(super) struct App {
    store: NodeStore,
    jobs: jobs::Jobs,
    visible_revision: u64,
    icons: icons::Icons,
    settings: settings::Settings,
    /// Interface scale currently applied to the egui context.
    ui_scale: f32,

    selected: Vec<NodeId>,
    primary: Option<NodeId>,
    anchor: Option<NodeId>,
    visible: Vec<VisibleRow>,
    tree_animation: Option<tree::TreeAnimation>,
    command_flags: menus::StateFlags,
    scroll_to: Option<NodeId>,

    dialog: Option<Dialog>,
    message: Option<MessageBoxState>,
    message_ok: Option<Pending>,

    pending: Vec<Action>,
    search_session: Option<SearchSession>,

    clipboard_data: Option<ClipboardData>,
    clipboard: Option<arboard::Clipboard>,

    replace_window: Option<ReplaceWindow>,
    close_requested: bool,
    exit_after_job: bool,
}

impl App {
    pub(super) fn new(icons: icons::Icons, settings: settings::Settings) -> App {
        let ui_scale = settings.ui_scale;
        App {
            store: NodeStore::new(),
            jobs: jobs::Jobs::default(),
            visible_revision: 0,
            icons,
            settings,
            ui_scale,
            selected: Vec::new(),
            primary: None,
            anchor: None,
            visible: Vec::new(),
            tree_animation: None,
            command_flags: Default::default(),
            scroll_to: None,
            dialog: None,
            message: None,
            message_ok: None,
            pending: Vec::new(),
            search_session: None,
            clipboard_data: None,
            clipboard: arboard::Clipboard::new().ok(),
            replace_window: None,
            close_requested: false,
            exit_after_job: false,
        }
    }

    fn show_message(&mut self, message: impl Into<crate::dialogs::Message>) {
        self.message = Some(MessageBoxState {
            title: None,
            message: message.into(),
            ok_cancel: false,
        });
        self.message_ok = None;
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::ui_text::set_language(self.settings.language);
        let ctx = root.ctx().clone();
        if let Some(label) = self.poll_jobs(&ctx) {
            if ctx.input(|input| input.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.exit_after_job = true;
            }
            self.draw_menu(root);
            self.draw_toolbar(root);
            self.draw_tree(root, Some(label));
            return;
        }
        if self.exit_after_job {
            self.exit_after_job = false;
            self.handle(Action::Exit, &ctx);
        }
        self.prune_selection();
        self.handle_zoom_shortcuts(&ctx);
        self.handle_shortcuts(&ctx);
        self.handle_tree_keys(&ctx);
        self.handle_dropped_files(&ctx);

        if ctx.input(|input| input.viewport().close_requested())
            && !self.close_requested
            && self.store.has_modifications()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.message.is_none() {
                self.confirm(TextKey::ConfirmClose, Pending::Exit);
            }
        }

        self.command_flags = self.state_flags();
        self.draw_menu(root);
        self.draw_toolbar(root);
        self.draw_tree(root, None);
        self.draw_replace_window(&ctx);
        self.draw_dialogs(&ctx);

        let pending = std::mem::take(&mut self.pending);
        for action in pending {
            self.handle(action, &ctx);
        }

        if !self.jobs_idle() || self.visible_revision != self.store.revision() {
            ctx.request_repaint();
        }
        if self.message.is_none() {
            if let Some(error) = self.store.take_error() {
                self.show_message(error);
                ctx.request_repaint();
            }
        }
        if self.close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
    }
}
