//! The NBTExplorer data-node model (`NBTModel/Data/Nodes/*`).
//!
//! A [`NodeStore`] owns every node in an arena and hands out stable
//! [`NodeId`]s.  Nodes keep parent/child links, expansion state and the
//! modified flags of the original `DataNode` class, and reproduce its display
//! strings, capabilities and operations.

use crate::shared::SharedCell;
use crate::{EditError, NodeText, StoreError};
use nbt_text::I18n;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nbt_format::numfmt::{parse_f32, parse_f64, parse_i16, parse_i32, parse_i64, parse_u8};
use nbt_format::{
    load_tree_file_with_order, save_tree_file_with_order, ByteOrder, CompressionType, NbtTree,
    RegionFile, RegionKey, SaveOptions, Tag, TagType,
};

use crate::registry;
use crate::shared::{
    deep_copy_shared, default_tag_shared, new_compound_shared, ptr_eq, shared_to_tag,
    tag_to_shared, tag_type, tree_from_shared, tree_to_shared, SharedTag, SharedTree, TagValue,
};

pub type NodeId = usize;

/// `NodeCapabilities`
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NodeCapabilities(pub u32);

impl NodeCapabilities {
    pub const NONE: NodeCapabilities = NodeCapabilities(0);
    pub const CUT: NodeCapabilities = NodeCapabilities(0x1);
    pub const COPY: NodeCapabilities = NodeCapabilities(0x2);
    pub const PASTE_INTO: NodeCapabilities = NodeCapabilities(0x4);
    pub const RENAME: NodeCapabilities = NodeCapabilities(0x8);
    pub const EDIT: NodeCapabilities = NodeCapabilities(0x10);
    pub const DELETE: NodeCapabilities = NodeCapabilities(0x20);
    pub const CREATE_TAG: NodeCapabilities = NodeCapabilities(0x40);
    pub const SEARCH: NodeCapabilities = NodeCapabilities(0x80);
    pub const REORDER: NodeCapabilities = NodeCapabilities(0x100);
    pub const REFRESH: NodeCapabilities = NodeCapabilities(0x200);

    pub fn contains(self, other: NodeCapabilities) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn union(self, other: NodeCapabilities) -> NodeCapabilities {
        NodeCapabilities(self.0 | other.0)
    }
}

impl std::ops::BitOr for NodeCapabilities {
    type Output = NodeCapabilities;
    fn bitor(self, rhs: NodeCapabilities) -> NodeCapabilities {
        NodeCapabilities(self.0 | rhs.0)
    }
}

/// `GroupCapabilities`
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GroupCapabilities(pub u32);

impl GroupCapabilities {
    pub const SINGLE: GroupCapabilities = GroupCapabilities(0x0);
    pub const SIBLING_SAME_TYPE: GroupCapabilities = GroupCapabilities(0x1);
    pub const SIBLING_MIXED_TYPE: GroupCapabilities = GroupCapabilities(0x2 | 0x1);
    pub const MULTI_SAME_TYPE: GroupCapabilities = GroupCapabilities(0x4 | 0x1);
    pub const MULTI_MIXED_TYPE: GroupCapabilities = GroupCapabilities(0x8 | 0x4 | 0x1 | 0x2 | 0x1);
    pub const ELIDE_CHILDREN: GroupCapabilities = GroupCapabilities(0x10);
    pub const ALL: GroupCapabilities = GroupCapabilities(0x8 | 0x4 | 0x1 | 0x2 | 0x1 | 0x10);

    pub fn contains(self, other: GroupCapabilities) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn intersect(self, other: GroupCapabilities) -> GroupCapabilities {
        GroupCapabilities(self.0 & other.0)
    }
}

impl std::ops::BitAnd for GroupCapabilities {
    type Output = GroupCapabilities;
    fn bitand(self, rhs: GroupCapabilities) -> GroupCapabilities {
        GroupCapabilities(self.0 & rhs.0)
    }
}

impl std::ops::BitOr for GroupCapabilities {
    type Output = GroupCapabilities;
    fn bitor(self, rhs: GroupCapabilities) -> GroupCapabilities {
        GroupCapabilities(self.0 | rhs.0)
    }
}

/// A node in the explorer tree.
pub struct Node {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub kind: NodeKind,
    pub expanded: bool,
    pub data_modified: bool,
    pub child_modified: bool,
    pub alive: bool,
}

pub enum NodeKind {
    /// `TagDataNode` (any tag type, including compound/list containers).
    Tag { tag: SharedTag },
    /// `NbtFileDataNode`
    NbtFile {
        path: PathBuf,
        compression: CompressionType,
        byte_order: ByteOrder,
        tree: Option<SharedTree>,
    },
    /// `RegionFileDataNode`
    RegionFile {
        path: PathBuf,
        region: Option<Arc<SharedCell<RegionFile>>>,
        delete_queue: Vec<RegionKey>,
    },
    /// `RegionChunkDataNode`
    RegionChunk {
        region: Arc<SharedCell<RegionFile>>,
        x: i32,
        z: i32,
        tree: Option<SharedTree>,
    },
    /// `CubicRegionDataNode`
    CubicRegion {
        path: PathBuf,
        region: Option<Arc<SharedCell<RegionFile>>>,
        delete_queue: Vec<RegionKey>,
    },
    /// `DirectoryDataNode`
    Directory { path: PathBuf },
}

/// Clipboard payload (`NbtClipboardData`): an optional name plus a deep-copied
/// tag.  The original serializes the tag to bytes for the Windows clipboard;
/// the portable form used here is a deep copy.
#[derive(Clone)]
pub struct ClipboardData {
    pub name: Option<String>,
    pub tag: SharedTag,
}

pub struct NodeStore {
    revision: u64,
    next_id: NodeId,
    nodes: HashMap<NodeId, Node>,
    roots: Vec<NodeId>,
    virtual_root_display: String,
    pending_errors: std::collections::VecDeque<StoreError>,
    save_options: SaveOptions,
    open_byte_order: Option<ByteOrder>,
    document_locks: Vec<nbt_format::FileLock>,
    locked_paths: HashSet<PathBuf>,
    lock_documents: bool,
}

pub struct ExpandSet(pub std::collections::HashMap<String, ExpandSet>);

impl Default for NodeStore {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeStore {
    pub fn new() -> NodeStore {
        NodeStore {
            revision: 0,
            next_id: 0,
            nodes: HashMap::new(),
            roots: Vec::new(),
            virtual_root_display: String::new(),
            pending_errors: Default::default(),
            save_options: SaveOptions::default(),
            open_byte_order: Some(ByteOrder::Big),
            document_locks: Vec::new(),
            locked_paths: HashSet::new(),
            lock_documents: false,
        }
    }

    pub fn set_save_options(&mut self, options: SaveOptions) {
        self.save_options = options;
    }

    /// Selects the byte order for subsequently opened standalone NBT files.
    pub fn set_open_byte_order(&mut self, order: ByteOrder) {
        self.open_byte_order = Some(order);
    }

    /// `None` enables automatic byte-order detection for subsequently opened
    /// standalone NBT files.
    pub fn set_open_byte_order_mode(&mut self, order: Option<ByteOrder>) {
        self.open_byte_order = order;
    }

    pub fn open_byte_order(&self) -> ByteOrder {
        self.open_byte_order.unwrap_or(ByteOrder::Big)
    }

    pub fn open_byte_order_mode(&self) -> Option<ByteOrder> {
        self.open_byte_order
    }

    /// Hold a cross-process lock before loading a document. Locks live until
    /// the store is dropped so concurrent CLI edits cannot overwrite stale data.
    pub fn set_document_locking(&mut self, enabled: bool) {
        self.lock_documents = enabled;
    }

