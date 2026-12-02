use super::{Action, App};
use eframe::egui::{self, emath::GuiRounding, Color32, FontId, Key, Pos2, Rect, Sense, Vec2};
use nbt_model::shared::tag_type;
use nbt_model::{natural_compare, NodeId, NodeKind, NodeStore, TagType};

const ROW_HEIGHT: f32 = 18.0;
/// Left padding of a tree row, before the depth indentation.
const TREE_ROW_PADDING: f32 = 4.0;
/// Indent added by one tree depth level; also the width of the expander gutter.
const TREE_INDENT: f32 = 14.0;
/// Side length of the `+`/`−` expander box drawn for expandable rows.
const TREE_EXPANDER_SIZE: f32 = 9.0;

fn icon_for_node(store: &NodeStore, id: NodeId) -> &'static str {
    match store.kind(id) {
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

pub(super) struct VisibleRow {
    pub(super) node: NodeId,
    depth: usize,
    pub(super) display: String,
    icon: &'static str,
    expanded: bool,
    has_children: bool,
}

impl VisibleRow {
    fn new(store: &NodeStore, node: NodeId, depth: usize) -> Self {
        Self {
            node,
            depth,
            display: store.node_display(node),
            icon: icon_for_node(store, node),
            expanded: store.is_expanded(node),
            has_children: store.has_unexpanded_children(node) || !store.children(node).is_empty(),
        }
    }
}

pub(super) fn visible_rows(store: &NodeStore) -> Vec<VisibleRow> {
    let mut rows = Vec::new();
    let mut stack: Vec<_> = store
        .roots()
        .iter()
        .rev()
        .map(|&id| VisibleRow::new(store, id, 0))
        .collect();
    while let Some(row) = stack.pop() {
        let id = row.node;
        let depth = row.depth + 1;
        let expanded = row.expanded;
        rows.push(row);
        if !expanded {
            continue;
        }
        let children = store
            .children(id)
            .iter()
            .map(|&child| VisibleRow::new(store, child, depth));
        if store.is_ordered_container(id) {
            stack.extend(children.rev());
        } else {
            let mut children: Vec<_> = children
                .map(|row| {
                    let order = match store.tag_type_of(row.node) {
                        Some(TagType::Compound) => 0,
                        Some(TagType::List) => 1,
                        Some(
                            TagType::ByteArray
                            | TagType::IntArray
                            | TagType::LongArray
                            | TagType::ShortArray,
                        ) => 3,
                        Some(_) => 2,
                        None => {
                            u8::from(!matches!(store.kind(row.node), NodeKind::Directory { .. }))
                        }
                    };
                    (order, row)
                })
                .collect();
            children.sort_by(|(a, left), (b, right)| {
                a.cmp(b)
                    .then_with(|| natural_compare(&left.display, &right.display))
            });
            stack.extend(children.into_iter().rev().map(|(_, row)| row));
        }
    }
    rows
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

impl App {
    pub(super) fn delete_selection(&mut self) {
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

    pub(super) fn move_selection(&mut self, offset: i32) {
        if let Some(node) = self.primary {
            if self.store.change_relative_position(node, offset) {
                self.scroll_to = Some(node);
            }
        }
    }

    pub(super) fn select_single(&mut self, node: NodeId) {
        self.selected.clear();
        self.selected.push(node);
        self.primary = Some(node);
        self.anchor = Some(node);
    }

    pub(super) fn single(&self) -> Option<NodeId> {
        if self.selected.len() == 1 {
            self.primary
        } else {
            None
        }
    }

    fn toggle_expand(&mut self, node: NodeId) {
        self.schedule(
            "Updating tree...",
            move |store| {
                if !store.is_alive(node) {
                    return Ok(());
                }
                if store.is_expanded(node) {
                    store.collapse(node);
                    Ok(())
                } else {
                    store.expand(node)
                }
            },
            |app, result| {
                if let Err(error) = result {
                    app.show_message("", &error);
                }
            },
        );
    }

    fn expand_descendants(&mut self, node: NodeId, recursive: bool) {
        self.schedule(
            "Expanding tree...",
            move |store| {
                let mut stack = vec![node];
                while let Some(id) = stack.pop() {
                    if store.is_alive(id) && store.expand(id).is_ok() && (recursive || id == node) {
                        stack.extend(store.children(id).iter().rev().copied());
                    }
                }
            },
            |_, _| (),
        );
    }

    pub(super) fn prune_selection(&mut self) {
        if self
            .replace_window
            .as_ref()
            .and_then(|w| w.search_root)
            .is_some_and(|id| !self.store.is_alive(id))
        {
            self.replace_window = None;
        }
        self.selected.retain(|&node| self.store.is_alive(node));
        if let Some(primary) = self.primary {
            if !self.store.is_alive(primary) {
                self.primary = self.selected.first().copied();
            }
        }
    }

    pub(super) fn draw_tree(&mut self, root: &mut egui::Ui, busy: Option<&str>) {
        egui::CentralPanel::default().show(root, |ui| {
            if let Some(label) = busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
            let row_count = self.visible.len();
            let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(target) = self.scroll_to.take() {
                if let Some(index) = self.visible.iter().position(|row| row.node == target) {
                    let stride = ROW_HEIGHT + ui.spacing().item_spacing.y;
                    scroll = scroll.vertical_scroll_offset(
                        (index as f32 * stride - (ui.available_height() - stride) / 2.0).max(0.0),
                    );
                }
            }
            scroll.show_rows(ui, ROW_HEIGHT, row_count, |ui, range| {
                for index in range {
                    self.draw_row(ui, index, busy.is_none());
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

    fn draw_row(&mut self, ui: &mut egui::Ui, index: usize, interactive: bool) {
        let row = &self.visible[index];
        let (node, depth) = (row.node, row.depth);
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());

        let selected = self.selected.contains(&node);
        let text_color = if selected {
            Color32::WHITE
        } else {
            ui.visuals().text_color()
        };
        let has_children = row.has_children;
        let expanded = row.expanded;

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

            if let Some(texture) = self.icons.get(row.icon) {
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
                &row.display,
                FontId::proportional(13.0),
                text_color,
            );
        }

        if !interactive {
            return;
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
                    if let Some(from) = self.visible.iter().position(|row| row.node == anchor) {
                        let (start, end) = if from <= index {
                            (from, index)
                        } else {
                            (index, from)
                        };
                        for row in &self.visible[start..=end] {
                            let id = row.node;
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
                if matches!(self.store.kind(node), NodeKind::Directory { .. })
                    && ui.button("Open in Explorer").clicked()
                {
                    row_command = Some(RowCommand::OpenExplorer);
                    ui.close();
                }
            });
        }

        match row_command {
            Some(RowCommand::Collapse | RowCommand::Expand) => self.toggle_expand(node),
            Some(RowCommand::ExpandChildren) => self.expand_descendants(node, false),
            Some(RowCommand::ExpandTree) => self.expand_descendants(node, true),
            Some(RowCommand::MoveUp) => self.pending.push(Action::MoveUp),
            Some(RowCommand::MoveDown) => self.pending.push(Action::MoveDown),
            Some(RowCommand::OpenExplorer) => self.pending.push(Action::OpenInExplorer),
            None => {}
        }
    }

    pub(super) fn handle_tree_keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.message.is_some() || self.replace_window.is_some() {
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.visible.is_empty() {
            return;
        }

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
        if typed.is_none() && action.is_none() {
            return;
        }
        let current = self
            .primary
            .and_then(|id| self.visible.iter().position(|row| row.node == id));
        if let Some(character) = typed {
            let start = current.map(|index| index + 1).unwrap_or(0);
            let count = self.visible.len();
            for offset in 0..count {
                let index = (start + offset) % count;
                let node = self.visible[index].node;
                if self.visible[index]
                    .display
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
                let node = self.visible[target].node;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
            TreeKeyAction::Left => {
                let Some(node) = self.primary else { return };
                if self.store.is_expanded(node) && !self.store.children(node).is_empty() {
                    if !self.store.is_modified(node) {
                        self.toggle_expand(node);
                    }
                } else if let Some(parent) = self.store.parent(node) {
                    self.select_single(parent);
                    self.scroll_to = Some(parent);
                }
            }
            TreeKeyAction::Right => {
                let Some(node) = self.primary else { return };
                if !self.store.is_expanded(node) {
                    self.toggle_expand(node);
                } else if let Some(child) = current
                    .and_then(|i| self.visible.get(i + 1))
                    .map(|row| row.node)
                    .filter(|&child| self.store.parent(child) == Some(node))
                {
                    self.select_single(child);
                    self.scroll_to = Some(child);
                }
            }
            TreeKeyAction::Home => {
                let node = self.visible[0].node;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
            TreeKeyAction::End => {
                let node = self.visible[self.visible.len() - 1].node;
                self.select_single(node);
                self.scroll_to = Some(node);
            }
        }
    }
}
