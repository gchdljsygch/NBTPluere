//! NBTExplorer GUI (Rust + egui port of the WinForms application).
//!
//! Layout and flows follow the original: menu bar, icon toolbar and the NBT
//! tree.  Editing dialogs, validation messages and clipboard handling reuse the
//! strings from `NBTExplorer/Windows/*`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chunk_finder;
mod dialogs;
mod hex_editor;
mod icons;
mod replace_view;
mod settings;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use eframe::egui::{
    self, emath::GuiRounding, Align, Color32, FontId, Key, Pos2, Rect, Sense, Vec2,
};
use nbt_model::format::numfmt::{parse_f32_checked, parse_f64_checked, FloatParseError};
use nbt_model::search;
use nbt_model::shared::{deserialize_tag_from_bytes, serialize_tag_to_bytes, tag_type, TagValue};
use nbt_model::{
    deep_copy_shared, natural_compare, ClipboardData, NodeId, NodeKind, NodeStore, SharedTag,
    TagType,
};

use chunk_finder::ChunkFinderState;
use dialogs::{
    CreateTagState, EditNameState, EditStringState, EditValueState, FindState, MessageBoxOutcome,
    MessageBoxState, Outcome, RenameTarget,
};
use hex_editor::HexEditorState;
use replace_view::{ReplaceAction, ReplaceWindow};

const APP_TITLE: &str = "NBTExplorer";
/// Client size of the WinForms original at 100% scale, in egui points.
const WINDOW_SIZE: [f32; 2] = [619.0, 423.0];
const MIN_WINDOW_SIZE: [f32; 2] = [320.0, 200.0];
const ROW_HEIGHT: f32 = 18.0;
/// Left padding of a tree row, before the depth indentation.
const TREE_ROW_PADDING: f32 = 4.0;
/// Indent added by one tree depth level; also the width of the expander gutter.
const TREE_INDENT: f32 = 14.0;
/// Side length of the `+`/`−` expander box drawn for expandable rows.
const TREE_EXPANDER_SIZE: f32 = 9.0;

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

// ----------------------------------------------------------------------
// Commands
// ----------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Action {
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
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetUiScale(f32),
    Exit,
}

#[derive(Clone, Debug)]
enum Pending {
    OpenFileDialog,
    OpenFolderDialog,
    OpenPaths(Vec<String>),
    OpenMinecraft,
    Refresh(NodeId),
    Exit,
}

enum Dialog {
    EditName(EditNameState),
    EditString(EditStringState),
    EditValue(EditValueState),
    CreateTag(CreateTagState),
    Find(FindState),
    Hex(HexEditorState),
    ChunkFinder(ChunkFinderState),
    About,
}

struct SearchSession {
    root: NodeId,
    results: Vec<Vec<String>>,
    index: usize,
}

struct App {
    store: NodeStore,
    icons: icons::Icons,
    settings: settings::Settings,
    /// Interface scale currently applied to the egui context.
    ui_scale: f32,

    selected: Vec<NodeId>,
    primary: Option<NodeId>,
    anchor: Option<NodeId>,
    visible: Vec<(NodeId, usize)>,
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
}

impl App {
    fn new(icons: icons::Icons, settings: settings::Settings) -> App {
        let ui_scale = settings.ui_scale;
        App {
            store: NodeStore::new(),
            icons,
            settings,
            ui_scale,
            selected: Vec::new(),
            primary: None,
            anchor: None,
            visible: Vec::new(),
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
        }
    }

    // ------------------------------------------------------------------
    // Document handling
    // ------------------------------------------------------------------

    fn open_paths(&mut self, paths: Vec<String>) {
        let fail_count = self.store.open_paths(&paths);
        for path in &paths {
            let path_ref = Path::new(path);
            if path_ref.is_dir() {
                settings::Settings::add_recent(&mut self.settings.recent_directories, path);
            } else if path_ref.is_file() {
                settings::Settings::add_recent(&mut self.settings.recent_files, path);
            }
        }
        self.settings.save();
        self.selected.clear();
        self.primary = None;
        self.anchor = None;

        if fail_count > 0 {
            self.show_message("", "One or more selected files failed to open.");
        }
        if let Some(&first) = self.store.roots().first() {
            if let Err(error) = self.store.expand(first) {
                self.show_message("", &error);
            }
        }
    }

    fn open_minecraft_directory(&mut self) {
        let mut roaming = std::env::var("APPDATA").unwrap_or_default();
        if !Path::new(&roaming).is_dir() {
            roaming = std::env::var("USERPROFILE")
                .map(|profile| format!("{profile}\\AppData\\Roaming"))
                .unwrap_or_default();
        }
        let mut saves = std::path::PathBuf::from(roaming)
            .join(".minecraft")
            .join("saves");
        if !saves.is_dir() {
            // .NET Framework resolves SpecialFolder.MyComputer to an empty
            // string, so the original opens an empty path and shows a tree with
            // no nodes.
            saves = std::path::PathBuf::new();
        }
        self.open_paths(vec![saves.to_string_lossy().into_owned()]);
    }

    fn save_all(&mut self) {
        if let Err(error) = self.store.save_all_roots() {
            self.show_message("", &error);
        }
    }

    fn confirm(&mut self, suffix: &str, pending: Pending) {
        if self.store.has_modifications() {
            self.message = Some(MessageBoxState {
                title: "Unsaved Changes".to_string(),
                message: format!("You currently have unsaved changes.  {suffix}"),
                ok_cancel: true,
            });
            self.message_ok = Some(pending);
        } else {
            self.execute_pending(pending);
        }
    }

    fn execute_pending(&mut self, pending: Pending) {
        match pending {
            Pending::OpenFileDialog => {
                let files = rfd::FileDialog::new()
                    .add_filter("All Files", &["*"])
                    .add_filter(
                        "NBT Files (*.dat, *.schematic)",
                        &["dat", "nbt", "schematic"],
                    )
                    .add_filter("Region Files (*.mca, *.mcr)", &["mca", "mcr"])
                    .pick_files();
                if let Some(files) = files {
                    let paths = files
                        .into_iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect();
                    self.open_paths(paths);
                }
            }
            Pending::OpenFolderDialog => {
                let mut dialog = rfd::FileDialog::new();
                if let Some(start) = self.settings.open_folder_path.as_ref() {
                    dialog = dialog.set_directory(start);
                }
                if let Some(folder) = dialog.pick_folder() {
                    let text = folder.to_string_lossy().into_owned();
                    self.settings.open_folder_path = Some(text.clone());
                    self.open_paths(vec![text]);
                }
            }
            Pending::OpenPaths(paths) => self.open_paths(paths),
            Pending::OpenMinecraft => self.open_minecraft_directory(),
            Pending::Refresh(node) => {
                if self.store.refresh(node) {
                    self.expand_to_edge(node);
                }
            }
            Pending::Exit => {
                self.settings.save();
                self.close_requested = true;
            }
        }
    }

    fn expand_to_edge(&mut self, node: NodeId) {
        if !self.store.is_expanded(node) {
            return;
        }
        for child in self.store.children(node).to_vec() {
            self.expand_to_edge(child);
        }
    }

    // ------------------------------------------------------------------
    // Messages
    // ------------------------------------------------------------------

