use nbt_model::format::{ByteOrder, CompressionType};
use nbt_text::{I18n, Key};
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Command {
    None,
    Print,
    PrintTree,
    SetValue,
    SetList,
    Set,
    Remove,
    Create,
    Merge,
    Json,
    DeleteFile,
    Help,
}

pub(super) struct Options {
    pub(super) path: Option<String>,
    pub(super) command: Command,
    pub(super) values: Vec<String>,
    pub(super) show_types: bool,
    pub(super) tag_path: Option<String>,
    pub(super) machine_json: bool,
    pub(super) agent: bool,
    pub(super) max_output: Option<usize>,
    pub(super) max_tree_bytes: usize,
    pub(super) friendly_errors: bool,
    pub(super) backup: Option<String>,
    pub(super) backup_dir: Option<String>,
    pub(super) byte_order: Option<ByteOrder>,
    pub(super) compression: Option<CompressionType>,
    pub(super) root_name: Option<String>,
    pub(super) overwrite: bool,
    pub(super) simulate: bool,
    pub(super) output_chars_used: usize,
}

const OPTION_NAMES: &[&str] = &[
    "path",
    "print",
    "printtree",
    "types",
    "json",
    "setvalue",
    "setlist",
    "set",
    "remove",
    "create",
    "merge",
    "delete-file",
    "tag-path",
    "tagpath",
    "machine-json",
    "json-machine",
    "agent",
    "max-output",
    "max-tree-bytes",
    "friendly-errors",
    "backup",
    "backup-dir",
    "byte-order",
    "compression",
    "root-name",
    "overwrite",
    "simulate",
    "help",
];

pub(super) fn parse_options(args: &[String]) -> Result<Options, OptionError> {
    let mut options = Options {
        path: None,
        command: Command::None,
        values: Vec::new(),
        show_types: false,
        tag_path: None,
        machine_json: false,
        agent: false,
        max_output: None,
        max_tree_bytes: 1024 * 1024,
        friendly_errors: false,
        backup: None,
        backup_dir: None,
        byte_order: None,
        compression: None,
        root_name: None,
        overwrite: false,
        simulate: false,
        output_chars_used: 0,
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
            if let Some("setvalue" | "setlist" | "set" | "create" | "merge") = current_key {
                options.values.push(argument.clone());
            }
            continue;
        }

        let (name, inline_value) = split_option(argument);
        let name = name.trim_start_matches('-').to_string();
        if name.is_empty() {
            // "-" alone is a positional argument in NDesk.
            if let Some("setvalue" | "setlist" | "set" | "create" | "merge") = current_key {
                options.values.push(argument.clone());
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
            "set" | "create" | "merge" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.command = match name.as_str() {
                    "set" => Command::Set,
                    "create" => Command::Create,
                    _ => Command::Merge,
                };
                current_key = Some(match name.as_str() {
                    "set" => "set",
                    "create" => "create",
                    _ => "merge",
                });
                options.values.push(value);
            }
            "remove" => {
                no_value(inline_value, &name)?;
                options.command = Command::Remove;
                current_key = None;
            }
            "delete-file" => {
                no_value(inline_value, &name)?;
                options.command = Command::DeleteFile;
                current_key = None;
            }
            "tag-path" | "tagpath" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.tag_path = Some(value);
            }
            "machine-json" | "json-machine" => {
                no_value(inline_value, &name)?;
                options.machine_json = true;
            }
            "agent" => {
                no_value(inline_value, &name)?;
                options.agent = true;
                options.machine_json = true;
            }
            "max-output" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                let parsed = value
                    .parse::<usize>()
                    .map_err(|_| OptionError::InvalidValue {
                        option: name.clone(),
                        value,
                    })?;
                options.max_output = Some(parsed);
            }
            "max-tree-bytes" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.max_tree_bytes =
                    value
                        .parse::<usize>()
                        .map_err(|_| OptionError::InvalidValue {
                            option: name.clone(),
                            value,
                        })?;
            }
            "friendly-errors" => {
                no_value(inline_value, &name)?;
                options.friendly_errors = true;
            }
            "backup" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.backup = Some(value);
            }
            "backup-dir" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.backup_dir = Some(value);
            }
            "byte-order" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.byte_order = match value.to_ascii_lowercase().as_str() {
                    "auto" => None,
                    "big" | "be" => Some(ByteOrder::Big),
                    "little" | "le" => Some(ByteOrder::Little),
                    _ => {
                        return Err(OptionError::InvalidValue {
                            option: name,
                            value,
                        })
                    }
                };
            }
            "compression" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.compression = Some(match value.to_ascii_lowercase().as_str() {
                    "gzip" | "gz" => CompressionType::GZip,
                    "zlib" => CompressionType::Zlib,
                    "deflate" => CompressionType::Deflate,
                    "none" | "raw" => CompressionType::None,
                    _ => {
                        return Err(OptionError::InvalidValue {
                            option: name,
                            value,
                        })
                    }
                });
            }
            "root-name" => {
                let (value, consumed) = required_value(inline_value, args, index, &name)?;
                index += consumed;
                options.root_name = Some(value);
            }
            "overwrite" => {
                no_value(inline_value, &name)?;
                options.overwrite = true;
            }
            "simulate" => {
                no_value(inline_value, &name)?;
                options.simulate = true;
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
            _ => return Err(OptionError::Unknown(argument.clone())),
        }
    }

    Ok(options)
}

