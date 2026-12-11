//! A tag-only path syntax for CLI operations.
//!
//! Paths are independent of the filesystem-oriented [`crate::NbtPathEnumerator`].
//! `$` addresses the selected document/tag root, `.Name` selects a compound
//! member, `["Name"]` quotes keys containing punctuation, and `[0]` selects a
//! list or primitive-array element. Negative indices count from the end.
//! `[+]` appends to a list and is valid for `create`.

use crate::format::{Tag, TagCompound, TagList};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathSegment {
    Key(String),
    Index(usize),
    IndexFromEnd(usize),
    Append,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagPath {
    pub segments: Vec<PathSegment>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TagPathError {
    ExpectedRoot,
    ExpectedKey,
    ExpectedBracket,
    UnterminatedString,
    InvalidEscape(char),
    InvalidIndex(String),
    EmptyPath,
    NotFound,
    NotCompound,
    NotList,
    IndexOutOfRange,
    CannotReplaceRoot,
    CannotRemoveRoot,
    AlreadyExists,
    TypeMismatch,
    NotContainer,
}

impl fmt::Display for TagPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::ExpectedRoot => "a tag path must be empty or start with '$'",
            Self::ExpectedKey => "expected a compound key",
            Self::ExpectedBracket => "expected ']'",
            Self::UnterminatedString => "unterminated quoted key",
            Self::InvalidEscape(ch) => return write!(f, "invalid escape '\\{ch}'"),
            Self::InvalidIndex(text) => return write!(f, "invalid index '{text}'"),
            Self::EmptyPath => "the tag path is empty",
            Self::NotFound => "tag path does not exist",
            Self::NotCompound => "expected a compound tag",
            Self::NotList => "expected a list tag",
            Self::IndexOutOfRange => "index is out of range",
            Self::CannotReplaceRoot => "the selected root cannot be replaced with this type",
            Self::CannotRemoveRoot => "the selected root cannot be removed",
            Self::AlreadyExists => "a tag with that name already exists",
            Self::TypeMismatch => "the new value does not match the list element type",
            Self::NotContainer => "expected a compound or list tag",
        };
        f.write_str(text)
    }
}

impl std::error::Error for TagPathError {}

