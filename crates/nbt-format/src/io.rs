//! NBT stream reading and writing (`Substrate.Nbt.NbtTree`).
//!
//! Quirks preserved from the original reader:
//!
//! * The root tag must be `TAG_COMPOUND`; any other leading type byte yields a
//!   tree with no root instead of an error.
//! * Strings are UTF-8 with an **unsigned 16-bit** byte length. Invalid UTF-8 is
//!   decoded with replacement characters, like `Encoding.UTF8`.
//! * A list whose element type is `TAG_END` is read as an *empty byte list*
//!   even when its length field is non-zero (no payload is consumed).
//! * Legacy `TAG_SHORT_ARRAY` (13) values are accepted on read but written as a
//!   standard `TAG_LIST` of `TAG_SHORT` values.
//! * Compound entries are written in map enumeration order, terminated by a
//!   lone `TAG_END` byte.

use crate::compound::TagCompound;
use crate::error::{NbtError, Result};
use crate::tag::{Tag, TagList, TagType};
use std::io::{Read, Write};

/// Counts open lists and compounds, including the root. Parsed trees are also
/// traversed recursively by the editor, serializer and drop implementations.
const MAX_CONTAINER_DEPTH: usize = 128;

/// Byte order used by a standalone NBT payload.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ByteOrder {
    #[default]
    Big,
    Little,
}

impl ByteOrder {
    fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Big => u16::from_be_bytes(bytes),
            Self::Little => u16::from_le_bytes(bytes),
        }
    }

    fn i16(self, bytes: [u8; 2]) -> i16 {
        match self {
            Self::Big => i16::from_be_bytes(bytes),
            Self::Little => i16::from_le_bytes(bytes),
        }
    }

    fn i32(self, bytes: [u8; 4]) -> i32 {
        match self {
            Self::Big => i32::from_be_bytes(bytes),
            Self::Little => i32::from_le_bytes(bytes),
        }
    }

    fn i64(self, bytes: [u8; 8]) -> i64 {
        match self {
            Self::Big => i64::from_be_bytes(bytes),
            Self::Little => i64::from_le_bytes(bytes),
        }
    }

    fn f32(self, bytes: [u8; 4]) -> f32 {
        match self {
            Self::Big => f32::from_be_bytes(bytes),
            Self::Little => f32::from_le_bytes(bytes),
        }
    }

    fn f64(self, bytes: [u8; 8]) -> f64 {
        match self {
            Self::Big => f64::from_be_bytes(bytes),
            Self::Little => f64::from_le_bytes(bytes),
        }
    }

    fn bytes_f32(self, value: f32) -> [u8; 4] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    fn bytes_f64(self, value: f64) -> [u8; 8] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    fn bytes_u16(self, value: u16) -> [u8; 2] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    fn bytes_i16(self, value: i16) -> [u8; 2] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    fn bytes_i32(self, value: i32) -> [u8; 4] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    fn bytes_i64(self, value: i64) -> [u8; 8] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }
}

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
        Self::read_from_with_order(reader, ByteOrder::Big)
    }

    /// Reads a standalone NBT payload using an explicitly selected byte order.
    /// Bedrock `level.dat` headers and LevelDB containers are not handled here.
    pub fn read_from_with_order<R: Read>(reader: &mut R, order: ByteOrder) -> Result<NbtTree> {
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
        let name = read_string_with_order(reader, order)?;
        let root = read_compound_payload(reader, 1, order)?;
        Ok(NbtTree {
            name,
            root: Some(root),
        })
    }

    /// `NbtTree.WriteTo(stream)`; writes nothing when there is no root.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        self.write_to_with_order(writer, ByteOrder::Big)
    }

    /// Writes a standalone NBT payload using an explicitly selected byte order.
    pub fn write_to_with_order<W: Write>(&self, writer: &mut W, order: ByteOrder) -> Result<()> {
        if let Some(root) = &self.root {
            writer.write_all(&[TagType::Compound as u8])?;
            write_string_with_order(writer, &self.name, order)?;
            write_compound_payload(writer, root, 1, order)?;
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

fn read_i16<R: Read>(reader: &mut R, order: ByteOrder) -> Result<i16> {
    let mut b = [0u8; 2];
    if read_some(reader, &mut b)? < 2 {
        return Err(NbtError::EndOfStream);
    }
    Ok(order.i16(b))
}

fn read_i32<R: Read>(reader: &mut R, order: ByteOrder) -> Result<i32> {
    let mut b = [0u8; 4];
    if read_some(reader, &mut b)? < 4 {
        return Err(NbtError::EndOfStream);
    }
    Ok(order.i32(b))
}

fn read_i64<R: Read>(reader: &mut R, order: ByteOrder) -> Result<i64> {
    let mut b = [0u8; 8];
    if read_some(reader, &mut b)? < 8 {
        return Err(NbtError::EndOfStream);
    }
    Ok(order.i64(b))
}

/// Reads a length-prefixed UTF-8 string.
pub fn read_string<R: Read>(reader: &mut R) -> Result<String> {
    read_string_with_order(reader, ByteOrder::Big)
}

fn read_string_with_order<R: Read>(reader: &mut R, order: ByteOrder) -> Result<String> {
    let mut length_bytes = [0u8; 2];
    if read_some(reader, &mut length_bytes)? < 2 {
        return Err(NbtError::EndOfStream);
    }
    let bytes = read_exact_bytes(reader, order.u16(length_bytes) as usize)?;
    // .NET `Encoding.UTF8.GetString` replaces invalid sequences with U+FFFD.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Writes a length-prefixed UTF-8 string using the NBT unsigned 16-bit byte
/// length. Strings longer than 65535 UTF-8 bytes cannot be represented.
pub fn write_string<W: Write>(writer: &mut W, value: &str) -> Result<()> {
    write_string_with_order(writer, value, ByteOrder::Big)
}

fn write_string_with_order<W: Write>(writer: &mut W, value: &str, order: ByteOrder) -> Result<()> {
    let bytes = value.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "NBT string exceeds 65535 UTF-8 bytes",
        )
    })?;
    writer.write_all(&order.bytes_u16(len))?;
    writer.write_all(bytes)?;
    Ok(())
}

