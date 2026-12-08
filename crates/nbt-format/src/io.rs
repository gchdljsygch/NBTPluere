//! NBT stream reading and writing (`Substrate.Nbt.NbtTree`).
//!
//! Quirks preserved from the original reader:
//!
//! * The root tag must be `TAG_COMPOUND`; any other leading type byte yields a
//!   tree with no root instead of an error.
//! * Strings are UTF-8 with a **signed 16-bit** byte length.  Invalid UTF-8 is
//!   decoded with replacement characters, like `Encoding.UTF8`.
//! * A list whose element type is `TAG_END` is read as an *empty byte list*
//!   even when its length field is non-zero (no payload is consumed).
//! * The writer casts the UTF-8 byte length to `short`, so strings longer than
//!   32767 bytes wrap to a negative length (the file becomes unreadable by this
//!   same reader).  This is reproduced for byte-identical output.
//! * Compound entries are written in map enumeration order, terminated by a
//!   lone `TAG_END` byte.

use crate::compound::TagCompound;
use crate::error::{NbtError, Result};
use crate::tag::{Tag, TagList, TagType};
use std::io::{Read, Write};

/// Counts open lists and compounds, including the root. Parsed trees are also
/// traversed recursively by the editor, serializer and drop implementations.
const MAX_CONTAINER_DEPTH: usize = 128;

/// A parsed NBT tree: a root compound plus the name stored in the root header.
#[derive(Clone, Debug, PartialEq)]
pub struct NbtTree {
    pub name: String,
    pub root: Option<TagCompound>,
}

impl Default for NbtTree {
    fn default() -> Self {
        NbtTree::new()
    }
}

impl NbtTree {
    /// An empty tree (`NbtTree()` in Substrate: an empty compound root).
    pub fn new() -> NbtTree {
        NbtTree {
            name: String::new(),
            root: Some(TagCompound::new()),
        }
    }

    pub fn with_root(name: impl Into<String>, root: TagCompound) -> NbtTree {
        NbtTree {
            name: name.into(),
            root: Some(root),
        }
    }

    pub fn has_root(&self) -> bool {
        self.root.is_some()
    }

    /// `NbtTree.ReadFrom(stream)`
    pub fn read_from<R: Read>(reader: &mut R) -> Result<NbtTree> {
        let mut first = [0u8; 1];
        let read = read_some(reader, &mut first)?;
        if read == 0 {
            // Substrate: ReadByte() returns -1, (TagType)(-1) != TAG_COMPOUND.
            return Ok(NbtTree {
                name: String::new(),
                root: None,
            });
        }
        if first[0] != TagType::Compound as u8 {
            return Ok(NbtTree {
                name: String::new(),
                root: None,
            });
        }
        let name = read_string(reader)?;
        let root = read_compound_payload(reader, 1)?;
        Ok(NbtTree {
            name,
            root: Some(root),
        })
    }

    /// `NbtTree.WriteTo(stream)`; writes nothing when there is no root.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        if let Some(root) = &self.root {
            writer.write_all(&[TagType::Compound as u8])?;
            write_string(writer, &self.name)?;
            write_compound_payload(writer, root, 1)?;
        }
        Ok(())
    }

    /// Serialize to a byte vector (memory stream equivalent).
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.write_to(&mut out)?;
        Ok(out)
    }
}

fn read_some<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

fn read_exact_bytes<R: Read>(reader: &mut R, len: usize) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    reader.take(len as u64).read_to_end(&mut buf)?;
    if buf.len() < len {
        // Substrate would silently use zero-filled bytes on a short read.
        // Treat truncation as an error like every other malformed input.
        return Err(NbtError::EndOfStream);
    }
    Ok(buf)
}

fn read_u8_raw<R: Read>(reader: &mut R) -> Result<u8> {
    let mut b = [0u8; 1];
    if read_some(reader, &mut b)? == 0 {
        return Err(NbtError::EndOfStream);
    }
    Ok(b[0])
}

