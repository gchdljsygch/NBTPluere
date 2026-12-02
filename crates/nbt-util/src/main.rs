//! `NBTUtil` — command line NBT query/editor.
//!
//! This is a port of `NBTUtil` (`Program.cs`, `ConsoleRunner.cs`,
//! `ConsoleOptions.cs`, `Ops/*`).  Option syntax, output text and exit
//! behaviour mirror the original:
//!
//! * Monies-style options: `-path=...`, `--path ...`, `-print`, ...
//! * Every target node prints `"<node path>: OK"` even when the command was
//!   not applicable (the original calls `Process`/`Save` unconditionally).
//! * The final summary is `"Operation complete.  Nodes succeeded: N  Nodes
//!   failed: M"`.
//! * Console line endings are `\r\n` on Windows, matching `Console.WriteLine`.

use std::io::Write;

use nbt_model::shared::{shared_to_tag, tag_type, TagValue};
use nbt_model::store::{parse_tag_text, NodeKind};
use nbt_model::{default_tag_shared, NbtPathEnumerator, NodeId, NodeStore, TagType};

use nbt_model::format::{json, Tag};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Command {
    None,
    Print,
    PrintTree,
    SetValue,
    SetList,
    Json,
    Help,
}

struct Options {
    path: Option<String>,
    command: Command,
    values: Vec<String>,
    show_types: bool,
}

const OPTION_NAMES: &[&str] = &[
    "path",
    "print",
    "printtree",
    "types",
    "json",
    "setvalue",
    "setlist",
    "help",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
}

/// Console.WriteLine with the platform newline (.NET uses CRLF on Windows).
fn out_line(text: &str) {
    if cfg!(windows) {
        print!("{text}\r\n");
    } else {
        println!("{text}");
    }
}

fn run(args: &[String]) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            // NDesk.Options throws an uncaught OptionException in the original.
            eprintln!("Unhandled exception: {error}");
            return 2;
        }
    };

    if options.command == Command::Help {
        print_help();
        return 0;
    }

    let Some(path) = options.path.as_deref() else {
        print_usage("Error: You must specify a path");
        return 0;
    };

    if options.command == Command::None {
        print_usage("Error: No command specified");
        return 0;
    }

    if !options_valid(&options) {
        out_line("Error: Invalid options specified for the given command");
        return 0;
    }

    let mut store = NodeStore::new();
    let enumerator = NbtPathEnumerator::new(path);
    let targets = enumerator.enumerate(&mut store);

    let mut success_count = 0usize;
    let mut fail_count = 0usize;

    for target in targets {
        if !can_process(&store, target, &options) {
            out_line(&format!(
                "{}: ERROR (invalid command)",
                store.node_path(target)
            ));
            fail_count += 1;
        }

        if !process(&mut store, target, &options) {
            out_line(&format!("{}: ERROR (apply)", store.node_path(target)));
            fail_count += 1;
        }

        let root = root_of(&store, target);
        if let Err(error) = store.save(root) {
            eprintln!("Unhandled exception: {error}");
            return 2;
        }

        out_line(&format!("{}: OK", store.node_path(target)));
        success_count += 1;
    }

    out_line(&format!(
        "Operation complete.  Nodes succeeded: {success_count}  Nodes failed: {fail_count}"
    ));
    0
}

fn root_of(store: &NodeStore, mut id: NodeId) -> NodeId {
    while let Some(parent) = store.parent(id) {
        id = parent;
    }
    id
}

// ----------------------------------------------------------------------
// Option parsing (NDesk.Options subset)
// ----------------------------------------------------------------------

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        path: None,
        command: Command::None,
        values: Vec::new(),
        show_types: false,
    };
    let mut current_key: Option<&'static str> = None;
    let mut index = 0;
    let mut end_of_options = false;

    while index < args.len() {
        let argument = &args[index];
        index += 1;

        if !end_of_options && argument == "--" {
            end_of_options = true;
            continue;
        }

        let is_option = !end_of_options
            && argument.len() > 1
            && (argument.starts_with('-') || is_slash_option(argument));

        if !is_option {
            match current_key {
                Some("setvalue") | Some("setlist") => options.values.push(argument.clone()),
                _ => {}
            }
            continue;
        }

        let (name, inline_value) = split_option(argument);
        let name = name.trim_start_matches('-').to_string();
        if name.is_empty() {
            // "-" alone is a positional argument in NDesk.
            match current_key {
                Some("setvalue") | Some("setlist") => options.values.push(argument.clone()),
                _ => {}
            }
            continue;
        }

        match name.as_str() {
            "path" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.path = Some(value);
            }
            "json" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.command = Command::Json;
                options.values.push(value);
            }
            "setvalue" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.command = Command::SetValue;
                current_key = Some("setvalue");
                if !value.is_empty() {
                    options.values.push(value);
                }
            }
            "setlist" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.command = Command::SetList;
                current_key = Some("setlist");
                if !value.is_empty() {
                    options.values.push(value);
                }
            }
            "print" => {
                no_value(inline_value, &name)?;
                options.command = Command::Print;
            }
            "printtree" => {
                no_value(inline_value, &name)?;
                options.command = Command::PrintTree;
            }
            "types" => {
                no_value(inline_value, &name)?;
                options.show_types = true;
            }
            "help" => {
                no_value(inline_value, &name)?;
                options.command = Command::Help;
            }
            _ => return Err(format!("No option found for: {argument}")),
        }
    }

    Ok(options)
}

