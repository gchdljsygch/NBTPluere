//! Modal dialogs ported from `NBTExplorer/Windows/*`.
//!
//! Rendering is separated from validation: the dialogs only collect text and
//! buttons and return an [`Outcome`]; the application validates and applies the
//! result, showing the original `MessageBox` strings on failure.

use crate::ui_text::{renderer, tr, TextKey};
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
    title: TextKey,
    width: f32,
    ok_label: TextKey,
    add_contents: impl FnOnce(&mut egui::Ui, &mut Outcome),
) -> Outcome {
    let mut outcome = Outcome::None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(tr(title));
        ui.add_space(6.0);
        add_contents(ui, &mut outcome);
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr(TextKey::Cancel)).clicked() {
                outcome = Outcome::Cancel;
            }
            if ui.button(tr(ok_label)).clicked() {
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
            ui.heading(tr(TextKey::EditName));
            ui.add_space(6.0);
            let response = ui.text_edit_singleline(&mut self.value);
            response.request_focus();
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Outcome::Cancel;
                }
                if ui.button(tr(TextKey::Ok)).clicked() {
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
            tr(TextKey::EditString),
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
            if ui.button(tr(TextKey::Cancel)).clicked() {
                outcome = Outcome::Cancel;
            }
            if ui.button(tr(TextKey::Ok)).clicked() {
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
            TextKey::EditValueTitle,
            220.0,
            TextKey::Ok,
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
            TextKey::CreateTag,
            277.0,
            TextKey::Ok,
            |ui, outcome| {
                egui::Grid::new("create_tag_grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(tr(TextKey::NameLabel));
                        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(209.0));
                        ui.end_row();
                        if sized {
                            ui.label(tr(TextKey::SizeLabel));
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
            TextKey::Find,
            361.0,
            TextKey::Find,
            |ui, outcome| {
                egui::Grid::new("find_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.checkbox(&mut self.check_name, tr(TextKey::NameLabel));
                        let response =
                            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(273.0));
                        if response.changed() {
                            self.check_name = true;
                        }
                        ui.end_row();
                        ui.checkbox(&mut self.check_value, tr(TextKey::ValueLabel));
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

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const UPSTREAM_URL: &str = "https://github.com/jaquadro/NBTExplorer";

pub fn about_text() -> String {
    renderer().format(TextKey::AboutBody, &[&APP_VERSION])
}

pub fn show_about(ctx: &egui::Context, open_url: &mut bool) -> Outcome {
    let mut outcome = Outcome::None;
    egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading(tr(TextKey::AboutNBTPluere));
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(about_text()).size(13.0));
                ui.add_space(4.0);
                if ui.link(tr(TextKey::UpstreamProjectPage)).clicked() {
                    *open_url = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr(TextKey::Ok)).clicked() {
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

pub enum Message {
    Label(TextKey),
    Store(nbt_model::StoreError),
    Edit(nbt_model::EditError),
    Io(std::io::Error),
    Confirm(TextKey),
}
impl From<TextKey> for Message {
    fn from(key: TextKey) -> Self {
        Self::Label(key)
    }
}
impl From<nbt_model::StoreError> for Message {
    fn from(error: nbt_model::StoreError) -> Self {
        Self::Store(error)
    }
}
impl From<nbt_model::EditError> for Message {
    fn from(error: nbt_model::EditError) -> Self {
        Self::Edit(error)
    }
}
impl Message {
    fn render(&self, i18n: nbt_text::I18n) -> String {
        match self {
            Self::Label(key) => i18n.text(*key).into(),
            Self::Store(e) => e.render(i18n),
            Self::Edit(e) => e.render(i18n),
            Self::Io(e) => e.to_string(),
            Self::Confirm(key) => i18n.format(TextKey::UnsavedChangesPrompt, &[&i18n.text(*key)]),
        }
    }
}
pub struct MessageBoxState {
    pub title: Option<TextKey>,
    pub message: Message,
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
            if let Some(key) = self.title {
                ui.heading(tr(key));
            }
            ui.add_space(6.0);
            ui.label(self.message.render(renderer()));
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.ok_cancel {
                    if ui.button(tr(TextKey::Cancel)).clicked() {
                        outcome = MessageBoxOutcome::Cancel;
                    }
                    if ui.button(tr(TextKey::Ok)).clicked() {
                        outcome = MessageBoxOutcome::Ok;
                    }
                } else if ui.button(tr(TextKey::Ok)).clicked() {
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

pub struct SettingsDialog {
    pub language: nbt_text::Lang,
    pub percent: u32,
}
impl SettingsDialog {
    pub fn new(settings: &crate::settings::Settings) -> Self {
        Self {
            language: settings.language,
            percent: (settings.ui_scale * 100.).round() as u32,
        }
    }
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::None;
        let response = egui::Modal::new(egui::Id::unique("settings_dialog")).show(ctx, |ui| {
            ui.heading(tr(TextKey::Settings));
            ui.horizontal(|ui| {
                ui.label(tr(TextKey::Language));
                egui::ComboBox::from_id_salt("language")
                    .selected_text(tr(self.language.name_key()))
                    .show_ui(ui, |ui| {
                        for &lang in nbt_text::Lang::ALL {
                            ui.selectable_value(&mut self.language, lang, tr(lang.name_key()));
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(tr(TextKey::Scale));
                ui.add(egui::DragValue::new(&mut self.percent).suffix("%").range(
                    (crate::settings::MIN_UI_SCALE * 100.) as u32
                        ..=(crate::settings::MAX_UI_SCALE * 100.) as u32,
                ));
            });
            ui.horizontal(|ui| {
                if ui.button(tr(TextKey::Ok)).clicked() {
                    outcome = Outcome::Ok;
                }
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
        if response.should_close() && outcome == Outcome::None {
            Outcome::Cancel
        } else {
            outcome
        }
    }
}
