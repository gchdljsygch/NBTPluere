//! Compression helpers matching `Substrate.Core.NBTFile`.
//!
//! * Inputs may be gzip, zlib, deflate or raw.
//! * Outputs are produced from an in-memory buffer and then the destination
//!   file is created/truncated, like `NBTFile.NBTBuffer.Close()`.

use crate::error::{NbtError, Result};
use crate::io::NbtTree;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::Compression;
use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::path::Path;

/// `Substrate.Core.CompressionType`
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompressionType {
    None,
    Zlib,
    Deflate,
    GZip,
}

impl CompressionType {
    /// `NBTFile` defaults to gzip.
    pub const DEFAULT: CompressionType = CompressionType::GZip;
}

/// Decompresses a complete buffer.
pub fn decompress_bytes(compression: CompressionType, data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let outcome = match compression {
        CompressionType::None => {
            out.extend_from_slice(data);
            Ok(())
        }
        CompressionType::GZip => GzDecoder::new(data).read_to_end(&mut out).map(|_| ()),
        CompressionType::Zlib => ZlibDecoder::new(data).read_to_end(&mut out).map(|_| ()),
        CompressionType::Deflate => DeflateDecoder::new(data).read_to_end(&mut out).map(|_| ()),
    };
    outcome.map_err(|e| {
        NbtError::Compression(format!(
            "Failed to decompress {} data: {e}",
            match compression {
                CompressionType::None => "raw",
                CompressionType::GZip => "gzip",
                CompressionType::Zlib => "zlib",
                CompressionType::Deflate => "deflate",
            }
        ))
    })?;
    Ok(out)
}

/// Compresses a complete buffer with the default .NET compression level.
pub fn compress_bytes(compression: CompressionType, data: &[u8]) -> Result<Vec<u8>> {
    let level = Compression::default();
    let build = |compression: CompressionType| -> Result<Vec<u8>> {
        match compression {
            CompressionType::None => Ok(data.to_vec()),
            CompressionType::GZip => {
                let mut encoder = GzEncoder::new(Vec::new(), level);
                encoder.write_all(data).map_err(NbtError::Io)?;
                encoder.finish().map_err(NbtError::Io)
            }
            CompressionType::Zlib => {
                let mut encoder = ZlibEncoder::new(Vec::new(), level);
                encoder.write_all(data).map_err(NbtError::Io)?;
                encoder.finish().map_err(NbtError::Io)
            }
            CompressionType::Deflate => {
                let mut encoder = DeflateEncoder::new(Vec::new(), level);
                encoder.write_all(data).map_err(NbtError::Io)?;
                encoder.finish().map_err(NbtError::Io)
            }
        }
    };
    build(compression)
}

/// Loads an NBT tree from a file using the given compression.
///
/// `CompressionType::None` reads the file verbatim (matching Substrate's
/// memory-stream path).
pub fn load_tree_file(path: impl AsRef<Path>, compression: CompressionType) -> Result<NbtTree> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(NbtError::Io)?;
    match compression {
        CompressionType::None => {
            // NbtTree.ReadFrom on a memory stream.
            NbtTree::read_from(&mut Cursor::new(bytes))
        }
        _ => {
            let data = decompress_bytes(compression, &bytes)?;
            NbtTree::read_from(&mut Cursor::new(data))
        }
    }
}

/// Writes an NBT tree to a file, creating/truncating it like
/// `NBTFile.GetDataOutputStream(...).Close()`.
pub fn save_tree_file(
    path: impl AsRef<Path>,
    compression: CompressionType,
    tree: &NbtTree,
) -> Result<()> {
    let raw = tree.to_bytes()?;
    let data = compress_bytes(compression, &raw)?;
    let mut file = File::create(path.as_ref()).map_err(NbtError::Io)?;
    file.write_all(&data).map_err(NbtError::Io)?;
    file.flush().map_err(NbtError::Io)?;
    Ok(())
}

/// Tries gzip first, then uncompressed, mirroring
/// `NbtFileDataNode.TryCreateFrom`.
pub fn load_tree_file_auto(path: impl AsRef<Path>) -> Result<(NbtTree, CompressionType)> {
    let path = path.as_ref();
    match load_tree_file(path, CompressionType::GZip) {
        Ok(tree) => Ok((tree, CompressionType::GZip)),
        Err(_) => match load_tree_file(path, CompressionType::None) {
            Ok(tree) => Ok((tree, CompressionType::None)),
            Err(_) => Err(NbtError::Compression(
                "Failed to read NBT file as gzip or uncompressed".to_string(),
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::TagCompound;
    use crate::tag::Tag;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "nbt-format-compression-{name}-{}-{}.dat",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        path
    }

    fn sample() -> NbtTree {
        let mut root = TagCompound::new();
        root.add("a", Tag::Int(42));
        NbtTree::with_root("root", root)
    }

    #[test]
    fn all_compression_types_round_trip() {
        for compression in [
            CompressionType::None,
            CompressionType::GZip,
            CompressionType::Zlib,
            CompressionType::Deflate,
        ] {
            let path = temp_file("roundtrip");
            let tree = sample();
            save_tree_file(&path, compression, &tree).unwrap();
            let loaded = load_tree_file(&path, compression).unwrap();
            assert_eq!(loaded, tree, "{compression:?}");
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn auto_falls_back_to_uncompressed() {
        let path = temp_file("auto");
        save_tree_file(&path, CompressionType::None, &sample()).unwrap();
        let (tree, compression) = load_tree_file_auto(&path).unwrap();
        assert_eq!(compression, CompressionType::None);
        assert_eq!(tree, sample());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn gzip_file_has_gzip_magic() {
        let path = temp_file("magic");
        save_tree_file(&path, CompressionType::GZip, &sample()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..2], &[0x1f, 0x8b]);
        let _ = std::fs::remove_file(path);
    }
}
