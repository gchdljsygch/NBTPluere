//! `nbt-format` is a faithful Rust port of the parts of the Substrate library
//! that NBTExplorer depends on.
//!
//! It provides:
//!
//! * [`Tag`]/[`TagType`] — the NBT tag model, including legacy read support for
//!   the non-standard `TAG_SHORT_ARRAY` (13). It is written as a standard list of
//!   shorts, alongside `TAG_LONG_ARRAY` (12).
//! * [`TagCompound`] — a string keyed map that reproduces .NET
//!   `Dictionary<string, TagNode>` enumeration order (insertion order with
//!   LIFO reuse of removed slots).  Byte-for-byte reproduction of files written
//!   by NBTExplorer depends on this.
//! * [`NbtTree`] — NBT stream reader/writer.
//! * [`CompressionType`] and helpers to load/save `.dat`/`.nbt` files with
//!   gzip, zlib, deflate or no compression.
//! * [`RegionFile`] — MCR/MCA region files, plus the 256-byte-sector variant
//!   used by Cubic Chunks (`r2.x.y.z.mca`).
//! * [`json`] — the exact JSON shape produced by Substrate's
//!   `JSONSerializer`, used by `NBTUtil --json`.
//! * [`numfmt`] — .NET Framework compatible number parsing/formatting.
//!
//! Behavioural quirks of the original C# code are intentional and documented
//! at each site.

mod atomic_save;
pub mod compound;
pub mod compression;
pub mod error;
mod file_lock;
pub mod io;
pub mod json;
pub mod numfmt;
pub mod region;
pub mod save;
pub mod snbt;
pub mod tag;

pub use compound::TagCompound;
pub use compression::{
    compress_bytes, decompress_bytes, load_tree_file, load_tree_file_auto_detect,
    load_tree_file_with_order, probe_tree_file_auto, save_tree_file, save_tree_file_with_options,
    save_tree_file_with_order, CompressionType,
};
pub use error::{NbtError, RegionError, Result};
pub use file_lock::FileLock;
pub use io::{read_tag_value, write_tag_value, ByteOrder, NbtTree};
pub use region::{RegionCoordinates, RegionFile, RegionKey};
pub use save::{delete_file_with_options, BackupPolicy, SaveOptions};
pub use tag::{Tag, TagList, TagType};