/// Reads a tag payload for a known type.  `TAG_END` returns `Tag::End` (the
/// reader never reaches this case because END is handled as a terminator).
pub fn read_tag_value<R: Read>(reader: &mut R, tag_type: TagType) -> Result<Tag> {
    read_value_at_depth(reader, tag_type, 0, ByteOrder::Big)
}

fn read_value_at_depth<R: Read>(
    reader: &mut R,
    tag_type: TagType,
    depth: usize,
    order: ByteOrder,
) -> Result<Tag> {
    check_nesting(tag_type, depth)?;
    match tag_type {
        TagType::List => read_list(reader, depth + 1, order),
        TagType::Compound => Ok(Tag::Compound(read_compound_payload(
            reader,
            depth + 1,
            order,
        )?)),
        TagType::End => Ok(Tag::End),
        TagType::Byte => Ok(Tag::Byte(read_u8_raw(reader)?)),
        TagType::Short => Ok(Tag::Short(read_i16(reader, order)?)),
        TagType::Int => Ok(Tag::Int(read_i32(reader, order)?)),
        TagType::Long => Ok(Tag::Long(read_i64(reader, order)?)),
        TagType::Float => Ok(Tag::Float(order.f32(read_array::<4, R>(reader)?))),
        TagType::Double => Ok(Tag::Double(order.f64(read_array::<8, R>(reader)?))),
        TagType::ByteArray => {
            let len = read_i32(reader, order)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let data = read_exact_bytes(reader, len as usize)?;
            Ok(Tag::ByteArray(data))
        }
        TagType::String => Ok(Tag::String(read_string_with_order(reader, order)?)),
        TagType::IntArray => {
            let len = read_i32(reader, order)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i32(reader, order)?);
            }
            Ok(Tag::IntArray(data))
        }
        TagType::LongArray => {
            let len = read_i32(reader, order)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i64(reader, order)?);
            }
            Ok(Tag::LongArray(data))
        }
        TagType::ShortArray => {
            let len = read_i32(reader, order)?;
            if len < 0 {
                return Err(NbtError::NegativeLength);
            }
            let mut data = Vec::new();
            for _ in 0..len {
                data.push(read_i16(reader, order)?);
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

fn read_list<R: Read>(reader: &mut R, depth: usize, order: ByteOrder) -> Result<Tag> {
    let value_type_byte = read_u8_raw(reader)?;
    if TagType::is_out_of_range(value_type_byte) {
        return Err(NbtError::InvalidType(value_type_byte));
    }
    let value_type = TagType::from_byte(value_type_byte).expect("range checked");
    let len = read_i32(reader, order)?;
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
        let item = read_value_at_depth(reader, value_type, depth, order)?;
        // `Add` enforces the type; the reader produced a matching type.
        list.items_mut().push(item);
    }
    Ok(Tag::List(list))
}

fn read_compound_payload<R: Read>(
    reader: &mut R,
    depth: usize,
    order: ByteOrder,
) -> Result<TagCompound> {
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
        let name = read_string_with_order(reader, order)?;
        let value = read_value_at_depth(reader, tag_type, depth, order)?;
        // `parent[name] = value`: duplicates overwrite in place.
        compound.set(name, value);
    }
}

