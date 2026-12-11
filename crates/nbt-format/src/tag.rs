//! NBT tag values.
//!
//! Ported from `Substrate.Nbt` (`TagNode*`).  Notable Substrate quirks that are
//! preserved deliberately:
//!
//! * `TagNodeByte` stores an *unsigned* `byte`.  It is displayed as signed by
//!   `TagByteDataNode`, but numeric search comparisons use the unsigned value
//!   (`TagNodeByte.ToTagLong()` widens the unsigned byte).
//! * `TagNodeByteArray.ToString()` and friends call `Array.ToString()`, which
//!   yields the CLR type name, not the contents.  Those strings are reproduced
//!   even though NBTExplorer overrides the display for those nodes.
//! * `TagNodeList.ChangeValueType` clears the list when the type changes.

use crate::compound::TagCompound;

/// `Substrate.Nbt.TagType`
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TagType {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
    LongArray = 12,
    /// Legacy non-standard type retained for read compatibility. The writer
    /// emits a standard `TAG_LIST` whose element type is `TAG_SHORT`.
    ShortArray = 13,
}

/// Highest valid `TagType` discriminant (Substrate uses
/// `Enum.GetValues(typeof(TagType)).GetUpperBound(0)` when validating lists).
pub const MAX_TAG_TYPE: u8 = TagType::ShortArray as u8;

impl TagType {
    /// Mirrors the unchecked `(TagType)byte` casts in Substrate, but only for
    /// known values.
    pub fn from_byte(b: u8) -> Option<TagType> {
        Some(match b {
            0 => TagType::End,
            1 => TagType::Byte,
            2 => TagType::Short,
            3 => TagType::Int,
            4 => TagType::Long,
            5 => TagType::Float,
            6 => TagType::Double,
            7 => TagType::ByteArray,
            8 => TagType::String,
            9 => TagType::List,
            10 => TagType::Compound,
            11 => TagType::IntArray,
            12 => TagType::LongArray,
            13 => TagType::ShortArray,
            _ => return None,
        })
    }

    /// True when `b` is greater than the highest valid type, matching
    /// `TagType > ...GetUpperBound(0)` checks.
    pub fn is_out_of_range(b: u8) -> bool {
        b > MAX_TAG_TYPE
    }

    pub fn num(self) -> u8 {
        self as u8
    }

    /// The enum member name, as used by `Enum.GetName`/`ToString`.
    pub fn name(self) -> &'static str {
        match self {
            TagType::End => "TAG_END",
            TagType::Byte => "TAG_BYTE",
            TagType::Short => "TAG_SHORT",
            TagType::Int => "TAG_INT",
            TagType::Long => "TAG_LONG",
            TagType::Float => "TAG_FLOAT",
            TagType::Double => "TAG_DOUBLE",
            TagType::ByteArray => "TAG_BYTE_ARRAY",
            TagType::String => "TAG_STRING",
            TagType::List => "TAG_LIST",
            TagType::Compound => "TAG_COMPOUND",
            TagType::IntArray => "TAG_INT_ARRAY",
            TagType::LongArray => "TAG_LONG_ARRAY",
            TagType::ShortArray => "TAG_SHORT_ARRAY",
        }
    }

    /// Human readable label used by NBTExplorer's "Add Tag" UI.
    ///
    /// The original UI builds its add-tag buttons from hard-coded menu items;
    /// this is the descriptive form of the same list.
    pub fn display_name(self) -> &'static str {
        match self {
            TagType::End => "Tag End",
            TagType::Byte => "Tag Byte",
            TagType::Short => "Tag Short",
            TagType::Int => "Tag Int",
            TagType::Long => "Tag Long",
            TagType::Float => "Tag Float",
            TagType::Double => "Tag Double",
            TagType::ByteArray => "Tag Byte Array",
            TagType::String => "Tag String",
            TagType::List => "Tag List",
            TagType::Compound => "Tag Compound",
            TagType::IntArray => "Tag Int Array",
            TagType::LongArray => "Tag Long Array",
            TagType::ShortArray => "Tag Short Array",
        }
    }

    /// Every creatable type in menu order (TAG_END is not creatable).
    pub fn creatable() -> &'static [TagType] {
        &[
            TagType::Byte,
            TagType::Short,
            TagType::Int,
            TagType::Long,
            TagType::Float,
            TagType::Double,
            TagType::ByteArray,
            TagType::String,
            TagType::List,
            TagType::Compound,
            TagType::IntArray,
            TagType::LongArray,
        ]
    }
}