fn read_i16<R: Read>(reader: &mut R) -> Result<i16> {
    let mut b = [0u8; 2];
    if read_some(reader, &mut b)? < 2 {
        return Err(NbtError::EndOfStream);
    }
    Ok(i16::from_be_bytes(b))
}

fn read_i32<R: Read>(reader: &mut R) -> Result<i32> {
    let mut b = [0u8; 4];
    if read_some(reader, &mut b)? < 4 {
        return Err(NbtError::EndOfStream);
    }
    Ok(i32::from_be_bytes(b))
}

fn read_i64<R: Read>(reader: &mut R) -> Result<i64> {
    let mut b = [0u8; 8];
    if read_some(reader, &mut b)? < 8 {
        return Err(NbtError::EndOfStream);
    }
    Ok(i64::from_be_bytes(b))
}

/// Reads a length-prefixed UTF-8 string.
pub fn read_string<R: Read>(reader: &mut R) -> Result<String> {
    let len = read_i16(reader)?;
    if len < 0 {
        return Err(NbtError::NegativeLength);
    }
    let bytes = read_exact_bytes(reader, len as usize)?;
    // .NET `Encoding.UTF8.GetString` replaces invalid sequences with U+FFFD.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Writes a length-prefixed UTF-8 string, wrapping the length to 16 bits like
/// `BitConverter.GetBytes((short)bytes.Length)`.
pub fn write_string<W: Write>(writer: &mut W, value: &str) -> Result<()> {
    let bytes = value.as_bytes();
    let len = bytes.len() as u16;
    writer.write_all(&len.to_be_bytes())?;
    writer.write_all(bytes)?;
    Ok(())
}

/// Reads a tag payload for a known type.  `TAG_END` returns `Tag::End` (the
/// reader never reaches this case because END is handled as a terminator).
pub fn read_tag_value<R: Read>(reader: &mut R, tag_type: TagType) -> Result<Tag> {
    read_value_at_depth(reader, tag_type, 0)
}

fn read_value_at_depth<R: Read>(reader: &mut R, tag_type: TagType, depth: usize) -> Result<Tag> {
    check_nesting(tag_type, depth)?;
    match tag_type {
        TagType::List => read_list(reader, depth + 1),
        TagType::Compound => Ok(Tag::Compound(read_compound_payload(reader, depth + 1)?)),
        TagType::End => Ok(Tag::End),
        TagType::Byte => Ok(Tag::Byte(read_u8_raw(reader)?)),
        TagType::Short => Ok(Tag::Short(read_i16(reader)?)),
        TagType::Int => Ok(Tag::Int(read_i32(reader)?)),
        TagType::Long => Ok(Tag::Long(read_i64(reader)?)),
        TagType::Float => Ok(Tag::Float(f32::from_be_bytes(read_array::<4, R>(reader)?))),
        TagType::Double => Ok(Tag::Double(f64::from_be_bytes(read_array::<8, R>(reader)?))),
        TagType::ByteArray => {
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let data = read_exact_bytes(reader, len as usize)?;
            Ok(Tag::ByteArray(data))
        }
        TagType::String => Ok(Tag::String(read_string(reader)?)),
        TagType::IntArray => {
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i32(reader)?);
            }
            Ok(Tag::IntArray(data))
        }
        TagType::LongArray => {
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i64(reader)?);
            }
            Ok(Tag::LongArray(data))
        }
        TagType::ShortArray => {
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i16(reader)?);
            }
            Ok(Tag::ShortArray(data))
        }
    }
}

fn read_array<const N: usize, R: Read>(reader: &mut R) -> Result<[u8; N]> {
    let mut b = [0u8; N];
    if read_some(reader, &mut b)? < N {
        return Err(NbtError::EndOfStream);
    }
    Ok(b)
}

