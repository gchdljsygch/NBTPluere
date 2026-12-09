//! Chunk Finder dialog (`NBTExplorer/Windows/FindBlock.cs`).
//!
//! Five coordinate spaces (Region / Chunk / Block / Local Chunk / Local Block)
//! stay in sync exactly like the original: editing one field derives the
//! others, and derived values are shown as placeholders.

use crate::ui_text::{renderer, tr, TextKey};
use eframe::egui::{self, Align};
use nbt_model::{NodeId, NodeKind, NodeStore};

#[derive(Default, Clone)]
struct CoordGroup {
    region: Option<i32>,
    chunk: Option<i32>,
    block: Option<i32>,
    local_chunk: Option<i32>,
    local_block: Option<i32>,

    region_text: String,
    chunk_text: String,
    block_text: String,
    local_chunk_text: String,
    local_block_text: String,

    region_hint: String,
    chunk_hint: String,
    block_hint: String,
    local_chunk_hint: String,
    local_block_hint: String,
}

#[derive(Clone)]
pub struct ChunkFinderState {
    pub root: Option<NodeId>,
    x: CoordGroup,
    z: CoordGroup,
}

pub enum ChunkFinderOutcome {
    None,
    Cancel,
    Find,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Field {
    Region,
    Chunk,
    Block,
    LocalChunk,
    LocalBlock,
}

impl ChunkFinderState {
    pub fn new(root: Option<NodeId>) -> ChunkFinderState {
        let mut state = ChunkFinderState {
            root,
            x: CoordGroup::default(),
            z: CoordGroup::default(),
        };
        state.x.region_text = "0".to_string();
        state.z.region_text = "0".to_string();
        apply(&mut state.x, Field::Region, "0", true);
        apply(&mut state.z, Field::Region, "0", true);
        state
    }

    fn valid(&self) -> bool {
        self.x.local_chunk.is_some() && self.z.local_chunk.is_some()
    }

    pub fn show(&mut self, ctx: &egui::Context) -> ChunkFinderOutcome {
        let mut outcome = ChunkFinderOutcome::None;
        egui::Modal::new(egui::Id::unique("chunk_finder")).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.heading(tr(TextKey::ChunkFinder));
            ui.add_space(4.0);
            egui::Grid::new("chunk_finder_grid")
                .num_columns(3)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    group_box(
                        ui,
                        tr(TextKey::Region),
                        &mut self.x,
                        &mut self.z,
                        Field::Region,
                    );
                    group_box(
                        ui,
                        tr(TextKey::Chunk),
                        &mut self.x,
                        &mut self.z,
                        Field::Chunk,
                    );
                    group_box(
                        ui,
                        tr(TextKey::Block),
                        &mut self.x,
                        &mut self.z,
                        Field::Block,
                    );
                    ui.end_row();
                    ui.label("");
                    group_box(
                        ui,
                        tr(TextKey::LocalChunk),
                        &mut self.x,
                        &mut self.z,
                        Field::LocalChunk,
                    );
                    group_box(
                        ui,
                        tr(TextKey::LocalBlock),
                        &mut self.x,
                        &mut self.z,
                        Field::LocalBlock,
                    );
                    ui.end_row();
                });
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(TextKey::Cancel)).clicked() {
                    outcome = ChunkFinderOutcome::Cancel;
                }
                if ui
                    .add_enabled(self.valid(), egui::Button::new(tr(TextKey::FindChunk)))
                    .clicked()
                {
                    outcome = ChunkFinderOutcome::Find;
                }
            });
        });
        if matches!(outcome, ChunkFinderOutcome::None) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                outcome = ChunkFinderOutcome::Cancel;
            } else if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && self.valid() {
                outcome = ChunkFinderOutcome::Find;
            }
        }
        outcome
    }

    /// `FindBlock.Search`: only directories, region files and chunks are
    /// descended; NBT files and other nodes are ignored.
    pub fn find(&self, store: &mut NodeStore) -> Option<NodeId> {
        let root = self.root.filter(|&id| store.is_alive(id))?;
        let rx = self.x.region?;
        let rz = self.z.region?;
        let lx = self.x.local_chunk?;
        let lz = self.z.local_chunk?;
        search(store, root, rx, rz, lx, lz)
    }
}

