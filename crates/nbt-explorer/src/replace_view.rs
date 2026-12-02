//! Find & Replace window (`NBTExplorer/Windows/FindReplace.cs`).
//!
//! The original is a modeless window with two rule trees: match rules on the
//! left and replacement tags on the right.  It searches compound tag nodes and
//! replaces matched tags by adding the replacement tags (or deleting the
//! matches first).

use crate::ui_text::{breadcrumb_label, tr, TextKey, UI};
use eframe::egui::{self, Align, Color32, RichText};
use nbt_model::format::numfmt::{parse_f64, parse_i16, parse_i32, parse_i64};
use nbt_model::search::{
    GroupRule, NumericOperator, Rule, StringOperator, StringRule, WildcardOperator, WildcardRule,
};
use nbt_model::shared::{tag_type, TagValue};
use nbt_model::{NodeId, NodeStore, NodeText, SharedTag, TagType};

use crate::hex_editor::{HexEditorState, HexOutcome};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RuleKind {
    Numeric(TagType),
    Float(TagType),
    String,
    Wildcard,
}

pub struct RuleEditor {
    pub kind: RuleKind,
    pub name: String,
    pub value: String,
    pub operator_index: usize,
    pub target: RuleTarget,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum RuleTarget {
    New(Vec<usize>),
    Edit(Vec<usize>),
}

pub struct ReplacementTag {
    pub name: String,
    pub tag: SharedTag,
}

struct TagCreateDialog {
    tag_type: TagType,
    name: String,
    size: String,
    error: Option<String>,
}

struct ValueEditDialog {
    index: usize,
    text: String,
    error: Option<String>,
}

struct RenameDialog {
    index: usize,
    value: String,
    error: Option<String>,
}

struct ArrayEditDialog {
    index: usize,
    hex: HexEditorState,
}

pub struct ReplaceWindow {
    pub search_root: Option<NodeId>,
    pub rules: Rule,
    /// Path of indices into nested group rules; empty selects the root rule.
    pub selected_rule: Vec<usize>,
    pub replacements: Vec<ReplacementTag>,
    pub selected_replacement: Option<usize>,
    pub delete_tags: bool,

    editor: Option<RuleEditor>,
    tag_create: Option<TagCreateDialog>,
    value_edit: Option<ValueEditDialog>,
    rename_dialog: Option<RenameDialog>,
    array_edit: Option<ArrayEditDialog>,

    pub matches: Option<Vec<Vec<String>>>,
    pub match_index: usize,
    pub current: Option<Vec<String>>,
}

pub enum ReplaceAction {
    None,
    Cancel,
    FindNext,
    Replace,
    ReplaceAll,
}

impl ReplaceWindow {
    pub fn new(search_root: Option<NodeId>) -> ReplaceWindow {
        ReplaceWindow {
            search_root,
            rules: Rule::Root(GroupRule::new()),
            selected_rule: Vec::new(),
            replacements: Vec::new(),
            selected_replacement: None,
            delete_tags: false,
            editor: None,
            tag_create: None,
            value_edit: None,
            rename_dialog: None,
            array_edit: None,
            matches: None,
            match_index: 0,
            current: None,
        }
    }