fn read_list<R: Read>(reader: &mut R, depth: usize) -> Result<Tag> {
    let value_type_byte = read_u8_raw(reader)?;
    if TagType::is_out_of_range(value_type_byte) {
        return Err(NbtError::InvalidType(value_type_byte));
    }
    let value_type = TagType::from_byte(value_type_byte).expect("range checked");
    let len = read_i32(reader)?;
    if len < 0 {
        return Err(NbtError::NegativeLength);
    }

    // TAG_END is the on-disk representation of an empty list with no declared
    // element type. Preserve it so an unrelated edit round-trips byte-for-byte.
    if value_type == TagType::End {
        return Ok(Tag::List(TagList::new(TagType::End)));
    }

    let mut list = TagList::new(value_type);
    for _ in 0..len {
        let item = read_value_at_depth(reader, value_type, depth)?;
        // `Add` enforces the type; the reader produced a matching type.
        list.items_mut().push(item);
    }
    Ok(Tag::List(list))
}

fn read_compound_payload<R: Read>(reader: &mut R, depth: usize) -> Result<TagCompound> {
    let mut compound = TagCompound::new();
    loop {
        let type_byte = read_u8_raw(reader)?;
        if type_byte == TagType::End as u8 {
            return Ok(compound);
        }
        let Some(tag_type) = TagType::from_byte(type_byte) else {
            // Substrate throws when ReadValue sees an unknown type.
            return Err(NbtError::InvalidType(type_byte));
        };
        let name = read_string(reader)?;
        let value = read_value_at_depth(reader, tag_type, depth)?;
        // `parent[name] = value`: duplicates overwrite in place.
        compound.set(name, value);
    }
}

/// Writes a tag payload for its type.
pub fn write_tag_value<W: Write>(writer: &mut W, tag: &Tag) -> Result<()> {
    write_value_at_depth(writer, tag, 0)
}

fn check_nesting(tag_type: TagType, depth: usize) -> Result<()> {
    if depth >= MAX_CONTAINER_DEPTH && matches!(tag_type, TagType::List | TagType::Compound) {
        return Err(NbtError::NestingLimit(MAX_CONTAINER_DEPTH));
    }
    Ok(())
}

fn write_value_at_depth<W: Write>(writer: &mut W, tag: &Tag, depth: usize) -> Result<()> {
    check_nesting(tag.tag_type(), depth)?;
    match tag {
        Tag::End => {}
        Tag::Byte(v) => writer.write_all(&[*v])?,
        Tag::Short(v) => writer.write_all(&v.to_be_bytes())?,
        Tag::Int(v) => writer.write_all(&v.to_be_bytes())?,
        Tag::Long(v) => writer.write_all(&v.to_be_bytes())?,
        Tag::Float(v) => writer.write_all(&v.to_be_bytes())?,
        Tag::Double(v) => writer.write_all(&v.to_be_bytes())?,
        Tag::ByteArray(data) => {
            writer.write_all(&(data.len() as i32).to_be_bytes())?;
            writer.write_all(data)?;
        }
        Tag::String(s) => write_string(writer, s)?,
        Tag::List(list) => {
            if list.is_empty() {
                // An empty list keeps its declared value type in Substrate.
                writer.write_all(&[list.value_type() as u8])?;
                writer.write_all(&0i32.to_be_bytes())?;
            } else {
                writer.write_all(&[list.value_type() as u8])?;
                writer.write_all(&(list.len() as i32).to_be_bytes())?;
                for item in list.items() {
                    write_value_at_depth(writer, item, depth + 1)?;
                }
            }
        }
        Tag::Compound(compound) => write_compound_payload(writer, compound, depth + 1)?,
        Tag::IntArray(data) => {
            writer.write_all(&(data.len() as i32).to_be_bytes())?;
            for v in data {
                writer.write_all(&v.to_be_bytes())?;
            }
        }
        Tag::LongArray(data) => {
            writer.write_all(&(data.len() as i32).to_be_bytes())?;
            for v in data {
                writer.write_all(&v.to_be_bytes())?;
            }
        }
        Tag::ShortArray(data) => {
            writer.write_all(&(data.len() as i32).to_be_bytes())?;
            for v in data {
                writer.write_all(&v.to_be_bytes())?;
            }
        }
    }
    Ok(())
}

