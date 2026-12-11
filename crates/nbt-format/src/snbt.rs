//! Textual NBT (SNBT) parsing for the command-line editor.
//!
//! The parser accepts the commonly used Minecraft SNBT forms: quoted and bare
//! strings, numeric type suffixes, homogeneous lists, typed arrays and
//! compounds.  It intentionally produces the same owned [`Tag`] model as the
//! binary reader so callers can validate and edit values before touching a
//! document.

use crate::tag::{Tag, TagList, TagType};
use std::fmt;

const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnbtError {
    pub position: usize,
    pub message: String,
}

impl fmt::Display for SnbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.message, self.position)
    }
}

impl std::error::Error for SnbtError {}

/// Parse one complete SNBT value. Trailing whitespace is allowed; trailing
/// values are rejected.
pub fn parse(input: &str) -> Result<Tag, SnbtError> {
    let mut parser = Parser::new(input);
    let value = parser.parse_value(0)?;
    parser.skip_whitespace();
    if !parser.eof() {
        return Err(parser.error("unexpected trailing input"));
    }
    Ok(value)
}

/// Serialize a tag as compact, standard SNBT.
pub fn serialize(tag: &Tag) -> String {
    let mut output = String::new();
    write_tag(tag, &mut output);
    output
}

fn write_tag(tag: &Tag, output: &mut String) {
    match tag {
        Tag::End => output.push_str("0b"),
        Tag::Byte(value) => {
            output.push_str(&(*value as i8).to_string());
            output.push('b');
        }
        Tag::Short(value) => {
            output.push_str(&value.to_string());
            output.push('s');
        }
        Tag::Int(value) => output.push_str(&value.to_string()),
        Tag::Long(value) => {
            output.push_str(&value.to_string());
            output.push('L');
        }
        Tag::Float(value) => {
            output.push_str(&value.to_string());
            output.push('f');
        }
        Tag::Double(value) => {
            output.push_str(&value.to_string());
            output.push('d');
        }
        Tag::ByteArray(values) => {
            write_array("B", values.iter().map(|v| (*v as i8).to_string()), output)
        }
        Tag::IntArray(values) => write_array("I", values.iter().map(ToString::to_string), output),
        Tag::LongArray(values) => write_array("L", values.iter().map(|v| format!("{v}L")), output),
        Tag::String(value) => write_string(value, output),
        Tag::List(list) => {
            output.push('[');
            for (index, value) in list.items().iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_tag(value, output);
            }
            output.push(']');
        }
        Tag::Compound(compound) => {
            output.push('{');
            for (index, (key, value)) in compound.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_key(key, output);
                output.push(':');
                write_tag(value, output);
            }
            output.push('}');
        }
        // The binary writer also emits legacy short arrays as standard lists.
        Tag::ShortArray(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&value.to_string());
                output.push('s');
            }
            output.push(']');
        }
    }
}

fn write_array<T: ToString>(prefix: &str, values: impl Iterator<Item = T>, output: &mut String) {
    output.push('[');
    output.push_str(prefix);
    output.push(';');
    for (index, value) in values.enumerate() {
        if index > 0 {
            output.push(',');
        }
        if prefix == "B" {
            output.push_str(&value.to_string());
            output.push('b');
        } else {
            output.push_str(&value.to_string());
        }
    }
    output.push(']');
}

fn write_key(key: &str, output: &mut String) {
    if !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
    {
        output.push_str(key);
    } else {
        write_string(key, output);
    }
}