    fn show_message(&mut self, title: &str, message: &str) {
        self.message = Some(MessageBoxState {
            title: title.to_string(),
            message: message.to_string(),
            ok_cancel: false,
        });
        self.message_ok = None;
    }

    // ------------------------------------------------------------------
    // Command handling
    // ------------------------------------------------------------------

    fn handle(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::OpenFile => self.confirm("Open new file anyway?", Pending::OpenFileDialog),
            Action::OpenFolder => {
                self.confirm("Open new folder anyway?", Pending::OpenFolderDialog)
            }
            Action::OpenMinecraft => {
                self.confirm("Open Minecraft save folder anyway?", Pending::OpenMinecraft)
            }
            Action::OpenPath(paths) => {
                self.confirm("Open the selected paths anyway?", Pending::OpenPaths(paths))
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
                        self.confirm("Refresh data anyway?", Pending::Refresh(node));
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
                self.dialog = Some(Dialog::ChunkFinder(ChunkFinderState::new(self.primary)));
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
            Action::Exit => {
                if self.store.has_modifications() {
                    self.message = Some(MessageBoxState {
                        title: "Unsaved Changes".to_string(),
                        message: "You currently have unsaved changes.  Close anyway?".to_string(),
                        ok_cancel: true,
                    });
                    self.message_ok = Some(Pending::Exit);
                } else {
                    self.settings.save();
                    self.close_requested = true;
                }
            }
        }
        if self.close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Applies a new interface scale (egui zoom factor) and stores it, so the
    /// size survives a restart.  Everything the app draws - fonts, icons,
    /// paddings and hit targets - is in egui points and scales with it.
    fn set_ui_scale(&mut self, scale: f32, ctx: &egui::Context) {
        let scale = settings::clamp_ui_scale(scale);
        if (scale - self.ui_scale).abs() < 0.0005 {
            return;
        }
        self.ui_scale = scale;
        ctx.set_zoom_factor(scale);
        self.settings.ui_scale = scale;
        self.settings.save();
    }

    fn open_in_explorer(&mut self, path: &Path) {
        let result = if cfg!(windows) {
            std::process::Command::new("explorer").arg(path).spawn()
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(path).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(path).spawn()
        };
        if let Err(error) = result {
            let text = error.to_string();
            self.show_message("Can't open directory", &text);
        }
    }

    fn delete_selection(&mut self) {
        // Batch deletion elides children whose ancestor is also selected.
        let mut targets: Vec<NodeId> = Vec::new();
        for &node in &self.selected {
            let mut parent = self.store.parent(node);
            let mut has_selected_ancestor = false;
            while let Some(id) = parent {
                if self.selected.contains(&id) {
                    has_selected_ancestor = true;
                    break;
                }
                parent = self.store.parent(id);
            }
            if !has_selected_ancestor {
                targets.push(node);
            }
        }
        let mut changed = false;
        for node in targets {
            if self.store.is_alive(node) && self.store.delete_node(node) {
                changed = true;
            }
        }
        if changed {
            self.selected.retain(|&node| self.store.is_alive(node));
            if let Some(primary) = self.primary {
                if !self.store.is_alive(primary) {
                    self.primary = self.selected.first().copied();
                }
            }
        }
    }

    fn move_selection(&mut self, offset: i32) {
        if let Some(node) = self.primary {
            if self.store.change_relative_position(node, offset) {
                self.scroll_to = Some(node);
            }
        }
    }

    fn begin_rename(&mut self) {
        let Some(node) = self.primary else {
            return;
        };
        if !self.store.can_rename_node(node) {
            return;
        }
        if let NodeKind::NbtFile { tree, .. } = self.store.kind(node) {
            let name = tree
                .as_ref()
                .map(|tree| tree.name.clone())
                .unwrap_or_default();
            self.dialog = Some(Dialog::EditName(EditNameState::new(
                name,
                true,
                Vec::new(),
                RenameTarget::NbtFileRoot(node),
            )));
            return;
        }
        let Some(name) = self.store.node_name(node) else {
            return;
        };
        let Some(parent) = self.store.parent(node) else {
            return;
        };
        let invalid = self
            .store
            .compound_tag(parent)
            .map(|compound| {
                if let TagValue::Compound(map) = &*compound.borrow() {
                    map.keys()
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
        self.dialog = Some(Dialog::EditName(EditNameState::new(
            name,
            false,
            invalid,
            RenameTarget::Tag(node),
        )));
    }

    fn begin_edit(&mut self) {
        let Some(node) = self.primary else {
            return;
        };
        if !self.store.can_edit_node(node) {
            return;
        }
        let Some(tag) = self.store.tag_node_of(node) else {
            return;
        };
        let tag_type = tag_type(&tag);
        match tag_type {
            TagType::String => {
                let value = match &*tag.borrow() {
                    TagValue::String(value) => value.clone(),
                    _ => String::new(),
                };
                self.dialog = Some(Dialog::EditString(EditStringState {
                    value,
                    target: node,
                }));
            }
            TagType::ByteArray | TagType::ShortArray | TagType::IntArray | TagType::LongArray => {
                let Some((bytes, bytes_per_elem)) = self.store.array_bytes(node) else {
                    return;
                };
                let name = self.store.node_name(node).unwrap_or_default();
                self.dialog = Some(Dialog::Hex(HexEditorState::new(
                    node,
                    &name,
                    bytes,
                    bytes_per_elem,
                )));
            }
            _ => {
                let text = match &*tag.borrow() {
                    TagValue::Byte(value) => value.to_string(),
                    TagValue::Short(value) => value.to_string(),
                    TagValue::Int(value) => value.to_string(),
                    TagValue::Long(value) => value.to_string(),
                    TagValue::Float(value) => nbt_model::format::numfmt::format_g_f32(*value),
                    TagValue::Double(value) => nbt_model::format::numfmt::format_g_f64(*value),
                    _ => return,
                };
                self.dialog = Some(Dialog::EditValue(EditValueState {
                    text,
                    target: node,
                    tag_type,
                }));
            }
        }
    }

    fn begin_create_tag(&mut self, tag_type: TagType) {
        let Some(container) = self.primary else {
            return;
        };
        if !self.store.can_create_tag(container, tag_type) {
            return;
        }
        // Lists create their default tag directly, without a dialog.
        if self.store.list_value_type(container).is_some() {
            if let Err(error) = self.store.create_tag(container, tag_type, None) {
                self.show_message("", &error);
            }
            return;
        }
        let invalid = self
            .store
            .compound_tag(container)
            .map(|compound| {
                if let TagValue::Compound(map) = &*compound.borrow() {
                    map.keys()
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
        self.dialog = Some(Dialog::CreateTag(CreateTagState {
            tag_type,
            name: String::new(),
            size: String::new(),
            invalid_names: invalid,
            target: container,
        }));
    }

    fn set_clipboard(&mut self, data: ClipboardData) {
        if let Some(board) = self.clipboard.as_mut() {
            let _ = board.set_text(encode_clipboard(&data));
        }
        self.clipboard_data = Some(data);
    }

    fn read_clipboard(&mut self) {
        let Some(board) = self.clipboard.as_mut() else {
            return;
        };
        let Ok(text) = board.get_text() else {
            return;
        };
        if let Some(data) = decode_clipboard(&text) {
            self.clipboard_data = Some(data);
        }
    }

    // ------------------------------------------------------------------
    // Search
    // ------------------------------------------------------------------

    fn begin_find(&mut self) {
        let Some(node) = self.primary else {
            return;
        };
        if !self.store.can_search_node(node) {
            return;
        }
        self.dialog = Some(Dialog::Find(FindState {
            name: String::new(),
            value: String::new(),
            check_name: false,
            check_value: false,
            root: node,
        }));
    }

    fn start_search(&mut self, root: NodeId, name: String, value: String) {
        let mut results: Vec<Vec<String>> = Vec::new();
        {
            let mut test = |store: &mut NodeStore, node: NodeId| {
                search::matches_name_value(store, node, Some(&name), Some(&value))
            };
            let mut discover = |store: &mut NodeStore, node: NodeId| {
                let path = relative_path_names(store, root, node);
                if !results.contains(&path) {
                    results.push(path);
                }
            };
            let mut collapse = |_store: &mut NodeStore, _node: NodeId| {};
            search::walk(
                &mut self.store,
                root,
                false,
                &mut test,
                &mut discover,
                &mut collapse,
            );
        }
        if results.is_empty() {
            self.search_session = None;
            self.show_message("", "End of results");
            return;
        }
        self.search_session = Some(SearchSession {
            root,
            results,
            index: 0,
        });
        self.show_search_result();
    }

    fn show_search_result(&mut self) {
        let Some(session) = self.search_session.as_mut() else {
            return;
        };
        if session.index >= session.results.len() {
            self.search_session = None;
            self.show_message("", "End of results");
            return;
        }
        let root = session.root;
        let path = session.results[session.index].clone();
        session.index += 1;
        if let Some(node) = resolve_relative_path(&mut self.store, root, &path) {
            self.select_single(node);
            self.scroll_to = Some(node);
        }
    }

    fn find_next(&mut self) {
        if self.search_session.is_some() {
            self.show_search_result();
        } else {
            self.begin_find();
        }
    }

    // ------------------------------------------------------------------
    // Selection helpers
    // ------------------------------------------------------------------

    fn select_single(&mut self, node: NodeId) {
        self.selected.clear();
        self.selected.push(node);
        self.primary = Some(node);
        self.anchor = Some(node);
    }

    fn single(&self) -> Option<NodeId> {
        if self.selected.len() == 1 {
            self.primary
        } else {
            None
        }
    }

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

    // ------------------------------------------------------------------
    // Tree drawing
    // ------------------------------------------------------------------

    fn sorted_children(&self, id: NodeId) -> Vec<NodeId> {
        let mut children = self.store.children(id).to_vec();
        // TAG_LIST children keep their insertion (index) order.
        if self.store.is_ordered_container(id) {
            return children;
        }
        children.sort_by(|&left, &right| self.compare_nodes(left, right));
        children
    }

    fn compare_nodes(&self, left: NodeId, right: NodeId) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let left_is_tag = self.store.is_tag_node(left);
        let right_is_tag = self.store.is_tag_node(right);
        if !left_is_tag || !right_is_tag {
            let order_left = if matches!(self.store.kind(left), NodeKind::Directory { .. }) {
                0
            } else {
                1
            };
            let order_right = if matches!(self.store.kind(right), NodeKind::Directory { .. }) {
                0
            } else {
                1
            };
            return order_left.cmp(&order_right).then_with(|| {
                natural_compare(
                    &self.store.node_display(left),
                    &self.store.node_display(right),
                )
            });
        }

        fn order_for_tag(tag: TagType) -> u8 {
            match tag {
                TagType::Compound => 0,
                TagType::List => 1,
                TagType::Byte
                | TagType::Short
                | TagType::Int
                | TagType::Long
                | TagType::Float
                | TagType::Double
                | TagType::String => 2,
                _ => 3,
            }
        }

        let left_order = self.store.tag_type_of(left).map(order_for_tag).unwrap_or(3);
        let right_order = self
            .store
            .tag_type_of(right)
            .map(order_for_tag)
            .unwrap_or(3);
        match left_order.cmp(&right_order) {
            Ordering::Equal => natural_compare(
                &self.store.node_display(left),
                &self.store.node_display(right),
            ),
            other => other,
        }
    }

    fn collect_visible(&self, id: NodeId, depth: usize, out: &mut Vec<(NodeId, usize)>) {
        out.push((id, depth));
        if self.store.is_expanded(id) {
            for child in self.sorted_children(id) {
                self.collect_visible(child, depth + 1, out);
            }
        }
    }

    fn icon_for_node(&self, id: NodeId) -> &'static str {
        match self.store.kind(id) {
            NodeKind::Directory { .. } => "folder-open",
            NodeKind::NbtFile { .. } => "wooden-box",
            NodeKind::RegionFile { .. } | NodeKind::CubicRegion { .. } => "block",
            NodeKind::RegionChunk { .. } => "box",
            NodeKind::Tag { tag } => match tag_type(tag) {
                TagType::Byte => "document-attribute-b",
                TagType::Short => "document-attribute-s",
                TagType::Int => "document-attribute-i",
                TagType::Long => "document-attribute-l",
                TagType::Float => "document-attribute-f",
                TagType::Double => "document-attribute-d",
                TagType::ByteArray => "edit-code",
                TagType::IntArray => "edit-code-i",
                TagType::ShortArray => "edit-code-s",
                TagType::LongArray => "edit-code-l",
                TagType::String => "edit-small-caps",
                TagType::List => "edit-list",
                TagType::Compound => "box",
                TagType::End => "question-white",
            },
        }
    }

    fn toggle_expand(&mut self, node: NodeId) {
        if self.store.is_expanded(node) {
            if !self.store.is_modified(node) {
                self.store.collapse(node);
            }
        } else if let Err(error) = self.store.expand(node) {
            self.show_message("", &error);
        }
    }

    fn expand_tree(&mut self, node: NodeId) {
        if self.store.expand(node).is_err() {
            return;
        }
        for child in self.store.children(node).to_vec() {
            self.expand_tree(child);
        }
    }

    fn draw_tree(&mut self, root: &mut egui::Ui) {
        self.selected.retain(|&node| self.store.is_alive(node));
        if let Some(primary) = self.primary {
            if !self.store.is_alive(primary) {
                self.primary = self.selected.first().copied();
            }
        }

        let mut visible = Vec::new();
        for root in self.store.roots().to_vec() {
            self.collect_visible(root, 0, &mut visible);
        }
        self.visible = visible;

        egui::CentralPanel::default().show(root, |ui| {
            let row_count = self.visible.len();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, row_count, |ui, range| {
                    for index in range {
                        let (node, depth) = self.visible[index];
                        self.draw_row(ui, index, node, depth);
                    }
                });
        });
    }

    /// Draws the expand/collapse box of one tree row: the small `+`/`−` box the
    /// WinForms original shows (`TreeView.ShowPlusMinus`).
    ///
    /// The box is painted from shapes rather than from the `▶`/`▼` characters,
    /// because the bundled fonts have no glyph for those code points: epaint
    /// falls back to the `.notdef` "tofu" box, which reads as a missing
    /// indicator instead of an expander.
    fn draw_expander(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
        let pixels_per_point = painter.ctx().pixels_per_point();
        let rect = Rect::from_center_size(center, Vec2::splat(TREE_EXPANDER_SIZE))
            .round_to_pixels(pixels_per_point);
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );

        // The horizontal arm is the `−`; the vertical one turns it into a `+`.
        let inset = 2.0;
        let arm = |min: Pos2, max: Pos2| {
            painter.rect_filled(
                Rect::from_min_max(min, max).round_to_pixels(pixels_per_point),
                0.0,
                color,
            );
        };
        let center = rect.center();
        arm(
            Pos2::new(rect.left() + inset, center.y - 0.5),
            Pos2::new(rect.right() - inset, center.y + 0.5),
        );
        if !expanded {
            arm(
                Pos2::new(center.x - 0.5, rect.top() + inset),
                Pos2::new(center.x + 0.5, rect.bottom() - inset),
            );
        }
    }

    fn draw_row(&mut self, ui: &mut egui::Ui, index: usize, node: NodeId, depth: usize) {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
        if self.scroll_to == Some(node) {
            ui.scroll_to_rect(rect, Some(Align::Center));
            self.scroll_to = None;
        }

        let selected = self.selected.contains(&node);
        let text_color = if selected {
            Color32::WHITE
        } else {
            ui.visuals().text_color()
        };
        let has_children =
            self.store.has_unexpanded_children(node) || !self.store.children(node).is_empty();
        let expanded = self.store.is_expanded(node);

        // One geometry for both painting and hit-testing, so the box the user
        // sees is exactly the box that responds to clicks.
        let gutter_left = rect.left() + TREE_ROW_PADDING + depth as f32 * TREE_INDENT;
        let expander_center = Pos2::new(gutter_left + TREE_EXPANDER_SIZE * 0.5, rect.center().y);
        let expander_hit =
            Rect::from_center_size(expander_center, Vec2::splat(TREE_INDENT)).intersect(rect);
        // Positions are taken from the row's own response, so they are in the
        // same space as `rect` and `expander_hit`.
        let expander_hovered = response
            .hover_pos()
            .map(|position| expander_hit.contains(position))
            .unwrap_or(false);
        let expander_clicked = response
            .interact_pointer_pos()
            .map(|position| expander_hit.contains(position))
            .unwrap_or(false);

        {
            let painter = ui.painter();
            if selected {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(0, 120, 215));
            } else if response.hovered() {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(229, 243, 255));
            }

            if has_children {
                let expander_color = if selected {
                    Color32::WHITE
                } else if expander_hovered {
                    ui.visuals().widgets.hovered.fg_stroke.color
                } else {
                    ui.visuals().weak_text_color()
                };
                Self::draw_expander(painter, expander_center, expanded, expander_color);
            }

            let mut x = gutter_left + TREE_INDENT;

            if let Some(texture) = self.icons.get(self.icon_for_node(node)) {
                let icon_rect =
                    Rect::from_min_size(Pos2::new(x, rect.center().y - 8.0), Vec2::new(16.0, 16.0));
                painter.image(
                    texture.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            x += 20.0;

            painter.text(
                Pos2::new(x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                self.store.node_display(node),
                FontId::proportional(13.0),
                text_color,
            );
        }

        if response.clicked() {
            let modifiers = ui.input(|input| input.modifiers);
            if expander_clicked && has_children {
                self.select_single(node);
                self.toggle_expand(node);
            } else if modifiers.command {
                if selected {
                    self.selected.retain(|&id| id != node);
                    if self.primary == Some(node) {
                        self.primary = self.selected.last().copied();
                    }
                } else {
                    self.selected.push(node);
                    self.primary = Some(node);
                }
                self.anchor = Some(node);
            } else if modifiers.shift {
                if let Some(anchor) = self.anchor {
                    if let Some(from) = self.visible.iter().position(|&(id, _)| id == anchor) {
                        let (start, end) = if from <= index {
                            (from, index)
                        } else {
                            (index, from)
                        };
                        for &(id, _) in &self.visible[start..=end] {
                            if !self.selected.contains(&id) {
                                self.selected.push(id);
                            }
                        }
                    }
                }
                self.primary = Some(node);
            } else {
                self.select_single(node);
            }
        }

        if response.double_clicked() {
            self.select_single(node);
            self.pending.push(Action::EditValue);
        }
        if response.secondary_clicked() {
            self.select_single(node);
        }

        let mut row_command: Option<RowCommand> = None;
        let has_children =
            self.store.has_unexpanded_children(node) || !self.store.children(node).is_empty();
        let has_context_menu = has_children
            || self.store.can_reorder_node(node)
            || matches!(self.store.kind(node), NodeKind::Directory { .. });
        if has_context_menu {
            response.context_menu(|ui| {
                let has_children = self.store.has_unexpanded_children(node)
                    || !self.store.children(node).is_empty();
                if has_children {
                    if self.store.is_expanded(node) {
                        let collapse = egui::RichText::new("Collapse").strong();
                        if ui.button(collapse).clicked() {
                            row_command = Some(RowCommand::Collapse);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Expand Children").clicked() {
                            row_command = Some(RowCommand::ExpandChildren);
                            ui.close();
                        }
                        if ui.button("Expand Tree").clicked() {
                            row_command = Some(RowCommand::ExpandTree);
                            ui.close();
                        }
                    } else if ui.button(egui::RichText::new("Expand").strong()).clicked() {
                        row_command = Some(RowCommand::Expand);
                        ui.close();
                    }
                }
                if self.store.can_reorder_node(node) {
                    if ui
                        .add_enabled(
                            self.store.can_move_node_up(node),
                            egui::Button::new("Move Up"),
                        )
                        .clicked()
                    {
                        row_command = Some(RowCommand::MoveUp);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.store.can_move_node_down(node),
                            egui::Button::new("Move Down"),
                        )
                        .clicked()
                    {
                        row_command = Some(RowCommand::MoveDown);
                        ui.close();
                    }
                }
                if matches!(self.store.kind(node), NodeKind::Directory { .. }) {
                    if ui.button("Open in Explorer").clicked() {
                        row_command = Some(RowCommand::OpenExplorer);
                        ui.close();
                    }
                }
            });
        }

        match row_command {
            Some(RowCommand::Collapse) => {
                if !self.store.is_modified(node) {
                    self.store.collapse(node);
                }
            }
            Some(RowCommand::Expand) => self.toggle_expand(node),
            Some(RowCommand::ExpandChildren) => {
                let _ = self.store.expand(node);
                for child in self.store.children(node).to_vec() {
                    let _ = self.store.expand(child);
                }
            }
            Some(RowCommand::ExpandTree) => self.expand_tree(node),
            Some(RowCommand::MoveUp) => self.pending.push(Action::MoveUp),
            Some(RowCommand::MoveDown) => self.pending.push(Action::MoveDown),
            Some(RowCommand::OpenExplorer) => self.pending.push(Action::OpenInExplorer),
            None => {}
        }
    }

    // ------------------------------------------------------------------
    // UI state for menus/toolbar
    // ------------------------------------------------------------------

    fn state_flags(&self) -> StateFlags {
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
}

struct StateFlags {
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

enum TreeKeyAction {
    Move(i32),
    Left,
    Right,
    Home,
    End,
}

enum RowCommand {
    Collapse,
    Expand,
    ExpandChildren,
    ExpandTree,
    MoveUp,
    MoveDown,
    OpenExplorer,
}

// ----------------------------------------------------------------------
// Clipboard encoding (portable replacement for the .NET BinaryFormatter
// payload the original puts on the Windows clipboard).
// ----------------------------------------------------------------------

fn encode_clipboard(data: &ClipboardData) -> String {
    let bytes = serialize_tag_to_bytes(&data.tag).unwrap_or_default();
    let name = data.name.clone().unwrap_or_default();
    format!(
        "NBTExplorer1:{}:{}",
        base64_encode(name.as_bytes()),
        base64_encode(&bytes)
    )
}

fn decode_clipboard(text: &str) -> Option<ClipboardData> {
    let rest = text.trim().strip_prefix("NBTExplorer1:")?;
    let (name_b64, data_b64) = rest.split_once(':')?;
    let name_bytes = base64_decode(name_b64)?;
    let data_bytes = base64_decode(data_b64)?;
    let tag = deserialize_tag_from_bytes(&data_bytes)?;
    Some(ClipboardData {
        name: Some(String::from_utf8_lossy(&name_bytes).into_owned()),
        tag: deep_copy_shared(&tag),
    })
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3F] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(triple >> 6) as usize & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[triple as usize & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut values = Vec::new();
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        values.push(value);
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() > 3 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    Some(out)
}

enum ReplaceFindResult {
    Found(NodeId),
    End,
    None,
}

fn node_or_root(store: &NodeStore) -> NodeId {
    store.roots().first().copied().unwrap_or(0)
}

fn ensure_rule_matches(store: &mut NodeStore, window: &mut ReplaceWindow) {
    if window.matches.is_some() {
        return;
    }
    let Some(root) = window.search_root else {
        window.matches = Some(Vec::new());
        return;
    };
    let rule = window.rules.clone();
    let mut results: Vec<Vec<String>> = Vec::new();
    {
        let mut test = |store: &mut NodeStore, node: NodeId| {
            let mut matched = Vec::new();
            search::matches_rule(store, node, &rule, &mut matched)
        };
        let mut discover = |store: &mut NodeStore, node: NodeId| {
            let path = relative_path_names(store, root, node);
            if !results.contains(&path) {
                results.push(path);
            }
        };
        let mut collapse = |_store: &mut NodeStore, _node: NodeId| {};
        search::walk(store, root, false, &mut test, &mut discover, &mut collapse);
    }
    window.matches = Some(results);
    window.match_index = 0;
    window.current = None;
}

fn replace_find_next_impl(store: &mut NodeStore, window: &mut ReplaceWindow) -> ReplaceFindResult {
    ensure_rule_matches(store, window);
    let Some(root) = window.search_root else {
        return ReplaceFindResult::None;
    };
    let Some(matches) = window.matches.as_ref() else {
        return ReplaceFindResult::None;
    };
    if window.match_index >= matches.len() {
        return ReplaceFindResult::End;
    }
    let path = matches[window.match_index].clone();
    window.match_index += 1;
    window.current = Some(path.clone());
    match resolve_relative_path(store, root, &path) {
        Some(node) => ReplaceFindResult::Found(node),
        None => ReplaceFindResult::None,
    }
}

fn replace_at(store: &mut NodeStore, window: &ReplaceWindow, node: NodeId) -> bool {
    let mut matched = Vec::new();
    if !search::matches_rule(store, node, &window.rules, &mut matched) {
        return false;
    }
    let names: Vec<String> = window
        .replacements
        .iter()
        .map(|replacement| replacement.name.clone())
        .collect();
    for child in matched {
        let delete = window.delete_tags
            || store
                .node_name(child)
                .map(|name| names.iter().any(|candidate| *candidate == name))
                .unwrap_or(false);
        if delete {
            store.delete_node(child);
        }
    }
    for replacement in &window.replacements {
        store.add_named_tag_copy(node, &replacement.name, &replacement.tag);
    }
    store.sync_tag(node);
    true
}

fn relative_path_names(store: &NodeStore, root: NodeId, node: NodeId) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = node;
    while current != root {
        names.push(store.node_path_name(current));
        match store.parent(current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    names.reverse();
    names
}

fn resolve_relative_path(store: &mut NodeStore, root: NodeId, names: &[String]) -> Option<NodeId> {
    let mut current = root;
    for name in names {
        let _ = store.expand(current);
        let children = store.children(current).to_vec();
        current = children
            .into_iter()
            .find(|&child| store.node_path_name(child) == *name)?;
    }
    Some(current)
}

// ----------------------------------------------------------------------
// Dialog application
// ----------------------------------------------------------------------

impl App {
    fn draw_replace_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.replace_window.take() else {
            return;
        };
        let action = window.show(ctx, &self.store);
        let mut keep = true;
        match action {
            ReplaceAction::None => {}
            ReplaceAction::Cancel => keep = false,
            ReplaceAction::FindNext => self.replace_find_next(&mut window),
            ReplaceAction::Replace => {
                if let Some(path) = window.current.clone() {
                    let root = window
                        .search_root
                        .unwrap_or_else(|| node_or_root(&self.store));
                    if let Some(node) = resolve_relative_path(&mut self.store, root, &path) {
                        if replace_at(&mut self.store, &window, node) {
                            let _ = self.store.expand(node);
                        }
                    }
                }
            }
            ReplaceAction::ReplaceAll => self.replace_all(&mut window),
        }
        if keep {
            self.replace_window = Some(window);
        }
    }

    fn replace_find_next(&mut self, window: &mut ReplaceWindow) {
        match replace_find_next_impl(&mut self.store, window) {
            ReplaceFindResult::Found(node) => {
                self.select_single(node);
                let _ = self.store.expand(node);
                self.scroll_to = Some(node);
            }
            ReplaceFindResult::End => {
                // SearchWorker keeps its terminated state in the original, so
                // repeated Find Next clicks keep reporting the end until the
                // search root changes or the window is closed.
                self.show_message("", "End of Results");
            }
            ReplaceFindResult::None => {}
        }
    }

    fn replace_all(&mut self, window: &mut ReplaceWindow) {
        ensure_rule_matches(&mut self.store, window);
        let matches = window.matches.clone().unwrap_or_default();
        let Some(root) = window.search_root else {
            return;
        };
        for path in matches {
            if let Some(node) = resolve_relative_path(&mut self.store, root, &path) {
                replace_at(&mut self.store, window, node);
            }
        }
        window.reset_search();
        self.show_message("", "End of Results");
    }

    fn draw_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut dialog) = self.dialog.take() {
            let mut keep_open = true;
            match &mut dialog {
                Dialog::EditName(state) => {
                    let outcome = state.show(ctx);
                    if outcome == Outcome::Ok {
                        keep_open = !self.apply_edit_name(state);
                    } else if outcome == Outcome::Cancel {
                        keep_open = false;
                    }
                }
                Dialog::EditString(state) => {
                    let outcome = state.show(ctx);
                    if outcome == Outcome::Ok {
                        let value = state.value.trim().to_string();
                        if self.store.set_string_value(state.target, &value) {
                            keep_open = false;
                        }
                    } else if outcome == Outcome::Cancel {
                        keep_open = false;
                    }
                }
                Dialog::EditValue(state) => {
                    let outcome = state.show(ctx);
                    if outcome == Outcome::Ok {
                        match apply_edit_value(&mut self.store, state) {
                            Ok(()) => keep_open = false,
                            Err(message) => self.show_message("", &message),
                        }
                    } else if outcome == Outcome::Cancel {
                        keep_open = false;
                    }
                }
                Dialog::CreateTag(state) => {
                    let outcome = state.show(ctx);
                    if outcome == Outcome::Ok {
                        match self.apply_create_tag(state) {
                            Ok(()) => keep_open = false,
                            Err(message) => self.show_message("", &message),
                        }
                    } else if outcome == Outcome::Cancel {
                        keep_open = false;
                    }
                }
                Dialog::Find(state) => {
                    let outcome = state.show(ctx);
                    if outcome == Outcome::Ok {
                        let root = state.root;
                        let name = state.name.clone();
                        let value = state.value.clone();
                        keep_open = false;
                        self.start_search(root, name, value);
                    } else if outcome == Outcome::Cancel {
                        keep_open = false;
                    }
                }
                Dialog::Hex(state) => match state.show(ctx) {
                    hex_editor::HexOutcome::None => {}
                    hex_editor::HexOutcome::Cancel => keep_open = false,
                    hex_editor::HexOutcome::Ok => {
                        // The original applies the selected view's bytes on OK
                        // and marks the tag modified even when nothing changed.
                        let _ = self.store.set_array_bytes(state.tag_node, &state.bytes);
                        keep_open = false;
                    }
                },
                Dialog::ChunkFinder(state) => match state.show(ctx) {
                    chunk_finder::ChunkFinderOutcome::None => {}
                    chunk_finder::ChunkFinderOutcome::Cancel => keep_open = false,
                    chunk_finder::ChunkFinderOutcome::Find => {
                        let result = state.find(&mut self.store);
                        keep_open = false;
                        if let Some(node) = result {
                            self.select_single(node);
                            let _ = self.store.expand(node);
                            self.scroll_to = Some(node);
                        } else {
                            self.show_message("", "Chunk not found.");
                        }
                    }
                },
                Dialog::About => {
                    let mut open_url = false;
                    let outcome = dialogs::show_about(ctx, &mut open_url);
                    if open_url {
                        let _ = open_new_browser(dialogs::ABOUT_URL);
                    }
                    if !matches!(outcome, Outcome::None) {
                        keep_open = false;
                    }
                }
            }
            if keep_open {
                self.dialog = Some(dialog);
            }
        }

        if let Some(mut message) = self.message.take() {
            match message.show(ctx) {
                MessageBoxOutcome::None => self.message = Some(message),
                MessageBoxOutcome::Ok => {
                    if let Some(pending) = self.message_ok.take() {
                        self.execute_pending(pending);
                    }
                }
                MessageBoxOutcome::Cancel => {
                    self.message_ok = None;
                }
            }
        }
    }

    fn apply_edit_name(&mut self, state: &EditNameState) -> bool {
        let text = state.value.trim().to_string();
        if text.is_empty() && !state.allow_empty {
            self.show_message("", "You must provide a nonempty name.");
            return false;
        }
        if text != state.original && state.invalid_names.iter().any(|name| *name == text) {
            self.show_message("", "Duplicate name provided.");
            return false;
        }
        if text == state.original {
            return true;
        }
        match state.target {
            RenameTarget::Tag(node) | RenameTarget::NbtFileRoot(node) => {
                let _ = self.store.rename_tag(node, &text);
            }
        }
        true
    }

    fn apply_create_tag(&mut self, state: &CreateTagState) -> Result<(), String> {
        let name = state.name.trim().to_string();
        if name.is_empty() {
            return Err("You must provide a nonempty name.".to_string());
        }
        if state.invalid_names.iter().any(|invalid| *invalid == name) {
            return Err("Duplicate name provided.".to_string());
        }
        let mut size = 0usize;
        if CreateTagState::is_sized(state.tag_type) {
            let parsed: i32 = state
                .size
                .trim()
                .parse()
                .map_err(|_| "Size must be a valid integer value.".to_string())?;
            size = parsed.max(0) as usize;
        }
        let tag = create_tag_value(state.tag_type, size);
        self.store
            .create_tag_with(state.target, Some(&name), tag)
            .map(|_| ())
    }
}

pub(crate) fn create_tag_value(tag_type: TagType, size: usize) -> SharedTag {
    let value = match tag_type {
        TagType::Byte => TagValue::Byte(0),
        TagType::ByteArray => TagValue::ByteArray(vec![0; size]),
        TagType::Compound => TagValue::Compound(nbt_model::SharedCompound::new()),
        TagType::Double => TagValue::Double(0.0),
        TagType::Float => TagValue::Float(0.0),
        TagType::Int => TagValue::Int(0),
        TagType::IntArray => TagValue::IntArray(vec![0; size]),
        TagType::List => TagValue::List(nbt_model::SharedList::new(TagType::Byte)),
        TagType::Long => TagValue::Long(0),
        TagType::LongArray => TagValue::LongArray(vec![0; size]),
        TagType::Short => TagValue::Short(0),
        TagType::String => TagValue::String(String::new()),
        // CreateNodeForm.CreateTag has no TAG_SHORT_ARRAY case and falls
        // through to a byte node (no toolbar button reaches this path).
        TagType::ShortArray | TagType::End => TagValue::Byte(0),
    };
    Rc::new(RefCell::new(value))
}

fn apply_edit_value(store: &mut NodeStore, state: &EditValueState) -> Result<(), String> {
    let text = state.text.trim();
    let value = match state.tag_type {
        TagType::Byte => {
            let parsed: i8 = text
                .parse()
                .map_err(|error: std::num::ParseIntError| classify_int_error(error))?;
            TagValue::Byte(parsed as u8)
        }
        TagType::Short => {
            let parsed: i16 = text
                .parse()
                .map_err(|error: std::num::ParseIntError| classify_int_error(error))?;
            TagValue::Short(parsed)
        }
        TagType::Int => {
            let parsed: i32 = text
                .parse()
                .map_err(|error: std::num::ParseIntError| classify_int_error(error))?;
            TagValue::Int(parsed)
        }
        TagType::Long => {
            let parsed: i64 = text
                .parse()
                .map_err(|error: std::num::ParseIntError| classify_int_error(error))?;
            TagValue::Long(parsed)
        }
        TagType::Float => {
            let parsed = parse_f32_checked(text).map_err(|error| match error {
                FloatParseError::Overflow => RANGE_MESSAGE.to_string(),
                FloatParseError::Format => FORMAT_MESSAGE.to_string(),
            })?;
            TagValue::Float(parsed)
        }
        TagType::Double => {
            let parsed = parse_f64_checked(text).map_err(|error| match error {
                FloatParseError::Overflow => RANGE_MESSAGE.to_string(),
                FloatParseError::Format => FORMAT_MESSAGE.to_string(),
            })?;
            TagValue::Double(parsed)
        }
        TagType::String => TagValue::String(state.text.clone()),
        _ => return Err(FORMAT_MESSAGE.to_string()),
    };
    if store.set_tag_value(state.target, value) {
        Ok(())
    } else {
        Err(FORMAT_MESSAGE.to_string())
    }
}

const FORMAT_MESSAGE: &str = "The value is formatted incorrectly for the given type.";
const RANGE_MESSAGE: &str = "The value is outside the acceptable range for the given type.";

fn classify_int_error(error: std::num::ParseIntError) -> String {
    use std::num::IntErrorKind;
    match error.kind() {
        IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => RANGE_MESSAGE.to_string(),
        _ => FORMAT_MESSAGE.to_string(),
    }
}

fn open_new_browser(url: &str) -> std::io::Result<()> {
    if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
    } else {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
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

fn menu_entry(ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let button = if shortcut.is_empty() {
        egui::Button::new(label)
    } else {
        egui::Button::new(label).shortcut_text(shortcut)
    };
    ui.add_enabled(enabled, button).clicked()
}

fn toolbar_button(
    ui: &mut egui::Ui,
    icons: &icons::Icons,
    icon: &str,
    tooltip: &str,
    enabled: bool,
) -> bool {
    let Some(image) = icons.image(icon, 16.0) else {
        return false;
    };
    let button = egui::Button::image(image)
        .frame(false)
        .min_size(Vec2::new(24.0, 22.0));
    ui.add_enabled(enabled, button)
        .on_hover_text(tooltip)
        .clicked()
}

// ----------------------------------------------------------------------
// eframe application
// ----------------------------------------------------------------------

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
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
                self.message = Some(MessageBoxState {
                    title: "Unsaved Changes".to_string(),
                    message: "You currently have unsaved changes.  Close anyway?".to_string(),
                    ok_cancel: true,
                });
                self.message_ok = Some(Pending::Exit);
            }
        }

        self.draw_menu(root, &ctx);
        self.draw_toolbar(root, &ctx);
        self.draw_tree(root);
        self.draw_replace_window(&ctx);
        self.draw_dialogs(&ctx);

        let pending = std::mem::take(&mut self.pending);
        for action in pending {
            self.handle(action, &ctx);
        }

        while let Some(message) = self.store.take_message() {
            self.show_message("", &message);
        }
        if self.close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
    }
}

impl App {
    fn handle_tree_keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.message.is_some() || self.replace_window.is_some() {
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.visible.is_empty() {
            return;
        }
        let current = self
            .primary
            .and_then(|primary| self.visible.iter().position(|&(node, _)| node == primary));
        let mut action: Option<TreeKeyAction> = None;
        let mut typed: Option<char> = None;
        ctx.input(|input| {
            if input.modifiers.command || input.modifiers.alt {
                return;
            }
            if input.key_pressed(Key::ArrowDown) {
                action = Some(TreeKeyAction::Move(1));
            } else if input.key_pressed(Key::ArrowUp) {
                action = Some(TreeKeyAction::Move(-1));
            } else if input.key_pressed(Key::ArrowLeft) {
                action = Some(TreeKeyAction::Left);
            } else if input.key_pressed(Key::ArrowRight) {
                action = Some(TreeKeyAction::Right);
            } else if input.key_pressed(Key::Home) {
                action = Some(TreeKeyAction::Home);
            } else if input.key_pressed(Key::End) {
                action = Some(TreeKeyAction::End);
            } else if input.key_pressed(Key::PageUp) {
                action = Some(TreeKeyAction::Move(-16));
            } else if input.key_pressed(Key::PageDown) {
                action = Some(TreeKeyAction::Move(16));
            } else {
                for event in &input.events {
                    if let egui::Event::Text(text) = event {
                        if !text.chars().any(|ch| ch.is_control()) && !text.is_empty() {
                            typed = text.chars().next();
                        }
                    }
                }
            }
        });
        if let Some(character) = typed {
            let start = current.map(|index| index + 1).unwrap_or(0);
            let count = self.visible.len();
            for offset in 0..count {
                let index = (start + offset) % count;
                let node = self.visible[index].0;
                if self
                    .store
                    .node_display(node)
                    .to_lowercase()
                    .starts_with(character.to_ascii_lowercase())
                {
                    self.select_single(node);
                    self.scroll_to = Some(node);
                    break;
                }
            }
            return;
        }
        let Some(action) = action else {
            return;
        };
        match action {
            TreeKeyAction::Move(offset) => {
                let base = current.unwrap_or(0) as isize;
                let target =
                    (base + offset as isize).clamp(0, self.visible.len() as isize - 1) as usize;
                let node = self.visible[target].0;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
            TreeKeyAction::Left => {
                let Some(node) = self.primary else { return };
                if self.store.is_expanded(node) && !self.store.children(node).is_empty() {
                    if !self.store.is_modified(node) {
                        self.store.collapse(node);
                    }
                } else if let Some(parent) = self.store.parent(node) {
                    self.select_single(parent);
                    self.scroll_to = Some(parent);
                }
            }
            TreeKeyAction::Right => {
                let Some(node) = self.primary else { return };
                if !self.store.is_expanded(node) {
                    if let Err(error) = self.store.expand(node) {
                        self.show_message("", &error);
                    }
                } else if let Some(child) = self.sorted_children(node).first().copied() {
                    self.select_single(child);
                    self.scroll_to = Some(child);
                }
            }
            TreeKeyAction::Home => {
                let node = self.visible[0].0;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
            TreeKeyAction::End => {
                let node = self.visible[self.visible.len() - 1].0;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
        }
    }

    /// `Ctrl +`, `Ctrl -` and `Ctrl 0` resize the whole interface, like in a
    /// browser.  They are handled here instead of through egui's built-in
    /// keyboard zoom (`Options::zoom_with_keyboard`, disabled in `main`) so the
    /// value can be persisted and `Ctrl 0` restores the app's default scale
    /// rather than 100%.
    fn handle_zoom_shortcuts(&mut self, ctx: &egui::Context) {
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

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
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
            self.handle(action, ctx);
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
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

    fn draw_menu(&mut self, root: &mut egui::Ui, ctx: &egui::Context) {
        let mut action: Option<Action> = None;
        let flags = self.state_flags();
        let recent_files = self.settings.recent_files.clone();
        let recent_dirs = self.settings.recent_directories.clone();
        let ui_scale = self.ui_scale;

        egui::Panel::top("menu_bar").show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if menu_entry(ui, "Open...", "Ctrl+O", true) {
                        action = Some(Action::OpenFile);
                        ui.close();
                    }
                    if menu_entry(ui, "Open Folder...", "Ctrl+Shift+O", true) {
                        action = Some(Action::OpenFolder);
                        ui.close();
                    }
                    if menu_entry(ui, "Open Minecraft Save Folder", "", true) {
                        action = Some(Action::OpenMinecraft);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Open in Explorer", "Ctrl+Shift+E", flags.open_explorer) {
                        action = Some(Action::OpenInExplorer);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Save", "Ctrl+S", flags.save) {
                        action = Some(Action::Save);
                        ui.close();
                    }
                    if menu_entry(ui, "Refresh", "F5", flags.refresh) {
                        action = Some(Action::Refresh);
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button("Recent Files", |ui| {
                        for (index, path) in recent_files.iter().enumerate() {
                            if ui.button(format!("{} {path}", index + 1)).clicked() {
                                action = Some(Action::OpenPath(vec![path.clone()]));
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Recent Folders", |ui| {
                        for (index, path) in recent_dirs.iter().enumerate() {
                            if ui.button(format!("{} {path}", index + 1)).clicked() {
                                action = Some(Action::OpenPath(vec![path.clone()]));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if menu_entry(ui, "Exit", "Alt+F4", true) {
                        action = Some(Action::Exit);
                        ui.close();
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if menu_entry(ui, "Cut", "Ctrl+X", flags.cut) {
                        action = Some(Action::Cut);
                        ui.close();
                    }
                    if menu_entry(ui, "Copy", "Ctrl+C", flags.copy) {
                        action = Some(Action::Copy);
                        ui.close();
                    }
                    if menu_entry(ui, "Paste", "Ctrl+V", flags.paste) {
                        action = Some(Action::Paste);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Rename", "Ctrl+R", flags.rename) {
                        action = Some(Action::Rename);
                        ui.close();
                    }
                    if menu_entry(ui, "Edit Value", "Ctrl+E", flags.edit) {
                        action = Some(Action::EditValue);
                        ui.close();
                    }
                    if menu_entry(ui, "Delete", "Delete", flags.delete) {
                        action = Some(Action::Delete);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Move Up", "Ctrl+Up", flags.move_up) {
                        action = Some(Action::MoveUp);
                        ui.close();
                    }
                    if menu_entry(ui, "Move Down", "Ctrl+Down", flags.move_down) {
                        action = Some(Action::MoveDown);
                        ui.close();
                    }
                });

                ui.menu_button("View", |ui| {
                    // Everything the app draws is in egui points, so one zoom
                    // factor resizes the text, the icons and the spacing
                    // together.  The choice is written to settings.ini.
                    if menu_entry(ui, "Zoom In", "Ctrl++", ui_scale < settings::MAX_UI_SCALE) {
                        action = Some(Action::ZoomIn);
                        ui.close();
                    }
                    if menu_entry(ui, "Zoom Out", "Ctrl+-", ui_scale > settings::MIN_UI_SCALE) {
                        action = Some(Action::ZoomOut);
                        ui.close();
                    }
                    if menu_entry(
                        ui,
                        "Reset Zoom",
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
                            format!("{percent}% (Default)")
                        } else {
                            format!("{percent}%")
                        };
                        if ui.selectable_label(selected, label).clicked() {
                            action = Some(Action::SetUiScale(scale));
                            ui.close();
                        }
                    }
                });

                ui.menu_button("Search", |ui| {
                    if menu_entry(ui, "Find...", "Ctrl+F", flags.find) {
                        action = Some(Action::Find);
                        ui.close();
                    }
                    if menu_entry(ui, "Find Next", "F3", flags.find_next) {
                        action = Some(Action::FindNext);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Replace...", "Ctrl+H", true) {
                        action = Some(Action::Replace);
                        ui.close();
                    }
                    ui.separator();
                    if menu_entry(ui, "Chunk Finder...", "", true) {
                        action = Some(Action::ChunkFinder);
                        ui.close();
                    }
                });

                ui.menu_button("Help", |ui| {
                    if menu_entry(ui, "About", "F1", true) {
                        action = Some(Action::About);
                        ui.close();
                    }
                });
            });
        });

        if let Some(action) = action {
            self.handle(action, ctx);
        }
    }

    fn draw_toolbar(&mut self, root: &mut egui::Ui, ctx: &egui::Context) {
        let mut action: Option<Action> = None;
        let flags = self.state_flags();
        let find_next_button = flags.find || flags.find_next;
        let icons = &self.icons;

        egui::Panel::top("toolbar").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if toolbar_button(
                    ui,
                    icons,
                    "folder-open-document",
                    "Open NBT Data Source",
                    true,
                ) {
                    action = Some(Action::OpenFile);
                }
                if toolbar_button(ui, icons, "folder-open", "Open Folder", true) {
                    action = Some(Action::OpenFolder);
                }
                if toolbar_button(ui, icons, "disk", "Save All Modified Tags", flags.save) {
                    action = Some(Action::Save);
                }
                if toolbar_button(
                    ui,
                    icons,
                    "arrow-circle-double-135",
                    "Refresh Content From Disk",
                    flags.refresh,
                ) {
                    action = Some(Action::Refresh);
                }
                ui.separator();
                if toolbar_button(ui, icons, "scissors", "Cut", flags.cut) {
                    action = Some(Action::Cut);
                }
                if toolbar_button(ui, icons, "document-copy", "Copy", flags.copy) {
                    action = Some(Action::Copy);
                }
                if toolbar_button(ui, icons, "clipboard-paste", "Paste", flags.paste) {
                    action = Some(Action::Paste);
                }
                ui.separator();
                if toolbar_button(ui, icons, "pencil", "Rename Tag", flags.rename) {
                    action = Some(Action::Rename);
                }
                if toolbar_button(ui, icons, "edit-code", "Edit Tag Value", flags.edit) {
                    action = Some(Action::EditValue);
                }
                if toolbar_button(ui, icons, "cross", "Delete Tag", flags.delete) {
                    action = Some(Action::Delete);
                }
                ui.separator();
                let tooltips = [
                    "Add Byte Tag",
                    "Add Short Tag",
                    "Add Int Tag",
                    "Add Long Tag",
                    "Add Float Tag",
                    "Add Double Tag",
                    "Add Byte Array Tag",
                    "Add Int Array Tag",
                    "Add Long Array Tag",
                    "Add String Tag",
                    "Add List Tag",
                    "Add Compound Tag",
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
                if toolbar_button(ui, icons, "binocular", "Find / Find Next", find_next_button) {
                    action = Some(Action::FindNext);
                }
            });
        });

        if let Some(action) = action {
            self.handle(action, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Debug)]
    struct DroppedPath(&'static str);

    impl egui::DroppedFile for DroppedPath {
        fn path(&self) -> &Path {
            Path::new(self.0)
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            unreachable!("opening uses the file path")
        }
    }

    #[test]
    fn recent_and_dropped_paths_wait_for_confirmation_and_cancel_keeps_edits() {
        let ctx = egui::Context::default();
        let mut app = App::new(icons::Icons::load(&ctx), settings::Settings::default());
        let root = app.store.add_root(NodeKind::Directory {
            path: "current".into(),
        });
        app.store.set_data_modified(root, true);
        app.primary = Some(root);

        for dropped in [false, true] {
            let mut input = egui::RawInput::default();
            let mut paths = vec!["next.dat".to_owned()];
            if dropped {
                paths.push("another.dat".to_owned());
                input.dropped_files = vec![
                    Arc::new(DroppedPath("next.dat")),
                    Arc::new(DroppedPath("another.dat")),
                ];
            }
            ctx.run_ui(input, |_| {
                if dropped {
                    app.handle_dropped_files(&ctx);
                } else {
                    app.handle(Action::OpenPath(paths.clone()), &ctx);
                }
            })
            .textures_delta
            .clear();
            assert!(app.message.as_ref().unwrap().ok_cancel);
            assert!(
                matches!(&app.message_ok, Some(Pending::OpenPaths(pending)) if *pending == paths)
            );

            let escape = egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let input = egui::RawInput {
                events: vec![escape],
                ..Default::default()
            };
            ctx.run_ui(input, |_| app.draw_dialogs(&ctx))
                .textures_delta
                .clear();
            assert!(app.message.is_none() && app.message_ok.is_none());
            assert_eq!(app.store.roots(), &[root]);
            assert_eq!(app.primary, Some(root));
            assert!(app.store.has_modifications());
        }
    }
}