pub(super) fn load_snbt_inputs(options: &mut Options) -> Result<(), std::io::Error> {
    if !matches!(
        options.command,
        Command::Set | Command::Create | Command::Merge
    ) {
        return Ok(());
    }
    use std::io::Read;
    for value in &mut options.values {
        if value != "-" && !value.starts_with('@') {
            continue;
        }
        let mut text = String::new();
        if value == "-" {
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| {
                    std::io::Error::other(format!("failed to read SNBT from stdin: {error}"))
                })?;
        } else {
            let path = &value[1..];
            text = std::fs::read_to_string(path).map_err(|error| {
                std::io::Error::other(format!("failed to read SNBT file {path}: {error}"))
            })?;
        }
        *value = text;
    }
    Ok(())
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
) -> Result<(String, usize), OptionError> {
    if let Some(value) = inline {
        return Ok((value, 0));
    }
    if index < args.len() {
        return Ok((args[index].clone(), 1));
    }
    Err(OptionError::Missing(name.into()))
}

fn no_value(inline: Option<String>, name: &str) -> Result<(), OptionError> {
    match inline {
        None => Ok(()),
        Some(_) => Err(OptionError::Unexpected(name.into())),
    }
}

pub(super) fn options_valid(options: &Options) -> bool {
    if options.simulate
        && !matches!(
            options.command,
            Command::SetValue
                | Command::SetList
                | Command::Set
                | Command::Remove
                | Command::Create
                | Command::Merge
                | Command::Json
                | Command::DeleteFile
        )
    {
        return false;
    }
    if options.command != Command::Create
        && (options.compression.is_some() || options.root_name.is_some() || options.overwrite)
    {
        return false;
    }
    match options.command {
        Command::SetValue | Command::SetList => !options.values.is_empty(),
        Command::Set | Command::Create | Command::Merge => options.values.len() == 1,
        Command::DeleteFile => options.values.is_empty() && options.tag_path.is_none(),
        _ => true,
    }
}

#[derive(Debug)]
pub(super) enum OptionError {
    Unknown(String),
    Missing(String),
    Unexpected(String),
    InvalidValue { option: String, value: String },
}
impl OptionError {
    pub(super) fn render(&self, i18n: I18n) -> String {
        let (key, arg) = match self {
            Self::Unknown(v) => (Key::CliUnknown, v),
            Self::Missing(v) => (Key::CliMissing, v),
            Self::Unexpected(v) => (Key::CliUnexpected, v),
            Self::InvalidValue { option, value } => {
                return i18n.format(Key::CliInvalidValue, &[option, value])
            }
        };
        i18n.format(key, &[arg])
    }
}