    pub fn reset_search(&mut self) {
        self.matches = None;
        self.match_index = 0;
        self.current = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, store: &NodeStore) -> ReplaceAction {
        let mut open = true;
        let mut action = ReplaceAction::None;
        egui::Window::new(tr(TextKey::FindAndReplace))
            .id(egui::Id::unique("find_replace"))
            .open(&mut open)
            .default_size([718.0, 420.0])
            .default_pos([120.0, 120.0])
            .resizable(true)
            .show(ctx, |ui| {
                self.show_explorer_bar(ui, store);
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(340.0);
                        ui.group(|ui| {
                            ui.set_width(330.0);
                            ui.label(RichText::new(tr(TextKey::Find)).strong());
                            self.show_find_toolbar(ui);
                            self.show_rule_tree(ui);
                        });
                    });
                    ui.vertical(|ui| {
                        ui.set_width(340.0);
                        ui.group(|ui| {
                            ui.set_width(330.0);
                            ui.label(RichText::new(tr(TextKey::Replace)).strong());
                            self.show_replace_toolbar(ui);
                            self.show_replacement_tree(ui);
                        });
                        ui.checkbox(&mut self.delete_tags, tr(TextKey::DeleteMatchedTags));
                    });
                });
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr(TextKey::Cancel)).clicked() {
                        action = ReplaceAction::Cancel;
                    }
                    if ui.button(tr(TextKey::ReplaceAll)).clicked() {
                        action = ReplaceAction::ReplaceAll;
                    }
                    if ui.button(tr(TextKey::Replace)).clicked() {
                        action = ReplaceAction::Replace;
                    }
                    if ui.button(tr(TextKey::FindNext)).clicked() {
                        action = ReplaceAction::FindNext;
                    }
                });
            });
        if !open && matches!(action, ReplaceAction::None) {
            action = ReplaceAction::Cancel;
        }

        self.show_rule_editor(ctx);
        self.show_tag_create(ctx);
        self.show_value_edit(ctx);
        self.show_rename(ctx);
        self.show_array_edit(ctx);

        action
    }

    // ------------------------------------------------------------------
    // Explorer bar
    // ------------------------------------------------------------------

    fn show_explorer_bar(&mut self, ui: &mut egui::Ui, store: &NodeStore) {
        ui.horizontal(|ui| {
            ui.label(tr(TextKey::SearchRoot));
            let Some(root) = self.search_root else {
                ui.label(tr(TextKey::NoSearchRoot));
                return;
            };
            let mut chain = Vec::new();
            let mut current = Some(root);
            while let Some(node) = current {
                chain.push(node);
                current = store.parent(node);
            }
            chain.reverse();
            for (index, node) in chain.iter().copied().enumerate() {
                if index > 0 {
                    ui.label(">");
                }
                let label = breadcrumb_label(&store.node_text(node), UI);
                if ui
                    .add(egui::Button::new(label).frame(node != root))
                    .clicked()
                {
                    self.search_root = Some(node);
                    self.reset_search();
                }
            }
        });
    }

    // ------------------------------------------------------------------
    // Rule tree
    // ------------------------------------------------------------------

    fn show_find_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr(TextKey::DeleteSelectedRule))
                .on_hover_text(tr(TextKey::DeleteSelectedRule))
                .clicked()
            {
                self.delete_selected_rule();
            }
            if ui.button(tr(TextKey::AddMatchAllGroup)).clicked() {
                self.add_group(false);
            }
            if ui.button(tr(TextKey::AddMatchAnyGroup)).clicked() {
                self.add_group(true);
            }
            if ui
                .button(tr(TextKey::AddAnyTypeTagRule))
                .on_hover_text(tr(TextKey::AddAnyTypeTagRule))
                .clicked()
            {
                self.begin_rule_editor(RuleKind::Wildcard);
            }
            for (label, tag_type, kind) in [
                (
                    tr(TextKey::AddByteTagRule),
                    TagType::Byte,
                    RuleKind::Numeric(TagType::Byte),
                ),
                (
                    tr(TextKey::AddShortTagRule),
                    TagType::Short,
                    RuleKind::Numeric(TagType::Short),
                ),
                (
                    tr(TextKey::AddIntTagRule),
                    TagType::Int,
                    RuleKind::Numeric(TagType::Int),
                ),
                (
                    tr(TextKey::AddLongTagRule),
                    TagType::Long,
                    RuleKind::Numeric(TagType::Long),
                ),
                (
                    tr(TextKey::AddFloatTagRule),
                    TagType::Float,
                    RuleKind::Float(TagType::Float),
                ),
                (
                    tr(TextKey::AddDoubleTagRule),
                    TagType::Double,
                    RuleKind::Float(TagType::Double),
                ),
            ] {
                let short = tag_type_label(tag_type);
                if ui.button(short).on_hover_text(label).clicked() {
                    self.begin_rule_editor(kind);
                }
            }
            if ui
                .button(tr(TextKey::Text))
                .on_hover_text(tr(TextKey::AddTextTagRule))
                .clicked()
            {
                self.begin_rule_editor(RuleKind::String);
            }
            if ui
                .button(tr(TextKey::EditSelectedRule))
                .on_hover_text(tr(TextKey::EditSelectedRule))
                .clicked()
            {
                self.edit_selected_rule();
            }
        });
    }

    fn show_rule_tree(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("rule_tree")
            .max_height(240.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut clicked = None;
                let mut path = Vec::new();
                let root = self.rules.clone();
                Self::show_rule_node(ui, &root, &mut path, &self.selected_rule, &mut clicked, 0);
                if let Some(path) = clicked {
                    self.selected_rule = path;
                }
            });
    }

    fn show_rule_node(
        ui: &mut egui::Ui,
        rule: &Rule,
        path: &mut Vec<usize>,
        selected: &[usize],
        clicked: &mut Option<Vec<usize>>,
        depth: usize,
    ) {
        ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 14.0);
            let is_selected = path.as_slice() == selected;
            let label = rule.display_in(UI);
            if ui.selectable_label(is_selected, label).clicked() {
                *clicked = Some(path.clone());
            }
        });
        if let Some(group) = rule.group() {
            for (index, child) in group.rules.iter().enumerate() {
                path.push(index);
                Self::show_rule_node(ui, child, path, selected, clicked, depth + 1);
                path.pop();
            }
        }
    }

    fn add_group(&mut self, union: bool) {
        let parent_path = self.selected_rule.clone();
        if !get_rule(&self.rules, &parent_path)
            .map(|rule| rule.is_group())
            .unwrap_or(false)
        {
            return;
        }
        if let Some(group) = get_group_mut(&mut self.rules, &parent_path) {
            let rule = if union {
                Rule::Union(GroupRule::new())
            } else {
                Rule::Intersect(GroupRule::new())
            };
            group.rules.push(rule);
            let mut new_path = parent_path.clone();
            new_path.push(group.rules.len() - 1);
            self.selected_rule = new_path;
        }
    }

    fn begin_rule_editor(&mut self, kind: RuleKind) {
        let parent_path = self.selected_rule.clone();
        if !get_rule(&self.rules, &parent_path)
            .map(|rule| rule.is_group())
            .unwrap_or(false)
        {
            return;
        }
        if get_group_mut(&mut self.rules, &parent_path).is_none() {
            return;
        }
        self.editor = Some(RuleEditor {
            kind,
            name: String::new(),
            value: String::new(),
            operator_index: 0,
            target: RuleTarget::New(parent_path),
            error: None,
        });
    }

    fn edit_selected_rule(&mut self) {
        let path = self.selected_rule.clone();
        if path.is_empty() {
            return;
        }
        let Some(rule) = get_rule(&self.rules, &path).cloned() else {
            return;
        };
        let kind = match &rule {
            Rule::Byte(_) | Rule::Short(_) | Rule::Int(_) | Rule::Long(_) => {
                let tag_type = match &rule {
                    Rule::Byte(_) => TagType::Byte,
                    Rule::Short(_) => TagType::Short,
                    Rule::Int(_) => TagType::Int,
                    _ => TagType::Long,
                };
                RuleKind::Numeric(tag_type)
            }
            Rule::Float(_) => RuleKind::Float(TagType::Float),
            Rule::Double(_) => RuleKind::Float(TagType::Double),
            Rule::String(_) => RuleKind::String,
            Rule::Wildcard(_) => RuleKind::Wildcard,
            Rule::Union(_) | Rule::Intersect(_) | Rule::Root(_) => return,
        };
        let (name, value, operator_index) = match &rule {
            Rule::Byte(rule) | Rule::Short(rule) | Rule::Int(rule) | Rule::Long(rule) => (
                rule.name.clone(),
                rule.value.to_string(),
                numeric_index(rule.operator),
            ),
            Rule::Float(rule) | Rule::Double(rule) => (
                rule.name.clone(),
                rule.value.to_string(),
                numeric_index(rule.operator),
            ),
            Rule::String(rule) => (
                rule.name.clone(),
                rule.value.clone(),
                string_index(rule.operator),
            ),
            Rule::Wildcard(rule) => (
                rule.name.clone(),
                rule.value.clone(),
                wildcard_index(rule.operator),
            ),
            _ => return,
        };
        self.editor = Some(RuleEditor {
            kind,
            name,
            value,
            operator_index,
            target: RuleTarget::Edit(path),
            error: None,
        });
    }

    fn delete_selected_rule(&mut self) {
        let path = self.selected_rule.clone();
        if path.is_empty() {
            return;
        }
        let parent_path = path[..path.len() - 1].to_vec();
        let index = *path.last().unwrap();
        if let Some(group) = get_group_mut(&mut self.rules, &parent_path) {
            if index < group.rules.len() {
                group.rules.remove(index);
            }
        }
        self.selected_rule.clear();
    }

    fn show_rule_editor(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut outcome = None;
        let title = match editor.kind {
            RuleKind::Numeric(tag_type) | RuleKind::Float(tag_type) => {
                UI.format(TextKey::EditTagRule, &[&tag_type_label(tag_type)])
            }
            RuleKind::String => tr(TextKey::EditStringTagRule).to_string(),
            RuleKind::Wildcard => tr(TextKey::EditWildcardRule).to_string(),
        };
        egui::Modal::new(egui::Id::unique("rule_editor")).show(ctx, |ui| {
            ui.set_width(273.0);
            ui.heading(&title);
            ui.add_space(4.0);
            ui.group(|ui| {
                ui.set_width(250.0);
                ui.label(tr(TextKey::Rule));
                egui::Grid::new("rule_editor_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr(TextKey::TagName));
                        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(142.0));
                        ui.end_row();
                        ui.label(tr(TextKey::TagValue));
                        ui.add(egui::TextEdit::singleline(&mut editor.value).desired_width(142.0));
                        ui.end_row();
                        ui.label("");
                        let operators = operator_labels(editor.kind);
                        let selected = operators
                            .get(editor.operator_index)
                            .copied()
                            .unwrap_or(TextKey::Equals);
                        egui::ComboBox::from_id_salt("rule_operator")
                            .selected_text(tr(selected))
                            .width(142.0)
                            .show_ui(ui, |ui| {
                                for (index, label) in operators.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut editor.operator_index,
                                        index,
                                        tr(*label),
                                    );
                                }
                            });
                        ui.end_row();
                    });
            });
            if let Some(error) = &editor.error {
                ui.colored_label(Color32::RED, error);
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Some(false);
                }
                if ui.button(tr(TextKey::Ok)).clicked() {
                    outcome = Some(true);
                }
            });
        });
        match outcome {
            Some(true) => {
                if let Some(rule) = build_rule(editor) {
                    match editor.target.clone() {
                        RuleTarget::New(parent_path) => {
                            if let Some(group) = get_group_mut(&mut self.rules, &parent_path) {
                                group.rules.push(rule);
                                let mut new_path = parent_path.clone();
                                new_path.push(group.rules.len() - 1);
                                self.selected_rule = new_path;
                                self.editor = None;
                            }
                        }
                        RuleTarget::Edit(path) => {
                            if let Some(slot) = get_rule_mut(&mut self.rules, &path) {
                                *slot = rule;
                                self.editor = None;
                            }
                        }
                    }
                }
            }
            Some(false) => self.editor = None,
            None => {}
        }
    }

    // ------------------------------------------------------------------
    // Replacement tree
    // ------------------------------------------------------------------

    fn show_replace_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(TextKey::DeleteSelectedTag)).clicked() {
                if let Some(index) = self.selected_replacement {
                    if index < self.replacements.len() {
                        self.replacements.remove(index);
                        self.selected_replacement = None;
                    }
                }
            }
            for (label, tag_type) in [
                (tr(TextKey::Byte), TagType::Byte),
                (tr(TextKey::Short), TagType::Short),
                (tr(TextKey::Int), TagType::Int),
                (tr(TextKey::Long), TagType::Long),
                (tr(TextKey::Float), TagType::Float),
                (tr(TextKey::Double), TagType::Double),
                (tr(TextKey::ByteArray), TagType::ByteArray),
                (tr(TextKey::IntArray), TagType::IntArray),
                (tr(TextKey::LongArray), TagType::LongArray),
                (tr(TextKey::String), TagType::String),
                (tr(TextKey::List), TagType::List),
                (tr(TextKey::Compound), TagType::Compound),
            ] {
                let text = UI.format(TextKey::AddTypedTag, &[&label]);
                if ui.button(label).on_hover_text(&text).clicked() {
                    self.tag_create = Some(TagCreateDialog {
                        tag_type,
                        name: String::new(),
                        size: String::new(),
                        error: None,
                    });
                }
            }
            if ui.button(tr(TextKey::EditSelectedTag)).clicked() {
                if let Some(index) = self.selected_replacement {
                    self.begin_edit_replacement(index);
                }
            }
        });
    }

    fn show_replacement_tree(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("replacement_tree")
            .max_height(220.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.replacements.is_empty() {
                    ui.label(tr(TextKey::NoReplacementTags));
                }
                for index in 0..self.replacements.len() {
                    let selected = self.selected_replacement == Some(index);
                    let replacement = &self.replacements[index];
                    let label =
                        NodeText::tag(Some(replacement.name.clone()), &replacement.tag).render(UI);
                    let response = ui.selectable_label(selected, label);
                    if response.clicked() {
                        self.selected_replacement = Some(index);
                    }
                    if response.double_clicked() {
                        self.selected_replacement = Some(index);
                        self.begin_edit_replacement(index);
                    }
                    response.context_menu(|ui| {
                        if ui.button(tr(TextKey::EditValue)).clicked() {
                            self.selected_replacement = Some(index);
                            self.begin_edit_replacement(index);
                            ui.close();
                        }
                        if ui.button(tr(TextKey::Rename)).clicked() {
                            self.selected_replacement = Some(index);
                            self.rename_dialog = Some(RenameDialog {
                                index,
                                value: self.replacements[index].name.clone(),
                                error: None,
                            });
                            ui.close();
                        }
                        if ui.button(tr(TextKey::Delete)).clicked() {
                            self.replacements.remove(index);
                            self.selected_replacement = None;
                            ui.close();
                        }
                    });
                }
            });
    }

    fn begin_edit_replacement(&mut self, index: usize) {
        let Some(replacement) = self.replacements.get(index) else {
            return;
        };
        match &*replacement.tag.borrow() {
            TagValue::Byte(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: value.to_string(),
                    error: None,
                })
            }
            TagValue::Short(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: value.to_string(),
                    error: None,
                })
            }
            TagValue::Int(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: value.to_string(),
                    error: None,
                })
            }
            TagValue::Long(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: value.to_string(),
                    error: None,
                })
            }
            TagValue::Float(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: nbt_model::format::numfmt::format_g_f32(*value),
                    error: None,
                })
            }
            TagValue::Double(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: nbt_model::format::numfmt::format_g_f64(*value),
                    error: None,
                })
            }
            TagValue::String(value) => {
                self.value_edit = Some(ValueEditDialog {
                    index,
                    text: value.clone(),
                    error: None,
                })
            }
            TagValue::ByteArray(_)
            | TagValue::ShortArray(_)
            | TagValue::IntArray(_)
            | TagValue::LongArray(_) => {
                let (bytes, bytes_per_elem) = array_bytes(&replacement.tag);
                self.array_edit = Some(ArrayEditDialog {
                    index,
                    hex: HexEditorState::new(0, &replacement.name, bytes, bytes_per_elem),
                });
            }
            TagValue::Compound(_) | TagValue::List(_) => {}
        }
    }

    fn show_tag_create(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.tag_create.as_mut() else {
            return;
        };
        let mut outcome = None;
        egui::Modal::new(egui::Id::unique("replace_tag_create")).show(ctx, |ui| {
            ui.set_width(277.0);
            ui.heading(tr(TextKey::CreateTag));
            ui.add_space(4.0);
            egui::Grid::new("replace_tag_create_grid")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    ui.label(tr(TextKey::NameLabel));
                    ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(209.0));
                    ui.end_row();
                    if tag_is_sized(dialog.tag_type) {
                        ui.label(tr(TextKey::SizeLabel));
                        ui.add(egui::TextEdit::singleline(&mut dialog.size).desired_width(67.0));
                        ui.end_row();
                    }
                });
            if let Some(error) = &dialog.error {
                ui.colored_label(Color32::RED, error);
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Some(false);
                }
                if ui.button(tr(TextKey::Ok)).clicked() {
                    outcome = Some(true);
                }
            });
        });
        if let Some(true) = outcome {
            let name = dialog.name.trim().to_string();
            if name.is_empty() {
                dialog.error = Some(tr(TextKey::NameRequired).to_string());
            } else if self.replacements.iter().any(|tag| tag.name == name) {
                dialog.error = Some(tr(TextKey::DuplicateName).to_string());
            } else {
                let mut size = 0usize;
                let mut valid = true;
                if tag_is_sized(dialog.tag_type) {
                    match dialog.size.trim().parse::<i32>() {
                        Ok(value) => size = value.max(0) as usize,
                        Err(_) => {
                            dialog.error = Some(tr(TextKey::InvalidSize).to_string());
                            valid = false;
                        }
                    }
                }
                if valid {
                    let tag = crate::dialogs::create_tag_value(dialog.tag_type, size);
                    self.replacements.push(ReplacementTag { name, tag });
                    self.tag_create = None;
                }
            }
        } else if let Some(false) = outcome {
            self.tag_create = None;
        }
    }

    fn show_value_edit(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.value_edit.as_mut() else {
            return;
        };
        let mut outcome = None;
        egui::Modal::new(egui::Id::unique("replace_value_edit")).show(ctx, |ui| {
            ui.set_width(220.0);
            ui.heading(tr(TextKey::EditValueTitle));
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut dialog.text).desired_width(196.0));
            if let Some(error) = &dialog.error {
                ui.colored_label(Color32::RED, error);
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Some(false);
                }
                if ui.button(tr(TextKey::Ok)).clicked() {
                    outcome = Some(true);
                }
            });
        });
        match outcome {
            Some(true) => {
                let index = dialog.index;
                let text = dialog.text.clone();
                if let Some(replacement) = self.replacements.get(index) {
                    match apply_value_text(&replacement.tag, &text) {
                        Ok(()) => self.value_edit = None,
                        Err(error) => {
                            if let Some(dialog) = self.value_edit.as_mut() {
                                dialog.error = Some(error);
                            }
                        }
                    }
                }
            }
            Some(false) => self.value_edit = None,
            None => {}
        }
    }

    fn show_rename(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.rename_dialog.as_mut() else {
            return;
        };
        let mut outcome = None;
        egui::Modal::new(egui::Id::unique("replace_rename")).show(ctx, |ui| {
            ui.set_width(220.0);
            ui.heading(tr(TextKey::EditName));
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut dialog.value).desired_width(196.0));
            if let Some(error) = &dialog.error {
                ui.colored_label(Color32::RED, error);
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = Some(false);
                }
                if ui.button(tr(TextKey::Ok)).clicked() {
                    outcome = Some(true);
                }
            });
        });
        match outcome {
            Some(true) => {
                let name = dialog.value.trim().to_string();
                if name.is_empty() {
                    dialog.error = Some(tr(TextKey::NameRequired).to_string());
                } else if self
                    .replacements
                    .iter()
                    .enumerate()
                    .any(|(index, tag)| index != dialog.index && tag.name == name)
                {
                    dialog.error = Some(tr(TextKey::DuplicateName).to_string());
                } else {
                    let index = dialog.index;
                    if let Some(replacement) = self.replacements.get_mut(index) {
                        replacement.name = name;
                    }
                    self.rename_dialog = None;
                }
            }
            Some(false) => self.rename_dialog = None,
            None => {}
        }
    }

    fn show_array_edit(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.array_edit.as_mut() else {
            return;
        };
        match dialog.hex.show(ctx) {
            HexOutcome::None => {}
            HexOutcome::Cancel => self.array_edit = None,
            HexOutcome::Ok => {
                if let Some(replacement) = self.replacements.get(dialog.index) {
                    if let Some(value) = array_tag_value(&replacement.tag, &dialog.hex.bytes) {
                        *replacement.tag.borrow_mut() = value;
                    }
                }
                self.array_edit = None;
            }
        }
    }
}

