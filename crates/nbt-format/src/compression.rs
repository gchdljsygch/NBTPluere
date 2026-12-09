//! Compression helpers matching `Substrate.Core.NBTFile`.
//!
//! * Inputs may be gzip, zlib, deflate or raw.
use crate::error::{NbtError, Result};
use crate::io::{ByteOrder, NbtTree};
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
    load_tree_file_with_order(path, compression, ByteOrder::Big)
}

/// Loads a standalone NBT payload with an explicit byte order.
pub fn load_tree_file_with_order(
    path: impl AsRef<Path>,
    compression: CompressionType,
    order: ByteOrder,
) -> Result<NbtTree> {
    let file = File::open(path)?;
    match compression {
        CompressionType::None => NbtTree::read_from_with_order(&mut BufReader::new(file), order),
        CompressionType::GZip => read_compressed(GzDecoder::new(file), order),
        CompressionType::Zlib => read_compressed(ZlibDecoder::new(file), order),
        CompressionType::Deflate => read_compressed(DeflateDecoder::new(file), order),
    }
}

fn read_compressed(decoder: impl Read, order: ByteOrder) -> Result<NbtTree> {
    let mut reader = BufReader::new(decoder);
    let tree = NbtTree::read_from_with_order(&mut reader, order)?;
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
    save_tree_file_with_order(path, compression, tree, options, ByteOrder::Big)
}

/// Atomically saves a standalone NBT payload with an explicit byte order.
pub fn save_tree_file_with_order(
    path: impl AsRef<Path>,
    compression: CompressionType,
    tree: &NbtTree,
    options: crate::SaveOptions,
    order: ByteOrder,
) -> Result<()> {
    crate::atomic_save::replace_with_options(path.as_ref(), options, |file| {
        let mut output = BufWriter::new(file);
        let level = Compression::default();
        match compression {
            CompressionType::None => tree.write_to_with_order(&mut output, order)?,
            CompressionType::GZip => {
                let mut encoder = GzEncoder::new(&mut output, level);
                tree.write_to_with_order(&mut encoder, order)?;
                encoder.finish()?;
            }
            CompressionType::Zlib => {
                let mut encoder = ZlibEncoder::new(&mut output, level);
                tree.write_to_with_order(&mut encoder, order)?;
                encoder.finish()?;
            }
            CompressionType::Deflate => {
                let mut encoder = DeflateEncoder::new(&mut output, level);
                tree.write_to_with_order(&mut encoder, order)?;
                encoder.finish()?;
            }
        }
        Ok(output.flush()?)
    })
}

/// Inspect the compression wrapper and root type without parsing the payload.
pub fn probe_tree_file(path: &Path) -> Result<CompressionType> {
    probe_tree_file_with_order(path, ByteOrder::Big)
}

/// Probes the compression wrapper while treating the payload as the selected
/// byte order.
pub fn probe_tree_file_with_order(path: &Path, order: ByteOrder) -> Result<CompressionType> {
    use std::io::BufRead;
    let mut input = BufReader::with_capacity(64 * 1024, File::open(path)?);
    let file_len = input.get_ref().metadata()?.len();
    let header = input.fill_buf()?;
    let compound = crate::TagType::Compound as u8;
    if looks_like_bedrock_level_dat(header, file_len) {
        return Err(NbtError::UnsupportedFormat("Bedrock level.dat"));
    }
    if header.starts_with(&[compound]) {
        if order == ByteOrder::Big && looks_like_little_endian_nbt(header, file_len) {
            return Err(NbtError::UnsupportedFormat("little-endian NBT"));
        }
        return Ok(CompressionType::None);
    }
    if header.starts_with(&[0x1f, 0x8b]) {
        return if has_compound_root(GzDecoder::new(input), order)? {
            Ok(CompressionType::GZip)
        } else {
            Err(NbtError::NoRoot)
        };
    }
    if is_zlib_header(header) {
        return if has_compound_root(ZlibDecoder::new(input), order)? {
            Ok(CompressionType::Zlib)
        } else {
            Err(NbtError::NoRoot)
        };
    }
    // Raw deflate has no magic bytes. It is the final deterministic fallback;
    // malformed input still fails closed instead of being treated as raw NBT.
    if has_compound_root(DeflateDecoder::new(input), order)? {
        return Ok(CompressionType::Deflate);
    }
    Err(NbtError::NoRoot)
}

