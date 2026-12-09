//! `NBTUtil` — command line NBT query/editor.
//!
//! Legacy NDesk-style options and text output remain the default. New SNBT
//! commands, tag-only paths and JSON machine output are opt-in.

mod operations;
mod options;
mod output;

use nbt_model::format::{
    delete_file_with_options, BackupPolicy, ByteOrder, CompressionType, NbtError, NbtTree,
    SaveOptions, Tag,
};
use nbt_model::{
    shared_to_tag, tree_from_shared, tree_to_shared, NbtPathEnumerator, NodeId, NodeKind,
    NodeStore, TagPath,
};
use nbt_text::{I18n, Key};
use operations::{can_process, process};
use options::{options_valid, parse_options, Command};
use output::{out_line, print_help, print_usage};
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
}

fn run(args: &[String]) -> i32 {
    let i18n = I18n::default();
    let agent_requested = args.iter().any(|arg| {
        let name = arg.trim_start_matches('-').trim_start_matches('/');
        matches!(name.split(['=', ':']).next(), Some("agent"))
    });
    let machine_requested = agent_requested
        || args
            .iter()
            .any(|arg| matches!(arg.as_str(), "--machine-json" | "--json-machine"));
    let friendly_requested = args.iter().any(|arg| arg == "--friendly-errors");
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let message = error.render(i18n);
            if machine_requested {
                return print_machine_error_with_agent(
                    agent_requested,
                    "invalid_options",
                    &message,
                    2,
                );
            }
            if friendly_requested {
                eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
            } else {
                eprintln!("{}", i18n.format(Key::CliException, &[&message]));
            }
            return 2;
        }
    };

    if options.command == Command::Help {
        if options.machine_json {
            let mut result = json!({"ok": true, "command": "help"});
            add_agent_mode(&mut result, options.agent);
            out_line(&result.to_string());
        } else {
            print_help(i18n);
        }
        return 0;
    }

    let Some(path) = options.path.as_deref() else {
        if options.machine_json {
            return print_machine_error_for_options(
                &options,
                "missing_path",
                i18n.text(Key::CliNeedPath),
                1,
            );
        }
        print_usage(i18n, Key::CliNeedPath);
        return 1;
    };

    if options.command == Command::None {
        if options.machine_json {
            return print_machine_error_for_options(
                &options,
                "missing_command",
                i18n.text(Key::CliNeedCommand),
                1,
            );
        }
        print_usage(i18n, Key::CliNeedCommand);
        return 1;
    }

    if !options_valid(&options) {
        let message = i18n.text(Key::CliInvalidOptions);
        if options.machine_json {
            return print_machine_error_for_options(&options, "invalid_options", message, 1);
        }
        out_line(message);
        return 1;
    }

    let backup = match options.backup.as_deref() {
        Some(value) => match value.parse::<BackupPolicy>() {
            Ok(policy) => policy,
            Err(()) => {
                let error = i18n.format(Key::CliInvalidBackup, &[&value]);
                if options.machine_json {
                    return print_machine_error_for_options(&options, "invalid_backup", &error, 1);
                }
                if options.friendly_errors {
                    eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&error]));
                } else {
                    eprintln!("{}", i18n.format(Key::CliException, &[&error]));
                }
                return 2;
            }
        },
        None => BackupPolicy::default(),
    };
    let save_options = SaveOptions {
        backup,
        backup_dir: options.backup_dir.as_ref().map(std::path::PathBuf::from),
    };

    if options.command == Command::DeleteFile {
        return delete_file(path, &options, &save_options, i18n);
    }

    let tag_path = match TagPath::parse(options.tag_path.as_deref().unwrap_or("$")) {
        Ok(path) => path,
        Err(error) => {
            let message = i18n.format(Key::CliInvalidTagPath, &[&error.to_string()]);
            if options.machine_json {
                return print_machine_error_for_options(&options, "invalid_tag_path", &message, 1);
            }
            if options.friendly_errors {
                eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
            } else {
                eprintln!("{}", i18n.format(Key::CliException, &[&message]));
            }
            return 2;
        }
    };

    let mut store = NodeStore::new();
    store.set_save_options(save_options);
    store.set_open_byte_order_mode(options.byte_order);
    let enumerator = NbtPathEnumerator::new(path);
    let (mut targets, path_errors) = enumerator.enumerate_with_errors(&mut store);
    if targets.is_empty()
        && path_errors.is_empty()
        && options.command == Command::Create
        && can_create_missing_file(path)
    {
        let tree = NbtTree::new();
        let root = store.add_root(NodeKind::NbtFile {
            path: path.into(),
            compression: CompressionType::GZip,
            byte_order: options.byte_order.unwrap_or(ByteOrder::Big),
            tree: tree_to_shared(&tree),
        });
        targets.push(root);
    }

    let mut success_count = 0usize;
    let mut fail_count = path_errors.len();
    let mut machine_success = 0usize;
    let mut machine_fail = path_errors.len();
    let mut results = Vec::new();

    for error in path_errors {
        let message = error.render(i18n);
        if options.machine_json {
            results.push(json!({"path": path, "ok": false, "error": message}));
        } else if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
    }

    if targets.is_empty() && fail_count == 0 {
        let message = "the path did not select any nodes";
        if options.machine_json {
            return print_machine_error_for_options(&options, "no_targets", message, 1);
        }
        if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
        fail_count = 1;
    }

    for target in targets {
        let node_path = store.node_path(target);
        if !can_process(&store, target, &options) {
            let message = i18n.text(Key::CliInvalidCommand);
            emit(
                &options,
                &i18n.format(Key::CliInvalidCommand, &[&node_path]),
            );
            fail_count += 1;
            if options.machine_json {
                machine_fail += 1;
                results.push(json!({"path": node_path, "ok": false, "error": message}));
            }
            continue;
        }

        if let Err(error) = process(&mut store, target, &options, i18n) {
            emit(&options, &i18n.format(Key::CliApply, &[&node_path]));
            if options.friendly_errors {
                let detail = format!("{node_path}: {}", error.render(i18n));
                eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&detail]));
            }
            fail_count += 1;
            if options.machine_json {
                machine_fail += 1;
                results.push(json!({
                    "path": node_path,
                    "ok": false,
                    "error": error.render(i18n),
                }));
            }
            continue;
        }

        let root = root_of(&store, target);
        let validated = command_edits_document(options.command) && store.is_modified(root);
        if validated {
            if let Err(error) = validate_root(&store, root) {
                let message = i18n.format(Key::CliValidationFailed, &[&error.render(i18n)]);
                emit(&options, &i18n.format(Key::CliApply, &[&node_path]));
                if options.friendly_errors {
                    let detail = format!("{node_path}: {message}");
                    eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&detail]));
                }
                fail_count += 1;
                if options.machine_json {
                    machine_fail += 1;
                    results.push(json!({
                        "path": node_path,
                        "ok": false,
                        "error": message,
                    }));
                }
                continue;
            }
        }
        if let Err(error) = store.save(root) {
            let message = error.render(i18n);
            if options.machine_json {
                return print_machine_error_for_options(&options, "save_failed", &message, 2);
            }
            if options.friendly_errors {
                eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
            } else {
                eprintln!("{}", i18n.format(Key::CliException, &[&message]));
            }
            return 2;
        }

        emit(&options, &i18n.format(Key::CliOk, &[&node_path]));
        success_count += 1;
        if options.machine_json {
            machine_success += 1;
            let mut result = json!({"path": node_path, "ok": true});
            if validated {
                result["validated"] = json!(true);
            }
            add_machine_value(&mut result, &store, target, &tag_path, &options);
            if options.agent {
                add_agent_tree(&mut result, &store, target);
            }
            results.push(result);
        }
    }

    if options.machine_json {
        let ok = machine_fail == 0;
        let mut result = json!({
            "ok": ok,
            "command": command_name(options.command),
            "results": results,
            "summary": {"succeeded": machine_success, "failed": machine_fail},
        });
        add_agent_mode(&mut result, options.agent);
        out_line(&result.to_string());
        return if ok { 0 } else { 1 };
    }

    emit(
        &options,
        &i18n.format(Key::CliSummary, &[&success_count, &fail_count]),
    );
    if fail_count > 0 {
        1
    } else {
        0
    }
}