    pub fn lock_document(&mut self, path: &Path) -> Result<(), StoreError> {
        if !self.lock_documents {
            return Ok(());
        }
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self.locked_paths.contains(&key) {
            return Ok(());
        }
        let lock = nbt_format::FileLock::acquire(path).map_err(|source| StoreError::ReadFile {
            path: path.to_path_buf(),
            source: source.into(),
        })?;
        self.locked_paths.insert(key);
        self.document_locks.push(lock);
        Ok(())
    }

    // ------------------------------------------------------------------
    // Basic arena access
    // ------------------------------------------------------------------

    pub fn node(&self, id: NodeId) -> &Node {
        self.nodes.get(&id).expect("invalid NodeId")
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.revision = self.revision.wrapping_add(1);
        self.nodes.get_mut(&id).expect("invalid NodeId")
    }

    pub fn is_alive(&self, id: NodeId) -> bool {
        self.nodes.get(&id).map(|node| node.alive).unwrap_or(false)
    }

    pub fn kind(&self, id: NodeId) -> &NodeKind {
        &self.node(id).kind
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).parent
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.node(id).children
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    pub fn virtual_root_display(&self) -> &str {
        &self.virtual_root_display
    }

    pub fn set_virtual_root_display(&mut self, display: impl Into<String>) {
        self.virtual_root_display = display.into();
    }

    pub fn take_error(&mut self) -> Option<StoreError> {
        self.pending_errors.pop_front()
    }

    fn alloc(&mut self, kind: NodeKind, parent: Option<NodeId>) -> NodeId {
        self.revision = self.revision.wrapping_add(1);
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(
            id,
            Node {
                parent,
                children: Vec::new(),
                kind,
                expanded: false,
                data_modified: false,
                child_modified: false,
                alive: true,
            },
        );
        if let Some(parent) = parent {
            self.node_mut(parent).children.push(id);
        }
        id
    }

    fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.node(id).parent {
            let children = &mut self.node_mut(parent).children;
            if let Some(position) = children.iter().position(|&child| child == id) {
                children.remove(position);
            }
        }
        self.node_mut(id).parent = None;
    }

