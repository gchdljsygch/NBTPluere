use crate::options::Options;
use nbt_text::{I18n, Key};
use serde_json::{json, Value};
/// Console.WriteLine with the platform newline (.NET uses CRLF on Windows).
pub(super) fn out_line(text: &str) {
    if cfg!(windows) {
        print!("{text}\r\n");
    } else {
        println!("{text}");
    }
}

pub(super) fn emit_line(options: &mut Options, text: &str) {
    if options.machine_json {
        return;
    }
    let Some(limit) = options.max_output.filter(|limit| *limit > 0) else {
        out_line(text);
        return;
    };
    let remaining = limit.saturating_sub(options.output_chars_used);
    if remaining == 0 {
        return;
    }
    let newline_chars = if cfg!(windows) { 2 } else { 1 };
    let available = remaining.saturating_sub(newline_chars);
    if available == 0 {
        return;
    }
    let count = text.chars().count();
    let rendered = if count <= available {
        text.to_string()
    } else if available <= 3 {
        ".".repeat(available)
    } else {
        let mut rendered = text.chars().take(available - 3).collect::<String>();
        rendered.push_str("...");
        rendered
    };
    options.output_chars_used += rendered.chars().count() + newline_chars;
    out_line(&rendered);
}

pub(super) fn emit_machine_json(options: &Options, result: &mut Value) {
    let Some(limit) = options.max_output.filter(|limit| *limit > 0) else {
        out_line(&result.to_string());
        return;
    };
    let limit = limit.saturating_sub(if cfg!(windows) { 2 } else { 1 });
    let original_bytes = serde_json::to_vec(&result).map_or(0, |bytes| bytes.len());
    if original_bytes <= limit {
        out_line(&result.to_string());
        return;
    }
    result["output_truncated"] = json!(true);
    result["original_output_bytes"] = json!(original_bytes);
    if let Some(results) = result.get_mut("results").and_then(Value::as_array_mut) {
        for item in results {
            if item.get("tree").is_some() {
                item["tree"] = json!({"truncated": true});
                item["tree_truncated"] = json!(true);
            }
            if item.get("value").is_some() {
                item["value"] = json!({"truncated": true});
                item["value_truncated"] = json!(true);
            }
        }
    }
    let trimmed = result.to_string();
    if trimmed.len() <= limit {
        out_line(&trimmed);
        return;
    }
    let mut summary = json!({
        "ok": result["ok"],
        "command": result["command"],
        "output_truncated": true,
        "original_output_bytes": original_bytes,
    });
    if let Some(mode) = result.get("mode") {
        summary["mode"] = mode.clone();
    }
    if let Some(counts) = result.get("summary") {
        summary["summary"] = counts.clone();
    }
    let summary = summary.to_string();
    if summary.len() <= limit {
        out_line(&summary);
    } else {
        out_line(r#"{"ok":false,"output_truncated":true}"#);
    }
}

pub(super) fn print_help(i18n: I18n) {
    out_line(i18n.text(Key::CliCopyright));
    print_usage_text(i18n);
}

pub(super) fn print_usage(i18n: I18n, error: Key) {
    out_line(i18n.text(error));
    print_usage_text(i18n);
}

fn print_usage_text(i18n: I18n) {
    out_line(i18n.text(Key::CliOptions));
    let entries: &[(&str, Key)] = &[
        ("-path=VALUE", Key::CliPath),
        ("-print", Key::CliPrint),
        ("-printtree", Key::CliPrintTree),
        ("-types", Key::CliTypes),
        ("-json=VALUE", Key::CliJson),
        ("-setvalue=VALUE", Key::CliSetValue),
        ("-setlist=VALUE", Key::CliSetList),
        ("-tag-path=VALUE", Key::CliTagPath),
        ("-set=SNBT", Key::CliSet),
        ("-remove", Key::CliRemove),
        ("-create=SNBT", Key::CliCreate),
        ("-merge=SNBT", Key::CliMerge),
        ("-delete-file", Key::CliDeleteFile),
        ("-machine-json", Key::CliMachineJson),
        ("-agent", Key::CliAgent),
        ("-max-tree-bytes=VALUE", Key::CliMaxTreeBytes),
        ("-max-output=VALUE", Key::CliMaxOutput),
        ("-friendly-errors", Key::CliFriendlyErrors),
        ("-backup=MODE", Key::CliBackup),
        ("-backup-dir=VALUE", Key::CliBackupDir),
        ("-byte-order=VALUE", Key::CliByteOrder),
        ("-compression=VALUE", Key::CliCompression),
        ("-root-name=VALUE", Key::CliRootName),
        ("-overwrite", Key::CliOverwrite),
        ("-simulate", Key::CliSimulate),
        ("-help", Key::CliHelp),
    ];
    for (prototype, description) in entries {
        let mut line = format!("  {prototype}");
        while line.chars().count() < 29 {
            line.push(' ');
        }
        line.push_str(i18n.text(*description));
        out_line(&line);
    }
}