fn tag_type_label(tag_type: TagType) -> &'static str {
    match tag_type {
        TagType::Byte => tr(TextKey::Byte),
        TagType::Short => tr(TextKey::Short),
        TagType::Int => tr(TextKey::Int),
        TagType::Long => tr(TextKey::Long),
        TagType::Float => tr(TextKey::Float),
        TagType::Double => tr(TextKey::Double),
        TagType::String => tr(TextKey::String),
        _ => tr(TextKey::Tag),
    }
}

fn numeric_index(operator: NumericOperator) -> usize {
    match operator {
        NumericOperator::Equals => 0,
        NumericOperator::NotEquals => 1,
        NumericOperator::GreaterThan => 2,
        NumericOperator::LessThan => 3,
        NumericOperator::Any => 4,
    }
}

fn numeric_operator(index: usize) -> NumericOperator {
    match index {
        1 => NumericOperator::NotEquals,
        2 => NumericOperator::GreaterThan,
        3 => NumericOperator::LessThan,
        4 => NumericOperator::Any,
        _ => NumericOperator::Equals,
    }
}

fn string_index(operator: StringOperator) -> usize {
    match operator {
        StringOperator::Equals => 0,
        StringOperator::NotEquals => 1,
        StringOperator::Contains => 2,
        StringOperator::NotContains => 3,
        StringOperator::StartsWith => 4,
        StringOperator::EndsWith => 5,
        StringOperator::Any => 6,
    }
}