impl TagPath {
    pub fn parse(input: &str) -> Result<Self, TagPathError> {
        let mut parser = PathParser { input, position: 0 };
        parser.skip_whitespace();
        let rooted = parser.consume('$');
        if parser.eof() {
            return Ok(Self {
                segments: Vec::new(),
            });
        }

        let mut segments = Vec::new();
        loop {
            parser.skip_whitespace();
            if parser.eof() {
                break;
            }
            if parser.consume('.') || parser.consume('/') {
                segments.push(PathSegment::Key(parser.parse_key()?));
            } else if parser.consume('[') {
                parser.skip_whitespace();
                let segment = match parser.peek() {
                    Some('+') => {
                        parser.bump();
                        PathSegment::Append
                    }
                    Some('"') | Some('\'') => PathSegment::Key(parser.parse_string()?),
                    Some('-') => {
                        parser.bump();
                        if !parser.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                            return Err(TagPathError::ExpectedKey);
                        }
                        let index = parser.parse_index()?;
                        if index == 0 {
                            PathSegment::Index(0)
                        } else {
                            PathSegment::IndexFromEnd(index)
                        }
                    }
                    Some(ch) if ch.is_ascii_digit() => PathSegment::Index(parser.parse_index()?),
                    _ => return Err(TagPathError::ExpectedKey),
                };
                parser.skip_whitespace();
                if !parser.consume(']') {
                    return Err(TagPathError::ExpectedBracket);
                }
                segments.push(segment);
            } else if segments.is_empty() && !rooted {
                segments.push(PathSegment::Key(parser.parse_key()?));
            } else {
                return Err(TagPathError::ExpectedKey);
            }
        }
        if segments.is_empty() {
            return Ok(Self { segments });
        }
        Ok(Self { segments })
    }

    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn resolve<'a>(&self, root: &'a Tag) -> Result<&'a Tag, TagPathError> {
        let mut current = root;
        for segment in &self.segments {
            current = match (current, segment) {
                (Tag::Compound(compound), PathSegment::Key(key)) => {
                    compound.get(key).ok_or(TagPathError::NotFound)?
                }
                (
                    Tag::List(list),
                    segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
                ) => {
                    let index = resolve_index(list.len(), segment)?;
                    list.get(index).ok_or(TagPathError::IndexOutOfRange)?
                }
                (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
                | (Tag::List(_), PathSegment::Key(_)) => return Err(TagPathError::TypeMismatch),
                (_, PathSegment::Append) => return Err(TagPathError::NotFound),
                _ => return Err(TagPathError::NotContainer),
            };
        }
        Ok(current)
    }

    /// Resolves a path into an owned value. Unlike [`Self::resolve`], this can
    /// return scalar elements stored inside primitive NBT arrays.
    pub fn resolve_owned(&self, root: &Tag) -> Result<Tag, TagPathError> {
        resolve_owned_segments(root, &self.segments)
    }

    pub fn replace(&self, root: &mut Tag, value: Tag) -> Result<(), TagPathError> {
        if self.is_root() {
            *root = value;
            return Ok(());
        }
        let (parent_path, last) = self.split_last()?;
        let parent = parent_path.resolve_mut(root)?;
        match (parent, last) {
            (Tag::Compound(compound), PathSegment::Key(key)) => {
                compound.set(key.clone(), value);
                Ok(())
            }
            (Tag::List(list), segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_))) => {
                let index = resolve_index(list.len(), segment)?;
                let slot = list.get_mut(index).ok_or(TagPathError::IndexOutOfRange)?;
                if slot.tag_type() != value.tag_type() {
                    return Err(TagPathError::TypeMismatch);
                }
                *slot = value;
                Ok(())
            }
            (
                Tag::ByteArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Byte(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_index(values.len(), segment)?;
                *values.get_mut(index).ok_or(TagPathError::IndexOutOfRange)? = new;
                Ok(())
            }
            (
                Tag::ShortArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Short(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_index(values.len(), segment)?;
                *values.get_mut(index).ok_or(TagPathError::IndexOutOfRange)? = new;
                Ok(())
            }
            (
                Tag::IntArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Int(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_index(values.len(), segment)?;
                *values.get_mut(index).ok_or(TagPathError::IndexOutOfRange)? = new;
                Ok(())
            }
            (
                Tag::LongArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Long(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_index(values.len(), segment)?;
                *values.get_mut(index).ok_or(TagPathError::IndexOutOfRange)? = new;
                Ok(())
            }
            (Tag::List(_), PathSegment::Key(_))
            | (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
            | (
                Tag::ByteArray(_) | Tag::ShortArray(_) | Tag::IntArray(_) | Tag::LongArray(_),
                PathSegment::Key(_),
            ) => Err(TagPathError::TypeMismatch),
            (_, PathSegment::Append) => Err(TagPathError::NotFound),
            _ => Err(TagPathError::NotContainer),
        }
    }

    pub fn remove(&self, root: &mut Tag) -> Result<Tag, TagPathError> {
        if self.is_root() {
            return Err(TagPathError::CannotRemoveRoot);
        }
        let (parent_path, last) = self.split_last()?;
        let parent = parent_path.resolve_mut(root)?;
        match (parent, last) {
            (Tag::Compound(compound), PathSegment::Key(key)) => {
                compound.remove_value(key).ok_or(TagPathError::NotFound)
            }
            (Tag::List(list), segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_))) => {
                let index = resolve_index(list.len(), segment)?;
                list.remove_at(index).ok_or(TagPathError::IndexOutOfRange)
            }
            (
                Tag::ByteArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let index = resolve_index(values.len(), segment)?;
                Ok(Tag::Byte(values.remove(index)))
            }
            (
                Tag::ShortArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let index = resolve_index(values.len(), segment)?;
                Ok(Tag::Short(values.remove(index)))
            }
            (
                Tag::IntArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let index = resolve_index(values.len(), segment)?;
                Ok(Tag::Int(values.remove(index)))
            }
            (
                Tag::LongArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let index = resolve_index(values.len(), segment)?;
                Ok(Tag::Long(values.remove(index)))
            }
            (Tag::List(_), PathSegment::Key(_))
            | (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
            | (
                Tag::ByteArray(_) | Tag::ShortArray(_) | Tag::IntArray(_) | Tag::LongArray(_),
                PathSegment::Key(_),
            ) => Err(TagPathError::TypeMismatch),
            (_, PathSegment::Append) => Err(TagPathError::NotFound),
            _ => Err(TagPathError::NotContainer),
        }
    }

    /// Create the child addressed by this path. A final `[+]` appends to a
    /// list; a final key adds a compound member; a final index inserts.
    pub fn create(&self, root: &mut Tag, value: Tag) -> Result<(), TagPathError> {
        let (parent_path, last) = self.split_last()?;
        let parent = parent_path.resolve_mut(root)?;
        match (parent, last) {
            (Tag::Compound(compound), PathSegment::Key(key)) => {
                if !compound.add(key.clone(), value) {
                    return Err(TagPathError::AlreadyExists);
                }
                Ok(())
            }
            (Tag::List(list), PathSegment::Append) => append(list, value),
            (Tag::List(list), segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_))) => {
                let index = match segment {
                    PathSegment::Index(index) => *index,
                    PathSegment::IndexFromEnd(offset) => list
                        .len()
                        .checked_sub(*offset)
                        .ok_or(TagPathError::IndexOutOfRange)?,
                    _ => unreachable!(),
                };
                if !list.insert(index, value) {
                    return Err(if index > list.len() {
                        TagPathError::IndexOutOfRange
                    } else {
                        TagPathError::TypeMismatch
                    });
                }
                Ok(())
            }
            (
                Tag::ByteArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Byte(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_insert_index(values.len(), segment)?;
                values.insert(index, new);
                Ok(())
            }
            (
                Tag::ShortArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Short(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_insert_index(values.len(), segment)?;
                values.insert(index, new);
                Ok(())
            }
            (
                Tag::IntArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Int(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_insert_index(values.len(), segment)?;
                values.insert(index, new);
                Ok(())
            }
            (
                Tag::LongArray(values),
                segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
            ) => {
                let Tag::Long(new) = value else {
                    return Err(TagPathError::TypeMismatch);
                };
                let index = resolve_insert_index(values.len(), segment)?;
                values.insert(index, new);
                Ok(())
            }
            (Tag::List(_), PathSegment::Key(_))
            | (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
            | (
                Tag::ByteArray(_) | Tag::ShortArray(_) | Tag::IntArray(_) | Tag::LongArray(_),
                PathSegment::Key(_),
            ) => Err(TagPathError::TypeMismatch),
            (_, PathSegment::Append) => Err(TagPathError::NotList),
            _ => Err(TagPathError::NotContainer),
        }
    }

    /// Replace a value, creating missing compound members along the way.
    /// Existing scalar parents are never silently replaced.
    pub fn replace_or_create(&self, root: &mut Tag, value: Tag) -> Result<(), TagPathError> {
        if self.is_root() {
            *root = value;
            return Ok(());
        }
        let (parent_path, _) = self.split_last()?;
        ensure_compound_path(root, &parent_path.segments)?;
        self.replace(root, value)
    }

    pub fn merge(&self, root: &mut Tag, value: Tag) -> Result<(), TagPathError> {
        let Tag::Compound(source) = value else {
            return Err(TagPathError::NotCompound);
        };
        ensure_compound_path(root, &self.segments)?;
        let target = self.resolve_mut(root)?;
        let Tag::Compound(target) = target else {
            return Err(TagPathError::NotCompound);
        };
        merge_compounds(target, &source);
        Ok(())
    }

    fn split_last(&self) -> Result<(Self, &PathSegment), TagPathError> {
        let (last, parent) = self.segments.split_last().ok_or(TagPathError::EmptyPath)?;
        Ok((
            Self {
                segments: parent.to_vec(),
            },
            last,
        ))
    }

    fn resolve_mut<'a>(&self, root: &'a mut Tag) -> Result<&'a mut Tag, TagPathError> {
        let mut current = root;
        for segment in &self.segments {
            current = match (current, segment) {
                (Tag::Compound(compound), PathSegment::Key(key)) => {
                    compound.get_mut(key).ok_or(TagPathError::NotFound)?
                }
                (
                    Tag::List(list),
                    segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
                ) => {
                    let index = resolve_index(list.len(), segment)?;
                    list.get_mut(index).ok_or(TagPathError::IndexOutOfRange)?
                }
                (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
                | (Tag::List(_), PathSegment::Key(_)) => return Err(TagPathError::TypeMismatch),
                (_, PathSegment::Append) => return Err(TagPathError::NotFound),
                _ => return Err(TagPathError::NotContainer),
            };
        }
        Ok(current)
    }
}

fn ensure_compound_path(root: &mut Tag, segments: &[PathSegment]) -> Result<(), TagPathError> {
    let mut current = root;
    for segment in segments {
        match segment {
            PathSegment::Key(key) => {
                let Tag::Compound(compound) = current else {
                    return Err(TagPathError::NotCompound);
                };
                if !compound.contains_key(key) {
                    compound.add(key.clone(), Tag::Compound(TagCompound::new()));
                }
                current = match current {
                    Tag::Compound(compound) => {
                        compound.get_mut(key).ok_or(TagPathError::NotFound)?
                    }
                    _ => unreachable!(),
                };
            }
            PathSegment::Index(index) => {
                let Tag::List(list) = current else {
                    return Err(TagPathError::NotList);
                };
                current = list.get_mut(*index).ok_or(TagPathError::IndexOutOfRange)?;
            }
            PathSegment::IndexFromEnd(offset) => {
                let Tag::List(list) = current else {
                    return Err(TagPathError::NotList);
                };
                let index = list
                    .len()
                    .checked_sub(*offset)
                    .ok_or(TagPathError::IndexOutOfRange)?;
                current = list.get_mut(index).ok_or(TagPathError::IndexOutOfRange)?;
            }
            PathSegment::Append => return Err(TagPathError::NotFound),
        }
    }
    Ok(())
}

fn resolve_owned_segments(root: &Tag, segments: &[PathSegment]) -> Result<Tag, TagPathError> {
    let Some((segment, rest)) = segments.split_first() else {
        return Ok(root.clone());
    };
    match (root, segment) {
        (Tag::Compound(compound), PathSegment::Key(key)) => {
            resolve_owned_segments(compound.get(key).ok_or(TagPathError::NotFound)?, rest)
        }
        (Tag::List(list), segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_))) => {
            let index = resolve_index(list.len(), segment)?;
            resolve_owned_segments(list.get(index).ok_or(TagPathError::IndexOutOfRange)?, rest)
        }
        (
            Tag::ByteArray(values),
            segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
        ) => {
            let index = resolve_index(values.len(), segment)?;
            let value = Tag::Byte(*values.get(index).ok_or(TagPathError::IndexOutOfRange)?);
            resolve_owned_segments(&value, rest)
        }
        (
            Tag::ShortArray(values),
            segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
        ) => {
            let index = resolve_index(values.len(), segment)?;
            let value = Tag::Short(*values.get(index).ok_or(TagPathError::IndexOutOfRange)?);
            resolve_owned_segments(&value, rest)
        }
        (
            Tag::IntArray(values),
            segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
        ) => {
            let index = resolve_index(values.len(), segment)?;
            let value = Tag::Int(*values.get(index).ok_or(TagPathError::IndexOutOfRange)?);
            resolve_owned_segments(&value, rest)
        }
        (
            Tag::LongArray(values),
            segment @ (PathSegment::Index(_) | PathSegment::IndexFromEnd(_)),
        ) => {
            let index = resolve_index(values.len(), segment)?;
            let value = Tag::Long(*values.get(index).ok_or(TagPathError::IndexOutOfRange)?);
            resolve_owned_segments(&value, rest)
        }
        (Tag::Compound(_), PathSegment::Index(_) | PathSegment::IndexFromEnd(_))
        | (Tag::List(_), PathSegment::Key(_))
        | (
            Tag::ByteArray(_) | Tag::ShortArray(_) | Tag::IntArray(_) | Tag::LongArray(_),
            PathSegment::Key(_),
        ) => Err(TagPathError::TypeMismatch),
        (_, PathSegment::Append) => Err(TagPathError::NotFound),
        _ => Err(TagPathError::NotContainer),
    }
}