fn write_named_tag<W: Write>(writer: &mut W, name: &str, tag: &Tag, depth: usize) -> Result<()> {
    let tag_type = tag.tag_type();
    writer.write_all(&[tag_type as u8])?;
    if tag_type != TagType::End {
        write_string(writer, name)?;
        write_value_at_depth(writer, tag, depth)?;
    }
    Ok(())
}

fn write_compound_payload<W: Write>(
    writer: &mut W,
    compound: &TagCompound,
    depth: usize,
) -> Result<()> {
    for (name, value) in compound.iter() {
        write_named_tag(writer, name, value, depth)?;
    }
    writer.write_all(&[TagType::End as u8])?;
    Ok(())
}

/// Convenience for building a root compound from a list of entries while
/// keeping map order explicit.
pub fn compound_from_entries<I, S>(entries: I) -> TagCompound
where
    I: IntoIterator<Item = (S, Tag)>,
    S: Into<String>,
{
    let mut compound = TagCompound::new();
    for (name, value) in entries {
        compound.add(name, value);
    }
    compound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tree() -> NbtTree {
        let mut root = TagCompound::new();
        root.add("name", Tag::String("hello".into()));
        let mut list = TagList::new(TagType::Int);
        list.add(Tag::Int(1));
        list.add(Tag::Int(2));
        root.add("numbers", Tag::List(list));
        let mut nested = TagCompound::new();
        nested.add("x", Tag::Byte(255));
        root.add("nested", Tag::Compound(nested));
        NbtTree::with_root("Level", root)
    }

    #[test]
    fn round_trip() {
        let tree = sample_tree();
        let bytes = tree.to_bytes().unwrap();
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        assert_eq!(parsed, tree);
    }

    #[test]
    fn round_trip_binary_is_stable() {
        let tree = sample_tree();
        let bytes = tree.to_bytes().unwrap();
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn nesting_limit_counts_lists_and_compounds_together() {
        // Each pair is a named list containing one compound. The innermost
        // compound holds a named empty list, so even an empty container counts.
        let mut payload = vec![9, 0, 0, 1, 0, 0, 0, 0, 0];
        for _ in 0..(MAX_CONTAINER_DEPTH - 2) / 2 {
            let mut pair = vec![9, 0, 0, 10, 0, 0, 0, 1];
            pair.append(&mut payload);
            pair.push(0);
            payload = pair;
        }
        let mut bytes = vec![10, 0, 0];
        bytes.extend_from_slice(&payload);
        let tree = NbtTree::read_from(&mut bytes.as_slice()).unwrap();
        assert_eq!(tree.to_bytes().unwrap(), bytes);

        let mut deeper = vec![10, 0, 0];
        deeper.extend_from_slice(&bytes);
        deeper.push(0);
        assert!(matches!(
            NbtTree::read_from(&mut deeper.as_slice()),
            Err(NbtError::NestingLimit(MAX_CONTAINER_DEPTH))
        ));
        assert!(matches!(
            read_tag_value(&mut &deeper[3..], TagType::Compound),
            Err(NbtError::NestingLimit(MAX_CONTAINER_DEPTH))
        ));

        let mut root = TagCompound::new();
        root.add("", Tag::Compound(tree.root.unwrap()));
        assert!(matches!(
            NbtTree::with_root("", root).to_bytes(),
            Err(NbtError::NestingLimit(MAX_CONTAINER_DEPTH))
        ));
    }

    #[test]
    fn truncated_arrays_fail_without_allocating_the_declared_length() {
        for ty in [
            TagType::ByteArray,
            TagType::ShortArray,
            TagType::IntArray,
            TagType::LongArray,
        ] {
            let length = i32::MAX.to_be_bytes();
            assert!(matches!(
                read_tag_value(&mut length.as_slice(), ty),
                Err(NbtError::EndOfStream)
            ));
        }
    }

    #[test]
    fn empty_stream_has_no_root() {
        let parsed = NbtTree::read_from(&mut &[][..]).unwrap();
        assert!(!parsed.has_root());
    }

    #[test]
    fn non_compound_root_has_no_root() {
        // TAG_INT with payload; Substrate stops at the first byte.
        let parsed = NbtTree::read_from(&mut &[3u8, 0, 0, 0, 42][..]).unwrap();
        assert!(!parsed.has_root());
    }

    #[test]
    fn end_list_preserves_its_declared_type_on_round_trip() {
        // root name "", then a compound containing: TAG_LIST "x" of TAG_END,
        // length 0, then TAG_END terminator.
        let mut bytes: Vec<u8> = vec![10, 0, 0];
        bytes.extend_from_slice(&[9]); // TAG_LIST
        bytes.extend_from_slice(&[0, 1, b'x']);
        bytes.push(0); // TAG_END element type
        bytes.extend_from_slice(&0i32.to_be_bytes());
        bytes.push(0); // compound terminator
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        let tag = parsed.root.as_ref().unwrap().get("x").unwrap();
        let Tag::List(list) = tag else {
            panic!("not a list")
        };
        assert_eq!(list.value_type(), TagType::End);
        assert!(list.is_empty());
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn negative_string_length_is_error() {
        let mut bytes: Vec<u8> = vec![10];
        bytes.extend_from_slice(&[0xFF, 0xFE]); // -2
        let err = NbtTree::read_from(&mut &bytes[..]).unwrap_err();
        assert!(matches!(err, NbtError::NegativeLength));
    }

    #[test]
    fn duplicate_keys_overwrite_in_place() {
        let mut bytes: Vec<u8> = vec![10, 0, 0];
        for value in [1u8, 2u8] {
            bytes.push(1); // TAG_BYTE
            bytes.extend_from_slice(&[0, 1, b'k']);
            bytes.push(value);
        }
        bytes.push(0);
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        let root = parsed.root.unwrap();
        assert_eq!(root.len(), 1);
        assert_eq!(root.get("k"), Some(&Tag::Byte(2)));
    }

    #[test]
    fn string_length_wraps_to_short_on_write() {
        // A string of 40000 ASCII chars writes a wrapped (negative) length.
        let mut root = TagCompound::new();
        root.add("s", Tag::String("a".repeat(40000)));
        let tree = NbtTree::with_root("", root);
        let bytes = tree.to_bytes().unwrap();
        // Root: 10 00 00, then TAG_STRING 00 01 's', then length bytes.
        let len_offset = 3 + 1 + 2 + 1;
        assert_eq!(
            &bytes[len_offset..len_offset + 2],
            &(40000u16).to_be_bytes()
        );
        // Re-reading fails because the length is negative.
        assert!(NbtTree::read_from(&mut &bytes[..]).is_err());
    }

    #[test]
    fn compound_write_order_follows_map_slots() {
        let mut root = TagCompound::new();
        root.add("b", Tag::Int(1));
        root.add("a", Tag::Int(2));
        let tree = NbtTree::with_root("", root);
        let bytes = tree.to_bytes().unwrap();
        // Named int tags appear as: TAG_INT(3), name length 00 01, name, payload.
        let pos_b = bytes.windows(3).position(|w| w == [0, 1, b'b']).unwrap();
        let pos_a = bytes.windows(3).position(|w| w == [0, 1, b'a']).unwrap();
        assert!(pos_b < pos_a);
    }
}
