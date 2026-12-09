//! `FileTypeRegistry`: which file name patterns open as which node type.
//!
//! Registration order matches the C# static constructor:
//! 1. `NbtFileDataNode`   — `\.(dat|nbt|schematic|dat_mcr|dat_old|bpt|rc)$`
//! 2. `RegionFileDataNode`— `^r\.(-?\d+)\.(-?\d+)\.(mcr|mca)$`
//! 3. `CubicRegionDataNode` — `^r2(\.-?\d+){3}\.(mcr|mca)$`
//!
//! The directory expander evaluates every registered type and keeps the *last*
//! match, and NBTExplorer's "open file" path falls back to
//! `NbtFileDataNode.TryCreateFrom` when no pattern matched.

use std::path::Path;

use nbt_format::{ByteOrder, CompressionType};

use crate::store::NodeKind;
use crate::StoreError;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FileType {
    NbtFile,
    RegionFile,
    CubicRegionFile,
}

pub struct FileTypeRecord {
    pub file_type: FileType,
    pub name_pattern_test: fn(&str) -> bool,
}

pub const REGISTERED_TYPES: &[FileTypeRecord] = &[
    FileTypeRecord {
        file_type: FileType::NbtFile,
        name_pattern_test: nbt_file_name_pattern,
    },
    FileTypeRecord {
        file_type: FileType::RegionFile,
        name_pattern_test: region_file_name_pattern,
    },
    FileTypeRecord {
        file_type: FileType::CubicRegionFile,
        name_pattern_test: cubic_region_file_name_pattern,
    },
];

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `\.(dat|nbt|schematic|dat_mcr|dat_old|bpt|rc)$`
pub fn nbt_file_name_pattern(path: &str) -> bool {
    let name = file_name(path);
    [
        ".dat",
        ".nbt",
        ".schematic",
        ".dat_mcr",
        ".dat_old",
        ".bpt",
        ".rc",
    ]
    .iter()
    .any(|extension| name.ends_with(extension))
}

/// `^r\.(-?\d+)\.(-?\d+)\.(mcr|mca)$`
pub fn region_file_name_pattern(path: &str) -> bool {
    let name = file_name(path);
    let Some(stem) = name
        .strip_suffix(".mca")
        .or_else(|| name.strip_suffix(".mcr"))
    else {
        return false;
    };
    let mut segments = stem.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    let Some(x) = segments.next() else {
        return false;
    };
    let Some(z) = segments.next() else {
        return false;
    };
    if segments.next().is_some() {
        return false;
    }
    first == "r" && is_integer(x) && is_integer(z)
}

/// `^r2(\.-?\d+){3}\.(mcr|mca)$`
pub fn cubic_region_file_name_pattern(path: &str) -> bool {
    let name = file_name(path);
    let Some(stem) = name
        .strip_suffix(".mca")
        .or_else(|| name.strip_suffix(".mcr"))
    else {
        return false;
    };
    let mut segments = stem.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    if first != "r2" {
        return false;
    }
    let mut count = 0;
    for segment in segments {
        if !is_integer(segment) {
            return false;
        }
        count += 1;
    }
    count == 3
}

fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Applies the registry the way `DirectoryDataNode.ExpandCore` does: every
/// matching record creates a node and the last one wins.
pub fn create_node_for_path(path: &str) -> Option<NodeKind> {
    create_node_for_path_with_order(path, ByteOrder::Big)
}

pub fn create_node_for_path_with_order(path: &str, order: ByteOrder) -> Option<NodeKind> {
    create_node_for_path_with_order_mode(path, Some(order))
}

/// Creates a node while optionally auto-detecting standalone NBT byte order.
pub fn create_node_for_path_with_order_mode(
    path: &str,
    order: Option<ByteOrder>,
) -> Option<NodeKind> {
    create_node(registered_type(path)?, path, order)
}

fn registered_type(path: &str) -> Option<FileType> {
    REGISTERED_TYPES
        .iter()
        .rev()
        .find(|record| (record.name_pattern_test)(path))
        .map(|record| record.file_type)
}