fn string_operator(index: usize) -> StringOperator {
    match index {
        1 => StringOperator::NotEquals,
        2 => StringOperator::Contains,
        3 => StringOperator::NotContains,
        4 => StringOperator::StartsWith,
        5 => StringOperator::EndsWith,
        6 => StringOperator::Any,
        _ => StringOperator::Equals,
    }
}

fn wildcard_index(operator: WildcardOperator) -> usize {
    match operator {
        WildcardOperator::Equals => 0,
        WildcardOperator::NotEquals => 1,
        WildcardOperator::Any => 2,
    }
}

fn wildcard_operator(index: usize) -> WildcardOperator {
    match index {
        1 => WildcardOperator::NotEquals,
        2 => WildcardOperator::Any,
        _ => WildcardOperator::Equals,
    }
}

fn operator_labels(kind: RuleKind) -> &'static [TextKey] {
    match kind {
        RuleKind::Numeric(_) | RuleKind::Float(_) => &[
            TextKey::Equals,
            TextKey::NotEquals,
            TextKey::GreaterThan,
            TextKey::LessThan,
            TextKey::Any,
        ],
        RuleKind::String => &[
            TextKey::Equals,
            TextKey::NotEquals,
            TextKey::Contains,
            TextKey::NotContains,
            TextKey::StartsWith,
            TextKey::EndsWith,
            TextKey::Any,
        ],
        RuleKind::Wildcard => &[TextKey::Equals, TextKey::NotEquals, TextKey::Any],
    }
}