fn delete_file(
    path: &str,
    options: &options::Options,
    save_options: &SaveOptions,
    i18n: I18n,
) -> i32 {
    let valid_path =
        !path.is_empty() && !path.contains(['*', '?']) && std::path::Path::new(path).is_file();
    if !valid_path {
        let message = i18n.text(Key::CliDeleteFileInvalidPath);
        if options.machine_json {
            return print_machine_error_for_options(&options, "invalid_delete_path", message, 1);
        }
        if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
        return 1;
    }

    match delete_file_with_options(path, save_options.clone()) {
        Ok(()) => {
            if options.machine_json {
                let mut result = json!({
                    "ok": true,
                    "command": "delete_file",
                    "results": [{"path": path, "ok": true, "deleted": true}],
                    "summary": {"succeeded": 1, "failed": 0},
                });
                add_agent_mode(&mut result, options.agent);
                out_line(&result.to_string());
            } else {
                emit(options, &i18n.format(Key::CliOk, &[&path]));
                emit(options, &i18n.format(Key::CliSummary, &[&1, &0]));
            }
            0
        }
        Err(error) => {
            let message = error.render(i18n);
            if options.machine_json {
                return print_machine_error_for_options(&options, "delete_failed", &message, 1);
            }
            if options.friendly_errors {
                eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
            } else {
                eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
            }
            emit(options, &i18n.format(Key::CliSummary, &[&0, &1]));
            1
        }
    }
}

