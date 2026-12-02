//! Hex / text array editor, ported from `NBTExplorer/Windows/EditHex.cs`
//! (including its two tabs and number conversions).
//!
//! The original hosts a Be HexBox control with selection, nibble editing,
//! insert/overwrite mode and a Cut/Copy/Paste/SelectAll context menu.  This
//! module reproduces those behaviours in an egui grid.

use eframe::egui::{self, Align, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Vec2};

use nbt_model::NodeId;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HexTab {
    Text,
    Hex,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaretArea {
    HexHigh,
    HexLow,
    Ascii,
}

pub enum HexOutcome {
    None,
    Cancel,
    Ok,
}

pub struct HexEditorState {
    pub tag_node: NodeId,
    pub title: String,
    pub bytes_per_elem: usize,
    pub bytes: Vec<u8>,
    pub text: String,
    pub tab: HexTab,
    pub modified: bool,

    pub caret: usize,
    pub anchor: Option<usize>,
    pub area: CaretArea,
    pub insert_mode: bool,

    text_cursor: usize,
    last_line_count: usize,
}

impl HexEditorState {
    pub fn new(
        tag_node: NodeId,
        name: &str,
        bytes: Vec<u8>,
        bytes_per_elem: usize,
    ) -> HexEditorState {
        let normalized_elem = bytes_per_elem.max(1);
        let text = raw_to_text(&bytes, normalized_elem);
        HexEditorState {
            tag_node,
            title: format!("Editing: {name}"),
            bytes_per_elem: normalized_elem,
            bytes,
            text,
            // EditHex selects the hex view for single-byte elements on
            // Windows (Mono has no hex view, and multi-byte elements default
            // to the text view).
            tab: if normalized_elem > 1 {
                HexTab::Text
            } else {
                HexTab::Hex
            },
            modified: false,
            caret: 0,
            anchor: None,
            area: CaretArea::HexHigh,
            insert_mode: false,
            text_cursor: 0,
            last_line_count: 0,
        }
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if self.bytes.is_empty() {
            return None;
        }
        let start = anchor.min(self.caret).min(self.bytes.len() - 1);
        let end = anchor.max(self.caret).min(self.bytes.len() - 1);
        Some((start, end))
    }

    fn selected_bytes(&self) -> Vec<u8> {
        match self.selection() {
            Some((start, end)) => self.bytes[start..=end].to_vec(),
            None => Vec::new(),
        }
    }

    fn delete_selection_or_byte(&mut self) {
        if let Some((start, end)) = self.selection() {
            self.bytes.drain(start..=end);
            self.caret = start.min(self.bytes.len().saturating_sub(1));
            self.anchor = None;
            self.modified = true;
        } else if self.caret < self.bytes.len() {
            self.bytes.remove(self.caret);
            self.caret = self.caret.min(self.bytes.len().saturating_sub(1));
            self.modified = true;
        }
    }

    fn insert_bytes(&mut self, data: &[u8]) {
        match self.selection() {
            Some((start, end)) => {
                self.bytes.splice(start..=end, data.iter().copied());
                self.caret = start + data.len().saturating_sub(1);
                self.anchor = None;
            }
            None => {
                let at = self.caret.min(self.bytes.len());
                self.bytes.splice(at..at, data.iter().copied());
                self.caret = at + data.len().saturating_sub(1);
            }
        }
        self.modified = true;
    }

    fn write_bytes(&mut self, data: &[u8]) {
        if self.selection().is_some() || self.insert_mode {
            self.insert_bytes(data);
            return;
        }
        if self.bytes.is_empty() {
            self.bytes.extend_from_slice(data);
            self.caret = self.bytes.len().saturating_sub(1);
            self.modified = true;
            return;
        }
        let at = self.caret.min(self.bytes.len().saturating_sub(1));
        for (offset, byte) in data.iter().enumerate() {
            let index = at + offset;
            if index < self.bytes.len() {
                self.bytes[index] = *byte;
            } else {
                self.bytes.push(*byte);
            }
        }
        self.caret = at + data.len().saturating_sub(1);
        self.modified = true;
    }

    fn select_all(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        self.anchor = Some(0);
        self.caret = self.bytes.len() - 1;
    }

    fn move_caret(&mut self, target: usize, shift: bool) {
        if self.bytes.is_empty() {
            self.caret = 0;
            return;
        }
        let target = target.min(self.bytes.len() - 1);
        if shift {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = target;
    }

    fn apply_paste_text(&mut self, text: &str) {
        let data = parse_paste_hex(text);
        if !data.is_empty() {
            self.write_bytes(&data);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> HexOutcome {
        let mut outcome = HexOutcome::None;
        egui::Modal::new(egui::Id::unique("hex_editor")).show(ctx, |ui| {
            ui.set_width(532.0);
            ui.heading(&self.title);
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.tab == HexTab::Text, "Text View")
                    .clicked()
                {
                    if self.tab != HexTab::Text {
                        self.tab = HexTab::Text;
                        // TextView.SetRawData triggers TextChanged and marks
                        // the editor modified, exactly like the original.
                        self.text = raw_to_text(&self.bytes, self.bytes_per_elem);
                        self.modified = true;
                    }
                }
                if ui
                    .selectable_label(self.tab == HexTab::Hex, "Hex View")
                    .clicked()
                {
                    if self.tab != HexTab::Hex {
                        self.bytes = text_to_raw(&self.text, self.bytes_per_elem);
                        self.tab = HexTab::Hex;
                    }
                }
            });
            ui.separator();

            match self.tab {
                HexTab::Text => self.show_text_view(ui),
                HexTab::Hex => self.show_hex_view(ui, ctx),
            }

            ui.separator();
            self.show_status(ui);

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Import").clicked() {
                    self.import();
                }
                if ui.button("Export").clicked() {
                    self.export();
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        outcome = HexOutcome::Cancel;
                    }
                    if ui.button("OK").clicked() {
                        outcome = HexOutcome::Ok;
                    }
                });
            });
        });

        if matches!(outcome, HexOutcome::None) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            outcome = HexOutcome::Cancel;
        }
        if matches!(outcome, HexOutcome::Ok) && self.tab == HexTab::Text {
            // EditHex.Apply takes GetRawData() from the selected view.
            self.bytes = text_to_raw(&self.text, self.bytes_per_elem);
        }
        outcome
    }

    fn show_text_view(&mut self, ui: &mut egui::Ui) {
        let output = egui::ScrollArea::vertical()
            .max_height(263.0)
            .show(ui, |ui| {
                egui::TextEdit::multiline(&mut self.text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(500.0)
                    .desired_rows(14)
                    .show(ui)
            });
        let response = output.inner;
        if response.response.changed() {
            self.modified = true;
        }
        if let Some(range) = response.cursor_range {
            self.text_cursor = range.primary.index.0;
        }
    }

    fn show_hex_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let font = FontId::monospace(12.0);
        let char_width = 7.2_f32;
        let line_height = 17.0;
        let total_lines = (self.bytes.len() + 15) / 16;
        self.last_line_count = total_lines;

        let response = egui::ScrollArea::vertical()
            .max_height(263.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = 8.0 + (8.0 + 16.0 * 3.0 + 1.0 + 16.0 + 2.0) * char_width;
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(width, (total_lines.max(1) as f32) * line_height),
                    Sense::click_and_drag(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);

                let ascii_color = Color32::from_rgb(30, 30, 30);
                let text_color = ui.visuals().text_color();
                let selection_color = Color32::from_rgb(180, 210, 255);
                let caret_color = Color32::from_rgb(0, 90, 200);

                let hex_start = rect.left() + 8.0 * char_width;
                let byte_advance = 3.0 * char_width;
                let group_gap = char_width;
                let ascii_start = hex_start + 16.0 * byte_advance + group_gap + char_width;

                let byte_x = |index_in_line: usize| -> f32 {
                    hex_start
                        + index_in_line as f32 * byte_advance
                        + if index_in_line >= 8 { group_gap } else { 0.0 }
                };

                for line in 0..total_lines.max(1) {
                    let y = rect.top() + line as f32 * line_height;
                    if line < total_lines {
                        painter.text(
                            Pos2::new(rect.left(), y),
                            Align2::LEFT_TOP,
                            format!("{:08X}", line * 16),
                            font.clone(),
                            Color32::GRAY,
                        );
                    }
                    for column in 0..16 {
                        let index = line * 16 + column;
                        if index >= self.bytes.len() {
                            break;
                        }
                        let x = byte_x(column);
                        let selected = self
                            .selection()
                            .map(|(start, end)| index >= start && index <= end)
                            .unwrap_or(false);
                        if selected {
                            painter.rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(x - 1.0, y),
                                    Vec2::new(2.0 * char_width + 2.0, line_height),
                                ),
                                0.0,
                                selection_color,
                            );
                        }
                        painter.text(
                            Pos2::new(x, y),
                            Align2::LEFT_TOP,
                            format!("{:02X}", self.bytes[index]),
                            font.clone(),
                            text_color,
                        );
                        let ascii_byte = self.bytes[index];
                        let glyph = if (0x20..=0x7E).contains(&ascii_byte) {
                            ascii_byte as char
                        } else {
                            '.'
                        };
                        painter.text(
                            Pos2::new(ascii_start + column as f32 * char_width, y),
                            Align2::LEFT_TOP,
                            glyph.to_string(),
                            font.clone(),
                            ascii_color,
                        );
                        if index == self.caret {
                            let (caret_x, caret_width) = match self.area {
                                CaretArea::HexHigh => (x, char_width),
                                CaretArea::HexLow => (x + char_width, char_width),
                                CaretArea::Ascii => {
                                    (ascii_start + column as f32 * char_width, char_width)
                                }
                            };
                            painter.rect_stroke(
                                Rect::from_min_size(
                                    Pos2::new(caret_x, y),
                                    Vec2::new(caret_width.max(1.0), line_height),
                                ),
                                0.0,
                                egui::Stroke::new(1.0, caret_color),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }

                // Mouse interaction.
                if let Some(position) = response.interact_pointer_pos() {
                    if response.clicked() || response.dragged() {
                        let line = ((position.y - rect.top()) / line_height).floor() as isize;
                        let line = line.max(0) as usize;
                        if line < total_lines {
                            let mut index = None;
                            let mut area = CaretArea::HexHigh;
                            for column in 0..16 {
                                let x = byte_x(column);
                                if position.x >= x - 2.0 && position.x < x + 2.0 * char_width {
                                    index = Some(line * 16 + column);
                                    area = if position.x >= x + char_width {
                                        CaretArea::HexLow
                                    } else {
                                        CaretArea::HexHigh
                                    };
                                    break;
                                }
                            }
                            if index.is_none()
                                && position.x >= ascii_start - 2.0
                                && position.x < ascii_start + 16.0 * char_width
                            {
                                let column =
                                    ((position.x - ascii_start) / char_width).floor() as usize;
                                index = Some(line * 16 + column.min(15));
                                area = CaretArea::Ascii;
                            }
                            if let Some(index) = index {
                                let index = index.min(self.bytes.len().saturating_sub(1));
                                if response.dragged() {
                                    if self.anchor.is_none() {
                                        self.anchor = Some(self.caret);
                                    }
                                    self.caret = index;
                                } else {
                                    self.move_caret(index, ui.input(|i| i.modifiers.shift));
                                }
                                self.area = area;
                            }
                        }
                    }
                }

                response.context_menu(|ui| {
                    let has_selection = self.selection().is_some();
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Cut").shortcut_text("Ctrl+X"),
                        )
                        .clicked()
                    {
                        if let Some((start, end)) = self.selection() {
                            self.bytes.drain(start..=end);
                            self.anchor = None;
                            self.modified = true;
                            ui.close();
                        }
                    }
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Copy").shortcut_text("Ctrl+C"),
                        )
                        .clicked()
                    {
                        ctx.copy_text(hex_string(&self.selected_bytes()));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.bytes.is_empty(),
                            egui::Button::new("Paste").shortcut_text("Ctrl+V"),
                        )
                        .clicked()
                    {
                        if let Some(text) = read_clipboard(ctx) {
                            self.apply_paste_text(&text);
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("SelectAll").shortcut_text("Ctrl+A"))
                        .clicked()
                    {
                        self.select_all();
                        ui.close();
                    }
                });

                response
            })
            .inner;

        // Keyboard handling for the grid.
        if response.hovered() || self.tab == HexTab::Hex {
            let focused_text = ctx.memory(|memory| memory.focused().is_some());
            if !focused_text {
                self.handle_keys(ui, ctx);
            }
        }
    }

    fn handle_keys(&mut self, ui: &egui::Ui, ctx: &egui::Context) {
        let (events, modifiers) = ui.input(|input| (input.events.clone(), input.modifiers));
        let line_bytes = 16usize;
        for event in events {
            match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let shift = modifiers.shift;
                    match key {
                        Key::ArrowLeft => {
                            let target = self.caret.saturating_sub(1);
                            self.move_caret(target, shift);
                        }
                        Key::ArrowRight => {
                            let target = self.caret + 1;
                            self.move_caret(target, shift);
                        }
                        Key::ArrowUp => {
                            let target = self.caret.saturating_sub(line_bytes);
                            self.move_caret(target, shift);
                        }
                        Key::ArrowDown => {
                            let target = self.caret + line_bytes;
                            self.move_caret(target, shift);
                        }
                        Key::Home => {
                            let target = (self.caret / line_bytes) * line_bytes;
                            self.move_caret(target, shift);
                        }
                        Key::End => {
                            let target = (self.caret / line_bytes) * line_bytes + line_bytes - 1;
                            self.move_caret(target, shift);
                        }
                        Key::PageUp => {
                            let target = self.caret.saturating_sub(line_bytes * 16);
                            self.move_caret(target, shift);
                        }
                        Key::PageDown => {
                            let target = self.caret + line_bytes * 16;
                            self.move_caret(target, shift);
                        }
                        Key::Delete => self.delete_selection_or_byte(),
                        Key::Insert => self.insert_mode = !self.insert_mode,
                        Key::A if modifiers.command => self.select_all(),
                        Key::C if modifiers.command => {
                            ctx.copy_text(hex_string(&self.selected_bytes()));
                        }
                        Key::X if modifiers.command => {
                            ctx.copy_text(hex_string(&self.selected_bytes()));
                            if self.selection().is_some() {
                                self.delete_selection_or_byte();
                            }
                        }
                        Key::V if modifiers.command => {
                            if let Some(text) = read_clipboard(ctx) {
                                self.apply_paste_text(&text);
                            }
                        }
                        _ => {}
                    }
                }
                egui::Event::Text(text) => {
                    if modifiers.command {
                        continue;
                    }
                    self.type_text(&text);
                }
                egui::Event::Paste(text) => self.apply_paste_text(&text),
                _ => {}
            }
        }
    }

    fn type_text(&mut self, text: &str) {
        if self.bytes.is_empty() {
            return;
        }
        let index = self.caret.min(self.bytes.len() - 1);
        match self.area {
            CaretArea::Ascii => {
                for ch in text.chars() {
                    let code = ch as u32;
                    if code > 0xFF {
                        continue;
                    }
                    if self.insert_mode {
                        self.bytes.insert(index, code as u8);
                    } else {
                        self.bytes[index] = code as u8;
                    }
                    self.modified = true;
                    self.caret = (self.caret + 1).min(self.bytes.len().saturating_sub(1));
                }
            }
            CaretArea::HexHigh | CaretArea::HexLow => {
                for ch in text.chars() {
                    let Some(value) = ch.to_digit(16) else {
                        continue;
                    };
                    let value = value as u8;
                    match self.area {
                        CaretArea::HexHigh => {
                            self.bytes[index] = (self.bytes[index] & 0x0F) | (value << 4);
                            self.area = CaretArea::HexLow;
                        }
                        _ => {
                            self.bytes[index] = (self.bytes[index] & 0xF0) | value;
                            self.area = CaretArea::HexHigh;
                            self.caret = (self.caret + 1).min(self.bytes.len() - 1);
                        }
                    }
                    self.modified = true;
                }
            }
        }
    }

    fn show_status(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            HexTab::Hex => {
                let element = if self.bytes_per_elem == 0 {
                    0
                } else {
                    self.caret / self.bytes_per_elem
                };
                ui.horizontal(|ui| {
                    ui.monospace(format!("0x{:04X}", self.caret));
                    ui.monospace(format!("Element {element}"));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.monospace(if self.insert_mode {
                            "Insert"
                        } else {
                            "Overwrite"
                        });
                    });
                });
            }
            HexTab::Text => {
                let element = element_index_at(&self.text, self.text_cursor);
                ui.horizontal(|ui| {
                    ui.monospace(format!("Element {element}"));
                });
            }
        }
    }

    fn import(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("All Files", &["*"])
            .add_filter("Text Data (*.txt)", &["txt"])
            .pick_file()
        else {
            return;
        };
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(error) => {
                self.show_error("import", &path, &error.to_string());
                return;
            }
        };
        let imported = if extension == "txt" {
            let text = String::from_utf8_lossy(&data);
            text_to_raw(&text, self.bytes_per_elem)
        } else {
            data
        };
        self.bytes = imported.clone();
        self.text = raw_to_text(&imported, self.bytes_per_elem);
        self.caret = 0;
        self.anchor = None;
        self.modified = true;
    }

    fn export(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Binary Data", &["*"])
            .add_filter("Text Data (*.txt)", &["txt"])
            .save_file()
        else {
            return;
        };
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        let result = if extension == "txt" {
            std::fs::write(&path, raw_to_text(&self.bytes, self.bytes_per_elem))
        } else {
            std::fs::write(&path, &self.bytes)
        };
        if let Err(error) = result {
            self.show_error("export", &path, &error.to_string());
        }
    }

    fn show_error(&self, what: &str, path: &std::path::Path, error: &str) {
        let message = format!(
            "Failed to {what} data {} \"{}\"\n\nException: {error}",
            if what == "import" { "from" } else { "to" },
            path.to_string_lossy()
        );
        rfd::MessageDialog::new()
            .set_title("NBTExplorer")
            .set_description(message)
            .show();
    }
}