fn group_box(ui: &mut egui::Ui, title: &str, x: &mut CoordGroup, z: &mut CoordGroup, field: Field) {
    ui.group(|ui| {
        ui.set_width(142.0);
        ui.label(title);
        for (label, group) in [(tr(TextKey::AxisX), &mut *x), (tr(TextKey::AxisZ), &mut *z)] {
            ui.horizontal(|ui| {
                ui.label(label);
                let (text, hint) = field_parts(group, field);
                let hint = hint.clone();
                let response = ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width(100.0)
                        .hint_text(hint),
                );
                if response.changed() {
                    let value = text.clone();
                    if value.trim().parse::<i32>().is_ok() {
                        apply(group, field, &value, true);
                    }
                }
            });
        }
    });
}

fn field_parts(group: &mut CoordGroup, field: Field) -> (&mut String, &mut String) {
    match field {
        Field::Region => (&mut group.region_text, &mut group.region_hint),
        Field::Chunk => (&mut group.chunk_text, &mut group.chunk_hint),
        Field::Block => (&mut group.block_text, &mut group.block_hint),
        Field::LocalChunk => (&mut group.local_chunk_text, &mut group.local_chunk_hint),
        Field::LocalBlock => (&mut group.local_block_text, &mut group.local_block_hint),
    }
}

fn parse_int(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok()
}

fn coordinate_range(start: i32, end: i32) -> String {
    renderer().format(TextKey::CoordinateRange, &[&start, &end])
}

fn mod_positive(value: i32, modulus: i32) -> i32 {
    ((value % modulus) + modulus) % modulus
}

/// Sets the field's value and either its text (primary edits) or its
/// placeholder (derived values).
fn set(group: &mut CoordGroup, field: Field, value_text: &str, primary: bool) {
    let (text, hint) = field_parts(group, field);
    if primary {
        *text = value_text.to_string();
        hint.clear();
    } else {
        text.clear();
        *hint = value_text.to_string();
    }
    let value = parse_int(value_text);
    match field {
        Field::Region => group.region = value,
        Field::Chunk => group.chunk = value,
        Field::Block => group.block = value,
        Field::LocalChunk => group.local_chunk = value,
        Field::LocalBlock => group.local_block = value,
    }
}

fn apply(group: &mut CoordGroup, field: Field, value: &str, primary: bool) {
    match field {
        Field::Region => apply_region(group, value, primary),
        Field::Chunk => apply_chunk(group, value, primary),
        Field::Block => apply_block(group, value, primary),
        Field::LocalChunk => apply_local_chunk(group, value, primary),
        Field::LocalBlock => apply_local_block(group, value, primary),
    }
}

fn watermark_active(group: &CoordGroup, field: Field) -> bool {
    let text = match field {
        Field::Region => &group.region_text,
        Field::Chunk => &group.chunk_text,
        Field::Block => &group.block_text,
        Field::LocalChunk => &group.local_chunk_text,
        Field::LocalBlock => &group.local_block_text,
    };
    text.trim().is_empty()
}

fn apply_region(group: &mut CoordGroup, value: &str, primary: bool) {
    set(group, Field::Region, value, primary);
    if !primary {
        return;
    }
    let Some(region) = group.region else {
        return;
    };
    if group.local_chunk.is_some() && !watermark_active(group, Field::LocalChunk) {
        let local_chunk = group.local_chunk.unwrap();
        let chunk = region * 32 + local_chunk;
        apply_chunk(group, &chunk.to_string(), false);
        if group.local_block.is_some() && !watermark_active(group, Field::LocalBlock) {
            let block = region * 32 * 16 + local_chunk * 16 + group.local_block.unwrap();
            apply_block(group, &block.to_string(), false);
        } else {
            let start = chunk * 16;
            apply_block(group, &coordinate_range(start, start + 15), false);
            apply_local_block(group, &coordinate_range(0, 15), false);
        }
    } else {
        let chunk_start = region * 32;
        apply_chunk(
            group,
            &coordinate_range(chunk_start, chunk_start + 31),
            false,
        );
        let block_start = region * 32 * 16;
        apply_block(
            group,
            &coordinate_range(block_start, block_start + 511),
            false,
        );
        apply_local_chunk(group, &coordinate_range(0, 31), false);
        apply_local_block(group, &coordinate_range(0, 15), false);
    }
}