    fn kill(&mut self, id: NodeId) {
        self.detach(id);
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            if let Some(dead) = self.nodes.remove(&node) {
                stack.extend(dead.children);
            }
        }
    }

    pub fn add_root(&mut self, kind: NodeKind) -> NodeId {
        let id = self.alloc(kind, None);
        self.roots.push(id);
        id
    }

    pub fn clear_roots(&mut self) {
        let roots = std::mem::take(&mut self.roots);
        for root in roots {
            self.kill(root);
        }
    }

    /// `NodeTreeController.OpenPaths`: replaces the open documents.
    pub fn open_paths(&mut self, paths: &[String]) -> usize {
        self.clear_roots();
        let mut fail_count = 0;
        for path in paths {
            let node = if Path::new(path).is_dir() {
                Some(NodeKind::Directory {
                    path: PathBuf::from(path),
                })
            } else if Path::new(path).is_file() {
                let created =
                    registry::open_document_result_with_order_mode(path, self.open_byte_order).ok();
                if created.is_none() {
                    fail_count += 1;
                }
                created
            } else {
                None
            };

            if let Some(kind) = node {
                self.add_root(kind);
            }
        }
        if let Some(&first) = self.roots.first() {
            if let Err(error) = self.expand(first) {
                self.pending_errors.push_back(error);
            }
        }
        fail_count
    }

    // ------------------------------------------------------------------
    // Tags and containers
    // ------------------------------------------------------------------

    fn tag_of(&self, id: NodeId) -> Option<SharedTag> {
        match self.kind(id) {
            NodeKind::Tag { tag } => Some(tag.clone()),
            _ => None,
        }
    }

    /// The compound tag backing this node's named container, if loaded.
    pub fn compound_tag(&self, id: NodeId) -> Option<SharedTag> {
        match self.kind(id) {
            NodeKind::Tag { tag } => match &*tag.borrow() {
                TagValue::Compound(_) => Some(tag.clone()),
                _ => None,
            },
            NodeKind::NbtFile { tree, .. } => tree.as_ref().map(|tree| tree.root.clone()),
            NodeKind::RegionChunk { tree, .. } => tree.as_ref().map(|tree| tree.root.clone()),
            _ => None,
        }
    }

    fn list_tag(&self, id: NodeId) -> Option<SharedTag> {
        match self.kind(id) {
            NodeKind::Tag { tag } => match &*tag.borrow() {
                TagValue::List(_) => Some(tag.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// `IMetaTagContainer.IsNamedContainer` for a node.
    pub fn is_named_container(&self, id: NodeId) -> bool {
        matches!(
            self.kind(id),
            NodeKind::Tag { .. } | NodeKind::NbtFile { .. } | NodeKind::RegionChunk { .. }
        ) && self.compound_tag(id).is_some()
            || matches!(
                self.kind(id),
                NodeKind::NbtFile { .. } | NodeKind::RegionChunk { .. }
            )
    }

    /// `IMetaTagContainer.IsOrderedContainer` for a node.
    pub fn is_ordered_container(&self, id: NodeId) -> bool {
        self.list_tag(id).is_some()
    }

    /// Named container of a node's parent (`TagDataNode.TagParent`).
    fn parent_named_container(&self, id: NodeId) -> Option<SharedTag> {
        let parent = self.parent(id)?;
        match self.kind(parent) {
            NodeKind::Tag { .. } => match &*self.tag_of(parent)?.borrow() {
                TagValue::Compound(_) => Some(self.tag_of(parent)?),
                _ => None,
            },
            NodeKind::NbtFile { tree, .. } => tree.as_ref().map(|tree| tree.root.clone()),
            NodeKind::RegionChunk { tree, .. } => tree.as_ref().map(|tree| tree.root.clone()),
            _ => None,
        }
    }

    fn parent_list_container(&self, id: NodeId) -> Option<SharedTag> {
        let parent = self.parent(id)?;
        self.list_tag(parent)
    }

    fn compound_len(tag: &SharedTag) -> usize {
        match &*tag.borrow() {
            TagValue::Compound(compound) => compound.len(),
            _ => 0,
        }
    }

    pub fn tag_count(&self, id: NodeId) -> usize {
        if let Some(tag) = self.compound_tag(id) {
            return Self::compound_len(&tag);
        }
        if let Some(tag) = self.list_tag(id) {
            if let TagValue::List(list) = &*tag.borrow() {
                return list.len();
            }
        }
        0
    }

    /// `CompoundTagContainer.GetTagName(tag)` (or list index as text).
    pub fn tag_key_for(&self, tag: &SharedTag) -> Option<String> {
        let id = self.find_node_for_tag(tag)?;
        if let Some(parent) = self.parent(id) {
            if let Some(compound) = self.compound_tag(parent) {
                if let TagValue::Compound(map) = &*compound.borrow() {
                    return map.key_for_ptr(tag);
                }
            }
            if let Some(list) = self.list_tag(parent) {
                if let TagValue::List(list) = &*list.borrow() {
                    if let Some(index) = list.index_of_ptr(tag) {
                        return Some(index.to_string());
                    }
                }
            }
        }
        None
    }

    fn find_node_for_tag(&self, tag: &SharedTag) -> Option<NodeId> {
        self.nodes
            .iter()
            .filter_map(|(&id, node)| match &node.kind {
                NodeKind::Tag { tag: candidate } if ptr_eq(candidate, tag) => Some(id),
                _ => None,
            })
            .min()
    }

    // ------------------------------------------------------------------
    // Names / paths / displays
    // ------------------------------------------------------------------

    /// `DataNode.NodeName`
    pub fn node_name(&self, id: NodeId) -> Option<String> {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                if let Some(compound) = self.parent_named_container(id) {
                    if let TagValue::Compound(map) = &*compound.borrow() {
                        return map.key_for_ptr(tag);
                    }
                    return None;
                }
                None
            }
            NodeKind::NbtFile { path, .. } => Some(file_name(path)),
            _ => Some(String::new()),
        }
    }

    /// `DataNode.NodePathName`
    pub fn node_path_name(&self, id: NodeId) -> String {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                if let Some(list) = self.parent_list_container(id) {
                    if let TagValue::List(list) = &*list.borrow() {
                        if let Some(index) = list.index_of_ptr(tag) {
                            return index.to_string();
                        }
                    }
                }
                self.node_name(id).unwrap_or_default()
            }
            NodeKind::NbtFile { path, .. }
            | NodeKind::RegionFile { path, .. }
            | NodeKind::CubicRegion { path, .. } => file_name(path),
            NodeKind::RegionChunk { x, z, .. } => format!("{x}.{z}"),
            NodeKind::Directory { path } => directory_path_name(path),
        }
    }

    /// `DataNode.NodePath`
    pub fn node_path(&self, id: NodeId) -> String {
        let name = self.node_path_name(id);
        let name = if name.is_empty() { "*" } else { &name };
        match self.parent(id) {
            Some(parent) => format!("{}/{}", self.node_path(parent), name),
            None => format!("/{name}"),
        }
    }

    /// English display used by CLI output and existing model callers.
    pub fn node_display(&self, id: NodeId) -> String {
        self.node_text(id).render(I18n::default())
    }

    pub fn node_text(&self, id: NodeId) -> NodeText {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                NodeText::tag(self.node_name(id).filter(|s| !s.is_empty()), tag)
            }
            NodeKind::NbtFile {
                path,
                tree: Some(tree),
                ..
            } => NodeText::File {
                name: file_name(path),
                root: tree.name.clone(),
                entries: Self::compound_len(&tree.root),
            },
            NodeKind::NbtFile { path, .. }
            | NodeKind::RegionFile { path, .. }
            | NodeKind::CubicRegion { path, .. }
            | NodeKind::Directory { path } => NodeText::Name(file_name(path)),
            NodeKind::RegionChunk { region, x, z, .. } => {
                let key = region.borrow().parse_coordinates_from_name();
                NodeText::Chunk {
                    x: *x,
                    z: *z,
                    world: key.is_valid().then(|| {
                        (
                            i64::from(key.x) * 32 + i64::from(*x),
                            i64::from(key.z) * 32 + i64::from(*z),
                        )
                    }),
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Modification flags
    // ------------------------------------------------------------------

    pub fn is_modified(&self, id: NodeId) -> bool {
        let node = self.node(id);
        node.data_modified || node.child_modified
    }

    pub fn is_expanded(&self, id: NodeId) -> bool {
        self.node(id).expanded
    }

    fn calculate_child_modified_state(&mut self, id: NodeId) {
        let mut current = Some(id);
        while let Some(node) = current {
            let child_modified = self
                .children(node)
                .iter()
                .any(|&child| self.is_modified(child));
            let entry = self.node_mut(node);
            entry.child_modified = child_modified;
            current = entry.parent;
        }
    }

    pub fn set_data_modified(&mut self, id: NodeId, value: bool) {
        self.node_mut(id).data_modified = value;
        if value {
            let mut current = self.parent(id);
            while let Some(parent) = current {
                let node = self.node_mut(parent);
                if node.child_modified {
                    break;
                }
                node.child_modified = true;
                current = node.parent;
            }
        } else {
            self.calculate_child_modified_state(id);
        }
    }

    pub fn set_parent_data_modified(&mut self, id: NodeId, value: bool) {
        if let Some(parent) = self.parent(id) {
            self.set_data_modified(parent, value);
        }
    }

    // ------------------------------------------------------------------
    // Expansion / release / save / refresh
    // ------------------------------------------------------------------

    pub fn expand(&mut self, id: NodeId) -> Result<(), StoreError> {
        if self.is_expanded(id) {
            return Ok(());
        }
        match self.kind(id) {
            NodeKind::NbtFile {
                path, tree: None, ..
            }
            | NodeKind::RegionFile { path, .. }
            | NodeKind::CubicRegion { path, .. } => {
                let path = path.clone();
                self.lock_document(&path)?;
            }
            _ => {}
        }
        let result = match self.kind(id) {
            NodeKind::Tag { .. } => {
                if let Some(tag) = self.compound_tag(id) {
                    let entries = match &*tag.borrow() {
                        TagValue::Compound(map) => map.iter_sorted(),
                        _ => return Ok(()),
                    };
                    for (_, value) in entries {
                        self.alloc(NodeKind::Tag { tag: value }, Some(id));
                    }
                } else if let Some(tag) = self.list_tag(id) {
                    let items = match &*tag.borrow() {
                        TagValue::List(list) => list.items.clone(),
                        _ => Vec::new(),
                    };
                    for value in items {
                        self.alloc(NodeKind::Tag { tag: value }, Some(id));
                    }
                }
                Ok(())
            }
            NodeKind::NbtFile {
                path,
                compression,
                byte_order,
                tree,
            } => {
                let shared = match tree {
                    Some(shared) => shared.clone(),
                    None => {
                        let nbt = load_tree_file_with_order(path, *compression, *byte_order)
                            .map_err(|e| StoreError::ReadFile {
                                path: path.clone(),
                                source: e,
                            })?;
                        tree_to_shared(&nbt).ok_or_else(|| StoreError::NoFileRoot(path.clone()))?
                    }
                };
                let entries = match &*shared.root.borrow() {
                    TagValue::Compound(map) => map.iter_sorted(),
                    _ => Vec::new(),
                };
                self.set_tree(id, shared);
                for (_, value) in entries {
                    self.alloc(NodeKind::Tag { tag: value }, Some(id));
                }
                Ok(())
            }
            NodeKind::RegionFile { path, .. } => {
                let path = path.clone();
                match RegionFile::open(&path) {
                    Ok(region) => {
                        let region = Arc::new(SharedCell::new(region));
                        let mut chunks = Vec::new();
                        for x in 0..32 {
                            for z in 0..32 {
                                if region.borrow().has_chunk(x, z).unwrap_or(false) {
                                    chunks.push((x, z));
                                }
                            }
                        }
                        self.set_region(id, Some(region.clone()));
                        for (x, z) in chunks {
                            self.alloc(
                                NodeKind::RegionChunk {
                                    region: region.clone(),
                                    x,
                                    z,
                                    tree: None,
                                },
                                Some(id),
                            );
                        }
                        Ok(())
                    }
                    Err(source) => {
                        self.pending_errors.push_back(StoreError::InvalidRegion {
                            cubic: false,
                            source,
                        });
                        Ok(())
                    }
                }
            }
            NodeKind::CubicRegion { path, .. } => {
                let path = path.clone();
                match RegionFile::open_cubic(&path) {
                    Ok(region) => {
                        let region = Arc::new(SharedCell::new(region));
                        let mut chunks = Vec::new();
                        for x in 0..32 {
                            for z in 0..32 {
                                if region.borrow().has_chunk(x, z).unwrap_or(false) {
                                    chunks.push((x, z));
                                }
                            }
                        }
                        self.set_region(id, Some(region.clone()));
                        for (x, z) in chunks {
                            self.alloc(
                                NodeKind::RegionChunk {
                                    region: region.clone(),
                                    x,
                                    z,
                                    tree: None,
                                },
                                Some(id),
                            );
                        }
                        Ok(())
                    }
                    Err(source) => {
                        self.pending_errors.push_back(StoreError::InvalidRegion {
                            cubic: true,
                            source,
                        });
                        Ok(())
                    }
                }
            }
            NodeKind::RegionChunk { region, x, z, .. } => {
                let x = *x;
                let z = *z;
                let data = region.borrow_mut().get_chunk_data(x, z);
                match data {
                    Ok(Some(bytes)) => match NbtTree::read_from(&mut &bytes[..]) {
                        Ok(tree) => match tree_to_shared(&tree) {
                            Some(shared) => {
                                let entries = match &*shared.root.borrow() {
                                    TagValue::Compound(map) => map.iter(),
                                    _ => Vec::new(),
                                };
                                self.set_tree(id, shared);
                                for (_, value) in entries {
                                    self.alloc(NodeKind::Tag { tag: value }, Some(id));
                                }
                                Ok(())
                            }
                            None => Err(StoreError::NoChunkRoot { x, z }),
                        },
                        Err(error) => Err(StoreError::ReadChunk {
                            x,
                            z,
                            source: error,
                        }),
                    },
                    Ok(None) => Err(StoreError::EmptyChunk { x, z }),
                    Err(error) => Err(StoreError::ReadChunk {
                        x,
                        z,
                        source: error,
                    }),
                }
            }
            NodeKind::Directory { path } => {
                let path = path.clone();
                match fs::read_dir(&path) {
                    Ok(entries) => {
                        let mut directories = Vec::new();
                        let mut files = Vec::new();
                        for entry in entries.flatten() {
                            let entry_path = entry.path();
                            if entry_path.is_dir() {
                                directories.push(entry_path);
                            } else if entry_path.is_file() {
                                files.push(entry_path);
                            }
                        }
                        for directory in directories {
                            self.alloc(NodeKind::Directory { path: directory }, Some(id));
                        }
                        for file in files {
                            let text = file.to_string_lossy().into_owned();
                            if let Some(kind) = registry::create_node_for_path_with_order_mode(
                                &text,
                                self.open_byte_order,
                            ) {
                                self.alloc(kind, Some(id));
                            }
                        }
                        Ok(())
                    }
                    Err(error) => Err(StoreError::Directory {
                        path,
                        source: error,
                    }),
                }
            }
        };

        if result.is_ok() {
            self.node_mut(id).expanded = true;
        }
        result
    }

    fn set_tree(&mut self, id: NodeId, tree: SharedTree) {
        match self.node_mut(id).kind {
            NodeKind::NbtFile {
                tree: ref mut slot, ..
            } => *slot = Some(tree),
            NodeKind::RegionChunk {
                tree: ref mut slot, ..
            } => *slot = Some(tree),
            _ => {}
        }
    }

    fn set_region(&mut self, id: NodeId, region: Option<Arc<SharedCell<RegionFile>>>) {
        match self.node_mut(id).kind {
            NodeKind::RegionFile {
                region: ref mut slot,
                ..
            } => *slot = region,
            NodeKind::CubicRegion {
                region: ref mut slot,
                ..
            } => *slot = region,
            _ => {}
        }
    }

    /// `DataNode.Release`
    pub fn release(&mut self, id: NodeId) {
        match self.node_mut(id).kind {
            NodeKind::NbtFile { ref mut tree, .. } => *tree = None,
            NodeKind::RegionChunk { ref mut tree, .. } => *tree = None,
            NodeKind::RegionFile {
                ref mut region,
                ref mut delete_queue,
                ..
            }
            | NodeKind::CubicRegion {
                ref mut region,
                ref mut delete_queue,
                ..
            } => {
                delete_queue.clear();
                if let Some(region) = region.take() {
                    region.borrow_mut().close();
                }
            }
            _ => {}
        }
        let children = std::mem::take(&mut self.node_mut(id).children);
        for child in children {
            self.kill(child);
        }
        self.node_mut(id).expanded = false;
        if self.is_modified(id) {
            self.set_data_modified(id, false);
        }
    }

    pub fn collapse(&mut self, id: NodeId) {
        if self.is_expanded(id) && !self.is_modified(id) {
            self.release(id);
        }
    }

    /// `DataNode.Save`
    pub fn save(&mut self, id: NodeId) -> Result<(), StoreError> {
        if !self.is_modified(id) {
            return Ok(());
        }
        let save_options = self.save_options.clone();
        match self.kind(id) {
            NodeKind::Directory { .. } => {
                for child in self.children(id).to_vec() {
                    self.save(child)?;
                }
            }
            NodeKind::NbtFile {
                path,
                compression,
                byte_order,
                tree: Some(tree),
            } => {
                save_tree_file_with_order(
                    path,
                    *compression,
                    &tree_from_shared(tree),
                    save_options,
                    *byte_order,
                )
                .map_err(|error| StoreError::Save {
                    path: path.clone(),
                    source: error,
                })?;
            }
            NodeKind::RegionFile {
                path,
                region: Some(region),
                delete_queue,
            }
            | NodeKind::CubicRegion {
                path,
                region: Some(region),
                delete_queue,
            } => {
                region
                    .borrow_mut()
                    .edit_atomically_with_options(
                        |staged| {
                            for &child in self.children(id) {
                                if self.is_modified(child) {
                                    if let NodeKind::RegionChunk {
                                        x,
                                        z,
                                        tree: Some(tree),
                                        ..
                                    } = self.kind(child)
                                    {
                                        staged.write_chunk(
                                            *x,
                                            *z,
                                            &tree_from_shared(tree).to_bytes()?,
                                        )?;
                                    }
                                }
                            }
                            for key in delete_queue {
                                staged.delete_chunk(key.x, key.z)?;
                            }
                            Ok(())
                        },
                        save_options,
                    )
                    .map_err(|e| StoreError::Save {
                        path: path.clone(),
                        source: e,
                    })?;
                match &mut self.node_mut(id).kind {
                    NodeKind::RegionFile { delete_queue, .. }
                    | NodeKind::CubicRegion { delete_queue, .. } => delete_queue.clear(),
                    _ => unreachable!(),
                }
            }
            NodeKind::RegionChunk { .. } | NodeKind::Tag { .. } => {
                if let Some(parent) = self.parent(id) {
                    return self.save(parent);
                }
            }
            _ => return Err(StoreError::Unloaded(self.node_text(id))),
        }
        // Clear dirty bits only after the owning file was committed.
        let mut stack = vec![id];
        while let Some(current) = stack.pop() {
            stack.extend(
                self.children(current)
                    .iter()
                    .copied()
                    .filter(|&child| self.is_modified(child)),
            );
            let node = self.node_mut(current);
            node.data_modified = false;
            node.child_modified = false;
        }
        if let Some(parent) = self.parent(id) {
            self.calculate_child_modified_state(parent);
        }
        Ok(())
    }

    pub fn save_all_roots(&mut self) -> Result<(), StoreError> {
        for root in self.roots.clone() {
            self.save(root)?;
        }
        Ok(())
    }

    /// `DataNode.RefreshNode` — returns whether the node was expanded.
    pub fn refresh(&mut self, id: NodeId) -> bool {
        let expand_set = self.build_expand_set(id);
        self.release(id);
        self.restore_expand_set(id, expand_set.as_ref());
        expand_set.is_some()
    }

    fn build_expand_set(&self, id: NodeId) -> Option<ExpandSet> {
        if !self.is_expanded(id) {
            return None;
        }
        let mut set = std::collections::HashMap::new();
        for &child in self.children(id) {
            if let Some(child_set) = self.build_expand_set(child) {
                set.insert(self.node_path_name(child), child_set);
            }
        }
        Some(ExpandSet(set))
    }

    fn restore_expand_set(&mut self, id: NodeId, set: Option<&ExpandSet>) {
        let Some(set) = set else {
            return;
        };
        let _ = self.expand(id);
        let children = self.node(id).children.clone();
        for child in children {
            let key = self.node_path_name(child);
            if let Some(child_set) = set.0.get(&key) {
                self.restore_expand_set(child, Some(child_set));
            }
        }
    }

    // ------------------------------------------------------------------
    // Capabilities
    // ------------------------------------------------------------------

    pub fn capabilities(&self, id: NodeId) -> NodeCapabilities {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                let is_container =
                    matches!(&*tag.borrow(), TagValue::Compound(_) | TagValue::List(_));
                let parent_named = self.parent_named_container(id).is_some();
                let parent_ordered = self.parent_list_container(id).is_some();
                let mut caps =
                    NodeCapabilities::COPY | NodeCapabilities::CUT | NodeCapabilities::DELETE;
                if is_container {
                    caps = caps
                        | NodeCapabilities::CREATE_TAG
                        | NodeCapabilities::PASTE_INTO
                        | NodeCapabilities::SEARCH;
                } else {
                    caps = caps | NodeCapabilities::EDIT;
                }
                if parent_named {
                    caps = caps | NodeCapabilities::RENAME;
                }
                if parent_ordered {
                    caps = caps | NodeCapabilities::REORDER;
                }
                caps
            }
            NodeKind::NbtFile { .. } => {
                NodeCapabilities::CREATE_TAG
                    | NodeCapabilities::PASTE_INTO
                    | NodeCapabilities::SEARCH
                    | NodeCapabilities::REFRESH
                    | NodeCapabilities::RENAME
            }
            NodeKind::RegionFile { .. } => NodeCapabilities::SEARCH | NodeCapabilities::REFRESH,
            NodeKind::RegionChunk { .. } => {
                NodeCapabilities::CREATE_TAG
                    | NodeCapabilities::PASTE_INTO
                    | NodeCapabilities::SEARCH
                    | NodeCapabilities::DELETE
            }
            NodeKind::CubicRegion { .. } => NodeCapabilities::SEARCH | NodeCapabilities::REFRESH,
            NodeKind::Directory { .. } => NodeCapabilities::SEARCH | NodeCapabilities::REFRESH,
        }
    }

    fn has_capability(&self, id: NodeId, capability: NodeCapabilities) -> bool {
        self.capabilities(id).contains(capability)
    }

    pub fn can_rename_node(&self, id: NodeId) -> bool {
        if let NodeKind::NbtFile { tree, .. } = self.kind(id) {
            return tree.is_some();
        }
        self.has_capability(id, NodeCapabilities::RENAME)
    }

    pub fn can_edit_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::EDIT)
    }

    pub fn can_delete_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::DELETE)
    }

    pub fn can_copy_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::COPY)
    }

    pub fn can_cut_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::CUT)
    }

    pub fn can_paste_into_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::PASTE_INTO)
    }

    pub fn can_search_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::SEARCH)
    }

    pub fn can_reorder_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::REORDER)
    }

    pub fn can_refresh_node(&self, id: NodeId) -> bool {
        self.has_capability(id, NodeCapabilities::REFRESH)
    }

    pub fn can_move_node_up(&self, id: NodeId) -> bool {
        let Some(list) = self.parent_list_container(id) else {
            return false;
        };
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        if let TagValue::List(list) = &*list.borrow() {
            return list
                .index_of_ptr(&tag)
                .map(|index| index > 0)
                .unwrap_or(false);
        }
        false
    }

    pub fn can_move_node_down(&self, id: NodeId) -> bool {
        let Some(list) = self.parent_list_container(id) else {
            return false;
        };
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        if let TagValue::List(list) = &*list.borrow() {
            return list
                .index_of_ptr(&tag)
                .map(|index| index + 1 < list.len())
                .unwrap_or(false);
        }
        false
    }

    /// `DataNode.CanCreateTag(type)`
    pub fn can_create_tag(&self, id: NodeId, tag_type: TagType) -> bool {
        match self.kind(id) {
            NodeKind::Tag { .. } => {
                if let Some(compound) = self.compound_tag(id) {
                    let _ = compound;
                    return tag_type != TagType::End;
                }
                if let Some(list) = self.list_tag(id) {
                    if let TagValue::List(list) = &*list.borrow() {
                        if !list.is_empty() {
                            return list.value_type == tag_type;
                        }
                        return tag_type != TagType::End;
                    }
                }
                false
            }
            NodeKind::NbtFile { tree, .. } => tree.is_some() && tag_type != TagType::End,
            // RegionChunkDataNode never overrides CanCreateTag, so the original
            // enables the buttons through capabilities but the operation is a
            // no-op.  Both facts are modelled.
            _ => false,
        }
    }

    /// `DataNode.CreateNode(type)` where the dialog already supplied the name
    /// and the tag to create.
    pub fn create_tag(
        &mut self,
        container: NodeId,
        tag_type: TagType,
        name: Option<&str>,
    ) -> Result<Option<NodeId>, EditError> {
        if !self.can_create_tag(container, tag_type) {
            return Err(EditError::CannotCreate);
        }
        if let Some(compound) = self.compound_tag(container) {
            let Some(name) = name else {
                return Err(EditError::TagNameRequired);
            };
            let tag = default_tag_shared(tag_type);
            {
                let mut borrowed = compound.borrow_mut();
                let TagValue::Compound(map) = &mut *borrowed else {
                    return Err(EditError::NotCompound);
                };
                if !map.add(name, tag.clone()) {
                    return Err(EditError::ExistingName(name.into()));
                }
            }
            self.set_data_modified(container, true);
            if self.is_expanded(container) {
                return Ok(Some(self.alloc(NodeKind::Tag { tag }, Some(container))));
            }
            return Ok(None);
        }
        if let Some(list) = self.list_tag(container) {
            let tag = default_tag_shared(tag_type);
            {
                let mut borrowed = list.borrow_mut();
                let TagValue::List(map) = &mut *borrowed else {
                    return Err(EditError::NotList);
                };
                if map.is_empty() {
                    map.change_value_type(tag_type);
                }
                map.items.push(tag.clone());
            }
            self.set_data_modified(container, true);
            if self.is_expanded(container) {
                return Ok(Some(self.alloc(NodeKind::Tag { tag }, Some(container))));
            }
            return Ok(None);
        }
        Err(EditError::NotContainer)
    }

    /// `DataNode.CreateNode` with a caller-built tag (the "Create Tag..."
    /// dialog allows array sizes, which the default tag does not).
    pub fn create_tag_with(
        &mut self,
        container: NodeId,
        name: Option<&str>,
        tag: SharedTag,
    ) -> Result<Option<NodeId>, EditError> {
        let tag_type = tag_type(&tag);
        if !self.can_create_tag(container, tag_type) {
            return Err(EditError::CannotCreate);
        }
        if let Some(compound) = self.compound_tag(container) {
            let Some(name) = name else {
                return Err(EditError::TagNameRequired);
            };
            {
                let mut borrowed = compound.borrow_mut();
                let TagValue::Compound(map) = &mut *borrowed else {
                    return Err(EditError::NotCompound);
                };
                if !map.add(name, tag.clone()) {
                    return Err(EditError::ExistingName(name.into()));
                }
            }
            self.set_data_modified(container, true);
            if self.is_expanded(container) {
                return Ok(Some(self.alloc(NodeKind::Tag { tag }, Some(container))));
            }
            return Ok(None);
        }
        if self.list_tag(container).is_some() {
            if self.append_list_tag(container, tag) {
                return Ok(None);
            }
            return Err(EditError::CannotAppend);
        }
        Err(EditError::NotContainer)
    }

    /// Adds a deep copy of `tag` under `name` (the replacement-tree
    /// `NamedTagContainer.AddTag` call).  Returns false on duplicate names.
    pub fn add_named_tag_copy(&mut self, container: NodeId, name: &str, tag: &SharedTag) -> bool {
        let Some(compound) = self.compound_tag(container) else {
            return false;
        };
        let copy = deep_copy_shared(tag);
        let added = {
            let mut borrowed = compound.borrow_mut();
            match &mut *borrowed {
                TagValue::Compound(map) => map.add(name, copy.clone()),
                _ => false,
            }
        };
        if !added {
            return false;
        }
        self.set_data_modified(container, true);
        if self.is_expanded(container) {
            self.alloc(NodeKind::Tag { tag: copy }, Some(container));
        }
        true
    }

    /// True when any top-level document has unsaved changes.
    pub fn has_modifications(&self) -> bool {
        self.roots.iter().any(|&root| self.is_modified(root))
    }

    /// Appends an existing tag to a list (used by clipboard paste and by the
    /// CLI's `--setlist`).
    pub fn append_list_tag(&mut self, list_node: NodeId, tag: SharedTag) -> bool {
        let Some(list) = self.list_tag(list_node) else {
            return false;
        };
        let tag_type = tag_type(&tag);
        {
            let mut borrowed = list.borrow_mut();
            let TagValue::List(map) = &mut *borrowed else {
                return false;
            };
            if map.is_empty() {
                map.change_value_type(tag_type);
            }
            if map.value_type != tag_type {
                return false;
            }
            map.items.push(tag.clone());
        }
        self.set_data_modified(list_node, true);
        if self.is_expanded(list_node) {
            self.alloc(NodeKind::Tag { tag }, Some(list_node));
        }
        true
    }

    /// Clears a list (`TagListDataNode.Clear`).
    pub fn clear_list(&mut self, list_node: NodeId) -> bool {
        let Some(list) = self.list_tag(list_node) else {
            return false;
        };
        if self.tag_count(list_node) == 0 {
            return false;
        }
        {
            let mut borrowed = list.borrow_mut();
            if let TagValue::List(map) = &mut *borrowed {
                map.items.clear();
            }
        }
        let children = self.node(list_node).children.clone();
        for child in children {
            self.kill(child);
        }
        self.node_mut(list_node).children.clear();
        self.set_data_modified(list_node, true);
        true
    }

    // ------------------------------------------------------------------
    // Edit operations
    // ------------------------------------------------------------------

    pub fn parse_tag_value(&mut self, id: NodeId, text: &str) -> bool {
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let success = parse_tag_text(&tag, text);
        if success {
            self.set_data_modified(id, true);
        }
        success
    }

    /// The declared element type of a list node.
    pub fn list_value_type(&self, id: NodeId) -> Option<TagType> {
        let list = self.list_tag(id)?;
        let value_type = {
            let borrowed = list.borrow();
            match &*borrowed {
                TagValue::List(list) => Some(list.value_type),
                _ => None,
            }
        };
        value_type
    }

    /// Replaces the tag value when the new value has the same tag type
    /// (`TagDataNode.Tag`'s setter only accepts the same type).
    pub fn set_tag_value(&mut self, id: NodeId, value: TagValue) -> bool {
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let expected = tag_type(&tag);
        if crate::shared::value_tag_type(&value) != expected {
            return false;
        }
        *tag.borrow_mut() = value;
        self.set_data_modified(id, true);
        true
    }

    pub fn set_string_value(&mut self, id: NodeId, value: &str) -> bool {
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let mut borrowed = tag.borrow_mut();
        let TagValue::String(slot) = &mut *borrowed else {
            return false;
        };
        *slot = value.to_string();
        drop(borrowed);
        self.set_data_modified(id, true);
        true
    }

    pub fn tag_type_of(&self, id: NodeId) -> Option<TagType> {
        self.tag_of(id).map(|tag| tag_type(&tag))
    }

    /// Bytes for the hex editor plus element size, matching
    /// `BitConverter` conversions on a little-endian host.
    pub fn array_bytes(&self, id: NodeId) -> Option<(Vec<u8>, usize)> {
        let tag = self.tag_of(id)?;
        let borrowed = tag.borrow();
        match &*borrowed {
            TagValue::ByteArray(data) => Some((data.clone(), 1)),
            TagValue::ShortArray(data) => {
                let mut bytes = Vec::with_capacity(data.len() * 2);
                for value in data {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Some((bytes, 2))
            }
            TagValue::IntArray(data) => {
                let mut bytes = Vec::with_capacity(data.len() * 4);
                for value in data {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Some((bytes, 4))
            }
            TagValue::LongArray(data) => {
                let mut bytes = Vec::with_capacity(data.len() * 8);
                for value in data {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Some((bytes, 8))
            }
            _ => None,
        }
    }

    pub fn set_array_bytes(&mut self, id: NodeId, bytes: &[u8]) -> bool {
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let mut borrowed = tag.borrow_mut();
        let success = match &mut *borrowed {
            TagValue::ByteArray(data) => {
                *data = bytes.to_vec();
                true
            }
            TagValue::ShortArray(data) => {
                *data = bytes
                    .chunks_exact(2)
                    .map(|chunk| i16::from_le_bytes([chunk[0], chunk[1]]))
                    .collect();
                true
            }
            TagValue::IntArray(data) => {
                *data = bytes
                    .chunks_exact(4)
                    .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                    .collect();
                true
            }
            TagValue::LongArray(data) => {
                *data = bytes
                    .chunks_exact(8)
                    .map(|chunk| i64::from_le_bytes(chunk.try_into().expect("8 byte chunk")))
                    .collect();
                true
            }
            _ => false,
        };
        drop(borrowed);
        if success {
            self.set_data_modified(id, true);
        }
        success
    }

    // ------------------------------------------------------------------
    // Rename / delete / copy / paste / reorder
    // ------------------------------------------------------------------

    pub fn rename_tag(&mut self, id: NodeId, new_name: &str) -> bool {
        if !self.can_rename_node(id) {
            return false;
        }
        if let NodeKind::NbtFile { tree, .. } = self.kind(id) {
            let Some(tree) = tree else {
                return false;
            };
            let mut new_tree = tree.clone();
            if new_tree.name == new_name {
                return false;
            }
            new_tree.name = new_name.to_string();
            if let NodeKind::NbtFile { tree: slot, .. } = &mut self.node_mut(id).kind {
                *slot = Some(new_tree);
            }
            self.set_data_modified(id, true);
            return true;
        }
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let Some(compound) = self.parent_named_container(id) else {
            return false;
        };
        let renamed = {
            let mut borrowed = compound.borrow_mut();
            let TagValue::Compound(map) = &mut *borrowed else {
                return false;
            };
            map.rename_ptr(&tag, new_name)
        };
        if renamed {
            self.set_data_modified(id, true);
            true
        } else {
            false
        }
    }

    pub fn delete_node(&mut self, id: NodeId) -> bool {
        if !self.can_delete_node(id) {
            return false;
        }
        match self.kind(id) {
            NodeKind::Tag { .. } => {
                let Some(tag) = self.tag_of(id) else {
                    return false;
                };
                let mut removed = false;
                if let Some(compound) = self.parent_named_container(id) {
                    if let TagValue::Compound(map) = &mut *compound.borrow_mut() {
                        removed = map.remove_ptr(&tag).is_some();
                    }
                } else if let Some(list) = self.parent_list_container(id) {
                    if let TagValue::List(map) = &mut *list.borrow_mut() {
                        removed = map.remove_ptr(&tag);
                    }
                }
                if removed {
                    self.set_parent_data_modified(id, true);
                    self.kill(id);
                    true
                } else {
                    false
                }
            }
            NodeKind::RegionChunk { region, x, z, .. } => {
                let (x, z) = (*x, *z);
                if !region.borrow().has_chunk(x, z).unwrap_or(false) {
                    return false;
                }
                let Some(parent) = self.parent(id) else {
                    return false;
                };
                let delete_queue = match &mut self.node_mut(parent).kind {
                    NodeKind::RegionFile { delete_queue, .. }
                    | NodeKind::CubicRegion { delete_queue, .. } => delete_queue,
                    _ => return false,
                };
                let key = RegionKey::new(x, z);
                if !delete_queue.contains(&key) {
                    delete_queue.push(key);
                }
                self.set_data_modified(parent, true);
                self.kill(id);
                true
            }
            _ => false,
        }
    }

    pub fn copy_node(&self, id: NodeId) -> Option<ClipboardData> {
        if !self.can_copy_node(id) {
            return None;
        }
        let tag = self.tag_of(id)?;
        Some(ClipboardData {
            name: self.node_name(id),
            tag: deep_copy_shared(&tag),
        })
    }

    pub fn cut_node(&mut self, id: NodeId) -> Option<ClipboardData> {
        if !self.can_cut_node(id) {
            return None;
        }
        let data = self.copy_node(id)?;
        self.delete_node(id);
        Some(data)
    }

    /// Operation-level paste check that mirrors `DataNode.PasteNode`
    /// overrides (which differ from the capability flag).
    pub fn can_paste(&self, id: NodeId, clipboard: Option<&ClipboardData>) -> bool {
        match self.kind(id) {
            NodeKind::Tag { .. } => {
                if self.compound_tag(id).is_some() {
                    return clipboard.is_some();
                }
                if let Some(list) = self.list_tag(id) {
                    if let Some(clipboard) = clipboard {
                        if let TagValue::List(list) = &*list.borrow() {
                            return tag_type(&clipboard.tag) == list.value_type || list.is_empty();
                        }
                    }
                }
                false
            }
            NodeKind::NbtFile { tree, .. } => tree.is_some() && clipboard.is_some(),
            _ => false,
        }
    }

    pub fn paste_into(&mut self, id: NodeId, clipboard: &ClipboardData) -> bool {
        if !self.can_paste(id, Some(clipboard)) {
            return false;
        }
        if let Some(compound) = self.compound_tag(id) {
            let mut name = clipboard.name.clone().unwrap_or_default();
            if name.is_empty() {
                name = "UNNAMED".to_string();
            }
            let unique = self.make_unique_name(&compound, &name);
            let tag = deep_copy_shared(&clipboard.tag);
            let added = {
                let mut borrowed = compound.borrow_mut();
                let TagValue::Compound(map) = &mut *borrowed else {
                    return false;
                };
                map.add(unique, tag.clone())
            };
            if !added {
                return false;
            }
            self.set_data_modified(id, true);
            if self.is_expanded(id) {
                self.alloc(NodeKind::Tag { tag }, Some(id));
            }
            return true;
        }
        if let Some(list) = self.list_tag(id) {
            let tag = deep_copy_shared(&clipboard.tag);
            let tag_type = tag_type(&tag);
            {
                let mut borrowed = list.borrow_mut();
                let TagValue::List(map) = &mut *borrowed else {
                    return false;
                };
                if map.is_empty() {
                    map.change_value_type(tag_type);
                }
                if map.value_type != tag_type {
                    return false;
                }
                map.items.push(tag.clone());
            }
            self.set_data_modified(id, true);
            if self.is_expanded(id) {
                self.alloc(NodeKind::Tag { tag }, Some(id));
            }
            return true;
        }
        false
    }

    fn make_unique_name(&self, compound: &SharedTag, name: &str) -> String {
        if let TagValue::Compound(map) = &*compound.borrow() {
            if !map.contains_key(name) {
                return name.to_string();
            }
            let mut index = 1;
            loop {
                let candidate = format!("{name} (Copy {index})");
                if !map.contains_key(&candidate) {
                    return candidate;
                }
                index += 1;
            }
        }
        name.to_string()
    }

    pub fn change_relative_position(&mut self, id: NodeId, offset: i32) -> bool {
        if !self.can_reorder_node(id) {
            return false;
        }
        let Some(list) = self.parent_list_container(id) else {
            return false;
        };
        let Some(tag) = self.tag_of(id) else {
            return false;
        };
        let (current_index, new_index, count) = {
            let borrowed = list.borrow();
            let TagValue::List(map) = &*borrowed else {
                return false;
            };
            let Some(index) = map.index_of_ptr(&tag) else {
                return false;
            };
            let new_index = index as i32 + offset;
            if new_index < 0 || new_index as usize >= map.len() {
                return false;
            }
            (index, new_index as usize, map.len())
        };
        let _ = count;
        {
            let mut borrowed = list.borrow_mut();
            let TagValue::List(map) = &mut *borrowed else {
                return false;
            };
            map.items.remove(current_index);
            map.items.insert(new_index, tag.clone());
        }
        let Some(parent) = self.parent(id) else {
            return false;
        };
        {
            let children = &mut self.node_mut(parent).children;
            if let Some(position) = children.iter().position(|&child| child == id) {
                children.remove(position);
                children.insert(new_index, id);
            }
        }
        self.set_data_modified(parent, true);
        true
    }

    /// `TagCompoundDataNode.SyncTag`: reconciles the visible child nodes with
    /// the tags currently inside a compound (used by find & replace).
    pub fn sync_tag(&mut self, id: NodeId) {
        let Some(compound) = self.compound_tag(id) else {
            return;
        };
        let values = match &*compound.borrow() {
            TagValue::Compound(map) => map
                .iter()
                .into_iter()
                .map(|(_, tag)| tag)
                .collect::<Vec<_>>(),
            _ => return,
        };

        let children = self.node(id).children.clone();
        for child in children {
            let Some(tag) = self.tag_of(child) else {
                continue;
            };
            if !values.iter().any(|value| ptr_eq(value, &tag)) {
                self.kill(child);
            }
        }

        for value in values {
            let exists = self.node(id).children.iter().any(|&child| {
                self.tag_of(child)
                    .map(|tag| ptr_eq(&tag, &value))
                    .unwrap_or(false)
            });
            if !exists {
                let child = self.alloc(NodeKind::Tag { tag: value }, Some(id));
                let _ = self.expand(child);
            }
        }

        let children = self.node(id).children.clone();
        for child in children {
            self.sync_tag(child);
        }
    }

    // ------------------------------------------------------------------
    // Convenience for the GUI / CLI
    // ------------------------------------------------------------------

    pub fn tag_node_of(&self, id: NodeId) -> Option<SharedTag> {
        self.tag_of(id)
    }

    /// The tag addressed as `$` for CLI operations: a selected tag itself, or
    /// the compound root of a file/region chunk.
    pub fn document_root_tag(&self, id: NodeId) -> Option<SharedTag> {
        match self.kind(id) {
            NodeKind::Tag { .. } => self.tag_of(id),
            NodeKind::NbtFile { tree, .. } | NodeKind::RegionChunk { tree, .. } => {
                tree.as_ref().map(|tree| tree.root.clone())
            }
            _ => None,
        }
    }

    /// Replace a CLI-selected root while preserving shared identity and
    /// reconciling any expanded child nodes. NBT document roots must remain
    /// compounds, and list elements must retain the list's declared type.
    pub fn replace_document_root_tag(
        &mut self,
        id: NodeId,
        replacement: SharedTag,
    ) -> Result<(), EditError> {
        let root = self.document_root_tag(id).ok_or(EditError::NotContainer)?;
        match self.kind(id) {
            NodeKind::NbtFile { .. } | NodeKind::RegionChunk { .. } => {
                if tag_type(&replacement) != TagType::Compound {
                    return Err(EditError::NotCompound);
                }
            }
            NodeKind::Tag { .. } => {
                if let Some(list) = self.parent_list_container(id) {
                    let expected = match &*list.borrow() {
                        TagValue::List(list) => list.value_type,
                        _ => unreachable!(),
                    };
                    if tag_type(&replacement) != expected {
                        return Err(EditError::CannotAppend);
                    }
                }
            }
            _ => return Err(EditError::NotContainer),
        }

        *root.borrow_mut() = (*replacement.borrow()).clone();
        self.set_data_modified(id, true);
        self.rebuild_expanded_children(id);
        Ok(())
    }

    pub fn set_document_compression(&mut self, id: NodeId, compression: CompressionType) {
        if let NodeKind::NbtFile {
            compression: slot, ..
        } = &mut self.node_mut(id).kind
        {
            *slot = compression;
        }
    }

    pub fn set_document_root_name(&mut self, id: NodeId, name: String) {
        match &mut self.node_mut(id).kind {
            NodeKind::NbtFile {
                tree: Some(tree), ..
            }
            | NodeKind::RegionChunk {
                tree: Some(tree), ..
            } => tree.name = name,
            _ => {}
        }
    }

    fn rebuild_expanded_children(&mut self, id: NodeId) {
        if !self.is_expanded(id) {
            return;
        }
        let Some(root) = self.document_root_tag(id) else {
            return;
        };
        let values = match &*root.borrow() {
            TagValue::Compound(compound) => compound
                .iter_sorted()
                .into_iter()
                .map(|(_, tag)| tag)
                .collect::<Vec<_>>(),
            TagValue::List(list) => list.items.clone(),
            _ => Vec::new(),
        };
        let children = std::mem::take(&mut self.node_mut(id).children);
        for child in children {
            self.kill(child);
        }
        for value in values {
            self.alloc(NodeKind::Tag { tag: value }, Some(id));
        }
    }

    pub fn is_tag_node(&self, id: NodeId) -> bool {
        self.tag_of(id).is_some()
    }

    pub fn is_compound_tag_node(&self, id: NodeId) -> bool {
        self.tag_of(id)
            .map(|tag| matches!(&*tag.borrow(), TagValue::Compound(_)))
            .unwrap_or(false)
    }

    /// `DataNode.IsContainerType`
    pub fn is_container_type(&self, id: NodeId) -> bool {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                matches!(&*tag.borrow(), TagValue::Compound(_) | TagValue::List(_))
            }
            NodeKind::NbtFile { .. }
            | NodeKind::RegionFile { .. }
            | NodeKind::RegionChunk { .. }
            | NodeKind::CubicRegion { .. }
            | NodeKind::Directory { .. } => true,
        }
    }

    /// `DataNode.HasUnexpandedChildren`
    pub fn has_unexpanded_children(&self, id: NodeId) -> bool {
        match self.kind(id) {
            NodeKind::Tag { tag } => {
                let is_container =
                    matches!(&*tag.borrow(), TagValue::Compound(_) | TagValue::List(_));
                is_container && !self.is_expanded(id) && self.tag_count(id) > 0
            }
            NodeKind::NbtFile { .. }
            | NodeKind::RegionFile { .. }
            | NodeKind::RegionChunk { .. }
            | NodeKind::CubicRegion { .. }
            | NodeKind::Directory { .. } => !self.is_expanded(id),
        }
    }

    /// Builds an in-memory NBT tree for a node whose backing data lives in a
    /// tag (used by `--json`).
    pub fn tag_for_json(&self, id: NodeId) -> Option<Tag> {
        self.tag_of(id).map(|tag| shared_to_tag(&tag))
    }

    /// Replaces a node's tag contents after an external parse (CLI `--json`
    /// roots are transient; not used for editing).
    pub fn set_list_value_type(&mut self, id: NodeId, tag_type: TagType) -> bool {
        let Some(list) = self.list_tag(id) else {
            return false;
        };
        let mut borrowed = list.borrow_mut();
        let TagValue::List(map) = &mut *borrowed else {
            return false;
        };
        map.change_value_type(tag_type);
        true
    }
}