fn build_rule(editor: &mut RuleEditor) -> Option<Rule> {
    if editor.name.is_empty() {
        editor.error = Some(
            if matches!(editor.kind, RuleKind::Numeric(_) | RuleKind::Float(_)) {
                tr(TextKey::RuleMissingNameOrValue).to_string()
            } else {
                tr(TextKey::RuleMissingName).to_string()
            },
        );
        return None;
    }
    match editor.kind {
        RuleKind::Numeric(tag_type) => {
            let operator = numeric_operator(editor.operator_index);
            if operator != NumericOperator::Any {
                let parsed = parse_i64(&editor.value)
                    .or_else(|| parse_f64(&editor.value).map(|value| value as i64));
                let Some(value) = parsed else {
                    editor.error = Some(tr(TextKey::RuleMissingNameOrValue).to_string());
                    return None;
                };
                return Some(Rule::integral(
                    tag_type,
                    editor.name.clone(),
                    operator,
                    value,
                ));
            }
            Some(Rule::integral(tag_type, editor.name.clone(), operator, 0))
        }
        RuleKind::Float(tag_type) => {
            let operator = numeric_operator(editor.operator_index);
            if operator != NumericOperator::Any {
                let Some(value) = parse_f64(&editor.value) else {
                    editor.error = Some(tr(TextKey::RuleMissingNameOrValue).to_string());
                    return None;
                };
                return Some(Rule::float(tag_type, editor.name.clone(), operator, value));
            }
            Some(Rule::float(tag_type, editor.name.clone(), operator, 0.0))
        }
        RuleKind::String => Some(Rule::String(StringRule {
            name: editor.name.clone(),
            value: editor.value.clone(),
            operator: string_operator(editor.operator_index),
        })),
        RuleKind::Wildcard => Some(Rule::Wildcard(WildcardRule {
            name: editor.name.clone(),
            value: editor.value.clone(),
            operator: wildcard_operator(editor.operator_index),
        })),
    }
}

