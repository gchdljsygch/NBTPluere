use crate::options::{Command, Options};
use crate::output::out_line;
use nbt_model::format::{json, Tag};
use nbt_model::shared::tag_type;
use nbt_model::store::{parse_tag_text, NodeKind};
use nbt_model::{default_tag_shared, NodeId, NodeStore, TagType};
use nbt_text::I18n;
use std::io::Write;

fn type_key(store: &NodeStore, id: NodeId) -> Option<&'static str> {
    match store.kind(id) {
        NodeKind::Tag { tag } => match tag_type(tag) {
            TagType::Byte => Some("b"),
            TagType::Short => Some("s"),
            TagType::Int => Some("i"),
            TagType::Long => Some("l"),
            TagType::Float => Some("f"),
            TagType::Double => Some("d"),
            TagType::String => Some("T"),
            TagType::ByteArray => Some("B"),
            TagType::IntArray => Some("I"),
            TagType::ShortArray => Some("S"),
            TagType::LongArray => Some("L"),
            TagType::List => Some("L"),
            TagType::Compound => Some("C"),
            TagType::End => None,
        },
        NodeKind::NbtFile { .. } => Some("N"),
        NodeKind::RegionFile { .. } => Some("R"),
        NodeKind::RegionChunk { .. } => Some("r"),
        NodeKind::CubicRegion { .. } => Some("R"),
        NodeKind::Directory { .. } => Some("/"),
    }
}

fn print_node(store: &NodeStore, id: NodeId, show_types: bool, i18n: I18n) -> String {
    let Some(key) = type_key(store, id) else {
        return String::new();
    };
    if show_types {
        format!("<{key}> {}", store.node_text(id).render(i18n))
    } else {
        store.node_text(id).render(i18n)
    }
}

fn is_array_node(store: &NodeStore, id: NodeId) -> bool {
    match store.kind(id) {
        NodeKind::Tag { tag } => matches!(
            tag_type(tag),
            TagType::ByteArray | TagType::IntArray | TagType::ShortArray | TagType::LongArray
        ),
        _ => false,
    }
}

pub(super) fn can_process(store: &NodeStore, id: NodeId, options: &Options) -> bool {
    match options.command {
        Command::Print | Command::PrintTree => true,
        Command::SetValue => {
            store.is_tag_node(id) && store.can_edit_node(id) && !is_array_node(store, id)
        }
        Command::SetList => store.tag_type_of(id) == Some(TagType::List),
        Command::Json => {
            store.is_tag_node(id) || matches!(store.kind(id), NodeKind::NbtFile { .. })
        }
        Command::None | Command::Help => false,
    }
}

pub(super) fn process(store: &mut NodeStore, id: NodeId, options: &Options, i18n: I18n) -> bool {
    match options.command {
        Command::Print => {
            out_line(&print_node(store, id, options.show_types, i18n));
            if store.is_container_type(id) {
                let children = store.children(id).to_vec();
                for child in children {
                    out_line(&format!(
                        " | {}",
                        print_node(store, child, options.show_types, i18n)
                    ));
                }
            }
            true
        }
        Command::PrintTree => {
            print_subtree(store, id, "", true, options.show_types, i18n);
            true
        }
        Command::SetValue => {
            let Some(value) = options.values.first() else {
                return false;
            };
            store.parse_tag_value(id, value)
        }
        Command::SetList => {
            if !store.clear_list(id) && store.tag_count(id) > 0 {
                return false;
            }
            let Some(value_type) = store.list_value_type(id) else {
                return false;
            };
            for value in &options.values {
                let tag = default_tag_shared(value_type);
                if !parse_tag_text(&tag, value) {
                    return false;
                }
                if !store.append_list_tag(id, tag) {
                    return false;
                }
            }
            true
        }
        Command::Json => {
            let Some(json_path) = options.values.first() else {
                return false;
            };
            let json_text = if let Some(tag) = store.tag_for_json(id) {
                json::serialize(&tag)
            } else if matches!(store.kind(id), NodeKind::NbtFile { .. }) {
                if store.expand(id).is_err() {
                    return false;
                }
                let mut root = nbt_model::format::TagCompound::new();
                let children = store.children(id).to_vec();
                for child in children {
                    if let Some(tag) = store.tag_for_json(child) {
                        let name = store.node_name(child).unwrap_or_default();
                        // Dictionary.Add would throw on duplicates; skip them.
                        let _ = root.add(name, tag);
                    }
                }
                json::serialize(&Tag::Compound(root))
            } else {
                return false;
            };

            // File.OpenWrite does not truncate an existing file.
            let mut file = match std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(json_path)
            {
                Ok(file) => file,
                Err(_) => return false,
            };
            if file.write_all(json_text.as_bytes()).is_err() {
                return false;
            }
            true
        }
        Command::None | Command::Help => false,
    }
}

fn print_subtree(
    store: &mut NodeStore,
    id: NodeId,
    indent: &str,
    last: bool,
    show_types: bool,
    i18n: I18n,
) {
    out_line(&format!(
        "{indent} + {}",
        print_node(store, id, show_types, i18n)
    ));
    let indent = format!("{indent}{}", if last { "  " } else { " |" });
    let _ = store.expand(id);
    let children = store.children(id).to_vec();
    let count = children.len();
    for (index, child) in children.iter().copied().enumerate() {
        print_subtree(store, child, &indent, index + 1 == count, show_types, i18n);
    }
}