fn emit(options: &options::Options, text: &str) {
    if !options.machine_json {
        out_line(text);
    }
}

fn add_agent_mode(result: &mut Value, agent: bool) {
    if agent {
        result["mode"] = json!("agent");
    }
}

fn add_agent_tree(result: &mut Value, store: &NodeStore, target: NodeId) {
    let document = document_root_node(store, target);
    let Some(root) = store.document_root_tag(document) else {
        return;
    };
    let name = match store.kind(document) {
        NodeKind::NbtFile {
            tree: Some(tree), ..
        }
        | NodeKind::RegionChunk {
            tree: Some(tree), ..
        } => tree.name.clone(),
        _ => String::new(),
    };
    result["tree_path"] = json!(store.node_path(document));
    result["tree"] = tag_to_structured_node(&shared_to_tag(&root), &name);
}

fn document_root_node(store: &NodeStore, target: NodeId) -> NodeId {
    let mut current = target;
    loop {
        if matches!(
            store.kind(current),
            NodeKind::NbtFile { .. } | NodeKind::RegionChunk { .. }
        ) {
            return current;
        }
        match store.parent(current) {
            Some(parent) => current = parent,
            None => return current,
        }
    }
}

fn tag_to_structured_node(tag: &Tag, name: &str) -> Value {
    match tag {
        Tag::Compound(compound) => json!({
            "name": name,
            "type": "compound",
            "children": compound
                .iter()
                .map(|(key, value)| tag_to_structured_node(value, key))
                .collect::<Vec<_>>(),
        }),
        Tag::List(list) => json!({
            "name": name,
            "type": "list",
            "element_type": tag_type_value_name(list.value_type()),
            "children": list
                .items()
                .iter()
                .enumerate()
                .map(|(index, value)| tag_to_structured_node(value, &index.to_string()))
                .collect::<Vec<_>>(),
        }),
        _ => json!({
            "name": name,
            "type": tag_type_name(tag),
            "value": tag_to_json(tag),
        }),
    }
}

fn tag_type_value_name(tag_type: nbt_model::TagType) -> &'static str {
    match tag_type {
        nbt_model::TagType::End => "end",
        nbt_model::TagType::Byte => "byte",
        nbt_model::TagType::Short => "short",
        nbt_model::TagType::Int => "int",
        nbt_model::TagType::Long => "long",
        nbt_model::TagType::Float => "float",
        nbt_model::TagType::Double => "double",
        nbt_model::TagType::ByteArray => "byte_array",
        nbt_model::TagType::String => "string",
        nbt_model::TagType::List => "list",
        nbt_model::TagType::Compound => "compound",
        nbt_model::TagType::IntArray => "int_array",
        nbt_model::TagType::LongArray => "long_array",
        nbt_model::TagType::ShortArray => "short_array",
    }
}

fn add_machine_value(
    result: &mut Value,
    store: &NodeStore,
    target: NodeId,
    path: &TagPath,
    options: &options::Options,
) {
    if options.command == Command::Remove {
        result["removed"] = json!(true);
        return;
    }
    if options.command == Command::Json {
        result["output"] = json!(options.values.first().cloned().unwrap_or_default());
        return;
    }
    let Some(root) = store.document_root_tag(target) else {
        return;
    };
    let root = shared_to_tag(&root);
    if let Ok(tag) = path.resolve_owned(&root) {
        result["type"] = json!(tag_type_name(&tag));
        result["value"] = tag_to_json(&tag);
    }
}

fn tag_type_name(tag: &Tag) -> &'static str {
    match tag {
        Tag::Byte(_) => "byte",
        Tag::Short(_) => "short",
        Tag::Int(_) => "int",
        Tag::Long(_) => "long",
        Tag::Float(_) => "float",
        Tag::Double(_) => "double",
        Tag::ByteArray(_) => "byte_array",
        Tag::String(_) => "string",
        Tag::List(_) => "list",
        Tag::Compound(_) => "compound",
        Tag::IntArray(_) => "int_array",
        Tag::LongArray(_) => "long_array",
        Tag::ShortArray(_) => "short_array",
        Tag::End => "end",
    }
}

