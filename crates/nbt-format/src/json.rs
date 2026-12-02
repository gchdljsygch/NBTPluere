//! Substrate's `JSONSerializer`, used by `NBTUtil --json`.
//!
//! The output is deliberately not pretty-printed in a conventional way: the
//! original serializer emits a leading newline for every non-empty container,
//! indents with tabs, uses `[ ]` for empty arrays, and does **not** escape
//! backslashes (only quotes and control characters).  The exact shape is
//! reproduced here so existing scripts that parse the output keep working.

use crate::numfmt::{format_g_f32, format_g_f64};
use crate::tag::{Tag, TagList, TagType};

/// `Environment.NewLine`: CRLF on Windows, LF elsewhere.
pub fn newline() -> &'static str {
    if cfg!(windows) {
        "\r\n"
    } else {
        "\n"
    }
}

/// `JSONSerializer.Serialize(tag)`
pub fn serialize(tag: &Tag) -> String {
    let mut out = String::new();
    match tag {
        Tag::Compound(compound) => serialize_compound(compound, &mut out, 0),
        Tag::List(list) => serialize_list(list, &mut out, 0),
        Tag::ByteArray(data) => serialize_byte_array(data, &mut out),
        Tag::IntArray(data) => serialize_int_array(data, &mut out),
        other => serialize_scalar(other, &mut out),
    }
    out
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push('\t');
    }
}

fn add_line(out: &mut String, line: &str, level: usize) {
    indent(out, level);
    out.push_str(line);
    out.push_str(newline());
}

fn add(out: &mut String, text: &str, level: usize) {
    indent(out, level);
    out.push_str(text);
}

fn serialize_compound(compound: &crate::compound::TagCompound, out: &mut String, level: usize) {
    if compound.is_empty() {
        out.push_str("{ }");
        return;
    }

    out.push_str(newline());
    add_line(out, "{", level);

    let mut first = true;
    for (key, value) in compound.iter() {
        if !first {
            out.push(',');
            out.push_str(newline());
        }

        // Keys are not escaped by the original serializer.
        add(out, &format!("\"{}\": ", key), level + 1);

        match value {
            Tag::Compound(child) => serialize_compound(child, out, level + 1),
            Tag::List(list) => serialize_list(list, out, level + 1),
            Tag::ByteArray(data) => serialize_byte_array(data, out),
            Tag::IntArray(data) => serialize_int_array(data, out),
            other => serialize_scalar(other, out),
        }

        first = false;
    }

    out.push_str(newline());
    add(out, "}", level);
}

fn serialize_list(list: &TagList, out: &mut String, level: usize) {
    if list.is_empty() {
        out.push_str("[ ]");
        return;
    }

    out.push_str(newline());
    add_line(out, "[", level);

    let mut first = true;
    for item in list.items() {
        if !first {
            out.push(',');
        }

        match item {
            Tag::Compound(child) => serialize_compound(child, out, level + 1),
            Tag::List(child) => serialize_list(child, out, level + 1),
            other => {
                if !first {
                    out.push_str(newline());
                }
                indent(out, level + 1);
                match other {
                    Tag::IntArray(data) => serialize_int_array(data, out),
                    Tag::ByteArray(data) => serialize_byte_array(data, out),
                    scalar => serialize_scalar(scalar, out),
                }
            }
        }

        first = false;
    }

    out.push_str(newline());
    add(out, "]", level);
}

fn serialize_byte_array(data: &[u8], out: &mut String) {
    if data.is_empty() {
        out.push_str("[ ]");
        return;
    }
    out.push_str("[ ");
    for (index, byte) in data.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&byte.to_string());
    }
    out.push_str(" ]");
}

fn serialize_int_array(data: &[i32], out: &mut String) {
    if data.is_empty() {
        out.push_str("[ ]");
        return;
    }
    out.push_str("[ ");
    for (index, value) in data.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&value.to_string());
    }
    out.push_str(" ]");
}

fn serialize_scalar(tag: &Tag, out: &mut String) {
    match tag {
        Tag::String(value) => {
            out.push('"');
            out.push_str(&escape(value));
            out.push('"');
        }
        Tag::Byte(value) => out.push_str(&value.to_string()),
        Tag::Short(value) => out.push_str(&value.to_string()),
        Tag::Int(value) => out.push_str(&value.to_string()),
        Tag::Long(value) => out.push_str(&value.to_string()),
        Tag::Float(value) => out.push_str(&format_g_f32(*value)),
        Tag::Double(value) => out.push_str(&format_g_f64(*value)),
        Tag::ByteArray(data) => out.push_str(&base64_encode(data)),
        Tag::End => {}
        Tag::List(list) => {
            let mut nested = String::new();
            serialize_list(list, &mut nested, 0);
            out.push_str(&nested);
        }
        Tag::Compound(compound) => {
            let mut nested = String::new();
            serialize_compound(compound, &mut nested, 0);
            out.push_str(&nested);
        }
        Tag::IntArray(_) | Tag::LongArray(_) | Tag::ShortArray(_) => {}
    }
}