fn apply_chunk(group: &mut CoordGroup, value: &str, primary: bool) {
    set(group, Field::Chunk, value, primary);
    if !primary {
        return;
    }
    let Some(chunk) = group.chunk else {
        return;
    };
    apply_region(group, &(chunk >> 5).to_string(), false);
    apply_local_chunk(group, &mod_positive(chunk, 32).to_string(), false);
    if group.local_block.is_some() && !watermark_active(group, Field::LocalBlock) {
        let block = chunk * 16 + group.local_block.unwrap();
        apply_block(group, &block.to_string(), false);
    } else {
        let start = chunk * 16;
        apply_block(group, &coordinate_range(start, start + 15), false);
        apply_local_block(group, &coordinate_range(0, 15), false);
    }
}

fn apply_block(group: &mut CoordGroup, value: &str, primary: bool) {
    set(group, Field::Block, value, primary);
    if !primary {
        return;
    }
    let Some(block) = group.block else {
        return;
    };
    apply_region(group, &((block >> 4) >> 5).to_string(), false);
    apply_chunk(group, &(block >> 4).to_string(), false);
    apply_local_chunk(group, &mod_positive(block >> 4, 32).to_string(), false);
    apply_local_block(group, &mod_positive(block, 16).to_string(), false);
}

fn apply_local_chunk(group: &mut CoordGroup, value: &str, primary: bool) {
    set(group, Field::LocalChunk, value, primary);
    if !primary {
        return;
    }
    let Some(local_chunk) = group.local_chunk else {
        return;
    };
    if let Some(region) = group.region {
        let chunk = region * 32 + local_chunk;
        apply_chunk(group, &chunk.to_string(), false);
        if group.local_block.is_some() && !watermark_active(group, Field::LocalBlock) {
            let block = region * 32 * 16 + local_chunk * 16 + group.local_block.unwrap();
            apply_block(group, &block.to_string(), false);
        } else {
            let start = (region * 32 + local_chunk) * 16;
            apply_block(group, &coordinate_range(start, start + 15), false);
            apply_local_block(group, &coordinate_range(0, 15), false);
        }
    } else {
        apply_region(group, tr(TextKey::AnyCoordinate), false);
        apply_chunk(group, tr(TextKey::AnyCoordinate), false);
        apply_block(group, tr(TextKey::AnyCoordinate), false);
        apply_local_block(group, &coordinate_range(0, 15), false);
    }
}

fn apply_local_block(group: &mut CoordGroup, value: &str, primary: bool) {
    set(group, Field::LocalBlock, value, primary);
    if !primary {
        return;
    }
    if group.region.is_some()
        && group.local_chunk.is_some()
        && !watermark_active(group, Field::LocalChunk)
    {
        let region = group.region.unwrap();
        let local_chunk = group.local_chunk.unwrap();
        let local_block = group.local_block.unwrap_or(0);
        let chunk = region * 32 + local_chunk;
        apply_chunk(group, &chunk.to_string(), false);
        let block = region * 32 * 16 + local_chunk * 16 + local_block;
        apply_block(group, &block.to_string(), false);
    } else {
        apply_region(group, tr(TextKey::AnyCoordinate), false);
        apply_chunk(group, tr(TextKey::AnyCoordinate), false);
        apply_block(group, tr(TextKey::AnyCoordinate), false);
    }
}

