use crate::options::{Command, Options};
use crate::output::out_line;
use nbt_model::format::{json, snbt, Tag};
use nbt_model::shared::{tag_to_shared, tag_type};
use nbt_model::store::{parse_tag_text, NodeKind};
use nbt_model::{default_tag_shared, NodeId, NodeStore, PathSegment, TagPath, TagType};
use nbt_text::{I18n, Key};
use std::io::Write;

#[derive(Debug)]
pub(super) enum OperationError {
    MissingValue,
    InvalidTagValue,
    ClearList,
    NotList,
    InvalidListElement(String),
    AppendList,
    MissingJsonPath,
    ExpandNbt,
    JsonUnsupported,
    NoCommand,
    NoTagRoot,
    MissingSnbt,
    Message(String),
}

impl OperationError {
    pub(super) fn render(&self, i18n: I18n) -> String {
        match self {
            Self::MissingValue => i18n.text(Key::CliMissingValue).into(),
            Self::InvalidTagValue => i18n.text(Key::CliInvalidTagValue).into(),
            Self::ClearList => i18n.text(Key::CliClearList).into(),
            Self::NotList => i18n.text(Key::CliNotList).into(),
            Self::InvalidListElement(value) => i18n.format(Key::CliInvalidListElement, &[value]),
            Self::AppendList => i18n.text(Key::CliAppendList).into(),
            Self::MissingJsonPath => i18n.text(Key::CliMissingJsonPath).into(),
            Self::ExpandNbt => i18n.text(Key::CliExpandNbt).into(),
            Self::JsonUnsupported => i18n.text(Key::CliJsonUnsupported).into(),
            Self::NoCommand => i18n.text(Key::CliNoCommand).into(),
            Self::NoTagRoot => i18n.text(Key::CliNoTagRoot).into(),
            Self::MissingSnbt => i18n.text(Key::CliMissingSnbt).into(),
            Self::Message(message) => message.clone(),
        }
    }
}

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

fn print_node(store: &NodeStore, id: NodeId, options: &Options, i18n: I18n) -> String {
    let Some(key) = type_key(store, id) else {
        return String::new();
    };
    let text = if options.show_types {
        format!("<{key}> {}", store.node_text(id).render(i18n))
    } else {
        store.node_text(id).render(i18n)
    };
    truncate_output(&text, options.max_output)
}

fn truncate_output(text: &str, limit: Option<usize>) -> String {
    let Some(limit) = limit.filter(|limit| *limit > 0) else {
        return text.to_string();
    };
    if text.chars().count() <= limit {
        return text.to_string();
    }
    if limit <= 3 {
        return ".".repeat(limit);
    }
    let mut out = text.chars().take(limit - 3).collect::<String>();
    out.push_str("...");
    out
}

fn emit(options: &Options, text: &str) {
    if !options.machine_json {
        out_line(text);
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
        Command::Set | Command::Remove | Command::Create | Command::Merge => {
            store.document_root_tag(id).is_some()
        }
        Command::Json => {
            store.is_tag_node(id) || matches!(store.kind(id), NodeKind::NbtFile { .. })
        }
        Command::None | Command::Help => false,
    }
}

