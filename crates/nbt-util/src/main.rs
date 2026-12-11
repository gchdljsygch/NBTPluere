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
use options::{load_snbt_inputs, options_valid, parse_options, Command};
use output::{emit_line, emit_machine_json, out_line, print_help, print_usage};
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
    let mut options = match parse_options(args) {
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

    if let Err(error) = load_snbt_inputs(&mut options) {
        let message = error.to_string();
        if options.machine_json {
            return print_machine_error_for_options(&options, "invalid_snbt_input", &message, 2);
        }
        eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        return 2;
    }

    if options.command == Command::Help {
        if options.machine_json {
            let mut result = json!({"ok": true, "command": "help"});
            add_agent_mode(&mut result, options.agent);
            emit_machine_json(&mut options, &mut result);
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
        let delete_path = path.to_string();
        return delete_file(&delete_path, &mut options, &save_options, i18n);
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
    store.set_document_locking(!options.simulate && command_edits_document(options.command));
    let enumerator = NbtPathEnumerator::new(path);
    let (mut targets, mut path_errors) = enumerator.enumerate_with_errors(&mut store);
    if targets.is_empty()
        && path_errors.is_empty()
        && options.command == Command::Create
        && can_create_missing_file(path)
    {
        let tree = NbtTree::new();
        let root = store.add_root(NodeKind::NbtFile {
            path: path.into(),
            compression: options.compression.unwrap_or(CompressionType::GZip),
            byte_order: options.byte_order.unwrap_or(ByteOrder::Big),
            tree: tree_to_shared(&tree),
        });
        if let Err(error) = store.lock_document(std::path::Path::new(path)) {
            let message = error.render(i18n);
            if options.machine_json {
                return print_machine_error_for_options(&options, "read_failed", &message, 1);
            }
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
            return 1;
        }
        if !options.overwrite && std::path::Path::new(path).exists() {
            let message = nbt_model::TagPathError::AlreadyExists.to_string();
            if options.machine_json {
                return print_machine_error_for_options(&options, "already_exists", &message, 1);
            }
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
            return 1;
        }
        targets.push(root);
    }

    if options.agent {
        let (expanded, errors) = expand_agent_targets(&mut store, targets, &options);
        targets = expanded;
        path_errors.extend(errors);
    }

    if targets.is_empty() {
        if options.machine_json {
            if let Some(error) = path_errors.first() {
                let message = error.render(i18n);
                return print_machine_error_for_options(&options, "read_failed", &message, 1);
            }
            return print_machine_error_for_options(
                &options,
                "no_targets",
                "the path did not select any nodes",
                1,
            );
        }
    }

    let mut success_count = 0usize;
    let mut fail_count = path_errors.len();
    let mut machine_success = 0usize;
    let mut machine_fail = path_errors.len();
    let mut machine_exit_code = 1;
    let mut results = Vec::new();

    for error in path_errors {
        let message = error.render(i18n);
        if options.machine_json {
            let error_path = if options.agent {
                normalize_agent_path(path)
            } else {
                path.to_string()
            };
            results.push(json!({"path": error_path, "ok": false, "error": message}));
        } else if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
    }

    if targets.is_empty() && fail_count == 0 {
        let message = "the path did not select any nodes";
        if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
        fail_count = 1;
    }

    for target in targets {
        let node_path = if options.agent {
            agent_node_path(&store, target)
        } else {
            store.node_path(target)
        };
        if !can_process(&store, target, &options) {
            let message = i18n.text(Key::CliInvalidCommand);
            emit(
                &mut options,
                &i18n.format(Key::CliInvalidCommand, &[&node_path]),
            );
            fail_count += 1;
            if options.machine_json {
                machine_fail += 1;
                results.push(json!({"path": node_path, "ok": false, "error": message}));
            }
            continue;
        }

        if options.agent {
            if let Err(error) = store.expand(target) {
                let message = error.render(i18n);
                emit(&mut options, &i18n.format(Key::CliApply, &[&node_path]));
                fail_count += 1;
                machine_fail += 1;
                results.push(json!({
                    "path": node_path,
                    "ok": false,
                    "error": message,
                }));
                continue;
            }
        }

        if let Err(error) = process(&mut store, target, &mut options, i18n) {
            emit(&mut options, &i18n.format(Key::CliApply, &[&node_path]));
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
                emit(&mut options, &i18n.format(Key::CliApply, &[&node_path]));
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
        if !options.simulate {
            if let Err(error) = store.save(root) {
                let message = error.render(i18n);
                if options.machine_json {
                    fail_count += 1;
                    machine_fail += 1;
                    machine_exit_code = 2;
                    results.push(json!({
                        "path": node_path,
                        "ok": false,
                        "error": message,
                    }));
                    continue;
                }
                if options.friendly_errors {
                    eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
                } else {
                    eprintln!("{}", i18n.format(Key::CliException, &[&message]));
                }
                return 2;
            }
        }

        if options.simulate {
            emit(&mut options, &i18n.format(Key::CliSimulated, &[&node_path]));
            if command_edits_document(options.command) {
                if let Some(root) = store.document_root_tag(target) {
                    emit(
                        &mut options,
                        &nbt_model::format::snbt::serialize(&shared_to_tag(&root)),
                    );
                }
            }
        } else {
            emit(&mut options, &i18n.format(Key::CliOk, &[&node_path]));
        }
        success_count += 1;
        if options.machine_json {
            machine_success += 1;
            let mut result = json!({"path": node_path, "ok": true});
            if validated {
                result["validated"] = json!(true);
            }
            if options.simulate {
                result["simulated"] = json!(true);
                result["saved"] = json!(false);
                if command_edits_document(options.command) {
                    if let Some(root) = store.document_root_tag(target) {
                        result["preview"] =
                            json!(nbt_model::format::snbt::serialize(&shared_to_tag(&root)));
                    }
                } else if options.command == Command::Json {
                    if let Ok(preview) = operations::json_export_text(&mut store, target) {
                        result["preview"] = json!(preview);
                    }
                }
            }
            add_machine_value(&mut result, &store, target, &tag_path, &options);
            if options.agent {
                add_agent_tree(&mut result, &store, target, &options);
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
        add_simulation_mode(&mut result, options.simulate);
        emit_machine_json(&mut options, &mut result);
        return if ok { 0 } else { machine_exit_code };
    }

    emit(
        &mut options,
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
    options: &mut options::Options,
    save_options: &SaveOptions,
    i18n: I18n,
) -> i32 {
    let valid_path =
        !path.is_empty() && !path.contains(['*', '?']) && std::path::Path::new(path).is_file();
    if !valid_path {
        let message = i18n.text(Key::CliDeleteFileInvalidPath);
        if options.machine_json {
            return print_operation_error(options, "delete_file", path, message, 1);
        }
        if options.friendly_errors {
            eprintln!("{}", i18n.format(Key::CliFriendlyError, &[&message]));
        } else {
            eprintln!("{}", i18n.format(Key::CliReadError, &[&message]));
        }
        return 1;
    }

    if options.simulate {
        if options.machine_json {
            let result_path = if options.agent {
                normalize_agent_path(path)
            } else {
                path.to_string()
            };
            let mut result = json!({
                "ok": true,
                "command": "delete_file",
                "results": [{"path": result_path, "ok": true, "deleted": false, "simulated": true}],
                "summary": {"succeeded": 1, "failed": 0},
            });
            add_agent_mode(&mut result, options.agent);
            add_simulation_mode(&mut result, true);
            emit_machine_json(options, &mut result);
        } else {
            emit(options, &i18n.format(Key::CliDeletePreview, &[&path]));
            emit(options, &i18n.format(Key::CliSummary, &[&1, &0]));
        }
        return 0;
    }

    match delete_file_with_options(path, save_options.clone()) {
        Ok(()) => {
            if options.machine_json {
                let result_path = if options.agent {
                    normalize_agent_path(path)
                } else {
                    path.to_string()
                };
                let mut result = json!({
                    "ok": true,
                    "command": "delete_file",
                    "results": [{"path": result_path, "ok": true, "deleted": true}],
                    "summary": {"succeeded": 1, "failed": 0},
                });
                add_agent_mode(&mut result, options.agent);
                emit_machine_json(options, &mut result);
            } else {
                emit(options, &i18n.format(Key::CliOk, &[&path]));
                emit(options, &i18n.format(Key::CliSummary, &[&1, &0]));
            }
            0
        }
        Err(error) => {
            let message = error.render(i18n);
            if options.machine_json {
                return print_operation_error(options, "delete_file", path, &message, 1);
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

fn emit(options: &mut options::Options, text: &str) {
    emit_line(options, text);
}

fn add_agent_mode(result: &mut Value, agent: bool) {
    if agent {
        result["mode"] = json!("agent");
    }
}

fn add_simulation_mode(result: &mut Value, simulate: bool) {
    if simulate {
        result["simulated"] = json!(true);
    }
}

fn add_agent_tree(
    result: &mut Value,
    store: &NodeStore,
    target: NodeId,
    options: &options::Options,
) {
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
    let root = shared_to_tag(&root);
    result["tree_path"] = json!(agent_node_path(store, document));
    let tree_bytes = structured_node_bytes(&root, &name);
    if options.max_tree_bytes > 0 && tree_bytes > options.max_tree_bytes {
        let (tree, _, truncated) = budgeted_structured_node(&root, &name, options.max_tree_bytes);
        result["tree"] = tree;
        result["tree_truncated"] = json!(truncated);
        result["tree_bytes"] = json!(tree_bytes);
        result["tree_budget_bytes"] = json!(options.max_tree_bytes);
    } else {
        result["tree"] = tag_to_structured_node(&root, &name);
    }
}

fn document_root_node(store: &NodeStore, target: NodeId) -> NodeId {
    let mut current = target;
    loop {
        if matches!(
            store.kind(current),
            NodeKind::NbtFile { .. }
                | NodeKind::RegionChunk { .. }
                | NodeKind::RegionFile { .. }
                | NodeKind::CubicRegion { .. }
                | NodeKind::Directory { .. }
        ) {
            return current;
        }
        match store.parent(current) {
            Some(parent) => current = parent,
            None => return current,
        }
    }
}

fn expand_agent_targets(
    store: &mut NodeStore,
    targets: Vec<NodeId>,
    options: &options::Options,
) -> (Vec<NodeId>, Vec<nbt_model::StoreError>) {
    if !matches!(options.command, Command::Print | Command::PrintTree) {
        return (targets, Vec::new());
    }
    let mut expanded = Vec::new();
    let mut errors = Vec::new();
    for target in targets {
        collect_agent_documents(store, target, &mut expanded, &mut errors);
    }
    let mut seen = std::collections::HashSet::new();
    expanded.retain(|id| seen.insert(*id));
    (expanded, errors)
}

fn collect_agent_documents(
    store: &mut NodeStore,
    id: NodeId,
    targets: &mut Vec<NodeId>,
    errors: &mut Vec<nbt_model::StoreError>,
) {
    match store.kind(id) {
        NodeKind::Directory { .. } | NodeKind::RegionFile { .. } | NodeKind::CubicRegion { .. } => {
            if let Err(error) = store.expand(id) {
                errors.push(error);
                return;
            }
            for child in store.children(id).to_vec() {
                collect_agent_documents(store, child, targets, errors);
            }
        }
        NodeKind::NbtFile { .. } | NodeKind::RegionChunk { .. } | NodeKind::Tag { .. } => {
            targets.push(id);
        }
    }
}

fn agent_node_path(store: &NodeStore, target: NodeId) -> String {
    let document = document_root_node(store, target);
    let mut path = node_storage_path(store, document)
        .unwrap_or_else(|| std::path::PathBuf::from(store.node_path(document)));
    let mut segments = Vec::new();
    let mut current = target;
    while current != document {
        let name = store.node_path_name(current);
        if !name.is_empty() {
            segments.push(name);
        }
        match store.parent(current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    if !segments.is_empty() {
        let suffix = segments.into_iter().rev().collect::<Vec<_>>().join("/");
        path = std::path::PathBuf::from(format!(
            "{}/{}",
            path.to_string_lossy().trim_end_matches(['/', '\\']),
            suffix
        ));
    }
    normalize_agent_path(&path.to_string_lossy())
}

fn node_storage_path(store: &NodeStore, id: NodeId) -> Option<std::path::PathBuf> {
    match store.kind(id) {
        NodeKind::NbtFile { path, .. }
        | NodeKind::RegionFile { path, .. }
        | NodeKind::CubicRegion { path, .. }
        | NodeKind::Directory { path } => Some(path.clone()),
        NodeKind::RegionChunk { x, z, .. } => {
            let mut current = id;
            while let Some(parent) = store.parent(current) {
                if let NodeKind::RegionFile { path, .. } | NodeKind::CubicRegion { path, .. } =
                    store.kind(parent)
                {
                    return Some(path.join(format!("{x}.{z}")));
                }
                current = parent;
            }
            None
        }
        NodeKind::Tag { .. } => None,
    }
}

fn normalize_agent_path(path: &str) -> String {
    let path = std::path::Path::new(path);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|directory| directory.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let mut normalized = std::path::PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    let text = normalized.to_string_lossy().replace('\\', "/");
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else if trimmed.ends_with(':') {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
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
            "value": tag_to_agent_json(tag),
        }),
    }
}

fn structured_node_bytes(tag: &Tag, name: &str) -> usize {
    match tag {
        Tag::Compound(compound) => {
            let mut bytes = serde_json::to_vec(&tag_to_structured_node(
                &Tag::Compound(nbt_model::format::TagCompound::new()),
                name,
            ))
            .unwrap_or_default()
            .len();
            for (index, (key, value)) in compound.iter().enumerate() {
                bytes += structured_node_bytes(value, key) + usize::from(index > 0);
            }
            bytes
        }
        Tag::List(list) => {
            let empty = Tag::List(nbt_model::format::TagList::new(list.value_type()));
            let mut bytes = serde_json::to_vec(&tag_to_structured_node(&empty, name))
                .unwrap_or_default()
                .len();
            for (index, value) in list.items().iter().enumerate() {
                bytes += structured_node_bytes(value, &index.to_string()) + usize::from(index > 0);
            }
            bytes
        }
        _ => serde_json::to_vec(&tag_to_structured_node(tag, name))
            .unwrap_or_default()
            .len(),
    }
}

fn budgeted_structured_node(tag: &Tag, name: &str, budget: usize) -> (Value, usize, bool) {
    let full_bytes = structured_node_bytes(tag, name);
    if full_bytes <= budget {
        return (tag_to_structured_node(tag, name), full_bytes, false);
    }
    let marker = json!({
        "name": name,
        "type": tag_type_name(tag),
        "truncated": true,
        "original_bytes": full_bytes,
    });
    match tag {
        Tag::Compound(compound) => {
            let mut node = json!({"name": name, "type": "compound", "children": []});
            let mut used = serde_json::to_vec(&node).map_or(0, |bytes| bytes.len());
            let children = node["children"].as_array_mut().unwrap();
            for (key, value) in compound.iter() {
                let child_bytes = structured_node_bytes(value, key);
                let extra = child_bytes + usize::from(!children.is_empty());
                if used + extra <= budget {
                    children.push(tag_to_structured_node(value, key));
                    used += extra;
                    continue;
                }
                let child_marker = json!({
                    "name": key,
                    "type": tag_type_name(value),
                    "truncated": true,
                    "original_bytes": child_bytes,
                });
                let marker_bytes = serde_json::to_vec(&child_marker).map_or(0, |bytes| bytes.len());
                if used + marker_bytes + usize::from(!children.is_empty()) <= budget {
                    children.push(child_marker);
                }
                break;
            }
            let used = serde_json::to_vec(&node).map_or(used, |bytes| bytes.len());
            (node, used, true)
        }
        Tag::List(list) => {
            let mut node = json!({
                "name": name,
                "type": "list",
                "element_type": tag_type_value_name(list.value_type()),
                "children": [],
            });
            let mut used = serde_json::to_vec(&node).map_or(0, |bytes| bytes.len());
            let children = node["children"].as_array_mut().unwrap();
            for (index, value) in list.items().iter().enumerate() {
                let child_name = index.to_string();
                let child_bytes = structured_node_bytes(value, &child_name);
                let extra = child_bytes + usize::from(!children.is_empty());
                if used + extra <= budget {
                    children.push(tag_to_structured_node(value, &child_name));
                    used += extra;
                    continue;
                }
                let child_marker = json!({
                    "name": child_name,
                    "type": tag_type_name(value),
                    "truncated": true,
                    "original_bytes": child_bytes,
                });
                let marker_bytes = serde_json::to_vec(&child_marker).map_or(0, |bytes| bytes.len());
                if used + marker_bytes + usize::from(!children.is_empty()) <= budget {
                    children.push(child_marker);
                }
                break;
            }
            let used = serde_json::to_vec(&node).map_or(used, |bytes| bytes.len());
            (node, used, true)
        }
        _ => (marker, full_bytes, true),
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
        result["removed"] = json!(!options.simulate);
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
        if options.agent {
            add_agent_value(result, &tag, options.max_tree_bytes);
        } else {
            result["value"] = tag_to_json(&tag);
        }
    }
}

fn add_agent_value(result: &mut Value, tag: &Tag, max_bytes: usize) {
    let value = tag_to_agent_json(tag);
    let value_bytes = serde_json::to_vec(&value).map_or(usize::MAX, |bytes| bytes.len());
    if max_bytes > 0 && value_bytes > max_bytes {
        result["value"] = json!({"truncated": true});
        result["value_truncated"] = json!(true);
        result["value_bytes"] = json!(value_bytes);
        result["value_budget_bytes"] = json!(max_bytes);
    } else {
        result["value"] = value;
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

fn tag_to_agent_json(tag: &Tag) -> Value {
    match tag {
        Tag::Long(value) => json!(value.to_string()),
        Tag::LongArray(values) => {
            json!(values
                .iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>())
        }
        Tag::List(list) => Value::Array(list.items().iter().map(tag_to_agent_json).collect()),
        Tag::Compound(compound) => {
            let mut map = serde_json::Map::new();
            for (key, value) in compound.iter() {
                map.insert(key.to_string(), tag_to_agent_json(value));
            }
            Value::Object(map)
        }
        _ => tag_to_json(tag),
    }
}

fn tag_to_json(tag: &Tag) -> Value {
    match tag {
        Tag::Byte(value) => json!(*value as i8),
        Tag::Short(value) => json!(value),
        Tag::Int(value) => json!(value),
        Tag::Long(value) => json!(value.to_string()),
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
        Tag::LongArray(values) => {
            json!(values
                .iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>())
        }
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

fn print_operation_error(
    options: &options::Options,
    command: &str,
    path: &str,
    message: &str,
    exit_code: i32,
) -> i32 {
    let result_path = if options.agent {
        normalize_agent_path(path)
    } else {
        path.to_string()
    };
    let mut result = json!({
        "ok": false,
        "command": command,
        "results": [{"path": result_path, "ok": false, "error": message}],
        "summary": {"succeeded": 0, "failed": 1},
    });
    add_agent_mode(&mut result, options.agent);
    add_simulation_mode(&mut result, options.simulate);
    emit_machine_json(options, &mut result);
    exit_code
}

fn print_machine_error_for_options(
    options: &options::Options,
    code: &str,
    message: &str,
    exit_code: i32,
) -> i32 {
    let mut result = json!({
        "ok": false,
        "error": {"code": code, "message": message},
    });
    add_agent_mode(&mut result, options.agent);
    add_simulation_mode(&mut result, options.simulate);
    emit_machine_json(options, &mut result);
    exit_code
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
        root.add("text", Tag::String("x".repeat(65_536)));
        let tree = NbtTree::with_root("", root);
        let error = validate_tree(&tree, ByteOrder::Big).unwrap_err();
        assert!(
            matches!(
                error,
                NbtError::Io(ref error) if error.kind() == std::io::ErrorKind::InvalidInput
            ),
            "{error:?}"
        );
    }

    #[test]
    fn validation_accepts_normal_little_endian_payloads() {
        let mut root = TagCompound::new();
        root.add("value", Tag::Int(42));
        let tree = NbtTree::with_root("", root);
        assert!(validate_tree(&tree, ByteOrder::Little).is_ok());
    }
}
