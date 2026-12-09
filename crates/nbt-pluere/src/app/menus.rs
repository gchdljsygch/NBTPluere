use super::{Action, App};
use crate::ui_text::{renderer, tr, TextKey};
use crate::{icons, settings};
use eframe::egui::{self, Vec2};
use nbt_model::{NodeId, NodeKind, NodeStore, TagType};

#[derive(Default)]
pub(super) struct StateFlags {
    save: bool,
    delete: bool,
    cut: bool,
    copy: bool,
    paste: bool,
    rename: bool,
    edit: bool,
    refresh: bool,
    find: bool,
    find_next: bool,
    move_up: bool,
    move_down: bool,
    open_explorer: bool,
    create: [bool; 12],
}

const CREATE_TAG_ORDER: [TagType; 12] = [
    TagType::Byte,
    TagType::Short,
    TagType::Int,
    TagType::Long,
    TagType::Float,
    TagType::Double,
    TagType::ByteArray,
    TagType::IntArray,
    TagType::LongArray,
    TagType::String,
    TagType::List,
    TagType::Compound,
];

fn menu_entry(ui: &mut egui::Ui, label: TextKey, shortcut: &str, enabled: bool) -> bool {
    let button = if shortcut.is_empty() {
        egui::Button::new(tr(label))
    } else {
        egui::Button::new(tr(label)).shortcut_text(shortcut)
    };
    ui.add_enabled(enabled, button).clicked()
}

fn toolbar_button(
    ui: &mut egui::Ui,
    icons: &icons::Icons,
    icon: &str,
    tooltip: TextKey,
    enabled: bool,
) -> bool {
    let Some(image) = icons.image(icon, 16.0) else {
        return false;
    };
    let button = egui::Button::image(image)
        .frame(false)
        .min_size(Vec2::new(24.0, 22.0));
    ui.add_enabled(enabled, button)
        .on_hover_text(tr(tooltip))
        .clicked()
}

impl App {
    fn save_enabled(&self) -> bool {
        self.store.has_modifications()
    }

    fn delete_enabled(&self) -> bool {
        if self.selected.is_empty() {
            return false;
        }
        self.selected
            .iter()
            .all(|&node| self.store.is_alive(node) && self.store.can_delete_node(node))
    }

    fn paste_enabled(&self) -> bool {
        let Some(node) = self.single() else {
            return false;
        };
        // RegionChunkDataNode advertises PasteInto but does not override
        // CanPasteIntoNode/PasteNode, so the original leaves the button enabled
        // and the operation does nothing.
        if matches!(self.store.kind(node), NodeKind::RegionChunk { .. }) {
            return true;
        }
        self.store.can_paste(node, self.clipboard_data.as_ref())
    }

    pub(super) fn state_flags(&self) -> StateFlags {
        let single = self.single();
        let any = |test: &dyn Fn(&NodeStore, NodeId) -> bool| {
            single.map(|node| test(&self.store, node)).unwrap_or(false)
        };
        let mut create = [false; 12];
        if let Some(node) = single {
            for (index, tag_type) in CREATE_TAG_ORDER.iter().enumerate() {
                create[index] = self.store.can_create_tag(node, *tag_type);
            }
        }
        StateFlags {
            save: self.save_enabled(),
            delete: self.delete_enabled(),
            cut: any(&|store, node| store.can_cut_node(node)),
            copy: any(&|store, node| store.can_copy_node(node)),
            paste: self.paste_enabled(),
            rename: any(&|store, node| store.can_rename_node(node)),
            edit: any(&|store, node| store.can_edit_node(node)),
            refresh: any(&|store, node| store.can_refresh_node(node)),
            find: any(&|store, node| store.can_search_node(node)),
            find_next: self.search_session.is_some(),
            move_up: any(&|store, node| store.can_move_node_up(node)),
            move_down: any(&|store, node| store.can_move_node_down(node)),
            open_explorer: single
                .map(|node| matches!(self.store.kind(node), NodeKind::Directory { .. }))
                .unwrap_or(false),
            create,
        }
    }