fn has_compound_root(mut decoder: impl Read, order: ByteOrder) -> Result<bool> {
    // Enough for the maximum root name plus the first child's type and name.
    // This keeps probing bounded while allowing endian heuristics on compressed
    // payloads without decompressing the whole document.
    let mut header = Vec::new();
    decoder.by_ref().take(132 * 1024).read_to_end(&mut header)?;
    if header.first() != Some(&(crate::TagType::Compound as u8)) {
        return Ok(false);
    }
    if order == ByteOrder::Big && looks_like_little_endian_nbt(&header, header.len() as u64) {
        return Err(NbtError::UnsupportedFormat("little-endian NBT"));
    }
    Ok(true)
}

fn is_zlib_header(header: &[u8]) -> bool {
    header.len() >= 2
        && header[0] & 0x0f == 8
        && header[0] >> 4 <= 7
        && ((u16::from(header[0]) << 8) | u16::from(header[1])) % 31 == 0
}

fn looks_like_bedrock_level_dat(header: &[u8], file_len: u64) -> bool {
    header.len() >= 9
        && header[8] == crate::TagType::Compound as u8
        && u32::from_le_bytes(header[4..8].try_into().expect("four bytes")) as u64 == file_len - 8
}

fn looks_like_little_endian_nbt(header: &[u8], file_len: u64) -> bool {
    if header.len() < 3 || header[0] != crate::TagType::Compound as u8 {
        return false;
    }
    let remaining = file_len.saturating_sub(3) as usize;
    let root_name_be = u16::from_be_bytes([header[1], header[2]]) as usize;
    let root_name_le = u16::from_le_bytes([header[1], header[2]]) as usize;
    let root_be_bytes = header.get(3..3 + root_name_be);
    let root_le_bytes = header.get(3..3 + root_name_le);

    if root_name_be > remaining {
        return root_le_bytes.is_some_and(is_plausible_name);
    }
    if root_name_le > remaining {
        return false;
    }
    if let (Some(root_be), Some(root_le)) = (root_be_bytes, root_le_bytes) {
        let root_be_ok = is_plausible_name(root_be);
        let root_le_ok = is_plausible_name(root_le);
        if root_le_ok && !root_be_ok {
            return true;
        }
        if !root_be_ok || !root_le_ok || root_name_be == remaining {
            return false;
        }
    }

    // The root name is plausible in big-endian, so inspect the first named
    // child. A swapped key length is a strong signal for raw little-endian NBT.
    let child_type_offset = 3 + root_name_be;
    let Some(&child_type) = header.get(child_type_offset) else {
        return false;
    };
    if !(1..=crate::tag::MAX_TAG_TYPE).contains(&child_type) {
        return false;
    }
    let key_offset = child_type_offset + 1;
    if header.len() < key_offset + 2 {
        return false;
    }
    let key_remaining = file_len.saturating_sub(key_offset as u64 + 2) as usize;
    let key_be = u16::from_be_bytes([header[key_offset], header[key_offset + 1]]) as usize;
    let key_le = u16::from_le_bytes([header[key_offset], header[key_offset + 1]]) as usize;
    let key_be_bytes = header.get(key_offset + 2..key_offset + 2 + key_be);
    let key_le_bytes = header.get(key_offset + 2..key_offset + 2 + key_le);
    if key_be > key_remaining {
        return key_le_bytes.is_some_and(is_plausible_name);
    }
    if key_le > key_remaining {
        return false;
    }
    match (key_be_bytes, key_le_bytes) {
        (Some(key_be), Some(key_le)) => is_plausible_name(key_le) && !is_plausible_name(key_be),
        _ => false,
    }
}

fn is_plausible_name(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|name| !name.chars().any(char::is_control))
}

pub fn load_tree_file_auto(path: impl AsRef<Path>) -> Result<(NbtTree, CompressionType)> {
    load_tree_file_auto_with_order(path, ByteOrder::Big)
}

/// Auto-detects compression while requiring the caller to select the byte order.
pub fn load_tree_file_auto_with_order(
    path: impl AsRef<Path>,
    order: ByteOrder,
) -> Result<(NbtTree, CompressionType)> {
    let path = path.as_ref();
    let compression = probe_tree_file_with_order(path, order)?;
    Ok((
        load_tree_file_with_order(path, compression, order)?,
        compression,
    ))
}