/// `JSONSerializer.Escape`: control characters become `\uXXXX` (4 lowercase
/// hex digits of the low byte), quotes are escaped, backslashes are not.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if (ch as u32) < 0x20 {
            out.push_str(&format!("\\u{:04x}", (ch as u32) & 0xFF));
        } else if ch == '"' {
            out.push_str("\\\"");
        } else {
            out.push(ch);
        }
    }
    out
}

/// `Convert.ToBase64String`
fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3F] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3F] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Serialize a tag with a chosen newline (tests use this to be platform
/// independent).
pub fn serialize_with_newline(tag: &Tag, line_ending: &str) -> String {
    if line_ending == newline() {
        return serialize(tag);
    }
    serialize(tag).replace(newline(), line_ending)
}

/// Substrate's serializer ignores append-tag types it does not know by
/// producing an empty string; this helper documents the mapping used by
/// [`serialize`].
pub fn is_serializable(tag: &Tag) -> bool {
    !matches!(
        tag.tag_type(),
        TagType::End | TagType::LongArray | TagType::ShortArray
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::TagCompound;
    use crate::io::NbtTree;

    fn nl() -> &'static str {
        newline()
    }

    #[test]
    fn empty_containers() {
        let compound = Tag::Compound(TagCompound::new());
        assert_eq!(serialize(&compound), "{ }");
        let list = Tag::List(TagList::new(TagType::Int));
        assert_eq!(serialize(&list), "[ ]");
        let bytes = Tag::ByteArray(Vec::new());
        assert_eq!(serialize(&bytes), "[ ]");
    }

    #[test]
    fn compound_with_scalar() {
        let mut compound = TagCompound::new();
        compound.add("a", Tag::Int(1));
        let tag = Tag::Compound(compound);
        assert_eq!(
            serialize(&tag),
            format!("{nl}{{{nl}\t\"a\": 1{nl}}}", nl = nl())
        );
    }

    #[test]
    fn nested_list_shape() {
        let mut list = TagList::new(TagType::Int);
        list.add(Tag::Int(1));
        list.add(Tag::Int(2));
        let mut compound = TagCompound::new();
        compound.add("x", Tag::List(list));
        let tag = Tag::Compound(compound);
        assert_eq!(
            serialize(&tag),
            format!("{0}{{{0}\t\"x\": {0}\t[{0}\t\t1,{0}\t\t2{0}\t]{0}}}", nl())
        );
    }

    #[test]
    fn compound_inside_list() {
        let mut inner = TagCompound::new();
        inner.add("k", Tag::String("v".into()));
        let mut list = TagList::new(TagType::Compound);
        list.add(Tag::Compound(inner));
        let tag = Tag::List(list);
        assert_eq!(
            serialize(&tag),
            format!("{0}[{0}{0}\t{{{0}\t\t\"k\": \"v\"{0}\t}}{0}]", nl())
        );
    }

    #[test]
    fn string_escape_matches_original() {
        let tag = Tag::String("a\"b\nc\\d".into());
        // Backslash is not escaped; newline becomes \u000a; quote becomes \".
        assert_eq!(serialize(&tag), "\"a\\\"b\\u000ac\\d\"");
    }

    #[test]
    fn byte_values_are_unsigned() {
        let tag = Tag::Byte(255);
        assert_eq!(serialize(&tag), "255");
    }

    #[test]
    fn base64_for_top_level_byte_array_scalar_path() {
        // SerializeScaler is used for byte arrays appearing where Substrate's
        // switch routes them; verify the encoder itself.
        assert_eq!(base64_encode(b"abc"), "YWJj");
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_encode(b"a"), "YQ==");
    }

    #[test]
    fn tree_json_is_deterministic() {
        let mut root = TagCompound::new();
        root.add("b", Tag::Byte(1));
        root.add("a", Tag::Short(2));
        let tree = NbtTree::with_root("", root);
        let json = serialize(&Tag::Compound(tree.root.clone().unwrap()));
        assert!(json.starts_with(&format!("{}{{", nl())));
        let first = json.find("\"b\"").unwrap();
        let second = json.find("\"a\"").unwrap();
        assert!(first < second);
    }
}
