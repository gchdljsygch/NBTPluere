use super::App;
use crate::chunk_finder::{self, ChunkFinderState};
use crate::dialogs::{
    self, create_tag_value, CreateTagState, EditNameState, EditStringState, EditValueState,
    FindState, MessageBoxOutcome, Outcome, RenameTarget,
};
use crate::hex_editor::{self, HexEditorState};
use eframe::egui;
use nbt_model::format::numfmt::{parse_f32_checked, parse_f64_checked, FloatParseError};
use nbt_model::shared::{tag_type, TagValue};
use nbt_model::{NodeKind, NodeStore, TagType};

pub(super) enum Dialog {
    EditName(EditNameState),
    EditString(EditStringState),
    EditValue(EditValueState),
    CreateTag(CreateTagState),
    Find(FindState),
    Hex(HexEditorState),
    ChunkFinder(Box<ChunkFinderState>),
    About,
}

impl App {
    pub(super) fn begin_rename(&mut self) {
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

    pub(super) fn begin_edit(&mut self) {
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

    pub(super) fn begin_create_tag(&mut self, tag_type: TagType) {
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

    pub(super) fn draw_dialogs(&mut self, ctx: &egui::Context) {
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
                        let name = state.check_name.then(|| state.name.clone());
                        let value = state.check_value.then(|| state.value.clone());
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
                        let finder = state.as_ref().clone();
                        keep_open = false;
                        self.schedule(
                            "Finding chunk...",
                            move |store| {
                                let node = finder.find(store)?;
                                let _ = store.expand(node);
                                Some(node)
                            },
                            |app, result| {
                                if let Some(node) = result {
                                    app.select_single(node);
                                    app.scroll_to = Some(node);
                                } else {
                                    app.show_message("", "Chunk not found.");
                                }
                            },
                        );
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
        if text != state.original && state.invalid_names.contains(&text) {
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
        if state.invalid_names.contains(&name) {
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

fn apply_edit_value(store: &mut NodeStore, state: &EditValueState) -> Result<(), String> {
    let text = state.text.trim();
    let value = match state.tag_type {
        TagType::Byte => {
            let parsed: i8 = text.parse().map_err(classify_int_error)?;
            TagValue::Byte(parsed as u8)
        }
        TagType::Short => {
            let parsed: i16 = text.parse().map_err(classify_int_error)?;
            TagValue::Short(parsed)
        }
        TagType::Int => {
            let parsed: i32 = text.parse().map_err(classify_int_error)?;
            TagValue::Int(parsed)
        }
        TagType::Long => {
            let parsed: i64 = text.parse().map_err(classify_int_error)?;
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
