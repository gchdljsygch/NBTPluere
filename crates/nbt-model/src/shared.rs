//! Shared-mutable NBT values used by the model layer.
//!
//! NBTExplorer's model keeps direct references to the tag objects inside their
//! parent containers, so renaming/deleting/moving a tag is visible to both the
//! node and the compound it lives in.  Rust cannot alias owned tags that way,
//! so the model represents every tag as `Arc<SharedCell<TagValue>>`: a compound or
//! list owns the same `Arc` that its child node holds.
//!
//! The compound keeps .NET `Dictionary` enumeration order (see
//! `nbt_format::compound`), which keeps save output byte-identical.

use crate::natural::natural_compare;
use nbt_format::{NbtTree, Tag, TagCompound, TagList, TagType};
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::collections::HashMap;
use std::sync::Arc;

/// Shared values retain their identity when an editor job takes ownership of the store.
#[derive(Debug)]
pub struct SharedCell<T>(RwLock<T>);

impl<T> SharedCell<T> {
    pub fn new(value: T) -> Self {
        Self(RwLock::new(value))
    }
    pub fn borrow(&self) -> RwLockReadGuard<'_, T> {
        self.0.read()
    }
    pub fn replace(&self, value: T) -> T {
        std::mem::replace(&mut *self.borrow_mut(), value)
    }
    pub fn borrow_mut(&self) -> RwLockWriteGuard<'_, T> {
        self.0.write()
    }
}

pub type SharedTag = Arc<SharedCell<TagValue>>;