fn get_rule<'a>(rule: &'a Rule, path: &[usize]) -> Option<&'a Rule> {
    if path.is_empty() {
        return Some(rule);
    }
    let mut current = rule;
    for index in path {
        let group = current.group()?;
        current = group.rules.get(*index)?;
    }
    Some(current)
}

fn get_rule_mut<'a>(rule: &'a mut Rule, path: &[usize]) -> Option<&'a mut Rule> {
    if path.is_empty() {
        return Some(rule);
    }
    let mut current = rule;
    for index in path {
        let group = current.group_mut()?;
        current = group.rules.get_mut(*index)?;
    }
    Some(current)
}

fn get_group_mut<'a>(rule: &'a mut Rule, path: &[usize]) -> Option<&'a mut GroupRule> {
    get_rule_mut(rule, path)?.group_mut()
}

fn tag_is_sized(tag_type: TagType) -> bool {
    matches!(
        tag_type,
        TagType::ByteArray | TagType::IntArray | TagType::ShortArray | TagType::LongArray
    )
}

fn array_bytes(tag: &SharedTag) -> (Vec<u8>, usize) {
    match &*tag.borrow() {
        TagValue::ByteArray(data) => (data.clone(), 1),
        TagValue::ShortArray(data) => {
            let mut bytes = Vec::new();
            for value in data {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            (bytes, 2)
        }
        TagValue::IntArray(data) => {
            let mut bytes = Vec::new();
            for value in data {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            (bytes, 4)
        }
        TagValue::LongArray(data) => {
            let mut bytes = Vec::new();
            for value in data {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            (bytes, 8)
        }
        _ => (Vec::new(), 1),
    }
}

fn array_tag_value(tag: &SharedTag, bytes: &[u8]) -> Option<TagValue> {
    match tag_type(tag) {
        TagType::ByteArray => Some(TagValue::ByteArray(bytes.to_vec())),
        TagType::ShortArray => Some(TagValue::ShortArray(
            bytes
                .chunks_exact(2)
                .map(|chunk| i16::from_le_bytes([chunk[0], chunk[1]]))
                .collect(),
        )),
        TagType::IntArray => Some(TagValue::IntArray(
            bytes
                .chunks_exact(4)
                .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                .collect(),
        )),
        TagType::LongArray => Some(TagValue::LongArray(
            bytes
                .chunks_exact(8)
                .map(|chunk| i64::from_le_bytes(chunk.try_into().expect("8 byte chunk")))
                .collect(),
        )),
        _ => None,
    }
}

fn apply_value_text(tag: &SharedTag, text: &str) -> Result<(), String> {
    let mut borrowed = tag.borrow_mut();
    match &mut *borrowed {
        TagValue::Byte(value) => {
            let parsed: i8 = text
                .trim()
                .parse()
                .map_err(|error: std::num::ParseIntError| match error.kind() {
                    std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow => {
                        tr(TextKey::ValueOutOfRange).to_string()
                    }
                    _ => tr(TextKey::InvalidValueFormat).to_string(),
                })?;
            *value = parsed as u8;
        }
        TagValue::Short(value) => {
            *value = parse_i16(text).ok_or(tr(TextKey::InvalidValueFormat).to_string())?;
        }
        TagValue::Int(value) => {
            *value = parse_i32(text).ok_or(tr(TextKey::InvalidValueFormat).to_string())?;
        }
        TagValue::Long(value) => {
            *value = parse_i64(text).ok_or(tr(TextKey::InvalidValueFormat).to_string())?;
        }
        TagValue::Float(value) => {
            *value = nbt_model::format::numfmt::parse_f32_checked(text).map_err(
                |error| match error {
                    nbt_model::format::numfmt::FloatParseError::Overflow => {
                        tr(TextKey::ValueOutOfRange).to_string()
                    }
                    _ => tr(TextKey::InvalidValueFormat).to_string(),
                },
            )?;
        }
        TagValue::Double(value) => {
            *value = nbt_model::format::numfmt::parse_f64_checked(text).map_err(
                |error| match error {
                    nbt_model::format::numfmt::FloatParseError::Overflow => {
                        tr(TextKey::ValueOutOfRange).to_string()
                    }
                    _ => tr(TextKey::InvalidValueFormat).to_string(),
                },
            )?;
        }
        TagValue::String(value) => {
            *value = text.to_string();
        }
        _ => return Err(tr(TextKey::InvalidValueFormat).to_string()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(kind: RuleKind, name: &str, value: &str, operator_index: usize) -> RuleEditor {
        RuleEditor {
            kind,
            name: name.to_string(),
            value: value.to_string(),
            operator_index,
            target: RuleTarget::New(Vec::new()),
            error: None,
        }
    }

    #[test]
    fn numeric_rule_requires_name_and_value() {
        let mut state = editor(RuleKind::Numeric(TagType::Int), "", "1", 0);
        assert!(build_rule(&mut state).is_none());
        assert_eq!(state.error.as_deref(), Some("Rule missing name or value"));

        let mut state = editor(RuleKind::Numeric(TagType::Int), "Health", "abc", 0);
        assert!(build_rule(&mut state).is_none());
        assert_eq!(state.error.as_deref(), Some("Rule missing name or value"));

        let mut state = editor(RuleKind::Numeric(TagType::Int), "Health", "20", 0);
        let rule = build_rule(&mut state).unwrap();
        assert_eq!(rule.node_display(), "Health = 20");
    }

    #[test]
    fn numeric_any_operator_skips_value_validation() {
        let mut state = editor(RuleKind::Numeric(TagType::Byte), "Flag", "", 4);
        let rule = build_rule(&mut state).unwrap();
        assert_eq!(rule.node_display(), "Flag ANY ");
    }

    #[test]
    fn float_rule_accepts_long_text_via_double_parse() {
        let mut state = editor(RuleKind::Float(TagType::Double), "Ratio", "1.5", 2);
        let rule = build_rule(&mut state).unwrap();
        assert_eq!(rule.node_display(), "Ratio > 1.5");
    }

    #[test]
    fn string_rule_only_requires_name() {
        let mut state = editor(RuleKind::String, "", "", 0);
        assert!(build_rule(&mut state).is_none());
        assert_eq!(state.error.as_deref(), Some("Rule missing name"));

        let mut state = editor(RuleKind::String, "Name", "Steve", 2);
        let rule = build_rule(&mut state).unwrap();
        assert_eq!(rule.node_display(), "Name Contains \"Steve\"");
    }

    #[test]
    fn wildcard_rule_operators() {
        let mut state = editor(RuleKind::Wildcard, "Any", "", 2);
        let rule = build_rule(&mut state).unwrap();
        assert_eq!(rule.node_display(), "Any ANY ");
        assert_eq!(numeric_index(NumericOperator::LessThan), 3);
        assert_eq!(string_index(StringOperator::EndsWith), 5);
        assert_eq!(wildcard_index(WildcardOperator::NotEquals), 1);
    }
}
