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

mod operations;
mod options;
mod output;

use nbt_model::{NbtPathEnumerator, NodeId, NodeStore};
use operations::{can_process, process};
use options::{options_valid, parse_options, Command};
use output::{out_line, print_help, print_usage};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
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