#[derive(Clone, Debug)]
pub enum TagValue {
    Byte(u8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(SharedList),
    Compound(SharedCompound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    ShortArray(Vec<i16>),
}

#[derive(Clone, Debug)]
pub struct SharedList {
    pub value_type: TagType,
    pub items: Vec<SharedTag>,
}

impl SharedList {
    pub fn new(value_type: TagType) -> SharedList {
        SharedList {
            value_type,
            items: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn index_of_ptr(&self, tag: &SharedTag) -> Option<usize> {
        self.items.iter().position(|item| Arc::ptr_eq(item, tag))
    }

    /// `TagNodeList.Remove` uses `List.Remove`, i.e. reference equality for
    /// `TagNode` (no `Equals` override).
    pub fn remove_ptr(&mut self, tag: &SharedTag) -> bool {
        if let Some(index) = self.index_of_ptr(tag) {
            self.items.remove(index);
            true
        } else {
            false
        }
    }

    pub fn change_value_type(&mut self, value_type: TagType) {
        if value_type == self.value_type {
            return;
        }
        self.items.clear();
        self.value_type = value_type;
    }
}

#[derive(Clone, Debug)]
pub struct SharedCompound {
    entries: Vec<Option<(String, SharedTag)>>,
    index: HashMap<String, usize>,
    // Slot by tag identity. Aliased values use the original slot-order lookup.
    by_value: HashMap<usize, usize>,
    free: Vec<usize>,
    len: usize,
}

impl SharedCompound {
    pub fn new() -> SharedCompound {
        SharedCompound {
            entries: Vec::new(),
            index: HashMap::new(),
            by_value: HashMap::new(),
            free: Vec::new(),
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<SharedTag> {
        self.index
            .get(key)
            .and_then(|&i| self.entries[i].as_ref().map(|(_, v)| v.clone()))
    }

    /// `Dictionary.Add`: false when the key already exists.
    pub fn add(&mut self, key: impl Into<String>, value: SharedTag) -> bool {
        let key = key.into();
        if self.index.contains_key(&key) {
            return false;
        }
        self.insert_new(key, value);
        true
    }

    /// `IDictionary` indexer.
    pub fn set(&mut self, key: impl Into<String>, value: SharedTag) {
        let key = key.into();
        if let Some(&slot) = self.index.get(&key) {
            if let Some(entry) = self.entries[slot].as_mut() {
                if Arc::ptr_eq(&entry.1, &value) {
                    return;
                }
                let old = std::mem::replace(&mut entry.1, value.clone());
                self.forget_value(&old);
                self.index_value(&value, slot);
            }
            return;
        }
        self.insert_new(key, value);
    }

    fn insert_new(&mut self, key: String, value: SharedTag) {
        let slot = self.free.pop().unwrap_or(self.entries.len());
        self.index_value(&value, slot);
        if slot < self.entries.len() {
            self.entries[slot] = Some((key.clone(), value));
        } else {
            self.entries.push(Some((key.clone(), value)));
        }
        self.index.insert(key, slot);
        self.len += 1;
    }

    pub fn remove(&mut self, key: &str) -> Option<SharedTag> {
        let slot = self.index.remove(key)?;
        let entry = self.entries[slot].take();
        self.free.push(slot);
        self.len -= 1;
        let (_, value) = entry?;
        self.forget_value(&value);
        Some(value)
    }

    /// Removes the entry whose value is the same object as `tag`.
    pub fn remove_ptr(&mut self, tag: &SharedTag) -> Option<String> {
        let key = self.key_for_ptr(tag)?;
        self.remove(&key);
        Some(key)
    }

    pub fn key_for_ptr(&self, tag: &SharedTag) -> Option<String> {
        let &slot = self.by_value.get(&(Arc::as_ptr(tag) as usize))?;
        if slot != usize::MAX {
            return self.entries[slot].as_ref().map(|(name, _)| name.clone());
        }
        self.entries.iter().find_map(|entry| match entry {
            Some((key, value)) if Arc::ptr_eq(value, tag) => Some(key.clone()),
            _ => None,
        })
    }

    fn index_value(&mut self, value: &SharedTag, slot: usize) {
        self.by_value
            .entry(Arc::as_ptr(value) as usize)
            .and_modify(|s| *s = usize::MAX)
            .or_insert(slot);
    }

    fn forget_value(&mut self, value: &SharedTag) {
        let ptr = Arc::as_ptr(value) as usize;
        if self.by_value.remove(&ptr) == Some(usize::MAX) {
            let mut slots = self.entries.iter().enumerate().filter_map(|(i, entry)| {
                entry
                    .as_ref()
                    .filter(|(_, tag)| Arc::ptr_eq(tag, value))
                    .map(|_| i)
            });
            if let Some(first) = slots.next() {
                self.by_value.insert(
                    ptr,
                    if slots.next().is_some() {
                        usize::MAX
                    } else {
                        first
                    },
                );
            }
        }
    }

    pub fn rename(&mut self, old_key: &str, new_key: impl Into<String>) -> bool {
        let new_key = new_key.into();
        if self.contains_key(&new_key) {
            return false;
        }
        let Some(value) = self.remove(old_key) else {
            return false;
        };
        self.add(new_key, value);
        true
    }

    /// Renames the tag identified by pointer identity.
    pub fn rename_ptr(&mut self, tag: &SharedTag, new_key: impl Into<String>) -> bool {
        let Some(old_key) = self.key_for_ptr(tag) else {
            return false;
        };
        self.rename(&old_key, new_key)
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| e.as_ref().map(|(k, _)| k.clone()))
            .collect()
    }

    pub fn iter(&self) -> Vec<(String, SharedTag)> {
        self.entries
            .iter()
            .filter_map(|e| e.as_ref().map(|(k, v)| (k.clone(), v.clone())))
            .collect()
    }

    /// Entries sorted like `SortedList<TagKey, TagNode>`: by tag type number,
    /// then by tag name.
    pub fn iter_sorted(&self) -> Vec<(String, SharedTag)> {
        let mut items = self.iter();
        items.sort_by(|(name_a, tag_a), (name_b, tag_b)| {
            let type_a = tag_type(tag_a) as u8;
            let type_b = tag_type(tag_b) as u8;
            type_a
                .cmp(&type_b)
                .then_with(|| natural_compare(name_a, name_b))
        });
        items
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.by_value.clear();
        self.free.clear();
        self.len = 0;
    }
}

impl Default for SharedCompound {
    fn default() -> Self {
        Self::new()
    }
}

/// The root of a loaded NBT document.
#[derive(Clone, Debug)]
pub struct SharedTree {
    pub name: String,
    pub root: SharedTag,
}

/// The tag type represented by a `TagValue`.
pub fn value_tag_type(value: &TagValue) -> TagType {
    match value {
        TagValue::Byte(_) => TagType::Byte,
        TagValue::Short(_) => TagType::Short,
        TagValue::Int(_) => TagType::Int,
        TagValue::Long(_) => TagType::Long,
        TagValue::Float(_) => TagType::Float,
        TagValue::Double(_) => TagType::Double,
        TagValue::ByteArray(_) => TagType::ByteArray,
        TagValue::String(_) => TagType::String,
        TagValue::List(_) => TagType::List,
        TagValue::Compound(_) => TagType::Compound,
        TagValue::IntArray(_) => TagType::IntArray,
        TagValue::LongArray(_) => TagType::LongArray,
        TagValue::ShortArray(_) => TagType::ShortArray,
    }
}

pub fn tag_type(tag: &SharedTag) -> TagType {
    match &*tag.borrow() {
        TagValue::Byte(_) => TagType::Byte,
        TagValue::Short(_) => TagType::Short,
        TagValue::Int(_) => TagType::Int,
        TagValue::Long(_) => TagType::Long,
        TagValue::Float(_) => TagType::Float,
        TagValue::Double(_) => TagType::Double,
        TagValue::ByteArray(_) => TagType::ByteArray,
        TagValue::String(_) => TagType::String,
        TagValue::List(_) => TagType::List,
        TagValue::Compound(_) => TagType::Compound,
        TagValue::IntArray(_) => TagType::IntArray,
        TagValue::LongArray(_) => TagType::LongArray,
        TagValue::ShortArray(_) => TagType::ShortArray,
    }
}

pub fn ptr_eq(a: &SharedTag, b: &SharedTag) -> bool {
    Arc::ptr_eq(a, b)
}

pub fn new_compound_shared() -> SharedTag {
    Arc::new(SharedCell::new(TagValue::Compound(SharedCompound::new())))
}

pub fn new_list_shared(value_type: TagType) -> SharedTag {
    Arc::new(SharedCell::new(TagValue::List(SharedList::new(value_type))))
}

/// `TagDataNode.DefaultTag(TagType)`.
pub fn default_tag_shared(tag_type: TagType) -> SharedTag {
    let value = match tag_type {
        TagType::End => TagValue::Byte(0),
        TagType::Byte => TagValue::Byte(0),
        TagType::Short => TagValue::Short(0),
        TagType::Int => TagValue::Int(0),
        TagType::Long => TagValue::Long(0),
        TagType::Float => TagValue::Float(0.0),
        TagType::Double => TagValue::Double(0.0),
        TagType::ByteArray => TagValue::ByteArray(Vec::new()),
        TagType::String => TagValue::String(String::new()),
        TagType::List => TagValue::List(SharedList::new(TagType::Byte)),
        TagType::Compound => TagValue::Compound(SharedCompound::new()),
        TagType::IntArray => TagValue::IntArray(Vec::new()),
        TagType::LongArray => TagValue::LongArray(Vec::new()),
        TagType::ShortArray => TagValue::ShortArray(Vec::new()),
    };
    Arc::new(SharedCell::new(value))
}

/// Deep-copies an owned `Tag` into the shared representation.
pub fn tag_to_shared(tag: &Tag) -> SharedTag {
    let value = match tag {
        Tag::End => TagValue::Byte(0),
        Tag::Byte(v) => TagValue::Byte(*v),
        Tag::Short(v) => TagValue::Short(*v),
        Tag::Int(v) => TagValue::Int(*v),
        Tag::Long(v) => TagValue::Long(*v),
        Tag::Float(v) => TagValue::Float(*v),
        Tag::Double(v) => TagValue::Double(*v),
        Tag::ByteArray(v) => TagValue::ByteArray(v.clone()),
        Tag::String(v) => TagValue::String(v.clone()),
        Tag::IntArray(v) => TagValue::IntArray(v.clone()),
        Tag::LongArray(v) => TagValue::LongArray(v.clone()),
        Tag::ShortArray(v) => TagValue::ShortArray(v.clone()),
        Tag::List(list) => {
            let mut shared = SharedList::new(list.value_type());
            for item in list.items() {
                shared.items.push(tag_to_shared(item));
            }
            TagValue::List(shared)
        }
        Tag::Compound(compound) => TagValue::Compound(compound_to_shared(compound)),
    };
    Arc::new(SharedCell::new(value))
}

fn compound_to_shared(compound: &TagCompound) -> SharedCompound {
    let mut shared = SharedCompound::new();
    for (key, value) in compound.iter() {
        shared.add(key, tag_to_shared(value));
    }
    shared
}

/// Deep-copies shared values back into the owned format used for I/O.
pub fn shared_to_tag(tag: &SharedTag) -> Tag {
    match &*tag.borrow() {
        TagValue::Byte(v) => Tag::Byte(*v),
        TagValue::Short(v) => Tag::Short(*v),
        TagValue::Int(v) => Tag::Int(*v),
        TagValue::Long(v) => Tag::Long(*v),
        TagValue::Float(v) => Tag::Float(*v),
        TagValue::Double(v) => Tag::Double(*v),
        TagValue::ByteArray(v) => Tag::ByteArray(v.clone()),
        TagValue::String(v) => Tag::String(v.clone()),
        TagValue::IntArray(v) => Tag::IntArray(v.clone()),
        TagValue::LongArray(v) => Tag::LongArray(v.clone()),
        TagValue::ShortArray(v) => Tag::ShortArray(v.clone()),
        TagValue::List(list) => {
            let mut owned = TagList::new(list.value_type);
            for item in &list.items {
                owned.items_mut().push(shared_to_tag(item));
            }
            Tag::List(owned)
        }
        TagValue::Compound(compound) => {
            let mut owned = TagCompound::new();
            for (key, value) in compound.iter() {
                owned.add(key, shared_to_tag(&value));
            }
            Tag::Compound(owned)
        }
    }
}

/// Creates an independent deep copy of a shared tag.
pub fn deep_copy_shared(tag: &SharedTag) -> SharedTag {
    tag_to_shared(&shared_to_tag(tag))
}

pub fn tree_to_shared(tree: &NbtTree) -> Option<SharedTree> {
    let root = tree.root.as_ref()?;
    Some(SharedTree {
        name: tree.name.clone(),
        root: Arc::new(SharedCell::new(TagValue::Compound(compound_to_shared(
            root,
        )))),
    })
}

pub fn tree_from_shared(tree: &SharedTree) -> NbtTree {
    let Tag::Compound(compound) = shared_to_tag(&tree.root) else {
        return NbtTree::new();
    };
    NbtTree::with_root(tree.name.clone(), compound)
}

/// Builds a temporary NBT tree around a tag, as `NbtClipboardData` does with
/// its `"root"` wrapper.
pub fn serialize_tag_to_bytes(tag: &SharedTag) -> Option<Vec<u8>> {
    let mut compound = TagCompound::new();
    compound.add("root", shared_to_tag(tag));
    NbtTree::with_root("", compound).to_bytes().ok()
}

pub fn deserialize_tag_from_bytes(bytes: &[u8]) -> Option<SharedTag> {
    let tree = NbtTree::read_from(&mut &bytes[..]).ok()?;
    let root = tree.root?;
    let tag = root.get("root")?;
    Some(tag_to_shared(tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_compound_reuses_freed_slots() {
        let mut c = SharedCompound::new();
        c.add("a", default_tag_shared(TagType::Int));
        c.add("b", default_tag_shared(TagType::Int));
        c.add("c", default_tag_shared(TagType::Int));
        c.remove("a");
        c.remove("b");
        c.add("x", default_tag_shared(TagType::Int));
        assert_eq!(c.keys(), ["x", "c"]);
        c.add("y", default_tag_shared(TagType::Int));
        assert_eq!(c.keys(), ["y", "x", "c"]);
    }

    #[test]
    fn conversions_round_trip() {
        let mut compound = TagCompound::new();
        compound.add("s", Tag::String("hello".into()));
        let mut list = TagList::new(TagType::Int);
        list.add(Tag::Int(1));
        compound.add("l", Tag::List(list));
        let shared = tag_to_shared(&Tag::Compound(compound.clone()));
        let owned = shared_to_tag(&shared);
        assert_eq!(owned, Tag::Compound(compound));
    }

    #[test]
    fn runtime_type_changes_are_visible_through_the_shared_tag() {
        let list = new_list_shared(TagType::Byte);
        let child = default_tag_shared(TagType::Byte);
        if let TagValue::List(ref mut value) = &mut *list.borrow_mut() {
            value.items.push(child.clone());
        }
        child.replace(TagValue::Byte(7));
        let TagValue::List(value) = &*list.borrow() else {
            panic!("not a list");
        };
        assert_eq!(value.items.len(), 1);
        assert!(matches!(*value.items[0].borrow(), TagValue::Byte(7)));
    }

    #[test]
    fn deep_copy_is_independent() {
        let original = default_tag_shared(TagType::Compound);
        let copy = deep_copy_shared(&original);
        if let TagValue::Compound(ref mut compound) = &mut *copy.borrow_mut() {
            compound.add("a", default_tag_shared(TagType::Byte));
        }
        let TagValue::Compound(original_compound) = &*original.borrow() else {
            panic!();
        };
        assert_eq!(original_compound.len(), 0);
    }

    #[test]
    fn clipboard_round_trip() {
        let tag = tag_to_shared(&Tag::Int(42));
        let bytes = serialize_tag_to_bytes(&tag).unwrap();
        let parsed = deserialize_tag_from_bytes(&bytes).unwrap();
        assert_eq!(shared_to_tag(&parsed), Tag::Int(42));
    }
}
