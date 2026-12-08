//! A compound tag: `Dictionary<string, TagNode>` with .NET enumeration order.
//!
//! NBTExplorer writes compounds in `Dictionary` enumeration order.  .NET's
//! `Dictionary<TKey,TValue>` keeps an `entries` array plus a LIFO free list:
//!
//! * `Add` appends at the end, or reuses the most recently freed slot.
//! * `Remove` marks the slot free and pushes its index on the free list.
//! * Enumeration walks the `entries` array in slot order, skipping free slots.
//!
//! That means removing a key and adding a new one can place the new entry
//! *before* existing entries.  This matters because `CompoundTagContainer`
//! implements rename as `Remove(old)` followed by `Add(new)`, and the writer
//! emits the map order verbatim.  Reproducing the slot behavior keeps
//! NBTExplorer-written files byte-identical.

use crate::tag::Tag;
use std::collections::HashMap;

type Entry = Option<(String, Tag)>;

#[derive(Clone, Debug, PartialEq)]
pub struct TagCompound {
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    /// Indices of free slots, most recently freed last (a stack).
    free: Vec<usize>,
    len: usize,
}

impl Default for TagCompound {
    fn default() -> Self {
        Self::new()
    }
}

impl TagCompound {
    pub fn new() -> TagCompound {
        TagCompound {
            entries: Vec::new(),
            index: HashMap::new(),
            free: Vec::new(),
            len: 0,
        }
    }

    pub fn with_capacity(capacity: usize) -> TagCompound {
        TagCompound {
            entries: Vec::with_capacity(capacity),
            index: HashMap::with_capacity(capacity),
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

    /// `TagNodeCompound.Count`
    pub fn count(&self) -> usize {
        self.len
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.index
            .get(key)
            .and_then(|&i| self.entries[i].as_ref().map(|(_, v)| v))
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        match self.index.get(key) {
            Some(&i) => self.entries[i].as_mut().map(|(_, v)| v),
            None => None,
        }
    }

    /// `IDictionary.Add`: fails (rather than throwing) when the key exists.
    pub fn add(&mut self, key: impl Into<String>, value: Tag) -> bool {
        let key = key.into();
        if self.index.contains_key(&key) {
            return false;
        }
        self.insert_new(key, value);
        true
    }

    /// `IDictionary` indexer assignment: replaces an existing value in place,
    /// otherwise behaves like `Add` (including free-slot reuse).
    pub fn set(&mut self, key: impl Into<String>, value: Tag) {
        let key = key.into();
        if let Some(&slot) = self.index.get(&key) {
            if let Some(entry) = self.entries[slot].as_mut() {
                entry.1 = value;
            }
            return;
        }
        self.insert_new(key, value);
    }

    fn insert_new(&mut self, key: String, value: Tag) {
        let slot = if let Some(slot) = self.free.pop() {
            debug_assert!(self.entries[slot].is_none());
            self.entries[slot] = Some((key.clone(), value));
            slot
        } else {
            self.entries.push(Some((key.clone(), value)));
            self.entries.len() - 1
        };
        self.index.insert(key, slot);
        self.len += 1;
    }

    /// `IDictionary.Remove`
    pub fn remove(&mut self, key: &str) -> bool {
        let Some(slot) = self.index.remove(key) else {
            return false;
        };
        self.entries[slot] = None;
        self.free.push(slot);
        self.len -= 1;
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.free.clear();
        self.len = 0;
    }

    /// Iterate in .NET enumeration (slot) order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Tag)> + '_ {
        self.entries
            .iter()
            .filter_map(|e| e.as_ref().map(|(k, v)| (k.as_str(), v)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Tag)> + '_ {
        self.entries
            .iter_mut()
            .filter_map(|e| e.as_mut().map(|(k, v)| (k.as_str(), v)))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> + '_ {
        self.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl Iterator<Item = &Tag> + '_ {
        self.iter().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Tag> + '_ {
        self.iter_mut().map(|(_, v)| v)
    }

    /// The slot allocated for `key` (used by tests to assert .NET ordering).
    pub fn slot_of(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }

    /// Number of allocated slots (including free ones).
    pub fn slot_capacity(&self) -> usize {
        self.entries.len()
    }

    /// Rename a key when the new key is unused (`CompoundTagContainer` uses
    /// remove+add, which this mirrors exactly, including slot reuse order).
    pub fn rename(&mut self, old_key: &str, new_key: &str) -> bool {
        if self.contains_key(new_key) {
            return false;
        }
        let Some(value) = self.remove_value(old_key) else {
            return false;
        };
        self.add(new_key, value);
        true
    }

    /// Remove and return a value while preserving dictionary slot semantics.
    pub fn remove_value(&mut self, key: &str) -> Option<Tag> {
        let slot = self.index.remove(key)?;
        let entry = self.entries[slot].take();
        self.free.push(slot);
        self.len -= 1;
        entry.map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(c: &TagCompound) -> Vec<String> {
        c.keys().map(|s| s.to_string()).collect()
    }

    #[test]
    fn insertion_order() {
        let mut c = TagCompound::new();
        c.add("b", Tag::Int(1));
        c.add("a", Tag::Int(2));
        c.add("c", Tag::Int(3));
        assert_eq!(keys(&c), ["b", "a", "c"]);
    }

    #[test]
    fn duplicate_add_fails_and_keeps_order() {
        let mut c = TagCompound::new();
        assert!(c.add("a", Tag::Int(1)));
        assert!(!c.add("a", Tag::Int(2)));
        assert_eq!(c.get("a"), Some(&Tag::Int(1)));
    }

    #[test]
    fn indexer_replaces_in_place() {
        let mut c = TagCompound::new();
        c.add("a", Tag::Int(1));
        c.add("b", Tag::Int(2));
        c.set("a", Tag::Int(9));
        assert_eq!(keys(&c), ["a", "b"]);
        assert_eq!(c.get("a"), Some(&Tag::Int(9)));
    }

    #[test]
    fn remove_then_add_reuses_last_freed_slot() {
        // .NET: free list is LIFO; removing "a" then "b" and adding "x"
        // reuses b's slot first, then a's.
        let mut c = TagCompound::new();
        c.add("a", Tag::Int(1));
        c.add("b", Tag::Int(2));
        c.add("c", Tag::Int(3));
        c.remove("a");
        c.remove("b");
        c.add("x", Tag::Int(4));
        assert_eq!(keys(&c), ["x", "c"]);
        c.add("y", Tag::Int(5));
        assert_eq!(keys(&c), ["y", "x", "c"]);
    }

    #[test]
    fn rename_uses_remove_add() {
        let mut c = TagCompound::new();
        c.add("a", Tag::Int(1));
        c.add("b", Tag::Int(2));
        assert!(c.rename("b", "z"));
        // "b" was slot 1; it is freed and immediately reused by "z".
        assert_eq!(keys(&c), ["a", "z"]);
        assert!(!c.rename("a", "z"));
    }

    #[test]
    fn clear_resets_slots() {
        let mut c = TagCompound::new();
        c.add("a", Tag::Int(1));
        c.remove("a");
        c.clear();
        assert_eq!(c.slot_capacity(), 0);
        c.add("b", Tag::Int(2));
        assert_eq!(c.slot_of("b"), Some(0));
    }
}