fn read_clipboard(ctx: &egui::Context) -> Option<String> {
    let _ = ctx;
    arboard::Clipboard::new()
        .ok()
        .and_then(|mut clipboard| clipboard.get_text().ok())
}

fn hex_string(data: &[u8]) -> String {
    data.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_paste_hex(text: &str) -> Vec<u8> {
    let mut values = Vec::new();
    for token in text.split_whitespace() {
        if token.len() == 2 {
            if let Ok(value) = u8::from_str_radix(token, 16) {
                values.push(value);
                continue;
            }
        }
        // Fall back to UTF-8 bytes for non-hex clipboard text.
        values.extend_from_slice(token.as_bytes());
        values.push(b' ');
    }
    if values.last() == Some(&b' ') {
        values.pop();
    }
    values
}

fn element_index_at(text: &str, char_index: usize) -> usize {
    let mut element: usize = 0;
    let mut in_word = false;
    for (index, ch) in text.chars().enumerate() {
        if index > char_index {
            break;
        }
        let whitespace = ch.is_whitespace();
        if !whitespace && !in_word {
            element += 1;
        }
        in_word = !whitespace;
    }
    // The original stores zero-based element indices keyed by the first
    // character of each element; scanning back from the caret yields the
    // element number minus one.
    element.saturating_sub(1)
}

/// `HexEditor.RawToText` — signed values, two spaces between elements and a
/// line break every 16/8/4/2 elements depending on element size.
pub fn raw_to_text(data: &[u8], bytes_per_elem: usize) -> String {
    let elements_per_line = match bytes_per_elem {
        1 => 16,
        2 => 8,
        4 => 4,
        8 => 2,
        _ => 1,
    };
    let mut out = String::new();
    let mut index = 0;
    while index + bytes_per_elem <= data.len() {
        let value = match bytes_per_elem {
            1 => (data[index] as i8).to_string(),
            2 => i16::from_le_bytes([data[index], data[index + 1]]).to_string(),
            4 => i32::from_le_bytes([
                data[index],
                data[index + 1],
                data[index + 2],
                data[index + 3],
            ])
            .to_string(),
            8 => i64::from_le_bytes([
                data[index],
                data[index + 1],
                data[index + 2],
                data[index + 3],
                data[index + 4],
                data[index + 5],
                data[index + 6],
                data[index + 7],
            ])
            .to_string(),
            _ => String::new(),
        };
        out.push_str(&value);
        let element_number = index / bytes_per_elem;
        if element_number % elements_per_line == elements_per_line - 1 {
            out.push_str("\r\n");
        } else {
            out.push_str("  ");
        }
        index += bytes_per_elem;
    }
    out
}

/// `HexEditor.TextToRaw` — parses whitespace separated signed numbers.
pub fn text_to_raw(text: &str, bytes_per_elem: usize) -> Vec<u8> {
    let items: Vec<&str> = text.split_whitespace().collect();
    let mut data = vec![0u8; bytes_per_elem * items.len()];
    for (item_index, item) in items.iter().enumerate() {
        let index = item_index * bytes_per_elem;
        match bytes_per_elem {
            1 => {
                if let Ok(value) = item.parse::<i8>() {
                    data[index] = value as u8;
                }
            }
            2 => {
                if let Ok(value) = item.parse::<i16>() {
                    data[index..index + 2].copy_from_slice(&value.to_le_bytes());
                }
            }
            4 => {
                if let Ok(value) = item.parse::<i32>() {
                    data[index..index + 4].copy_from_slice(&value.to_le_bytes());
                }
            }
            8 => {
                if let Ok(value) = item.parse::<i64>() {
                    data[index..index + 8].copy_from_slice(&value.to_le_bytes());
                }
            }
            _ => {}
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_text_conversion() {
        let text = raw_to_text(&[0x01, 0xFF, 0x7F], 1);
        assert_eq!(text, "1  -1  127  ");
        let round = text_to_raw(&text, 1);
        assert_eq!(round, vec![0x01, 0xFF, 0x7F]);
    }

    #[test]
    fn short_text_conversion_is_little_endian() {
        let text = raw_to_text(&[0x01, 0x00, 0xFF, 0xFF], 2);
        assert_eq!(text, "1  -1  ");
        assert_eq!(text_to_raw(&text, 2), vec![0x01, 0x00, 0xFF, 0xFF]);
    }

    #[test]
    fn int_lines_break_every_four_elements() {
        // 16 elements of 4 bytes: four lines, each terminated by CRLF.
        let data = vec![0u8; 4 * 16];
        let text = raw_to_text(&data, 4);
        assert_eq!(text.matches("\r\n").count(), 4);
    }

    #[test]
    fn trailing_partial_element_is_dropped() {
        let text = raw_to_text(&[0x01, 0x02, 0x03], 2);
        assert_eq!(text, "513  ");
    }

    #[test]
    fn text_element_indices_are_zero_based() {
        let text = "1  2  3";
        assert_eq!(element_index_at(text, 0), 0);
        assert_eq!(element_index_at(text, 1), 0);
        assert_eq!(element_index_at(text, 2), 0);
        assert_eq!(element_index_at(text, 3), 1);
        assert_eq!(element_index_at(text, 5), 1);
        assert_eq!(element_index_at(text, 6), 2);
    }
}