fn is_slash_option(argument: &str) -> bool {
    if !argument.starts_with('/') {
        return false;
    }
    let (name, _) = split_option(argument);
    let name = name.trim_start_matches('/').to_ascii_lowercase();
    OPTION_NAMES.contains(&name.as_str())
}

fn split_option(argument: &str) -> (String, Option<String>) {
    let trimmed = argument.trim_start_matches('-');
    // Not used for trimming the separator search: paths may contain ':'.
    let offset = argument.len() - trimmed.len();
    let rest = &argument[offset..];
    if let Some(position) = rest.find('=') {
        let name = rest[..position].to_string();
        let value = rest[position + 1..].to_string();
        return (name, Some(value));
    }
    // NDesk also accepts ':' as a separator when it appears before any path
    // separator (so "-path:E:\x" still splits after "path").
    if let Some(position) = rest.find(':') {
        let name = rest[..position].to_string();
        let value = rest[position + 1..].to_string();
        if !value.is_empty() {
            return (name, Some(value));
        }
    }
    (rest.to_string(), None)
}

fn required_value(
    inline: Option<String>,
    args: &[String],
    index: usize,
    name: &str,
) -> Result<(String, usize), String> {
    if let Some(value) = inline {
        return Ok((value, 0));
    }
    if index < args.len() {
        return Ok((args[index].clone(), 1));
    }
    Err(format!("Missing required value for option '-{name}'"))
}

fn no_value(inline: Option<String>, name: &str) -> Result<(), String> {
    match inline {
        None => Ok(()),
        Some(_) => Err(format!("Cannot use a value with option '-{name}'")),
    }
}

// ----------------------------------------------------------------------
// Usage / options validation
// ----------------------------------------------------------------------

fn print_help() {
    out_line("NBTUtil - Copyright 2014 Justin Aquadro");
    print_usage_text();
}

fn print_usage(error: &str) {
    out_line(error);
    print_usage_text();
}

fn print_usage_text() {
    out_line("Program Options:");
    let entries: &[(&str, &str)] = &[
        ("-path=VALUE", "Path to NBT tag from current directory"),
        ("-print", "Print the value(s) of a tag"),
        ("-printtree", "Print the NBT tree rooted at a tag"),
        ("-types", "Show data types when printing tags"),
        ("-json=VALUE", "Export the NBT tree rooted at a tag as JSON"),
        ("-setvalue=VALUE", "Set a single tag value"),
        (
            "-setlist=VALUE",
            "Replace a list tag's contents with one or more values.",
        ),
        ("-help", "Print this help message"),
    ];
    for (prototype, description) in entries {
        let mut line = format!("  {prototype}");
        while line.chars().count() < 29 {
            line.push(' ');
        }
        line.push_str(description);
        out_line(&line);
    }
}

fn options_valid(options: &Options) -> bool {
    match options.command {
        Command::SetValue | Command::SetList => !options.values.is_empty(),
        _ => true,
    }
}

// ----------------------------------------------------------------------
// Operations
// ----------------------------------------------------------------------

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

fn print_node(store: &NodeStore, id: NodeId, show_types: bool) -> String {
    let Some(key) = type_key(store, id) else {
        return String::new();
    };
    if show_types {
        format!("<{key}> {}", store.node_display(id))
    } else {
        store.node_display(id)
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

fn can_process(store: &NodeStore, id: NodeId, options: &Options) -> bool {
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

fn process(store: &mut NodeStore, id: NodeId, options: &Options) -> bool {
    match options.command {
        Command::Print => {
            out_line(&print_node(store, id, options.show_types));
            if store.is_container_type(id) {
                let children = store.children(id).to_vec();
                for child in children {
                    out_line(&format!(
                        " | {}",
                        print_node(store, child, options.show_types)
                    ));
                }
            }
            true
        }
        Command::PrintTree => {
            print_subtree(store, id, "", true, options.show_types);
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

fn print_subtree(store: &mut NodeStore, id: NodeId, indent: &str, last: bool, show_types: bool) {
    out_line(&format!("{indent} + {}", print_node(store, id, show_types)));
    let indent = format!("{indent}{}", if last { "  " } else { " |" });
    let _ = store.expand(id);
    let children = store.children(id).to_vec();
    let count = children.len();
    for (index, child) in children.iter().copied().enumerate() {
        print_subtree(store, child, &indent, index + 1 == count, show_types);
    }
}

#[allow(dead_code)]
fn tag_value_debug(tag: &nbt_model::SharedTag) -> String {
    match &*tag.borrow() {
        TagValue::Int(value) => value.to_string(),
        _ => String::new(),
    }
}

#[allow(dead_code)]
fn tag_to_owned(tag: &nbt_model::SharedTag) -> Tag {
    shared_to_tag(tag)
}