/// Writes a tag payload for its type. Legacy `TAG_SHORT_ARRAY` values use the
/// standard `TAG_LIST`/`TAG_SHORT` wire representation.
pub fn write_tag_value<W: Write>(writer: &mut W, tag: &Tag) -> Result<()> {
    write_value_at_depth(writer, tag, 0, ByteOrder::Big)
}

fn check_nesting(tag_type: TagType, depth: usize) -> Result<()> {
    if depth >= MAX_CONTAINER_DEPTH && matches!(tag_type, TagType::List | TagType::Compound) {
        return Err(NbtError::NestingLimit(MAX_CONTAINER_DEPTH));
    }
    Ok(())
}

fn wire_tag_type(tag: &Tag) -> TagType {
    match tag {
        Tag::ShortArray(_) => TagType::List,
        _ => tag.tag_type(),
    }
}

fn write_value_at_depth<W: Write>(
    writer: &mut W,
    tag: &Tag,
    depth: usize,
    order: ByteOrder,
) -> Result<()> {
    check_nesting(wire_tag_type(tag), depth)?;
    match tag {
        Tag::End => {}
        Tag::Byte(v) => writer.write_all(&[*v])?,
        Tag::Short(v) => writer.write_all(&order.bytes_i16(*v))?,
        Tag::Int(v) => writer.write_all(&order.bytes_i32(*v))?,
        Tag::Long(v) => writer.write_all(&order.bytes_i64(*v))?,
        Tag::Float(v) => writer.write_all(&order.bytes_f32(*v))?,
        Tag::Double(v) => writer.write_all(&order.bytes_f64(*v))?,
        Tag::ByteArray(data) => {
            writer.write_all(&order.bytes_i32(data.len() as i32))?;
            writer.write_all(data)?;
        }
        Tag::String(s) => write_string_with_order(writer, s, order)?,
        Tag::List(list) => {
            let value_type = if list.value_type() == TagType::ShortArray {
                TagType::List
            } else {
                list.value_type()
            };
            writer.write_all(&[value_type as u8])?;
            writer.write_all(&order.bytes_i32(list.len() as i32))?;
            for item in list.items() {
                write_value_at_depth(writer, item, depth + 1, order)?;
            }
        }
        Tag::Compound(compound) => write_compound_payload(writer, compound, depth + 1, order)?,
        Tag::IntArray(data) => {
            writer.write_all(&order.bytes_i32(data.len() as i32))?;
            for v in data {
                writer.write_all(&order.bytes_i32(*v))?;
            }
        }
        Tag::LongArray(data) => {
            writer.write_all(&order.bytes_i32(data.len() as i32))?;
            for v in data {
                writer.write_all(&order.bytes_i64(*v))?;
            }
        }
        Tag::ShortArray(data) => {
            writer.write_all(&[TagType::Short as u8])?;
            writer.write_all(&order.bytes_i32(data.len() as i32))?;
            for v in data {
                writer.write_all(&order.bytes_i16(*v))?;
            }
        }
    }
    Ok(())
}