/// Explicit opens validate the entire file once, including unregistered extensions.
/// The node retains that tree until expansion or refresh.
pub(crate) fn open_document_result_with_order_mode(
    path: &str,
    order: Option<ByteOrder>,
) -> Result<NodeKind, StoreError> {
    match registered_type(path).unwrap_or(FileType::NbtFile) {
        FileType::NbtFile => {
            let (nbt, compression, byte_order) =
                match order {
                    Some(order) => {
                        let (nbt, compression) =
                            nbt_format::compression::load_tree_file_auto_with_order(path, order)
                                .map_err(|source| StoreError::ReadFile {
                                    path: Path::new(path).to_path_buf(),
                                    source,
                                })?;
                        (nbt, compression, order)
                    }
                    None => nbt_format::compression::load_tree_file_auto_detect(path).map_err(
                        |source| StoreError::ReadFile {
                            path: Path::new(path).to_path_buf(),
                            source,
                        },
                    )?,
                };
            let tree = crate::tree_to_shared(&nbt)
                .ok_or_else(|| StoreError::NoFileRoot(Path::new(path).to_path_buf()))?;
            Ok(NodeKind::NbtFile {
                path: Path::new(path).to_owned(),
                compression,
                byte_order,
                tree: Some(tree),
            })
        }
        file_type => create_node(file_type, path, order)
            .ok_or_else(|| StoreError::NoFileRoot(Path::new(path).to_path_buf())),
    }
}

fn create_node(file_type: FileType, path: &str, order: Option<ByteOrder>) -> Option<NodeKind> {
    match file_type {
        FileType::NbtFile => open_nbt_file_with_order_mode(path, order),
        FileType::RegionFile => Some(NodeKind::RegionFile {
            path: Path::new(path).to_path_buf(),
            region: None,
            delete_queue: Vec::new(),
        }),
        FileType::CubicRegionFile => Some(NodeKind::CubicRegion {
            path: Path::new(path).to_path_buf(),
            region: None,
            delete_queue: Vec::new(),
        }),
    }
}

/// Recognize the root header without parsing the payload during directory discovery.
pub fn open_nbt_file(path: &str) -> Option<NodeKind> {
    open_nbt_file_with_order(path, ByteOrder::Big)
}

pub fn open_nbt_file_with_order(path: &str, order: ByteOrder) -> Option<NodeKind> {
    open_nbt_file_with_order_mode(path, Some(order))
}

pub fn open_nbt_file_with_order_mode(path: &str, order: Option<ByteOrder>) -> Option<NodeKind> {
    let (compression, byte_order) = match order {
        Some(order) => (
            nbt_format::compression::probe_tree_file_with_order(Path::new(path), order).ok()?,
            order,
        ),
        None => nbt_format::compression::probe_tree_file_auto(Path::new(path)).ok()?,
    };
    Some(NodeKind::NbtFile {
        path: Path::new(path).to_path_buf(),
        compression,
        byte_order,
        tree: None,
    })
}

/// Falls back to detecting an NBT file for names outside the registry.
pub fn open_file_fallback(path: &str) -> Option<NodeKind> {
    open_nbt_file(path)
}

/// The two compression types `NbtFileDataNode.TryCreateFrom` attempts.
pub fn nbt_file_compression_candidates() -> [CompressionType; 2] {
    [CompressionType::GZip, CompressionType::None]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(nbt_file_name_pattern("level.dat"));
        assert!(nbt_file_name_pattern("level.dat_old"));
        assert!(nbt_file_name_pattern("foo.schematic"));
        assert!(nbt_file_name_pattern("C:\\x\\idcounts.dat"));
        assert!(!nbt_file_name_pattern("r.0.0.mca"));
        assert!(!nbt_file_name_pattern("level.dat.bak"));

        assert!(region_file_name_pattern("r.0.0.mca"));
        assert!(region_file_name_pattern("r.-1.-2.mcr"));
        assert!(!region_file_name_pattern("r2.0.0.0.mca"));
        assert!(!region_file_name_pattern("r.a.0.mca"));
        assert!(!region_file_name_pattern("xr.0.0.mca"));

        assert!(cubic_region_file_name_pattern("r2.0.0.0.mca"));
        assert!(cubic_region_file_name_pattern("r2.-1.2.-3.mcr"));
        assert!(!cubic_region_file_name_pattern("r2.0.0.mca"));
        assert!(!cubic_region_file_name_pattern("r.0.0.mca"));
    }

    #[test]
    fn registry_last_match_wins() {
        // No file matches two patterns, but the cubic record must be considered.
        assert!(matches!(
            create_node_for_path("r2.0.0.0.mca"),
            Some(NodeKind::CubicRegion { .. })
        ));
        assert!(matches!(
            create_node_for_path("r.0.0.mca"),
            Some(NodeKind::RegionFile { .. })
        ));
    }
}