fn write_string(value: &str, output: &mut String) {
    output.push('"');
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch.is_control() => {
                use std::fmt::Write as _;
                let _ = write!(output, "\\u{:04x}", ch as u32);
            }
            ch => output.push(ch),
        }
    }
    output.push('"');
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, position: 0 }
    }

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

    fn error(&self, message: impl Into<String>) -> SnbtError {
        SnbtError {
            position: self.position,
            message: message.into(),
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.peek() {
            if !ch.is_whitespace() {
                break;
            }
            self.bump();
        }
    }

    fn consume(&mut self, expected: char) -> bool {
        self.skip_whitespace();
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: char) -> Result<(), SnbtError> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(self.error(format!("expected '{expected}'")))
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Tag, SnbtError> {
        self.skip_whitespace();
        let ch = self.peek().ok_or_else(|| self.error("expected a value"))?;
        match ch {
            '{' => self.parse_compound(depth),
            '[' => self.parse_bracket(depth),
            '"' | '\'' => self.parse_string().map(Tag::String),
            _ => self.parse_bare_value(),
        }
    }

    fn parse_compound(&mut self, depth: usize) -> Result<Tag, SnbtError> {
        enter_container(depth)?;
        self.expect('{')?;
        let mut compound = crate::TagCompound::new();
        loop {
            self.skip_whitespace();
            if self.consume('}') {
                break;
            }
            let key = self.parse_key()?;
            self.expect(':')?;
            let value = self.parse_value(depth + 1)?;
            compound.set(key, value);
            self.skip_whitespace();
            if self.consume('}') {
                break;
            }
            self.expect(',')?;
        }
        Ok(Tag::Compound(compound))
    }

    fn parse_key(&mut self) -> Result<String, SnbtError> {
        self.skip_whitespace();
        match self.peek() {
            Some('"') | Some('\'') => self.parse_string(),
            Some(_) => self.parse_bare(false),
            None => Err(self.error("expected a compound key")),
        }
    }

    fn parse_bracket(&mut self, depth: usize) -> Result<Tag, SnbtError> {
        enter_container(depth)?;
        self.expect('[')?;
        self.skip_whitespace();
        let array_type = match self.peek() {
            Some('B') => {
                self.bump();
                Some(TagType::ByteArray)
            }
            Some('I') => {
                self.bump();
                Some(TagType::IntArray)
            }
            Some('L') => {
                self.bump();
                Some(TagType::LongArray)
            }
            Some('S') => {
                self.bump();
                Some(TagType::ShortArray)
            }
            Some('F' | 'D') => {
                let kind = self.bump().expect("checked array marker");
                return Err(self.error(format!(
                    "typed array [{kind};] is not supported; use a list of numeric tags"
                )));
            }
            _ => None,
        };
        if let Some(array_type) = array_type {
            self.expect(';')?;
            return self.parse_array(array_type, depth + 1);
        }

        let mut list = TagList::new(TagType::Byte);
        let mut first = true;
        loop {
            self.skip_whitespace();
            if self.consume(']') {
                break;
            }
            let value = self.parse_value(depth + 1)?;
            if first {
                list = TagList::new(value.tag_type());
                first = false;
            } else if value.tag_type() != list.value_type() {
                return Err(self.error(format!(
                    "list elements must all be {}",
                    list.value_type().name()
                )));
            }
            list.items_mut().push(value);
            self.skip_whitespace();
            if self.consume(']') {
                break;
            }
            self.expect(',')?;
        }
        Ok(Tag::List(list))
    }

    fn parse_array(&mut self, kind: TagType, depth: usize) -> Result<Tag, SnbtError> {
        debug_assert!(depth > 0);
        let mut bytes = Vec::new();
        let mut shorts = Vec::new();
        let mut ints = Vec::new();
        let mut longs = Vec::new();
        loop {
            self.skip_whitespace();
            if self.consume(']') {
                break;
            }
            let value = self.parse_value(depth)?;
            match (kind, value) {
                (TagType::ByteArray, Tag::Byte(v)) => bytes.push(v),
                (TagType::ByteArray, Tag::Int(v)) if (-128..=127).contains(&v) => {
                    bytes.push(v as u8)
                }
                (TagType::ShortArray, Tag::Short(v)) => shorts.push(v),
                (TagType::ShortArray, Tag::Int(v)) if i16::try_from(v).is_ok() => {
                    shorts.push(v as i16)
                }
                (TagType::IntArray, Tag::Int(v)) => ints.push(v),
                (TagType::LongArray, Tag::Long(v)) => longs.push(v),
                (TagType::LongArray, Tag::Int(v)) => longs.push(i64::from(v)),
                _ => return Err(self.error(format!("invalid element for {}", kind.name()))),
            }
            self.skip_whitespace();
            if self.consume(']') {
                break;
            }
            self.expect(',')?;
        }
        Ok(match kind {
            TagType::ByteArray => Tag::ByteArray(bytes),
            TagType::ShortArray => Tag::List(TagList::with_items(
                TagType::Short,
                shorts.into_iter().map(Tag::Short).collect(),
            )),
            TagType::IntArray => Tag::IntArray(ints),
            TagType::LongArray => Tag::LongArray(longs),
            _ => unreachable!(),
        })
    }

    fn parse_string(&mut self) -> Result<String, SnbtError> {
        let quote = self.bump().expect("checked quote");
        let mut out = String::new();
        loop {
            let ch = self
                .bump()
                .ok_or_else(|| self.error("unterminated string"))?;
            if ch == quote {
                return Ok(out);
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let escaped = self
                .bump()
                .ok_or_else(|| self.error("unterminated escape"))?;
            match escaped {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'u' => out.push(self.parse_unicode_escape()?),
                _ => return Err(self.error(format!("invalid escape '\\{escaped}'"))),
            }
        }
    }

    fn parse_unicode_escape(&mut self) -> Result<char, SnbtError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let ch = self
                .bump()
                .ok_or_else(|| self.error("short unicode escape"))?;
            let digit = ch
                .to_digit(16)
                .ok_or_else(|| self.error("invalid unicode escape"))?;
            value = value * 16 + digit;
        }
        char::from_u32(value).ok_or_else(|| self.error("invalid unicode scalar"))
    }

    fn parse_bare_value(&mut self) -> Result<Tag, SnbtError> {
        let text = self.parse_bare(true)?;
        parse_scalar(&text).ok_or_else(|| self.error("invalid numeric value"))
    }

    fn parse_bare(&mut self, allow_colon: bool) -> Result<String, SnbtError> {
        self.skip_whitespace();
        let start = self.position;
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() || matches!(ch, ',' | '}' | ']') || (!allow_colon && ch == ':') {
                break;
            }
            self.bump();
        }
        if start == self.position {
            return Err(self.error("expected a bare value"));
        }
        Ok(self.input[start..self.position].to_string())
    }
}