fn tag_to_json(tag: &Tag) -> Value {
    match tag {
        Tag::Byte(value) => json!(*value as i8),
        Tag::Short(value) => json!(value),
        Tag::Int(value) => json!(value),
        Tag::Long(value) => json!(value),
        Tag::Float(value) => finite_f64(*value as f64),
        Tag::Double(value) => finite_f64(*value),
        Tag::ByteArray(values) => {
            json!(values.iter().map(|value| *value as i8).collect::<Vec<_>>())
        }
        Tag::String(value) => json!(value),
        Tag::List(list) => Value::Array(list.items().iter().map(tag_to_json).collect()),
        Tag::Compound(compound) => {
            let mut map = serde_json::Map::new();
            for (key, value) in compound.iter() {
                map.insert(key.to_string(), tag_to_json(value));
            }
            Value::Object(map)
        }
        Tag::IntArray(values) => json!(values),
        Tag::LongArray(values) => json!(values),
        Tag::ShortArray(values) => json!(values),
        Tag::End => Value::Null,
    }
}

fn finite_f64(value: f64) -> Value {
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .unwrap_or_else(|| Value::String(value.to_string()))
}

fn command_name(command: Command) -> &'static str {
    match command {
        Command::None => "none",
        Command::Print => "print",
        Command::PrintTree => "printtree",
        Command::SetValue => "setvalue",
        Command::SetList => "setlist",
        Command::Set => "set",
        Command::Remove => "remove",
        Command::Create => "create",
        Command::Merge => "merge",
        Command::Json => "json",
        Command::DeleteFile => "delete_file",
        Command::Help => "help",
    }
}

fn print_machine_error_for_options(
    options: &options::Options,
    code: &str,
    message: &str,
    exit_code: i32,
) -> i32 {
    print_machine_error_with_agent(options.agent, code, message, exit_code)
}

fn print_machine_error_with_agent(agent: bool, code: &str, message: &str, exit_code: i32) -> i32 {
    let mut result = json!({
        "ok": false,
        "error": {"code": code, "message": message},
    });
    add_agent_mode(&mut result, agent);
    out_line(&result.to_string());
    exit_code
}

fn can_create_missing_file(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['*', '?'])
        && !path.ends_with(['/', '\\'])
        && !std::path::Path::new(path).exists()
}

fn command_edits_document(command: Command) -> bool {
    matches!(
        command,
        Command::SetValue
            | Command::SetList
            | Command::Set
            | Command::Remove
            | Command::Create
            | Command::Merge
    )
}

fn validate_root(store: &NodeStore, root: NodeId) -> Result<(), NbtError> {
    match store.kind(root) {
        NodeKind::NbtFile {
            tree: Some(tree),
            byte_order,
            ..
        } => validate_tree(&tree_from_shared(tree), *byte_order),
        NodeKind::RegionChunk {
            tree: Some(tree), ..
        } => validate_tree(&tree_from_shared(tree), ByteOrder::Big),
        NodeKind::RegionFile { .. } | NodeKind::CubicRegion { .. } => {
            for child in store.children(root) {
                if !store.is_modified(*child) {
                    continue;
                }
                if let NodeKind::RegionChunk {
                    tree: Some(tree), ..
                } = store.kind(*child)
                {
                    validate_tree(&tree_from_shared(tree), ByteOrder::Big)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_tree(tree: &NbtTree, byte_order: ByteOrder) -> Result<(), NbtError> {
    let mut bytes = Vec::new();
    tree.write_to_with_order(&mut bytes, byte_order)?;
    let parsed = NbtTree::read_from_with_order(&mut bytes.as_slice(), byte_order)?;
    if !parsed.has_root() {
        return Err(NbtError::NoRoot);
    }
    Ok(())
}

fn root_of(store: &NodeStore, mut id: NodeId) -> NodeId {
    while let Some(parent) = store.parent(id) {
        id = parent;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbt_model::format::TagCompound;

    #[test]
    fn validation_rejects_payloads_that_cannot_be_read_back() {
        let mut root = TagCompound::new();
        root.add("text", Tag::String("x".repeat(40000)));
        let tree = NbtTree::with_root("", root);
        let error = validate_tree(&tree, ByteOrder::Big).unwrap_err();
        assert!(matches!(error, NbtError::NegativeLength), "{error:?}");
    }

    #[test]
    fn validation_accepts_normal_little_endian_payloads() {
        let mut root = TagCompound::new();
        root.add("value", Tag::Int(42));
        let tree = NbtTree::with_root("", root);
        assert!(validate_tree(&tree, ByteOrder::Little).is_ok());
    }
}
