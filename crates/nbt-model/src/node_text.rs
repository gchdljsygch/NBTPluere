use crate::{SharedTag, TagValue};
use nbt_format::numfmt::{format_g_f32, format_g_f64};
use nbt_text::{I18n, Key, Lang};

/// An owned label snapshot. Tree rows (including rows retained for animation)
/// can be rendered while a worker owns the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeText {
    Name(String),
    Tag {
        name: Option<String>,
        value: TagText,
    },
    File {
        name: String,
        root: String,
        entries: usize,
    },
    Chunk {
        x: i32,
        z: i32,
        world: Option<(i64, i64)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagText {
    Scalar(String),
    Entries(usize),
    Bytes(usize),
    Integers(usize),
    Shorts(usize),
    LongIntegers(usize),
}

impl NodeText {
    pub fn tag(name: Option<String>, tag: &SharedTag) -> Self {
        let value = match &*tag.borrow() {
            TagValue::Byte(v) => TagText::Scalar((*v as i8).to_string()),
            TagValue::Short(v) => TagText::Scalar(v.to_string()),
            TagValue::Int(v) => TagText::Scalar(v.to_string()),
            TagValue::Long(v) => TagText::Scalar(v.to_string()),
            TagValue::Float(v) => TagText::Scalar(format_g_f32(*v)),
            TagValue::Double(v) => TagText::Scalar(format_g_f64(*v)),
            TagValue::String(v) => TagText::Scalar(v.replace('\n', "¶")),
            TagValue::Compound(v) => TagText::Entries(v.len()),
            TagValue::List(v) => TagText::Entries(v.len()),
            TagValue::ByteArray(v) => TagText::Bytes(v.len()),
            TagValue::IntArray(v) => TagText::Integers(v.len()),
            TagValue::ShortArray(v) => TagText::Shorts(v.len()),
            TagValue::LongArray(v) => TagText::LongIntegers(v.len()),
        };
        Self::Tag { name, value }
    }

    pub fn render(&self, i18n: I18n) -> String {
        match self {
            Self::Name(name) => name.clone(),
            Self::Tag { name, value } => {
                let value = match value {
                    TagText::Scalar(s) => s.clone(),
                    TagText::Entries(n @ 1) => i18n.format(Key::OneEntry, &[n]),
                    TagText::Entries(n) => i18n.format(Key::Entries, &[n]),
                    TagText::Bytes(n) => i18n.format(Key::Bytes, &[n]),
                    TagText::Integers(n) => i18n.format(Key::Integers, &[n]),
                    TagText::Shorts(n) => i18n.format(Key::Shorts, &[n]),
                    TagText::LongIntegers(n) => i18n.format(Key::LongIntegers, &[n]),
                };
                match name {
                    Some(name) => i18n.format(Key::NamedValue, &[name, &value]),
                    None => value,
                }
            }
            Self::File {
                name,
                root,
                entries,
            } if root.is_empty() => i18n.format(Key::FileEntries, &[name, entries]),
            Self::File {
                name,
                root,
                entries,
            } => i18n.format(Key::NamedFileEntries, &[name, root, entries]),
            Self::Chunk {
                x,
                z,
                world: Some((wx, wz)),
            } => i18n.format(Key::ChunkWorldPosition, &[x, z, wx, wz]),
            Self::Chunk { x, z, world: None } => i18n.format(Key::ChunkPosition, &[x, z]),
        }
    }

    /// The original natural comparer used the full English display string.
    pub fn node_sort_key(&self) -> String {
        self.render(I18n::new(Lang::En))
    }
}