fn enter_container(depth: usize) -> Result<(), SnbtError> {
    if depth >= MAX_DEPTH {
        Err(SnbtError {
            position: 0,
            message: format!("SNBT nesting exceeds {MAX_DEPTH} containers"),
        })
    } else {
        Ok(())
    }
}

fn parse_scalar(text: &str) -> Option<Tag> {
    let numeric = |value: &str| {
        value
            .strip_prefix(['+', '-'])
            .unwrap_or(value)
            .starts_with(|ch: char| ch.is_ascii_digit() || ch == '.')
    };
    if let Some(number) = text.strip_suffix('b') {
        if let Ok(value) = number.parse::<i8>() {
            return Some(Tag::Byte(value as u8));
        }
        if numeric(number) {
            return None;
        }
    }
    if let Some(number) = text.strip_suffix('s') {
        if let Ok(value) = number.parse::<i16>() {
            return Some(Tag::Short(value));
        }
        if numeric(number) {
            return None;
        }
    }
    if let Some(number) = text.strip_suffix('l').or_else(|| text.strip_suffix('L')) {
        if let Ok(value) = number.parse::<i64>() {
            return Some(Tag::Long(value));
        }
        if numeric(number) {
            return None;
        }
    }
    if let Some(number) = text.strip_suffix('f') {
        if let Ok(value) = number.parse::<f32>() {
            return Some(Tag::Float(value));
        }
        if numeric(number) {
            return None;
        }
    }
    if let Some(number) = text.strip_suffix('d') {
        if let Ok(value) = number.parse::<f64>() {
            return Some(Tag::Double(value));
        }
        if numeric(number) {
            return None;
        }
    }
    if text.contains(['.', 'e', 'E']) {
        if let Ok(value) = text.parse::<f64>() {
            return Some(Tag::Double(value));
        }
    }
    if let Ok(value) = text.parse::<i32>() {
        return Some(Tag::Int(value));
    }
    if numeric(text) {
        return None;
    }
    Some(Tag::String(text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_standard_snbt_and_round_trips_types() {
        let value = parse(
            r#"{text:"a\"b\n",key_with_space:{x:1b,short:2s,long:3L,float:1.5f,double:2.5d},list:[1,2],bytes:[B;-1b,2b],ints:[I;3,4],longs:[L;5L,6L]}"#,
        )
        .unwrap();
        let text = serialize(&value);
        assert!(text.contains("key_with_space:"), "{text}");
        assert!(text.contains("[B;-1b,2b]"), "{text}");
        assert_eq!(parse(&text).unwrap(), value);
    }

    #[test]
    fn serializes_legacy_short_arrays_as_standard_short_lists() {
        let value = Tag::ShortArray(vec![1, -2]);
        let text = serialize(&value);
        assert_eq!(text, "[1s,-2s]");
        assert_eq!(
            parse(&text).unwrap(),
            Tag::List(TagList::with_items(
                TagType::Short,
                vec![Tag::Short(1), Tag::Short(-2)]
            ))
        );
    }

    #[test]
    fn serializes_empty_containers_and_arrays() {
        for (tag, expected) in [
            (Tag::Compound(crate::TagCompound::new()), "{}"),
            (Tag::List(TagList::new(TagType::Byte)), "[]"),
            (Tag::ByteArray(Vec::new()), "[B;]"),
            (Tag::IntArray(Vec::new()), "[I;]"),
            (Tag::LongArray(Vec::new()), "[L;]"),
        ] {
            assert_eq!(serialize(&tag), expected);
            assert_eq!(parse(expected).unwrap(), tag);
        }
    }

    #[test]
    fn parses_scalar_suffixes_and_defaults() {
        assert_eq!(parse("1b").unwrap(), Tag::Byte(1));
        assert_eq!(parse("-1b").unwrap(), Tag::Byte(255));
        assert_eq!(parse("2s").unwrap(), Tag::Short(2));
        assert_eq!(parse("3").unwrap(), Tag::Int(3));
        assert_eq!(parse("4L").unwrap(), Tag::Long(4));
        assert_eq!(parse("1.5f").unwrap(), Tag::Float(1.5));
        assert_eq!(parse("2.5").unwrap(), Tag::Double(2.5));
        assert_eq!(
            parse("hello_world").unwrap(),
            Tag::String("hello_world".into())
        );
    }

    #[test]
    fn parses_quoted_strings_and_escapes() {
        assert_eq!(parse(r#""a\"b\n""#).unwrap(), Tag::String("a\"b\n".into()));
        assert_eq!(parse(r"'\u0041'").unwrap(), Tag::String("A".into()));
    }

    #[test]
    fn parses_compounds_lists_and_typed_arrays() {
        let value =
            parse(r#"{a:1b, nested:{text:"x"}, nums:[1,2,3], bytes:[B;1b,-1b], longs:[L;4L,5]}"#)
                .unwrap();
        let Tag::Compound(root) = value else {
            panic!("compound")
        };
        assert_eq!(root.get("a"), Some(&Tag::Byte(1)));
        assert_eq!(root.get("bytes"), Some(&Tag::ByteArray(vec![1, 255])));
        assert_eq!(root.get("longs"), Some(&Tag::LongArray(vec![4, 5])));
        let Tag::List(list) = root.get("nums").unwrap() else {
            panic!("list")
        };
        assert_eq!(list.items(), &[Tag::Int(1), Tag::Int(2), Tag::Int(3)]);
    }

    #[test]
    fn short_array_snbt_uses_standard_short_list() {
        let expected = Tag::List(TagList::with_items(
            TagType::Short,
            vec![Tag::Short(1), Tag::Short(2)],
        ));
        assert_eq!(parse("[S;1s,2s]").unwrap(), expected);
        assert_eq!(parse("[S;1,2]").unwrap(), expected);
        assert_eq!(parse("[1s,2s]").unwrap(), expected);
        assert_eq!(
            parse("[S;]").unwrap(),
            Tag::List(TagList::new(TagType::Short))
        );
    }

    #[test]
    fn accepts_empty_containers_and_trailing_commas() {
        assert_eq!(
            parse("{}").unwrap(),
            Tag::Compound(crate::TagCompound::new())
        );
        assert_eq!(parse("[B;]").unwrap(), Tag::ByteArray(Vec::new()));
        assert!(parse("{a:1,}").is_ok());
        assert!(parse("[1,2,]").is_ok());
    }

    #[test]
    fn rejects_bad_ranges_mixed_lists_and_trailing_input() {
        assert!(parse("128b").is_err());
        assert!(parse("[1,2s]").is_err());
        assert!(parse("{a:1} extra").is_err());
        assert!(parse(r#""unterminated"#).is_err());
    }

    #[test]
    fn rejects_unsupported_float_arrays_instead_of_silently_changing_type() {
        for input in ["[F;]", "[F;1.5f]", "[D;1.5]", "[D;1.5d,2.5d]"] {
            let error = parse(input).unwrap_err();
            assert!(
                error.message.contains("is not supported"),
                "{input}: {error}"
            );
        }
        assert_eq!(
            parse("[1.5f]").unwrap(),
            Tag::List(TagList::with_items(TagType::Float, vec![Tag::Float(1.5)]))
        );
    }
}