fn search(
    store: &mut NodeStore,
    node: NodeId,
    region_x: i32,
    region_z: i32,
    local_chunk_x: i32,
    local_chunk_z: i32,
) -> Option<NodeId> {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        match store.kind(node) {
            NodeKind::Directory { .. } => {}
            NodeKind::RegionFile { .. } => {
                let key = nbt_model::format::region::parse_region_name(&store.node_path_name(node));
                if !key.is_valid() || key.x != region_x || key.z != region_z {
                    continue;
                }
            }
            NodeKind::RegionChunk { x, z, .. } if *x == local_chunk_x && *z == local_chunk_z => {
                return Some(node)
            }
            _ => continue,
        }
        if store.expand(node).is_ok() {
            stack.extend(store.children(node).iter().rev().copied());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbt_format::{save_tree_file, CompressionType, NbtTree, RegionFile, TagCompound};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "chunk-finder-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn initial_state_matches_region_zero_and_needs_local_chunk() {
        let state = ChunkFinderState::new(Some(0));
        assert_eq!(state.x.region, Some(0));
        assert_eq!(state.z.region, Some(0));
        assert_eq!(state.x.local_chunk, None);
        assert!(!state.valid());
        assert_eq!(state.x.chunk_hint, "(0 to 31)");
        assert_eq!(state.x.block_hint, "(0 to 511)");
        assert_eq!(state.x.local_block_hint, "(0 to 15)");
    }

    #[test]
    fn editing_chunk_derives_region_and_locals() {
        let mut state = ChunkFinderState::new(Some(0));
        apply(&mut state.x, Field::Chunk, "5", true);
        apply(&mut state.z, Field::Chunk, "7", true);
        assert!(state.valid());
        assert_eq!(state.x.region, Some(0));
        assert_eq!(state.x.local_chunk, Some(5));
        assert_eq!(state.z.local_chunk, Some(7));
        assert_eq!(state.x.block, None);
        assert_eq!(state.x.block_hint, "(80 to 95)");
        assert_eq!(state.x.chunk_text, "5");
        assert_eq!(state.x.region_text, "");
        assert_eq!(state.x.region_hint, "0");
    }

    #[test]
    fn editing_local_block_below_local_chunk_derives_block_and_chunk() {
        let mut state = ChunkFinderState::new(Some(0));
        apply(&mut state.x, Field::LocalChunk, "5", true);
        apply(&mut state.x, Field::LocalBlock, "3", true);
        assert_eq!(state.x.chunk, Some(5));
        assert_eq!(state.x.block, Some(5 * 16 + 3));
        assert_eq!(state.x.local_block, Some(3));
    }

    #[test]
    fn watermarked_local_chunk_does_not_anchor_local_block() {
        // Matches FindBlock: typing Chunk leaves LocalChunk as a watermark, so
        // a subsequent Local Block edit takes the "(ANY)" branch.
        let mut state = ChunkFinderState::new(Some(0));
        apply(&mut state.x, Field::Chunk, "5", true);
        apply(&mut state.x, Field::LocalBlock, "3", true);
        assert_eq!(state.x.block, None);
        // ApplyLocalBlock assigns its own field before the ANY branch, and the
        // original leaves that assignment in place.
        assert_eq!(state.x.local_block, Some(3));
        assert_eq!(state.x.region, None);
        assert_eq!(state.x.chunk, None);
    }

    #[test]
    fn search_finds_matching_region_chunk() {
        let dir = temp_dir("search");
        let path = dir.join("r.0.0.mca");
        {
            let mut region = RegionFile::open(&path).unwrap();
            for (x, z) in [(1, 1), (5, 7)] {
                let tree = NbtTree::with_root("", TagCompound::new());
                region.write_chunk(x, z, &tree.to_bytes().unwrap()).unwrap();
            }
        }
        let mut store = nbt_model::NodeStore::new();
        let failures = store.open_paths(&[path.to_string_lossy().into_owned()]);
        assert_eq!(failures, 0);
        let root = store.roots()[0];

        let mut state = ChunkFinderState::new(Some(root));
        apply(&mut state.x, Field::Chunk, "5", true);
        apply(&mut state.z, Field::Chunk, "7", true);
        let found = state.find(&mut store).expect("chunk 5,7");
        assert_eq!(store.node_path_name(found), "5.7");

        // A different region coordinate must not match.
        let mut other = ChunkFinderState::new(Some(root));
        apply(&mut other.x, Field::Region, "1", true);
        apply(&mut other.z, Field::Region, "1", true);
        apply(&mut other.x, Field::LocalChunk, "5", true);
        apply(&mut other.z, Field::LocalChunk, "7", true);
        assert!(other.find(&mut store).is_none());

        let _ = save_tree_file(
            dir.join("unused.dat"),
            CompressionType::GZip,
            &NbtTree::with_root("", TagCompound::new()),
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
