/// Console.WriteLine with the platform newline (.NET uses CRLF on Windows).
pub(super) fn out_line(text: &str) {
    if cfg!(windows) {
        print!("{text}\r\n");
    } else {
        println!("{text}");
    }
}

pub(super) fn print_help() {
    out_line("NBTUtil - Copyright 2014 Justin Aquadro");
    print_usage_text();
}

pub(super) fn print_usage(error: &str) {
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
