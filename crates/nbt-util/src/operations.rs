use crate::options::{Command, Options};
use crate::output::emit_line;
use nbt_model::format::{json, snbt, Tag};
use nbt_model::shared::{shared_to_tag, tag_to_shared, tag_type};
use nbt_model::store::{parse_tag_text, NodeKind};
use nbt_model::{
    default_tag_shared, NodeId, NodeStore, PathSegment, TagPath, TagPathError, TagType,
};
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

fn tag_type_key(tag_type: TagType) -> Option<&'static str> {
    match tag_type {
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
    }
}

fn type_key(store: &NodeStore, id: NodeId) -> Option<&'static str> {
    match store.kind(id) {
        NodeKind::Tag { .. } => store.tag_type_of(id).and_then(tag_type_key),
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
    text
}

fn print_owned_tag(tag: &Tag, options: &Options, i18n: I18n) -> String {
    let Some(key) = tag_type_key(tag.tag_type()) else {
        return String::new();
    };
    let shared = tag_to_shared(tag);
    let text = nbt_model::NodeText::tag(None, &shared).render(i18n);
    let text = if options.show_types {
        format!("<{key}> {text}")
    } else {
        text
    };
    text
}

fn emit(options: &mut Options, text: &str) {
    emit_line(options, text);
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
            if options.tag_path.is_some() {
                store.document_root_tag(id).is_some()
            } else {
                store.is_tag_node(id) && store.can_edit_node(id) && !is_array_node(store, id)
            }
        }
        Command::SetList => store.tag_type_of(id) == Some(TagType::List),
        Command::Set | Command::Remove | Command::Create | Command::Merge => {
            store.document_root_tag(id).is_some()
        }
        Command::Json => {
            store.is_tag_node(id) || matches!(store.kind(id), NodeKind::NbtFile { .. })
        }
        Command::None | Command::Help | Command::DeleteFile => false,
    }
}