/// An NBT tag node.  `End` stands in for `TagNodeNull`; it is never produced by
/// the reader as a payload (the reader treats it as a terminator).
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    End,
    Byte(u8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(TagList),
    Compound(TagCompound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    ShortArray(Vec<i16>),
}

impl Tag {
    pub fn tag_type(&self) -> TagType {
        match self {
            Tag::End => TagType::End,
            Tag::Byte(_) => TagType::Byte,
            Tag::Short(_) => TagType::Short,
            Tag::Int(_) => TagType::Int,
            Tag::Long(_) => TagType::Long,
            Tag::Float(_) => TagType::Float,
            Tag::Double(_) => TagType::Double,
            Tag::ByteArray(_) => TagType::ByteArray,
            Tag::String(_) => TagType::String,
            Tag::List(_) => TagType::List,
            Tag::Compound(_) => TagType::Compound,
            Tag::IntArray(_) => TagType::IntArray,
            Tag::LongArray(_) => TagType::LongArray,
            Tag::ShortArray(_) => TagType::ShortArray,
        }
    }

    /// `TagNode.ToTagLong()` where Substrate implements it.
    ///
    /// * `TagNodeByte` widens the unsigned byte (0..=255).
    /// * `TagNodeShort`/`TagNodeInt`/`TagNodeLong` widen signed values.
    /// * Everything else throws `InvalidCastException` in Substrate → `None`.
    pub fn to_tag_long(&self) -> Option<i64> {
        match self {
            Tag::Byte(b) => Some(*b as i64),
            Tag::Short(s) => Some(*s as i64),
            Tag::Int(i) => Some(*i as i64),
            Tag::Long(l) => Some(*l),
            _ => None,
        }
    }

    /// `TagNode.ToTagDouble()` where Substrate implements it.
    pub fn to_tag_double(&self) -> Option<f64> {
        match self {
            Tag::Short(s) => Some(*s as f64),
            Tag::Float(f) => Some(*f as f64),
            Tag::Double(d) => Some(*d),
            _ => None,
        }
    }

    /// `TagNode.ToTagString()` is only valid on string nodes.
    pub fn to_tag_string(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }

    /// `TagNode.ToString()`.
    ///
    /// For containers/arrays this returns the CLR `ToString()` of the backing
    /// collection, exactly as Substrate does.  (`TagDataNode` overrides display
    /// for those nodes, so these strings are mostly of interest to API users.)
    pub fn to_display_string(&self) -> String {
        match self {
            Tag::End => String::new(),
            // Substrate stores bytes unsigned; ToString prints the byte value.
            Tag::Byte(b) => b.to_string(),
            Tag::Short(s) => s.to_string(),
            Tag::Int(i) => i.to_string(),
            Tag::Long(l) => l.to_string(),
            Tag::Float(f) => crate::numfmt::format_g_f32(*f),
            Tag::Double(d) => crate::numfmt::format_g_f64(*d),
            Tag::String(s) => s.clone(),
            Tag::ByteArray(_) => "System.Byte[]".to_string(),
            Tag::IntArray(_) => "System.Int32[]".to_string(),
            Tag::ShortArray(_) => "System.Int16[]".to_string(),
            Tag::LongArray(_) => "System.Int64[]".to_string(),
            Tag::Compound(_) => {
                "System.Collections.Generic.Dictionary`2[System.String,Substrate.Nbt.TagNode]"
                    .to_string()
            }
            Tag::List(_) => "System.Collections.Generic.List`1[Substrate.Nbt.TagNode]".to_string(),
        }
    }
}

/// `Substrate.Nbt.TagNodeList`
#[derive(Clone, Debug, PartialEq)]
pub struct TagList {
    value_type: TagType,
    items: Vec<Tag>,
}

impl TagList {
    pub fn new(value_type: TagType) -> TagList {
        TagList {
            value_type,
            items: Vec::new(),
        }
    }

    /// The type used by `TagDataNode.DefaultTag(TAG_LIST)`: an empty byte list.
    pub fn default_list() -> TagList {
        TagList::new(TagType::Byte)
    }

    pub fn with_items(value_type: TagType, items: Vec<Tag>) -> TagList {
        TagList { value_type, items }
    }

    pub fn value_type(&self) -> TagType {
        self.value_type
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Alias for `len()` mirroring `TagNodeList.Count`.
    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn items(&self) -> &[Tag] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut Vec<Tag> {
        &mut self.items
    }

    pub fn get(&self, index: usize) -> Option<&Tag> {
        self.items.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Tag> {
        self.items.get_mut(index)
    }

    /// `TagNodeList.Add`: rejects items whose type differs from the list type.
    pub fn add(&mut self, tag: Tag) -> bool {
        if tag.tag_type() != self.value_type {
            return false;
        }
        self.items.push(tag);
        true
    }

    /// `TagNodeList.Insert`.
    pub fn insert(&mut self, index: usize, tag: Tag) -> bool {
        if tag.tag_type() != self.value_type || index > self.items.len() {
            return false;
        }
        self.items.insert(index, tag);
        true
    }

    /// `TagNodeList.RemoveAt`.
    pub fn remove_at(&mut self, index: usize) -> Option<Tag> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    /// `TagNodeList.Remove(item)` using value equality.
    ///
    /// The application identifies list entries by reference; the shared-tag
    /// model in `nbt-model` provides pointer-identity removal for that use.
    pub fn remove(&mut self, tag: &Tag) -> bool {
        if let Some(pos) = self.items.iter().position(|t| t == tag) {
            self.items.remove(pos);
            true
        } else {
            false
        }
    }

    /// `TagNodeList.IndexOf(item)` using value equality.
    pub fn index_of(&self, tag: &Tag) -> Option<usize> {
        self.items.iter().position(|t| t == tag)
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// `TagNodeList.ChangeValueType`: clears the list when the type changes.
    pub fn change_value_type(&mut self, value_type: TagType) {
        if value_type == self.value_type {
            return;
        }
        self.items.clear();
        self.value_type = value_type;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::TagCompound;

    #[test]
    fn list_type_enforced() {
        let mut list = TagList::new(TagType::Int);
        assert!(!list.add(Tag::Byte(1)));
        assert!(list.add(Tag::Int(1)));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn change_value_type_clears() {
        let mut list = TagList::new(TagType::Int);
        list.add(Tag::Int(7));
        list.change_value_type(TagType::String);
        assert_eq!(list.len(), 0);
        assert_eq!(list.value_type(), TagType::String);
        // same type keeps contents
        let mut list2 = TagList::new(TagType::Int);
        list2.add(Tag::Int(7));
        list2.change_value_type(TagType::Int);
        assert_eq!(list2.len(), 1);
    }

    #[test]
    fn byte_conversion_is_unsigned() {
        assert_eq!(Tag::Byte(255).to_tag_long(), Some(255));
        assert_eq!(Tag::Byte(255).to_display_string(), "255");
    }

    #[test]
    fn compound_display_is_clr_typename() {
        let t = Tag::Compound(TagCompound::new());
        assert_eq!(
            t.to_display_string(),
            "System.Collections.Generic.Dictionary`2[System.String,Substrate.Nbt.TagNode]"
        );
    }
}