/// Detects compression and recognizable little-endian payloads. Ambiguous
/// headers retain the Java-compatible big-endian default.
pub fn probe_tree_file_auto(path: impl AsRef<Path>) -> Result<(CompressionType, ByteOrder)> {
    let path = path.as_ref();
    match probe_tree_file_with_order(path, ByteOrder::Big) {
        Ok(compression) => Ok((compression, ByteOrder::Big)),
        Err(NbtError::UnsupportedFormat("little-endian NBT")) => {
            let compression = probe_tree_file_with_order(path, ByteOrder::Little)?;
            Ok((compression, ByteOrder::Little))
        }
        Err(error) => Err(error),
    }
}

/// Auto-detects compression and byte order, returning the resolved byte order
/// so callers can preserve it when saving the document.
pub fn load_tree_file_auto_detect(
    path: impl AsRef<Path>,
) -> Result<(NbtTree, CompressionType, ByteOrder)> {
    let path = path.as_ref();
    let (compression, order) = probe_tree_file_auto(path)?;
    Ok((
        load_tree_file_with_order(path, compression, order)?,
        compression,
        order,
    ))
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
    fn auto_detects_every_supported_compression_type() {
        for expected in [
            CompressionType::None,
            CompressionType::GZip,
            CompressionType::Zlib,
            CompressionType::Deflate,
        ] {
            let path = temp_file("auto");
            save_tree_file(&path, expected, &sample()).unwrap();
            let (tree, compression) = load_tree_file_auto(&path).unwrap();
            assert_eq!(compression, expected);
            assert_eq!(tree, sample());
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn auto_rejects_recognizable_unsupported_formats() {
        let bedrock = temp_file("bedrock");
        let payload = sample().to_bytes().unwrap();
        let mut bytes = 4i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        std::fs::write(&bedrock, bytes).unwrap();
        assert!(matches!(
            probe_tree_file(&bedrock),
            Err(NbtError::UnsupportedFormat("Bedrock level.dat"))
        ));
        let _ = std::fs::remove_file(bedrock);

        let little_endian = temp_file("little-endian");
        std::fs::write(&little_endian, [10, 0, 0, 3, 1, 0, b'x', 42, 0, 0, 0, 0]).unwrap();
        assert!(matches!(
            probe_tree_file(&little_endian),
            Err(NbtError::UnsupportedFormat("little-endian NBT"))
        ));
        let _ = std::fs::remove_file(little_endian);

        // A swapped root-name length can still fit inside a large file. The
        // little-endian name is valid UTF-8 while the big-endian interpretation
        // consumes binary payload as the name, so this must also be rejected.
        let large_little_endian = temp_file("large-little-endian");
        let mut bytes = vec![10, 4, 0];
        bytes.extend_from_slice(b"root");
        bytes.extend_from_slice(&[3, 4, 0]);
        bytes.extend_from_slice(b"name");
        bytes.extend_from_slice(&42i32.to_le_bytes());
        bytes.push(0);
        bytes.resize(1100, 0);
        std::fs::write(&large_little_endian, bytes).unwrap();
        assert!(matches!(
            probe_tree_file(&large_little_endian),
            Err(NbtError::UnsupportedFormat("little-endian NBT"))
        ));
        let _ = std::fs::remove_file(large_little_endian);
    }

    #[test]
    fn compressed_little_endian_requires_explicit_byte_order() {
        for compression in [
            CompressionType::GZip,
            CompressionType::Zlib,
            CompressionType::Deflate,
        ] {
            let path = temp_file("compressed-little-endian");
            save_tree_file_with_order(
                &path,
                compression,
                &sample(),
                Default::default(),
                ByteOrder::Little,
            )
            .unwrap();
            assert!(matches!(
                probe_tree_file(&path),
                Err(NbtError::UnsupportedFormat("little-endian NBT"))
            ));
            let (tree, detected) =
                load_tree_file_auto_with_order(&path, ByteOrder::Little).unwrap();
            assert_eq!(detected, compression);
            assert_eq!(tree, sample());
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn auto_detects_little_endian_payloads_for_every_compression_type() {
        for expected in [
            CompressionType::None,
            CompressionType::GZip,
            CompressionType::Zlib,
            CompressionType::Deflate,
        ] {
            let path = temp_file("auto-little-endian");
            save_tree_file_with_order(
                &path,
                expected,
                &sample(),
                Default::default(),
                ByteOrder::Little,
            )
            .unwrap();
            let (tree, compression, order) = load_tree_file_auto_detect(&path).unwrap();
            assert_eq!(compression, expected);
            assert_eq!(order, ByteOrder::Little);
            assert_eq!(tree, sample());
            let _ = std::fs::remove_file(path);
        }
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