fn resolve_index(len: usize, segment: &PathSegment) -> Result<usize, TagPathError> {
    match segment {
        PathSegment::Index(index) => Ok(*index),
        PathSegment::IndexFromEnd(offset) => len
            .checked_sub(*offset)
            .filter(|index| *index < len)
            .ok_or(TagPathError::IndexOutOfRange),
        _ => unreachable!("only index segments are resolved here"),
    }
}

fn resolve_insert_index(len: usize, segment: &PathSegment) -> Result<usize, TagPathError> {
    let index = match segment {
        PathSegment::Index(index) => *index,
        PathSegment::IndexFromEnd(offset) => len
            .checked_sub(*offset)
            .ok_or(TagPathError::IndexOutOfRange)?,
        _ => unreachable!("only index segments are resolved here"),
    };
    if index > len {
        return Err(TagPathError::IndexOutOfRange);
    }
    Ok(index)
}

fn append(list: &mut TagList, value: Tag) -> Result<(), TagPathError> {
    if list.is_empty() {
        list.change_value_type(value.tag_type());
    }
    if list.add(value) {
        Ok(())
    } else {
        Err(TagPathError::TypeMismatch)
    }
}

fn merge_compounds(target: &mut TagCompound, source: &TagCompound) {
    for (key, value) in source.iter() {
        match (target.get_mut(key), value) {
            (Some(Tag::Compound(existing)), Tag::Compound(incoming)) => {
                merge_compounds(existing, incoming);
            }
            _ => target.set(key, value.clone()),
        }
    }
}