// ----------------------------------------------------------------------
// Display helpers
// ----------------------------------------------------------------------

pub fn tag_display(prefix: &str, tag: &SharedTag) -> String {
    format!(
        "{prefix}{}",
        NodeText::tag(None, tag).render(I18n::default())
    )
}

/// `Path.GetFileName` with Windows semantics.
pub fn file_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.ends_with('/') || text.ends_with('\\') {
        return String::new();
    }
    text.rsplit(['/', '\\']).next().unwrap_or("").to_string()
}

/// `DirectoryDataNode.NodePathName`: mirrors the original's
/// `Path.GetDirectoryName(path) ?? path.Substring(0, path.Length - 1)` followed
/// by taking the text after the last separator.
fn directory_path_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    let with_separator = if text.ends_with('/') || text.ends_with('\\') {
        text.to_string()
    } else {
        format!("{text}/")
    };
    let trimmed = with_separator.trim_end_matches(['/', '\\']);
    // `Path.GetDirectoryName` returns null for a drive root / UNC root / "/".
    let is_drive_root = trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':';
    let is_unc_root = trimmed.starts_with("\\\\")
        && trimmed[2..]
            .trim_start_matches(['/', '\\'])
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .count()
            <= 1;
    let is_posix_root = trimmed.is_empty();
    // With a trailing separator, GetDirectoryName returns the whole path minus
    // that separator, so `name` is normally just the trimmed path.
    let name = if is_drive_root || is_unc_root || is_posix_root {
        with_separator[..with_separator.len().saturating_sub(1)].to_string()
    } else {
        trimmed.to_string()
    };
    match name.rfind(['/', '\\']) {
        Some(position) if position > 0 => name[position + 1..].to_string(),
        _ => name,
    }
}