fn write_named_tag<W: Write>(
    writer: &mut W,
    name: &str,
    tag: &Tag,
    depth: usize,
    order: ByteOrder,
) -> Result<()> {
    let tag_type = wire_tag_type(tag);
    writer.write_all(&[tag_type as u8])?;
    if tag_type != TagType::End {
        write_string_with_order(writer, name, order)?;
        write_value_at_depth(writer, tag, depth, order)?;
    }
    Ok(())
}

fn write_compound_payload<W: Write>(
    writer: &mut W,
    compound: &TagCompound,
    depth: usize,
    order: ByteOrder,
) -> Result<()> {
    for (name, value) in compound.iter() {
        write_named_tag(writer, name, value, depth, order)?;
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
    fn unsigned_string_length_reads_full_16_bit_range() {
        for len in [32_768u16, 65_535] {
            let mut bytes = len.to_be_bytes().to_vec();
            bytes.resize(2 + len as usize, b'a');
            assert_eq!(
                read_string(&mut bytes.as_slice()).unwrap(),
                "a".repeat(len as usize)
            );
        }
    }

    #[test]
    fn truncated_unsigned_string_length_is_end_of_stream() {
        let err = read_string(&mut &0xFFFFu16.to_be_bytes()[..]).unwrap_err();
        assert!(matches!(err, NbtError::EndOfStream));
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
    fn string_lengths_round_trip_up_to_u16_max() {
        for len in [32_768usize, 65_535] {
            let mut root = TagCompound::new();
            root.add("s", Tag::String("a".repeat(len)));
            let tree = NbtTree::with_root("", root);
            let bytes = tree.to_bytes().unwrap();
            // Root: 10 00 00, then TAG_STRING 00 01 's', then length bytes.
            let len_offset = 3 + 1 + 2 + 1;
            assert_eq!(
                &bytes[len_offset..len_offset + 2],
                &(len as u16).to_be_bytes()
            );
            assert_eq!(NbtTree::read_from(&mut &bytes[..]).unwrap(), tree);
        }
    }

    #[test]
    fn little_endian_string_lengths_round_trip_up_to_u16_max() {
        let value = "a".repeat(65_535);
        let mut root = TagCompound::new();
        root.add("s", Tag::String(value.clone()));
        let tree = NbtTree::with_root("", root);
        let mut bytes = Vec::new();
        tree.write_to_with_order(&mut bytes, ByteOrder::Little)
            .unwrap();
        let len_offset = 3 + 1 + 2 + 1;
        assert_eq!(&bytes[len_offset..len_offset + 2], &65_535u16.to_le_bytes());
        let parsed =
            NbtTree::read_from_with_order(&mut bytes.as_slice(), ByteOrder::Little).unwrap();
        assert_eq!(
            parsed.root.as_ref().unwrap().get("s"),
            Some(&Tag::String(value))
        );
    }

    #[test]
    fn strings_over_u16_max_are_rejected_before_writing() {
        let mut bytes = Vec::new();
        let err = write_string(&mut bytes, &"a".repeat(65_536)).unwrap_err();
        assert!(matches!(
            err,
            NbtError::Io(ref error) if error.kind() == std::io::ErrorKind::InvalidInput
        ));
        assert!(bytes.is_empty());
    }

    #[test]
    fn short_array_writes_as_standard_short_list() {
        let mut root = TagCompound::new();
        root.add("s", Tag::ShortArray(vec![1, 2]));
        let tree = NbtTree::with_root("", root);
        let bytes = tree.to_bytes().unwrap();
        assert_eq!(
            bytes,
            vec![
                10, 0, 0, // root compound with an empty name
                9, 0, 1, b's', // TAG_LIST "s"
                2, 0, 0, 0, 2, // TAG_SHORT elements, length 2
                0, 1, 0, 2, // shorts 1 and 2
                0, // compound terminator
            ]
        );
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        let expected = Tag::List(TagList::with_items(
            TagType::Short,
            vec![Tag::Short(1), Tag::Short(2)],
        ));
        assert_eq!(parsed.root.as_ref().unwrap().get("s"), Some(&expected));
    }

    #[test]
    fn legacy_short_array_is_upgraded_on_write() {
        let bytes = vec![
            10, 0, 0, // root compound with an empty name
            13, 0, 1, b's', // legacy TAG_SHORT_ARRAY "s"
            0, 0, 0, 2, // length 2
            0, 1, 0, 2, // shorts 1 and 2
            0, // compound terminator
        ];
        let parsed = NbtTree::read_from(&mut &bytes[..]).unwrap();
        assert_eq!(
            parsed.root.as_ref().unwrap().get("s"),
            Some(&Tag::ShortArray(vec![1, 2]))
        );
        let rewritten = parsed.to_bytes().unwrap();
        assert!(!rewritten.contains(&13));
        let reparsed = NbtTree::read_from(&mut &rewritten[..]).unwrap();
        assert_eq!(
            reparsed.root.as_ref().unwrap().get("s"),
            Some(&Tag::List(TagList::with_items(
                TagType::Short,
                vec![Tag::Short(1), Tag::Short(2)],
            )))
        );
    }

    #[test]
    fn explicit_little_endian_round_trip_preserves_values() {
        let mut root = TagCompound::new();
        root.add("short", Tag::Short(-2));
        root.add("int", Tag::Int(0x12345678));
        root.add("long", Tag::Long(0x0102030405060708));
        root.add("float", Tag::Float(1.5));
        root.add("double", Tag::Double(-2.5));
        root.add("text", Tag::String("基岩".into()));
        root.add("ints", Tag::IntArray(vec![1, -2]));
        root.add("longs", Tag::LongArray(vec![3, -4]));
        let tree = NbtTree::with_root("root", root);
        let mut bytes = Vec::new();
        tree.write_to_with_order(&mut bytes, ByteOrder::Little)
            .unwrap();
        let parsed =
            NbtTree::read_from_with_order(&mut bytes.as_slice(), ByteOrder::Little).unwrap();
        assert_eq!(parsed, tree);
        assert_ne!(bytes, tree.to_bytes().unwrap());
    }

    #[test]
    fn little_endian_strings_and_floats_match_known_bytes() {
        let bytes = [
            10, 1, 0, b'r', // compound root named "r"
            5, 1, 0, b'f', 0, 0, 0xC0, 0x3F, // float 1.5
            6, 1, 0, b'd', 0, 0, 0, 0, 0, 0, 0xF8, 0xBF, // double -1.5
            0,
        ];
        let tree = NbtTree::read_from_with_order(&mut bytes.as_slice(), ByteOrder::Little).unwrap();
        let root = tree.root.as_ref().unwrap();
        assert_eq!(root.get("f"), Some(&Tag::Float(1.5)));
        assert_eq!(root.get("d"), Some(&Tag::Double(-1.5)));
        let mut rewritten = Vec::new();
        tree.write_to_with_order(&mut rewritten, ByteOrder::Little)
            .unwrap();
        assert_eq!(rewritten, bytes);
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
