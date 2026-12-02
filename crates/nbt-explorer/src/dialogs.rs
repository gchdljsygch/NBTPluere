//! Modal dialogs ported from `NBTExplorer/Windows/*`.
//!
//! Rendering is separated from validation: the dialogs only collect text and
//! buttons and return an [`Outcome`]; the application validates and applies the
//! result, showing the original `MessageBox` strings on failure.

use nbt_model::shared::{SharedCell, TagValue};
use nbt_model::SharedTag;
use std::sync::Arc;

use eframe::egui::{self, Align, Key, Layout, RichText};

use nbt_model::TagType;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Cancel,
    Ok,
}

/// Modal window helper: centered, fixed width, with OK/Cancel on the right.
fn modal(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    width: f32,
    ok_label: &str,
    cancel_label: &str,
    add_contents: impl FnOnce(&mut egui::Ui, &mut Outcome),
) -> Outcome {
    let mut outcome = Outcome::None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(title);
        ui.add_space(6.0);
        add_contents(ui, &mut outcome);
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(cancel_label).clicked() {
                outcome = Outcome::Cancel;
            }
            if ui.button(ok_label).clicked() {
                outcome = Outcome::Ok;
            }
        });
    });
    if outcome == Outcome::None && ctx.input(|i| i.key_pressed(Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    outcome
}

// ----------------------------------------------------------------------
// Edit Name...
// ----------------------------------------------------------------------

#[derive(Clone)]
pub enum RenameTarget {
    Tag(nbt_model::NodeId),
    NbtFileRoot(nbt_model::NodeId),
}

pub struct EditNameState {
    pub original: String,
    pub value: String,
    pub allow_empty: bool,
    pub invalid_names: Vec<String>,
    pub target: RenameTarget,
}

impl EditNameState {
    pub fn new(
        original: String,
        allow_empty: bool,
        invalid_names: Vec<String>,
        target: RenameTarget,
    ) -> Self {
        EditNameState {
            value: original.clone(),
            original,
            allow_empty,
            invalid_names,
            target,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::None;
        egui::Modal::new(egui::Id::unique("edit_name")).show(ctx, |ui| {
            ui.set_width(220.0);
            ui.heading("Edit Name...");
            ui.add_space(6.0);
            let response = ui.text_edit_singleline(&mut self.value);
            response.request_focus();
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    outcome = Outcome::Cancel;
                }
                if ui.button("OK").clicked() {
                    outcome = Outcome::Ok;
                }
            });
        });
        if outcome == Outcome::None {
            if ctx.input(|i| i.key_pressed(Key::Enter)) {
                outcome = Outcome::Ok;
            } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
                outcome = Outcome::Cancel;
            }
        }
        outcome
    }
}

// ----------------------------------------------------------------------
// Edit String...
// ----------------------------------------------------------------------

pub struct EditStringState {
    pub value: String,
    pub target: nbt_model::NodeId,
}

impl EditStringState {
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        modal_info_buttons(
            ctx,
            "edit_string",
            "Edit String...",
            355.0,
            |ui, outcome| {
                ui.add_sized([331.0, 116.0], egui::TextEdit::multiline(&mut self.value));
                let _ = outcome;
            },
        )
    }
}

/// Dialog body with OK/Cancel where Enter does **not** confirm (multiline
/// editors keep Enter for newlines, exactly like WinForms).
fn modal_info_buttons(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    width: f32,
    add_contents: impl FnOnce(&mut egui::Ui, &mut Outcome),
) -> Outcome {
    let mut outcome = Outcome::None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(title);
        ui.add_space(6.0);
        add_contents(ui, &mut outcome);
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Cancel;
            }
            if ui.button("OK").clicked() {
                outcome = Outcome::Ok;
            }
        });
    });
    if outcome == Outcome::None && ctx.input(|i| i.key_pressed(Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    outcome
}

// ----------------------------------------------------------------------
// Edit Value...
// ----------------------------------------------------------------------

pub struct EditValueState {
    pub text: String,
    pub target: nbt_model::NodeId,
    pub tag_type: TagType,
}

impl EditValueState {
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        modal(
            ctx,
            "edit_value",
            "Edit Value...",
            220.0,
            "OK",
            "Cancel",
            |ui, outcome| {
                ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(196.0));
                let _ = outcome;
            },
        )
    }
}