/// Identifies a candidate from its compression and root header.
pub fn detect_nbt_compression(path: &str) -> Option<CompressionType> {
    nbt_format::compression::probe_tree_file(Path::new(path)).ok()
}

/// Builds a shared tag from an owned one (re-export for the CLI).
pub fn shared_from_tag(tag: &Tag) -> SharedTag {
    tag_to_shared(tag)
}

/// `TagDataNode.Parse` for a standalone tag (the CLI uses this for
/// `--setlist`, where the value is parsed before it is appended).
pub fn parse_tag_text(tag: &SharedTag, text: &str) -> bool {
    let mut borrowed = tag.borrow_mut();
    match &mut *borrowed {
        TagValue::Byte(value) => parse_u8(text).map(|parsed| *value = parsed).is_some(),
        TagValue::Short(value) => parse_i16(text).map(|parsed| *value = parsed).is_some(),
        TagValue::Int(value) => parse_i32(text).map(|parsed| *value = parsed).is_some(),
        TagValue::Long(value) => parse_i64(text).map(|parsed| *value = parsed).is_some(),
        TagValue::Float(value) => parse_f32(text).map(|parsed| *value = parsed).is_some(),
        TagValue::Double(value) => parse_f64(text).map(|parsed| *value = parsed).is_some(),
        TagValue::String(value) => {
            *value = text.to_string();
            true
        }
        _ => false,
    }
}

/// Ensures a compound root exists; used by the CLI's JSON export.
pub fn empty_compound() -> SharedTag {
    new_compound_shared()
}
