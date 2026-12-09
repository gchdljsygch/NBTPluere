use nbt_text::{I18n, Key};
/// Console.WriteLine with the platform newline (.NET uses CRLF on Windows).
pub(super) fn out_line(text: &str) {
    if cfg!(windows) {
        print!("{text}\r\n");
    } else {
        println!("{text}");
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
