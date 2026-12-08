//! `nbt-model` — the NBTExplorer data model, ported from `NBTModel`.
//!
//! The crate mirrors the C# class structure closely enough that the GUI and
//! the command line tool share the same behaviour:
//!
//! * [`NodeStore`] owns the explorer tree (`DataNode` subclasses), with lazy
//!   expansion, modified flags, save/release semantics and capabilities.
//! * [`shared`] holds the reference-sharing tag graph the model needs.
//! * [`search`] implements `SearchRule` and the `SearchWorker` traversal.
//! * [`path`] implements `NbtPathEnumerator` used by `NBTUtil --path`.
//! * [`registry`] mirrors `FileTypeRegistry` (which names open as what).
//! * [`natural`] is the `NaturalComparer` used for tree ordering.

mod error;
pub use error::{parse_edit_value, EditError, StoreError};
pub mod natural;
pub mod node_text;
pub mod path;
pub mod registry;
pub mod search;
pub mod shared;
pub mod store;
pub mod tag_path;

pub use natural::natural_compare;
pub use node_text::NodeText;
pub use path::NbtPathEnumerator;
pub use registry::{
    cubic_region_file_name_pattern, nbt_file_name_pattern, region_file_name_pattern, FileType,
    FileTypeRecord, REGISTERED_TYPES,
};
pub use search::{
    FloatRule, GroupRule, IntegralRule, NumericOperator, Rule, StringOperator, StringRule,
    WildcardOperator, WildcardRule,
};
pub use shared::{
    deep_copy_shared, default_tag_shared, deserialize_tag_from_bytes, new_compound_shared,
    new_list_shared, ptr_eq, serialize_tag_to_bytes, shared_to_tag, tag_to_shared, tag_type,
    tree_from_shared, tree_to_shared, SharedCompound, SharedList, SharedTag, SharedTree, TagValue,
};
pub use store::{
    ClipboardData, GroupCapabilities, Node, NodeCapabilities, NodeId, NodeKind, NodeStore,
};
pub use tag_path::{PathSegment, TagPath, TagPathError};

pub use nbt_format as format;
pub use nbt_format::{CompressionType, NbtTree, Tag, TagType};