pub(super) fn process(
    store: &mut NodeStore,
    id: NodeId,
    options: &mut Options,
    i18n: I18n,
) -> Result<(), OperationError> {
    match options.command {
        Command::Print => {
            let path = TagPath::parse(options.tag_path.as_deref().unwrap_or("$"))
                .map_err(|error| OperationError::Message(error.to_string()))?;
            match select_tag_path_node(store, id, &path, i18n) {
                Ok(selected) => {
                    emit(options, &print_node(store, selected, options, i18n));
                    if store.is_container_type(selected) {
                        let children = store.children(selected).to_vec();
                        for child in children {
                            emit(
                                options,
                                &format!(" | {}", print_node(store, child, options, i18n)),
                            );
                        }
                    }
                }
                Err(_) => {
                    let root = store
                        .document_root_tag(id)
                        .ok_or(OperationError::NoTagRoot)?;
                    let tag = path
                        .resolve_owned(&shared_to_tag(&root))
                        .map_err(|error| OperationError::Message(error.to_string()))?;
                    emit(options, &print_owned_tag(&tag, options, i18n));
                }
            }
            Ok(())
        }
        Command::PrintTree => {
            let path = TagPath::parse(options.tag_path.as_deref().unwrap_or("$"))
                .map_err(|error| OperationError::Message(error.to_string()))?;
            match select_tag_path_node(store, id, &path, i18n) {
                Ok(selected) => print_subtree(store, selected, "", true, options, i18n),
                Err(_) => {
                    let root = store
                        .document_root_tag(id)
                        .ok_or(OperationError::NoTagRoot)?;
                    let tag = path
                        .resolve_owned(&shared_to_tag(&root))
                        .map_err(|error| OperationError::Message(error.to_string()))?;
                    emit(
                        options,
                        &format!(" + {}", print_owned_tag(&tag, options, i18n)),
                    );
                }
            }
            Ok(())
        }
        Command::SetValue => {
            let Some(value) = options.values.first() else {
                return Err(OperationError::MissingValue);
            };
            if let Some(tag_path) = options.tag_path.as_deref() {
                let path = TagPath::parse(tag_path)
                    .map_err(|error| OperationError::Message(error.to_string()))?;
                let root = store
                    .document_root_tag(id)
                    .ok_or(OperationError::NoTagRoot)?;
                let mut root_tag = shared_to_tag(&root);
                let selected = path
                    .resolve_owned(&root_tag)
                    .map_err(|error| OperationError::Message(error.to_string()))?;
                let selected_shared = tag_to_shared(&selected);
                if !parse_tag_text(&selected_shared, value) {
                    return Err(OperationError::InvalidTagValue);
                }
                path.replace(&mut root_tag, shared_to_tag(&selected_shared))
                    .map_err(|error| OperationError::Message(error.to_string()))?;
                store
                    .replace_document_root_tag(id, tag_to_shared(&root_tag))
                    .map_err(|error| OperationError::Message(error.render(i18n)))?;
                Ok(())
            } else {
                store
                    .parse_tag_value(id, value)
                    .then_some(())
                    .ok_or(OperationError::InvalidTagValue)
            }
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
            let json_text = json_export_text(store, id)?;

            if options.simulate {
                emit(options, &json_text);
                return Ok(());
            }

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
        Command::None | Command::Help | Command::DeleteFile => Err(OperationError::NoCommand),
    }
}

pub(super) fn json_export_text(
    store: &mut NodeStore,
    id: NodeId,
) -> Result<String, OperationError> {
    if let Some(tag) = store.tag_for_json(id) {
        return Ok(json::serialize(&tag));
    }
    if !matches!(store.kind(id), NodeKind::NbtFile { .. }) {
        return Err(OperationError::JsonUnsupported);
    }
    store.expand(id).map_err(|_| OperationError::ExpandNbt)?;
    let mut root = nbt_model::format::TagCompound::new();
    let children = store.children(id).to_vec();
    for child in children {
        if let Some(tag) = store.tag_for_json(child) {
            let name = store.node_name(child).unwrap_or_default();
            let _ = root.add(name, tag);
        }
    }
    Ok(json::serialize(&Tag::Compound(root)))
}

fn select_tag_path_node(
    store: &mut NodeStore,
    id: NodeId,
    path: &TagPath,
    i18n: I18n,
) -> Result<NodeId, OperationError> {
    let mut selected = id;
    for segment in &path.segments {
        match segment {
            PathSegment::Key(key) => {
                store
                    .expand(selected)
                    .map_err(|error| OperationError::Message(error.render(i18n)))?;
                selected = store
                    .children(selected)
                    .iter()
                    .copied()
                    .find(|child| store.node_path_name(*child) == key.as_str())
                    .ok_or_else(|| OperationError::Message(TagPathError::NotFound.to_string()))?;
            }
            PathSegment::Index(index) => {
                if store.tag_type_of(selected) != Some(TagType::List) {
                    return Err(OperationError::Message(
                        TagPathError::TypeMismatch.to_string(),
                    ));
                }
                store
                    .expand(selected)
                    .map_err(|error| OperationError::Message(error.render(i18n)))?;
                selected = store
                    .children(selected)
                    .get(*index)
                    .copied()
                    .ok_or_else(|| {
                        OperationError::Message(TagPathError::IndexOutOfRange.to_string())
                    })?;
            }
            PathSegment::IndexFromEnd(offset) => {
                if store.tag_type_of(selected) != Some(TagType::List) {
                    return Err(OperationError::Message(
                        TagPathError::TypeMismatch.to_string(),
                    ));
                }
                store
                    .expand(selected)
                    .map_err(|error| OperationError::Message(error.render(i18n)))?;
                let index = store
                    .children(selected)
                    .len()
                    .checked_sub(*offset)
                    .ok_or_else(|| {
                        OperationError::Message(TagPathError::IndexOutOfRange.to_string())
                    })?;
                selected = store
                    .children(selected)
                    .get(index)
                    .copied()
                    .ok_or_else(|| {
                        OperationError::Message(TagPathError::IndexOutOfRange.to_string())
                    })?;
            }
            PathSegment::Append => {
                return Err(OperationError::Message(TagPathError::NotFound.to_string()));
            }
        }
    }
    Ok(selected)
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
            path.replace_or_create(&mut root_tag, value)
                .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        Command::Remove => {
            path.remove(&mut root_tag)
                .map_err(|error| OperationError::Message(error.to_string()))?;
        }
        Command::Create => {
            if !path.is_root() && (options.overwrite || options.root_name.is_some()) {
                return Err(OperationError::Message(
                    "--overwrite and --root-name require the root tag path '$'".to_string(),
                ));
            }
            let value = snbt::parse(options.values.first().ok_or(OperationError::MissingSnbt)?)
                .map_err(|error| OperationError::Message(error.to_string()))?;
            if path.is_root() {
                if !matches!(value, Tag::Compound(_)) {
                    return Err(OperationError::Message(
                        TagPathError::NotCompound.to_string(),
                    ));
                }
                if !options.overwrite
                    && !matches!(&root_tag, Tag::Compound(compound) if compound.is_empty())
                {
                    return Err(OperationError::Message(
                        TagPathError::AlreadyExists.to_string(),
                    ));
                }
                root_tag = value;
            } else {
                if matches!(path.resolve(&root_tag), Ok(Tag::List(_))) {
                    let mut append = path.clone();
                    append.segments.push(PathSegment::Append);
                    append.create(&mut root_tag, value)
                } else {
                    path.create(&mut root_tag, value)
                }
                .map_err(|error| OperationError::Message(error.to_string()))?;
            }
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
    if options.command == Command::Create && path.is_root() {
        if let Some(compression) = options.compression {
            store.set_document_compression(id, compression);
        }
        if let Some(name) = &options.root_name {
            store.set_document_root_name(id, name.clone());
        }
    }
    Ok(())
}

fn print_subtree(
    store: &mut NodeStore,
    id: NodeId,
    indent: &str,
    last: bool,
    options: &mut Options,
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