// ----------------------------------------------------------------------
// Create Tag...
// ----------------------------------------------------------------------

pub struct CreateTagState {
    pub tag_type: TagType,
    pub name: String,
    pub size: String,
    pub invalid_names: Vec<String>,
    pub target: nbt_model::NodeId,
}

impl CreateTagState {
    pub fn is_sized(tag_type: TagType) -> bool {
        matches!(
            tag_type,
            TagType::ByteArray | TagType::IntArray | TagType::ShortArray | TagType::LongArray
        )
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let sized = Self::is_sized(self.tag_type);
        modal(
            ctx,
            "create_tag",
            "Create Tag...",
            277.0,
            "OK",
            "Cancel",
            |ui, outcome| {
                egui::Grid::new("create_tag_grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Name:");
                        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(209.0));
                        ui.end_row();
                        if sized {
                            ui.label("Size:");
                            ui.add(egui::TextEdit::singleline(&mut self.size).desired_width(67.0));
                            ui.end_row();
                        }
                    });
                let _ = outcome;
            },
        )
    }
}

// ----------------------------------------------------------------------
// Find
// ----------------------------------------------------------------------

pub struct FindState {
    pub name: String,
    pub value: String,
    pub check_name: bool,
    pub check_value: bool,
    pub root: nbt_model::NodeId,
}

impl FindState {
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        modal(
            ctx,
            "find_dialog",
            "Find",
            361.0,
            "Find",
            "Cancel",
            |ui, outcome| {
                egui::Grid::new("find_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.checkbox(&mut self.check_name, "Name:");
                        let response =
                            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(273.0));
                        if response.changed() {
                            self.check_name = true;
                        }
                        ui.end_row();
                        ui.checkbox(&mut self.check_value, "Value:");
                        let response = ui
                            .add(egui::TextEdit::singleline(&mut self.value).desired_width(273.0));
                        if response.changed() {
                            self.check_value = true;
                        }
                        ui.end_row();
                    });
                let _ = outcome;
            },
        )
    }
}

// ----------------------------------------------------------------------
// About
// ----------------------------------------------------------------------

pub const APP_VERSION: &str = "2.8.0";
pub const ABOUT_URL: &str = "https://github.com/jaquadro/NBTExplorer";

pub fn about_text() -> String {
    format!(
        "NBTExplorer {APP_VERSION}\r\n\
         Copyright \u{00A9}2011-2017 Justin Aquadro\r\n\
         \r\n\
         NBTExplorer is based on NBTEdit by copygirl\r\n\
         Fugue icon set: p.yusukekamiyamane.com\r\n\
         \r\n\
         Email: jaquadro@gmail.com"
    )
}

pub fn show_about(ctx: &egui::Context, open_url: &mut bool) -> Outcome {
    let mut outcome = Outcome::None;
    egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading("About NBTExplorer");
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(about_text()).size(13.0));
                ui.add_space(4.0);
                if ui.link("NBTExplorer Github Project Page").clicked() {
                    *open_url = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("OK").clicked() {
                outcome = Outcome::Cancel;
            }
        });
    });
    if outcome == Outcome::None && ctx.input(|i| i.key_pressed(Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    outcome
}

// ----------------------------------------------------------------------
// MessageBox
// ----------------------------------------------------------------------

pub struct MessageBoxState {
    pub title: String,
    pub message: String,
    pub ok_cancel: bool,
}

pub enum MessageBoxOutcome {
    None,
    Ok,
    Cancel,
}

impl MessageBoxState {
    pub fn show(&mut self, ctx: &egui::Context) -> MessageBoxOutcome {
        let mut outcome = MessageBoxOutcome::None;
        egui::Modal::new(egui::Id::unique("message_box")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(&self.title);
            ui.add_space(6.0);
            ui.label(&self.message);
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.ok_cancel {
                    if ui.button("Cancel").clicked() {
                        outcome = MessageBoxOutcome::Cancel;
                    }
                    if ui.button("OK").clicked() {
                        outcome = MessageBoxOutcome::Ok;
                    }
                } else if ui.button("OK").clicked() {
                    outcome = MessageBoxOutcome::Ok;
                }
            });
        });
        if matches!(outcome, MessageBoxOutcome::None) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            outcome = MessageBoxOutcome::Cancel;
        }
        outcome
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
    Arc::new(SharedCell::new(value))
}
