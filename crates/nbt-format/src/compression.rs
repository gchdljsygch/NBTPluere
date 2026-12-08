//! Compression helpers matching `Substrate.Core.NBTFile`.
//!
//! * Inputs may be gzip, zlib, deflate or raw.
use crate::error::{NbtError, Result};
use crate::io::NbtTree;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::Compression;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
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
    outcome.map_err(|source| NbtError::Compression {
        codec: compression,
        source,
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

/// Reads and decompresses the file incrementally, validating the compression trailer.
pub fn load_tree_file(path: impl AsRef<Path>, compression: CompressionType) -> Result<NbtTree> {
    let file = File::open(path)?;
    match compression {
        CompressionType::None => NbtTree::read_from(&mut BufReader::new(file)),
        CompressionType::GZip => read_compressed(GzDecoder::new(file)),
        CompressionType::Zlib => read_compressed(ZlibDecoder::new(file)),
        CompressionType::Deflate => read_compressed(DeflateDecoder::new(file)),
    }
}

fn read_compressed(decoder: impl Read) -> Result<NbtTree> {
    let mut reader = BufReader::new(decoder);
    let tree = NbtTree::read_from(&mut reader)?;
    // Read through the trailer even when the root ends on a buffer boundary.
    std::io::copy(&mut reader, &mut std::io::sink())?;
    Ok(tree)
}

/// Atomically saves the tree, keeping the previous file as `<name>.bak`.
pub fn save_tree_file(
    path: impl AsRef<Path>,
    compression: CompressionType,
    tree: &NbtTree,
) -> Result<()> {
    save_tree_file_with_options(path, compression, tree, crate::SaveOptions::default())
}

/// Atomically saves the tree using an explicit backup policy.
pub fn save_tree_file_with_options(
    path: impl AsRef<Path>,
    compression: CompressionType,
    tree: &NbtTree,
    options: crate::SaveOptions,
) -> Result<()> {
    crate::atomic_save::replace_with_options(path.as_ref(), options, |file| {
        let mut output = BufWriter::new(file);
        let level = Compression::default();
        match compression {
            CompressionType::None => tree.write_to(&mut output)?,
            CompressionType::GZip => {
                let mut encoder = GzEncoder::new(&mut output, level);
                tree.write_to(&mut encoder)?;
                encoder.finish()?;
            }
            CompressionType::Zlib => {
                let mut encoder = ZlibEncoder::new(&mut output, level);
                tree.write_to(&mut encoder)?;
                encoder.finish()?;
            }
            CompressionType::Deflate => {
                let mut encoder = DeflateEncoder::new(&mut output, level);
                tree.write_to(&mut encoder)?;
                encoder.finish()?;
            }
        }
        Ok(output.flush()?)
    })
}

/// Inspect only the root type (and gzip header for compressed input).
pub fn probe_tree_file(path: &Path) -> Result<CompressionType> {
    use std::io::BufRead;
    let mut input = BufReader::new(File::open(path)?);
    let header = input.fill_buf()?;
    let compound = crate::TagType::Compound as u8;
    if header.starts_with(&[compound]) {
        return Ok(CompressionType::None);
    }
    if header.starts_with(&[0x1f, 0x8b]) {
        let mut root = [0];
        GzDecoder::new(input).read_exact(&mut root)?;
        if root == [compound] {
            return Ok(CompressionType::GZip);
        }
    }
    Err(NbtError::NoRoot)
}

pub fn load_tree_file_auto(path: impl AsRef<Path>) -> Result<(NbtTree, CompressionType)> {
    let path = path.as_ref();
    let compression = probe_tree_file(path)?;
    Ok((load_tree_file(path, compression)?, compression))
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