pub(super) fn process(
    store: &mut NodeStore,
    id: NodeId,
    options: &Options,
    i18n: I18n,
) -> Result<(), OperationError> {
    match options.command {
        Command::Print => {
            emit(options, &print_node(store, id, options, i18n));
            if store.is_container_type(id) {
                let children = store.children(id).to_vec();
                for child in children {
                    emit(
                        options,
                        &format!(" | {}", print_node(store, child, options, i18n)),
                    );
                }
            }
            Ok(())
        }
        Command::PrintTree => {
            print_subtree(store, id, "", true, options, i18n);
            Ok(())
        }
        Command::SetValue => {
            let Some(value) = options.values.first() else {
                return Err(OperationError::MissingValue);
            };
            store
                .parse_tag_value(id, value)
                .then_some(())
                .ok_or(OperationError::InvalidTagValue)
        }
        Command::SetList => {
            if !store.clear_list(id) && store.tag_count(id) > 0 {
                return Err(OperationError::ClearList);
            }
            let Some(value_type) = store.list_value_type(id) else {
                return Err(OperationError::NotList);
            };
            for value in &options.values {
                let tag = default_tag_shared(value_type);
                if !parse_tag_text(&tag, value) {
                    return Err(OperationError::InvalidListElement(value.clone()));
                }
                if !store.append_list_tag(id, tag) {
                    return Err(OperationError::AppendList);
                }
            }
            Ok(())
        }
        Command::Set | Command::Remove | Command::Create | Command::Merge => {
            apply_tag_command(store, id, options, i18n)
        }
        Command::Json => {
            let Some(json_path) = options.values.first() else {
                return Err(OperationError::MissingJsonPath);
            };
            let json_text = if let Some(tag) = store.tag_for_json(id) {
                json::serialize(&tag)
            } else if matches!(store.kind(id), NodeKind::NbtFile { .. }) {
                if store.expand(id).is_err() {
                    return Err(OperationError::ExpandNbt);
                }
                let mut root = nbt_model::format::TagCompound::new();
                let children = store.children(id).to_vec();
                for child in children {
                    if let Some(tag) = store.tag_for_json(child) {
                        let name = store.node_name(child).unwrap_or_default();
                        let _ = root.add(name, tag);
                    }
                }
                json::serialize(&Tag::Compound(root))
            } else {
                return Err(OperationError::JsonUnsupported);
            };

            // Preserve the original File.OpenWrite behaviour: do not truncate.
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(json_path)
                .map_err(|error| OperationError::Message(error.to_string()))?;
            file.write_all(json_text.as_bytes())
                .map_err(|error| OperationError::Message(error.to_string()))
        }
        Command::None | Command::Help => Err(OperationError::NoCommand),
    }
}

fn apply_tag_command(
    store: &mut NodeStore,
    id: NodeId,
    options: &Options,
    i18n: I18n,
) -> Result<(), OperationError> {
    let path = TagPath::parse(options.tag_path.as_deref().unwrap_or("$"))
        .map_err(|error| OperationError::Message(error.to_string()))?;
    let root = store
        .document_root_tag(id)
        .ok_or(OperationError::NoTagRoot)?;
    let mut root_tag = nbt_model::shared_to_tag(&root);

    match options.command {
        Command::Set => {
            let value = snbt::parse(options.values.first().ok_or(OperationError::MissingSnbt)?)
                .map_err(|error| OperationError::Message(error.to_string()))?;
            path.replace(&mut root_tag, value)
                .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        Command::Remove => {
            path.remove(&mut root_tag)
                .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        Command::Create => {
            let value = snbt::parse(options.values.first().ok_or(OperationError::MissingSnbt)?)
                .map_err(|error| OperationError::Message(error.to_string()))?;
            if matches!(path.resolve(&root_tag), Ok(Tag::List(_))) {
                let mut append = path.clone();
                append.segments.push(PathSegment::Append);
                append.create(&mut root_tag, value)
            } else {
                path.create(&mut root_tag, value)
            }
            .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        Command::Merge => {
            let value = snbt::parse(options.values.first().ok_or(OperationError::MissingSnbt)?)
                .map_err(|error| OperationError::Message(error.to_string()))?;
            path.merge(&mut root_tag, value)
                .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        _ => unreachable!(),
    }

    store
        .replace_document_root_tag(id, tag_to_shared(&root_tag))
        .map_err(|error| OperationError::Message(error.render(i18n)))?;
    Ok(())
}

fn print_subtree(
    store: &mut NodeStore,
    id: NodeId,
    indent: &str,
    last: bool,
    options: &Options,
    i18n: I18n,
) {
    emit(
        options,
        &format!("{indent} + {}", print_node(store, id, options, i18n)),
    );
    let indent = format!("{indent}{}", if last { "  " } else { " |" });
    let _ = store.expand(id);
    let children = store.children(id).to_vec();
    let count = children.len();
    for (index, child) in children.iter().copied().enumerate() {
        print_subtree(store, child, &indent, index + 1 == count, options, i18n);
    }
}