    pub(super) fn draw_menu(&mut self, root: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        let flags = &self.command_flags;
        let recent_files = self.settings.recent_files.clone();
        let recent_dirs = self.settings.recent_directories.clone();
        let ui_scale = self.ui_scale;

        egui::Panel::top("menu_bar").show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(tr(TextKey::File), |ui| {
                    if menu_entry(ui, TextKey::OpenFileDialog, "Ctrl+O", true) {
                        action = Some(Action::OpenFile);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::OpenFolderDialog, "Ctrl+Shift+O", true) {
                        action = Some(Action::OpenFolder);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::OpenMinecraftSaveFolder, "", true) {
                        action = Some(Action::OpenMinecraft);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        TextKey::OpenInExplorer,
                        "Ctrl+Shift+E",
                        flags.open_explorer,
                    ) {
                        action = Some(Action::OpenInExplorer);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, TextKey::Save, "Ctrl+S", flags.save) {
                        action = Some(Action::Save);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::Refresh, "F5", flags.refresh) {
                        action = Some(Action::Refresh);
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button(tr(TextKey::RecentFiles), |ui| {
                        for (index, path) in recent_files.iter().enumerate() {
                            if ui
                                .button(
                                    renderer().format(TextKey::RecentPath, &[&(index + 1), &path]),
                                )
                                .clicked()
                            {
                                action = Some(Action::OpenPath(vec![path.clone()]));
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button(tr(TextKey::RecentFolders), |ui| {
                        for (index, path) in recent_dirs.iter().enumerate() {
                            if ui
                                .button(
                                    renderer().format(TextKey::RecentPath, &[&(index + 1), &path]),
                                )
                                .clicked()
                            {
                                action = Some(Action::OpenPath(vec![path.clone()]));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if menu_entry(ui, TextKey::Exit, "Alt+F4", true) {
                        action = Some(Action::Exit);
                        ui.close();
                    }
                });

                ui.menu_button(tr(TextKey::Edit), |ui| {
                    if menu_entry(ui, TextKey::Cut, "Ctrl+X", flags.cut) {
                        action = Some(Action::Cut);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::Copy, "Ctrl+C", flags.copy) {
                        action = Some(Action::Copy);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::Paste, "Ctrl+V", flags.paste) {
                        action = Some(Action::Paste);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, TextKey::Rename, "Ctrl+R", flags.rename) {
                        action = Some(Action::Rename);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::EditValue, "Ctrl+E", flags.edit) {
                        action = Some(Action::EditValue);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::Delete, "Delete", flags.delete) {
                        action = Some(Action::Delete);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, TextKey::MoveUp, "Ctrl+Up", flags.move_up) {
                        action = Some(Action::MoveUp);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::MoveDown, "Ctrl+Down", flags.move_down) {
                        action = Some(Action::MoveDown);
                        ui.close();
                    }
                });

                ui.menu_button(tr(TextKey::View), |ui| {
                    // Everything the app draws is in egui points, so one zoom
                    // factor resizes the text, the icons and the spacing
                    // together.  The choice is written to settings.ini.
                    if menu_entry(
                        ui,
                        TextKey::ZoomIn,
                        "Ctrl++",
                        ui_scale < settings::MAX_UI_SCALE,
                    ) {
                        action = Some(Action::ZoomIn);
                        ui.close();
                    }
                    if menu_entry(
                        ui,
                        TextKey::ZoomOut,
                        "Ctrl+-",
                        ui_scale > settings::MIN_UI_SCALE,
                    ) {
                        action = Some(Action::ZoomOut);
                        ui.close();
                    }
                    if menu_entry(
                        ui,
                        TextKey::ResetZoom,
                        "Ctrl+0",
                        (ui_scale - settings::DEFAULT_UI_SCALE).abs() > 0.0005,
                    ) {
                        action = Some(Action::ZoomReset);
                        ui.close();
                    }
                    ui.separator();
                    for percent in [100_u32, 125, 150, 175, 200] {
                        let scale = percent as f32 / 100.0;
                        let selected = (ui_scale - scale).abs() < 0.0005;
                        let label = if (scale - settings::DEFAULT_UI_SCALE).abs() < 0.0005 {
                            renderer().format(TextKey::DefaultZoom, &[&percent])
                        } else {
                            renderer().format(TextKey::ZoomPercent, &[&percent])
                        };
                        if ui.selectable_label(selected, label).clicked() {
                            action = Some(Action::SetUiScale(scale));
                            ui.close();
                        }
                    }
                });

                ui.menu_button(tr(TextKey::Search), |ui| {
                    if menu_entry(ui, TextKey::OpenFind, "Ctrl+F", flags.find) {
                        action = Some(Action::Find);
                        ui.close();
                    }
                    if menu_entry(ui, TextKey::FindNext, "F3", flags.find_next) {
                        action = Some(Action::FindNext);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, TextKey::OpenReplace, "Ctrl+H", true) {
                        action = Some(Action::Replace);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, TextKey::OpenChunkFinder, "", true) {
                        action = Some(Action::ChunkFinder);
                        ui.close();
                    }
                });

                ui.menu_button(tr(TextKey::Options), |ui| {
                    if menu_entry(ui, TextKey::Settings, "", true) {
                        action = Some(Action::Settings);
                        ui.close();
                    }
                });
                ui.menu_button(tr(TextKey::Help), |ui| {
                    if menu_entry(ui, TextKey::About, "F1", true) {
                        action = Some(Action::About);
                        ui.close();
                    }
                });
            });
        });

        if let Some(action) = action.filter(|_| self.jobs_idle()) {
            self.pending.push(action);
        }
    }

    pub(super) fn draw_toolbar(&mut self, root: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        let flags = &self.command_flags;
        let find_next_button = flags.find || flags.find_next;
        let icons = &self.icons;

        egui::Panel::top("toolbar").show(root, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if toolbar_button(
                    ui,
                    icons,
                    "folder-open-document",
                    TextKey::OpenNBTDataSource,
                    true,
                ) {
                    action = Some(Action::OpenFile);
                }
                if toolbar_button(ui, icons, "folder-open", TextKey::OpenFolder, true) {
                    action = Some(Action::OpenFolder);
                }
                if toolbar_button(ui, icons, "disk", TextKey::SaveAllModifiedTags, flags.save) {
                    action = Some(Action::Save);
                }
                if toolbar_button(
                    ui,
                    icons,
                    "arrow-circle-double-135",
                    TextKey::RefreshContentFromDisk,
                    flags.refresh,
                ) {
                    action = Some(Action::Refresh);
                }
                ui.separator();
                if toolbar_button(ui, icons, "scissors", TextKey::Cut, flags.cut) {
                    action = Some(Action::Cut);
                }
                if toolbar_button(ui, icons, "document-copy", TextKey::Copy, flags.copy) {
                    action = Some(Action::Copy);
                }
                if toolbar_button(ui, icons, "clipboard-paste", TextKey::Paste, flags.paste) {
                    action = Some(Action::Paste);
                }
                ui.separator();
                if toolbar_button(ui, icons, "pencil", TextKey::RenameTag, flags.rename) {
                    action = Some(Action::Rename);
                }
                if toolbar_button(ui, icons, "edit-code", TextKey::EditTagValue, flags.edit) {
                    action = Some(Action::EditValue);
                }
                if toolbar_button(ui, icons, "cross", TextKey::DeleteTag, flags.delete) {
                    action = Some(Action::Delete);
                }
                ui.separator();
                let tooltips = [
                    TextKey::AddByteTag,
                    TextKey::AddShortTag,
                    TextKey::AddIntTag,
                    TextKey::AddLongTag,
                    TextKey::AddFloatTag,
                    TextKey::AddDoubleTag,
                    TextKey::AddByteArrayTag,
                    TextKey::AddIntArrayTag,
                    TextKey::AddLongArrayTag,
                    TextKey::AddStringTag,
                    TextKey::AddListTag,
                    TextKey::AddCompoundTag,
                ];
                let icon_names = [
                    "document-attribute-b",
                    "document-attribute-s",
                    "document-attribute-i",
                    "document-attribute-l",
                    "document-attribute-f",
                    "document-attribute-d",
                    "edit-code",
                    "edit-code-i",
                    "edit-code-l",
                    "edit-small-caps",
                    "edit-list",
                    "box",
                ];
                for (index, tag_type) in CREATE_TAG_ORDER.iter().enumerate() {
                    if toolbar_button(
                        ui,
                        icons,
                        icon_names[index],
                        tooltips[index],
                        flags.create[index],
                    ) {
                        action = Some(Action::CreateTag(*tag_type));
                    }
                }
                ui.separator();
                if toolbar_button(
                    ui,
                    icons,
                    "binocular",
                    TextKey::FindOrFindNext,
                    find_next_button,
                ) {
                    action = Some(Action::FindNext);
                }
            });
        });

        if let Some(action) = action.filter(|_| self.jobs_idle()) {
            self.pending.push(action);
        }
    }
}
