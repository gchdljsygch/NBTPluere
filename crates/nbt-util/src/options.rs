use nbt_text::{I18n, Key};
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Command {
    None,
    Print,
    PrintTree,
    SetValue,
    SetList,
    Json,
    Help,
}

pub(super) struct Options {
    pub(super) path: Option<String>,
    pub(super) command: Command,
    pub(super) values: Vec<String>,
    pub(super) show_types: bool,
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

pub(super) fn parse_options(args: &[String]) -> Result<Options, OptionError> {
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
            _ => return Err(OptionError::Unknown(argument.clone())),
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
    match options.command {
        Command::SetValue | Command::SetList => !options.values.is_empty(),
        _ => true,
    }
}

#[derive(Debug)]
pub(super) enum OptionError {
    Unknown(String),
    Missing(String),
    Unexpected(String),
}
impl OptionError {
    pub(super) fn render(&self, i18n: I18n) -> String {
        let (key, arg) = match self {
            Self::Unknown(v) => (Key::CliUnknown, v),
            Self::Missing(v) => (Key::CliMissing, v),
            Self::Unexpected(v) => (Key::CliUnexpected, v),
        };
        i18n.format(key, &[arg])
    }
}