struct PathParser<'a> {
    input: &'a str,
    position: usize,
}

impl<'a> PathParser<'a> {
    fn eof(&self) -> bool {
        self.position >= self.input.len()
    }

    fn rest(&self) -> &'a str {
        &self.input[self.position..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.position += ch.len_utf8();
        Some(ch)
    }

    fn consume(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    fn parse_key(&mut self) -> Result<String, TagPathError> {
        let start = self.position;
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() || matches!(ch, '.' | '/' | '[' | ']') {
                break;
            }
            self.bump();
        }
        if start == self.position {
            return Err(TagPathError::ExpectedKey);
        }
        Ok(self.input[start..self.position].to_string())
    }

    fn parse_index(&mut self) -> Result<usize, TagPathError> {
        let start = self.position;
        while self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
            self.bump();
        }
        let text = &self.input[start..self.position];
        text.parse()
            .map_err(|_| TagPathError::InvalidIndex(text.into()))
    }

    fn parse_string(&mut self) -> Result<String, TagPathError> {
        let quote = self.bump().expect("checked quote");
        let mut out = String::new();
        loop {
            let ch = self.bump().ok_or(TagPathError::UnterminatedString)?;
            if ch == quote {
                return Ok(out);
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let escaped = self.bump().ok_or(TagPathError::UnterminatedString)?;
            match escaped {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'u' => {
                    let mut value = 0u32;
                    for _ in 0..4 {
                        let digit = self
                            .bump()
                            .and_then(|ch| ch.to_digit(16))
                            .ok_or(TagPathError::InvalidEscape('u'))?;
                        value = value * 16 + digit;
                    }
                    out.push(char::from_u32(value).ok_or(TagPathError::InvalidEscape('u'))?);
                }
                other => return Err(TagPathError::InvalidEscape(other)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::TagType;

    #[test]
    fn parses_root_dot_quoted_and_index_segments() {
        assert!(TagPath::parse("$").unwrap().is_root());
        assert_eq!(
            TagPath::parse("$.Player[\"a.b\"][2]").unwrap().segments,
            vec![
                PathSegment::Key("Player".into()),
                PathSegment::Key("a.b".into()),
                PathSegment::Index(2),
            ]
        );
        assert_eq!(
            TagPath::parse("Items[+]").unwrap().segments,
            vec![PathSegment::Key("Items".into()), PathSegment::Append]
        );
    }

    #[test]
    fn resolves_and_edits_tags() {
        let mut root = Tag::Compound(TagCompound::new());
        let mut list = TagList::new(TagType::Int);
        list.add(Tag::Int(1));
        if let Tag::Compound(compound) = &mut root {
            compound.add("Items", Tag::List(list));
        }
        let item = TagPath::parse("$.Items[0]").unwrap();
        assert_eq!(item.resolve(&root).unwrap(), &Tag::Int(1));
        item.replace(&mut root, Tag::Int(9)).unwrap();
        assert_eq!(item.resolve(&root).unwrap(), &Tag::Int(9));
        TagPath::parse("$.Items[+]")
            .unwrap()
            .create(&mut root, Tag::Int(10))
            .unwrap();
        assert_eq!(
            TagPath::parse("$.Items[1]")
                .unwrap()
                .resolve(&root)
                .unwrap(),
            &Tag::Int(10)
        );
    }

    #[test]
    fn negative_indices_select_from_the_end() {
        let mut root = Tag::Compound(TagCompound::new());
        let mut list = TagList::new(TagType::Int);
        for value in [1, 2, 3] {
            list.add(Tag::Int(value));
        }
        if let Tag::Compound(compound) = &mut root {
            compound.add("Items", Tag::List(list));
        }
        let last = TagPath::parse("$.Items[-1]").unwrap();
        assert_eq!(last.resolve(&root).unwrap(), &Tag::Int(3));
        last.replace(&mut root, Tag::Int(9)).unwrap();
        assert_eq!(last.resolve(&root).unwrap(), &Tag::Int(9));
        assert!(TagPath::parse("$.Items[-4]")
            .unwrap()
            .resolve(&root)
            .is_err());
    }

    #[test]
    fn array_indices_resolve_and_edit_primitive_elements() {
        let mut root = Tag::Compound(TagCompound::new());
        if let Tag::Compound(compound) = &mut root {
            compound.add("Longs", Tag::LongArray(vec![5, 6, 7]));
        }

        let middle = TagPath::parse("$.Longs[1]").unwrap();
        assert_eq!(middle.resolve_owned(&root).unwrap(), Tag::Long(6));
        middle.replace(&mut root, Tag::Long(42)).unwrap();
        assert_eq!(middle.resolve_owned(&root).unwrap(), Tag::Long(42));

        let last = TagPath::parse("$.Longs[-1]").unwrap();
        assert_eq!(last.resolve_owned(&root).unwrap(), Tag::Long(7));
        last.replace(&mut root, Tag::Long(99)).unwrap();
        assert_eq!(last.resolve_owned(&root).unwrap(), Tag::Long(99));
        assert!(last.replace(&mut root, Tag::Int(1)).is_err());
        assert!(TagPath::parse("$.Longs[-4]")
            .unwrap()
            .resolve_owned(&root)
            .is_err());
    }

    #[test]
    fn merges_compounds_recursively() {
        let source = crate::format::snbt::parse("{a:{x:2},b:3}").unwrap();
        let mut root = crate::format::snbt::parse("{a:{x:1,y:4}}").unwrap();
        TagPath::parse("$")
            .unwrap()
            .merge(&mut root, source)
            .unwrap();
        assert_eq!(
            root,
            crate::format::snbt::parse("{a:{x:2,y:4},b:3}").unwrap()
        );
    }
}
