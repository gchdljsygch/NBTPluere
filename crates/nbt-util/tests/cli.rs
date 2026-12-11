//! End-to-end tests for the `nbtutil` binary, mirroring `NBTUtil` usage.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nbt_format::{
    load_tree_file_auto_detect, save_tree_file, CompressionType, NbtTree, Tag, TagCompound,
    TagList, TagType,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "nbtutil-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sample_tree() -> NbtTree {
    let mut root = TagCompound::new();
    root.add("LevelName", Tag::String("Test World".into()));
    let mut level = TagCompound::new();
    level.add("Name", Tag::String("Steve".into()));
    level.add("Health", Tag::Short(20));
    level.add("Xp", Tag::Int(7));
    level.add("Seed", Tag::Long(1234567890123));
    level.add("Ratio", Tag::Float(0.5));
    level.add("Pos", Tag::Double(1.25));
    level.add("Flag", Tag::Byte(255));
    level.add("Bytes", Tag::ByteArray(vec![1, 2, 3]));
    level.add("Ints", Tag::IntArray(vec![10, 20]));
    level.add("Shorts", Tag::ShortArray(vec![-1, 2]));
    level.add("Longs", Tag::LongArray(vec![5]));
    let mut list = TagList::new(TagType::Int);
    list.add(Tag::Int(1));
    list.add(Tag::Int(2));
    level.add("Nums", Tag::List(list));
    root.add("Level", Tag::Compound(level));
    NbtTree::with_root("root", root)
}

fn write_fixture(dir: &TempDir, name: &str, compression: CompressionType) -> PathBuf {
    let path = dir.path().join(name);
    save_tree_file(&path, compression, &sample_tree()).unwrap();
    path
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nbtutil"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run nbtutil")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n")
}

fn normalized_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[test]
fn print_file_and_summary() {
    let dir = TempDir::new("print");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["--path", "test.dat", "--print"]);
    let text = stdout(&output);
    assert!(output.status.success());
    assert!(text.contains("/test.dat: OK"), "unexpected output: {text}");
    assert!(text.contains("Operation complete.  Nodes succeeded: 1  Nodes failed: 0"));
    assert!(text.contains("[root: 2 entries]"), "output: {text}");
}

#[test]
fn print_with_types() {
    let dir = TempDir::new("types");
    write_fixture(&dir, "test.dat", CompressionType::None);
    let output = run(dir.path(), &["--path", "test.dat", "--print", "--types"]);
    let text = stdout(&output);
    assert!(
        text.contains("<N> test.dat [root: 2 entries]"),
        "output: {text}"
    );
}

#[test]
fn print_node_and_children() {
    let dir = TempDir::new("node");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level", "--print", "--types"],
    );
    let text = stdout(&output);
    assert!(text.contains("<C> Level: 12 entries"), "output: {text}");
    assert!(text.contains(" | <T> Name: Steve"), "output: {text}");
    assert!(text.contains(" | <s> Health: 20"), "output: {text}");
    assert!(text.contains(" | <b> Flag: -1"), "output: {text}");
    assert!(text.contains(" | <B> Bytes: 3 bytes"), "output: {text}");
    assert!(text.contains(" | <L> Nums: 2 entries"), "output: {text}");
}

#[test]
fn printtree_layout() {
    let dir = TempDir::new("tree");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["-path", "test.dat", "-printtree"]);
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], " + test.dat [root: 2 entries]");
    // The root is the last child at its level, so its children continue with
    // two spaces, then the " + " marker.
    assert_eq!(lines[1], "   + LevelName: Test World");
    assert_eq!(lines[2], "   + Level: 12 entries");
    assert!(lines[3].starts_with("     + "), "line: {}", lines[3]);
    assert!(text.contains("+ Health: 20"), "output: {text}");
    assert!(text.contains("+ Name: Steve"), "output: {text}");
}

#[test]
fn setvalue_writes_value() {
    let dir = TempDir::new("setvalue");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Health", "--setvalue", "15"],
    );
    let text = stdout(&output);
    assert!(
        text.contains("/test.dat/Level/Health: OK"),
        "output: {text}"
    );

    let output = run(dir.path(), &["--path", "test.dat/Level/Health", "--print"]);
    let text = stdout(&output);
    assert!(text.contains("Health: 15"), "output: {text}");
}

#[test]
fn simulate_previews_edit_without_writing_or_creating_sidecars() {
    let dir = TempDir::new("simulate-edit");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let entries_before = std::fs::read_dir(dir.path()).unwrap().count();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "42s",
            "--simulate",
        ],
    );
    let text = stdout(&output);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("SIMULATED (not saved)"), "{text}");
    assert!(text.contains("Health:42s"), "{text}");
    assert!(!text.contains(": OK"), "{text}");
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!dir.path().join("test.dat.bak").exists());
    assert!(!dir.path().join("test.dat.nbtutil.lock").exists());
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        entries_before
    );
}

#[test]
fn simulate_machine_json_contains_typed_value_snbt_and_agent_tree() {
    let dir = TempDir::new("simulate-machine");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "42s",
            "--simulate",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["simulated"], true);
    assert_eq!(value["results"][0]["simulated"], true);
    assert_eq!(value["results"][0]["saved"], false);
    assert_eq!(value["results"][0]["validated"], true);
    assert_eq!(value["results"][0]["type"], "short");
    assert_eq!(value["results"][0]["value"], 42);
    let preview = value["results"][0]["preview"].as_str().unwrap();
    let tree = nbt_format::snbt::parse(preview).unwrap();
    let Tag::Compound(root) = tree else {
        panic!("preview root is not a compound");
    };
    let Tag::Compound(level) = root.get("Level").unwrap() else {
        panic!("Level is not a compound");
    };
    assert_eq!(level.get("Health"), Some(&Tag::Short(42)));
    assert_eq!(
        value["results"][0]["tree"]["children"][0]["name"],
        "LevelName"
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn simulate_nested_setvalue_previews_the_selected_tag() {
    let dir = TempDir::new("simulate-nested");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Health",
            "--setvalue",
            "15",
            "--simulate",
        ],
    );
    let text = stdout(&output);
    assert!(output.status.success(), "{output:?}");
    assert!(text.lines().any(|line| line == "15s"), "{text}");
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[test]
fn simulate_create_missing_file_does_not_create_it() {
    let dir = TempDir::new("simulate-create");
    let output = run(
        dir.path(),
        &["--path", "new.dat", "--create", "{Value:42}", "--simulate"],
    );
    let text = stdout(&output);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("{Value:42}"), "{text}");
    assert!(!dir.path().join("new.dat").exists());
    assert!(!dir.path().join("new.dat.nbtutil.lock").exists());
}

#[test]
fn simulate_json_export_writes_preview_to_stdout_only() {
    let dir = TempDir::new("simulate-json");
    let mut root = TagCompound::new();
    root.add("Name", Tag::String("Steve".into()));
    save_tree_file(
        dir.path().join("test.dat"),
        CompressionType::GZip,
        &NbtTree::with_root("root", root),
    )
    .unwrap();
    for machine in [false, true] {
        let mut args = vec!["--path", "test.dat", "--json", "level.json", "--simulate"];
        if machine {
            args.push("--machine-json");
        }
        let output = run(dir.path(), &args);
        assert!(output.status.success(), "{output:?}");
        let preview: serde_json::Value = if machine {
            let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(value["simulated"], true);
            assert_eq!(value["results"][0]["saved"], false);
            serde_json::from_str(value["results"][0]["preview"].as_str().unwrap()).unwrap()
        } else {
            let text = stdout(&output);
            let json_text = &text[text.find('{').unwrap()..text.rfind('}').unwrap() + 1];
            serde_json::from_str(json_text).unwrap_or_else(|error| panic!("{error}: {json_text:?}"))
        };
        assert_eq!(preview["Name"], "Steve");
        assert!(!dir.path().join("level.json").exists());
    }
}

#[test]
fn simulate_delete_keeps_file_and_creates_no_backup() {
    let dir = TempDir::new("simulate-delete");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--delete-file",
            "--simulate",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["simulated"], true);
    assert_eq!(value["results"][0]["deleted"], false);
    assert_eq!(value["results"][0]["simulated"], true);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!dir.path().join("test.dat.bak").exists());
}

#[test]
fn simulate_rejects_read_only_commands_and_invalid_edits_without_writing() {
    let dir = TempDir::new("simulate-invalid");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(dir.path(), &["--path", "test.dat", "--print", "--simulate"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(stdout(&output).contains("Invalid options"), "{output:?}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
            "--simulate",
            "--machine-json",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["summary"]["failed"], 1);
    assert!(value["results"][0].get("preview").is_none());
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert!(!dir.path().join("test.dat.bak").exists());
    assert!(!dir.path().join("test.dat.nbtutil.lock").exists());
}

#[test]
fn setvalue_string_and_float() {
    let dir = TempDir::new("setvalue2");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Name", "--setvalue", "Alex"],
    );
    assert!(stdout(&output).contains("OK"));
    let output = run(dir.path(), &["--path", "test.dat/Level/Name", "--print"]);
    assert!(stdout(&output).contains("Name: Alex"));

    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Ratio", "--setvalue", "0.75"],
    );
    assert!(stdout(&output).contains("OK"));
    let output = run(dir.path(), &["--path", "test.dat/Level/Ratio", "--print"]);
    assert!(stdout(&output).contains("Ratio: 0.75"));
}

#[test]
fn setvalue_byte_accepts_unsigned_text() {
    let dir = TempDir::new("setbyte");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Flag", "--setvalue", "127"],
    );
    assert!(stdout(&output).contains("OK"));
    let output = run(dir.path(), &["--path", "test.dat/Level/Flag", "--print"]);
    assert!(stdout(&output).contains("Flag: 127"));
    // 256 fails to parse (byte.TryParse) and prints both error and OK.
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Flag", "--setvalue", "256"],
    );
    let text = stdout(&output);
    assert!(text.contains("ERROR (apply)"), "output: {text}");
    assert!(text.contains("Nodes failed: 1"), "output: {text}");
}

#[test]
fn setlist_replaces_contents() {
    let dir = TempDir::new("setlist");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Nums", "--setlist", "7", "9", "11"],
    );
    let text = stdout(&output);
    assert!(text.contains("/test.dat/Level/Nums: OK"), "output: {text}");
    let output = run(dir.path(), &["--path", "test.dat/Level/Nums", "--print"]);
    let text = stdout(&output);
    assert!(text.contains("Nums: 3 entries"), "output: {text}");
    assert!(text.contains(" | 7"), "output: {text}");
    assert!(text.contains(" | 11"), "output: {text}");
}

#[test]
fn json_export_for_tag_and_file() {
    let dir = TempDir::new("json");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level", "--json", "level.json"],
    );
    assert!(stdout(&output).contains("OK"));
    let json_text = std::fs::read_to_string(dir.path().join("level.json")).unwrap();
    assert!(json_text.starts_with("\r\n{"), "json: {json_text:?}");
    assert!(json_text.contains("\"Health\": 20"));
    assert!(json_text.contains("\"Bytes\": [ 1, 2, 3 ]"));
    assert!(json_text.contains("\"Name\": \"Steve\""));

    let output = run(dir.path(), &["--path", "test.dat", "--json", "file.json"]);
    assert!(stdout(&output).contains("OK"));
    let json_text = std::fs::read_to_string(dir.path().join("file.json")).unwrap();
    // File JSON is built from the expanded child nodes in sorted order.
    assert!(json_text.contains("\"Level\""));
}

#[test]
fn json_overwrites_without_truncating() {
    let dir = TempDir::new("json-truncate");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let json_path = dir.path().join("out.json");
    {
        let mut file = std::fs::File::create(&json_path).unwrap();
        file.write_all(&vec![b'Z'; 4096]).unwrap();
    }
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Name", "--json", "out.json"],
    );
    assert!(stdout(&output).contains("OK"));
    let bytes = std::fs::read(&json_path).unwrap();
    assert!(bytes.len() >= 4096, "File.OpenWrite must not truncate");
    assert!(bytes.starts_with(b"\"Steve\""));
}

#[test]
fn help_lists_options() {
    let dir = TempDir::new("help");
    let output = run(dir.path(), &["--help"]);
    let text = stdout(&output);
    assert!(text.contains("NBTUtil - Copyright 2014 Justin Aquadro"));
    assert!(text.contains("Program Options:"));
    assert!(text.contains("-path=VALUE"));
    assert!(text.contains("-printtree"));
    assert!(text.contains("-tag-path=VALUE"));
    assert!(text.contains("-set=SNBT"));
    assert!(text.contains("-machine-json"));
    assert!(text.contains("-backup=MODE"));
    assert!(text.contains("-byte-order=VALUE"));
    assert!(text.contains("-compression=VALUE"));
    assert!(text.contains("-root-name=VALUE"));
    assert!(text.contains("-overwrite"));
    assert!(text.contains("-simulate"));
    assert!(text.contains("-delete-file"));
}

#[test]
fn missing_path_prints_error_and_usage() {
    let dir = TempDir::new("nopath");
    let output = run(dir.path(), &["--print"]);
    let text = stdout(&output);
    assert!(text.contains("Error: You must specify a path"));
    assert!(text.contains("Program Options:"));
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn friendly_errors_make_usage_failures_nonzero() {
    let dir = TempDir::new("friendly-usage");
    let output = run(dir.path(), &["--print", "--friendly-errors"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        stdout(&output).contains("You must specify a path"),
        "{output:?}"
    );
}

#[test]
fn no_command_prints_error() {
    let dir = TempDir::new("nocmd");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["-path", "test.dat"]);
    let text = stdout(&output);
    assert!(text.contains("Error: No command specified"));
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn invalid_options_for_command() {
    let dir = TempDir::new("invalidopts");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["-path", "test.dat", "--setvalue="]);
    let text = stdout(&output);
    assert!(text.contains("Error: Invalid options specified for the given command"));
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn unknown_option_crashes_like_ndesk() {
    let dir = TempDir::new("unknown");
    let output = run(dir.path(), &["--bogus"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("No option found for: --bogus"));
}

#[test]
fn missing_path_is_a_failure_in_plain_mode() {
    let dir = TempDir::new("missing");
    let output = run(dir.path(), &["--path", "does-not-exist.dat", "--print"]);
    let text = stdout(&output);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        text.contains("Nodes succeeded: 0  Nodes failed: 1"),
        "output: {text}"
    );
    assert!(
        stderr(&output).contains("did not select any nodes"),
        "{output:?}"
    );
}

#[test]
fn delete_file_creates_a_backup_and_reports_machine_result() {
    let dir = TempDir::new("delete-file");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &["--path", "test.dat", "--delete-file", "--machine-json"],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["command"], "delete_file");
    assert_eq!(value["results"][0]["deleted"], true);
    assert_eq!(value["summary"]["succeeded"], 1);
    assert!(!path.exists());
    assert_eq!(
        std::fs::read(dir.path().join("test.dat.bak")).unwrap(),
        original
    );
}

#[test]
fn delete_file_honors_never_and_timestamp_backup_policies() {
    let dir = TempDir::new("delete-file-policies");
    let path = write_fixture(&dir, "never.dat", CompressionType::None);
    let output = run(
        dir.path(),
        &["--path", "never.dat", "--delete-file", "--backup", "never"],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(!path.exists());
    assert!(!dir.path().join("never.dat.bak").exists());

    let path = write_fixture(&dir, "timestamp.dat", CompressionType::None);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "timestamp.dat",
            "--delete-file",
            "--backup",
            "timestamp",
            "--backup-dir",
            "backups",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(!path.exists());
    let backups = std::fs::read_dir(dir.path().join("backups"))
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(backups[0].path()).unwrap(), original);
}

#[test]
fn delete_file_rejects_wildcards_directories_and_missing_files() {
    let dir = TempDir::new("delete-file-invalid");
    write_fixture(&dir, "test.dat", CompressionType::None);
    let nested = dir.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    for path in ["*.dat", "nested", "missing.dat"] {
        let output = run(dir.path(), &["--path", path, "--delete-file"]);
        assert!(!output.status.success(), "{path}: {output:?}");
        assert!(
            stderr(&output).contains("existing regular file"),
            "{path}: {output:?}"
        );
    }
    assert!(dir.path().join("test.dat").exists());
    assert!(nested.exists());
}

#[test]
fn plain_apply_failures_return_nonzero_without_changing_the_file() {
    let dir = TempDir::new("plain-failure");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    assert!(stdout(&output).contains("Nodes failed: 1"), "{output:?}");
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn wildcard_paths() {
    let dir = TempDir::new("wildcard");
    write_fixture(&dir, "a.dat", CompressionType::GZip);
    write_fixture(&dir, "b.dat", CompressionType::GZip);
    let output = run(dir.path(), &["--path", "*", "--print", "--types"]);
    let text = stdout(&output);
    assert!(text.contains("/a.dat: OK"), "output: {text}");
    assert!(text.contains("/b.dat: OK"), "output: {text}");
    assert!(text.contains("Nodes succeeded: 2"), "output: {text}");
}

#[test]
fn uncompressed_file_round_trip() {
    let dir = TempDir::new("uncompressed");
    write_fixture(&dir, "raw.nbt", CompressionType::None);
    let output = run(
        dir.path(),
        &["--path", "raw.nbt/Level/Health", "--setvalue", "3"],
    );
    assert!(stdout(&output).contains("OK"));
    // The file must still be readable as uncompressed NBT.
    let tree = nbt_format::load_tree_file(dir.path().join("raw.nbt"), CompressionType::None);
    assert!(tree.is_ok());
}

#[test]
fn absolute_path_resolves_like_the_original() {
    let dir = TempDir::new("absolute");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let absolute = path.to_string_lossy().into_owned();
    let output = run(dir.path(), &["--path", &absolute, "--print"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("test.dat [root:"), "{stdout}");
    assert!(stdout.contains("Nodes succeeded: 1"), "{stdout}");
}

#[test]
fn region_chunk_path_resolves() {
    let dir = TempDir::new("region-cli");
    let path = dir.path().join("r.0.0.mca");
    {
        let mut region = nbt_format::RegionFile::open(&path).unwrap();
        region
            .write_chunk(5, 7, &sample_tree().to_bytes().unwrap())
            .unwrap();
        region.close();
    }
    let output = run(dir.path(), &["--path", "r.0.0.mca/5.7", "--print"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("Chunk [5, 7]"), "{stdout}");
    assert!(stdout.contains("Nodes succeeded: 1"), "{stdout}");
}

#[test]
fn snbt_set_uses_independent_tag_path() {
    let dir = TempDir::new("snbt-set");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "42s",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");
    let output = run(dir.path(), &["--path", "test.dat/Level/Health", "--print"]);
    assert!(stdout(&output).contains("Health: 42"), "{output:?}");
}

#[test]
fn snbt_remove_create_and_merge_update_files() {
    let dir = TempDir::new("snbt-edit");
    write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Name",
            "--remove",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");
    let output = run(dir.path(), &["--path", "test.dat/Level", "--print"]);
    assert!(!stdout(&output).contains(" | Name:"), "{output:?}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Created",
            "--create",
            "{A:1b,Text:\"ok\"}",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Nums[+]",
            "--create",
            "9",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level",
            "--merge",
            "{Name:\"Alex\",Extra:{X:1}}",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");

    let output = run(dir.path(), &["--path", "test.dat/Level", "--print"]);
    let text = stdout(&output);
    assert!(text.contains(" | Created: 2 entries"), "{text}");
    assert!(text.contains(" | Nums: 3 entries"), "{text}");
    assert!(text.contains(" | Extra: 1 entry"), "{text}");
    assert!(text.contains(" | Name: Alex"), "{text}");
}

#[test]
fn snbt_short_array_alias_writes_standard_short_list() {
    let dir = TempDir::new("snbt-short-list");
    let output = run(
        dir.path(),
        &["--path", "new.nbt", "--create", "{Shorts:[S;1s,2s]}"],
    );
    assert!(output.status.success(), "{output:?}");

    let (tree, _, _) = load_tree_file_auto_detect(dir.path().join("new.nbt")).unwrap();
    let Tag::List(list) = tree.root.as_ref().unwrap().get("Shorts").unwrap() else {
        panic!("Shorts is not a list");
    };
    assert_eq!(list.value_type(), TagType::Short);
    assert_eq!(list.items(), &[Tag::Short(1), Tag::Short(2)]);
}

#[test]
fn invalid_snbt_is_reported_without_changing_the_file() {
    let dir = TempDir::new("snbt-invalid");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
        ],
    );
    assert!(stdout(&output).contains("ERROR (apply)"), "{output:?}");
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn machine_json_prints_typed_values_without_human_output() {
    let dir = TempDir::new("machine-print");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--print",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["command"], "print");
    assert_eq!(value["summary"]["succeeded"], 1);
    assert_eq!(value["results"][0]["type"], "short");
    assert_eq!(value["results"][0]["value"], 20);
    assert!(!stdout(&output).contains("Operation complete"));
}

#[test]
fn machine_json_reports_edit_results_and_failures() {
    let dir = TempDir::new("machine-edit");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "42s",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["value"], 42);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
            "--machine-json",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["summary"]["failed"], 1);
    assert!(value["results"][0]["error"].is_string());
}

#[test]
fn machine_json_option_errors_stay_machine_readable() {
    let dir = TempDir::new("machine-option-error");
    let output = run(dir.path(), &["--machine-json", "--bogus"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "invalid_options");
}

#[test]
fn output_truncation_and_friendly_errors_are_opt_in() {
    let dir = TempDir::new("output-policy");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Name",
            "--print",
            "--max-output",
            "8",
        ],
    );
    assert!(stdout(&output).contains("Nam..."), "{output:?}");
    assert!(!stdout(&output).contains("Steve"), "{output:?}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
            "--friendly-errors",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).contains("Error:"), "{output:?}");
    assert!(
        !stderr(&output).contains("Unhandled exception"),
        "{output:?}"
    );
}

#[test]
fn backup_default_never_timestamp_and_directory_modes() {
    let dir = TempDir::new("backup-default");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Health", "--setvalue", "15"],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");
    assert_eq!(
        std::fs::read(dir.path().join("test.dat.bak")).unwrap(),
        original
    );

    let dir = TempDir::new("backup-never");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Health",
            "--setvalue",
            "15",
            "--backup",
            "never",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");
    assert!(!dir.path().join("test.dat.bak").exists());
    assert!(nbt_format::load_tree_file(path, CompressionType::GZip).is_ok());

    let dir = TempDir::new("backup-timestamp");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let original = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Health",
            "--setvalue",
            "15",
            "--backup",
            "timestamp",
            "--backup-dir",
            "backups",
        ],
    );
    assert!(stdout(&output).contains("OK"), "{output:?}");
    let backups = std::fs::read_dir(dir.path().join("backups"))
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(backups[0].path()).unwrap(), original);
    assert!(!dir.path().join("test.dat.bak").exists());
}

#[test]
fn tag_path_print_and_printtree_select_the_requested_tag() {
    let dir = TempDir::new("tag-path-print");
    write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Name",
            "--print",
            "--types",
        ],
    );
    let text = stdout(&output);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("<T> Name: Steve"), "output: {text}");
    assert!(!text.contains("LevelName"), "output: {text}");
    assert!(!text.contains("<N>"), "output: {text}");

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Name",
            "--printtree",
        ],
    );
    let text = stdout(&output);
    assert!(
        text.lines().next() == Some(" + Name: Steve"),
        "output: {text}"
    );
    assert!(!text.contains("LevelName"), "output: {text}");
}

#[test]
fn missing_tag_path_print_fails_instead_of_printing_the_root() {
    let dir = TempDir::new("tag-path-missing");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Nope",
            "--print",
            "--machine-json",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["summary"]["failed"], 1);
    assert!(value["results"][0]["error"].is_string());
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn friendly_errors_fail_when_no_path_matches() {
    let dir = TempDir::new("friendly-no-target");
    let output = run(
        dir.path(),
        &["--path", "missing.dat", "--print", "--friendly-errors"],
    );
    assert!(!output.status.success(), "{output:?}");
    assert!(
        stderr(&output).contains("did not select any nodes"),
        "{output:?}"
    );
}

#[test]
fn zlib_files_are_auto_detected_and_keep_their_compression() {
    let dir = TempDir::new("zlib-auto");
    let path = write_fixture(&dir, "test.dat", CompressionType::Zlib);
    let output = run(dir.path(), &["--path", "test.dat", "--print"]);
    assert!(output.status.success(), "{output:?}");
    assert!(stdout(&output).contains("Nodes succeeded: 1"), "{output:?}");

    let output = run(
        dir.path(),
        &["--path", "test.dat/Level/Health", "--setvalue", "15"],
    );
    assert!(output.status.success(), "{output:?}");
    let (tree, compression) = nbt_format::compression::load_tree_file_auto(path).unwrap();
    assert_eq!(compression, CompressionType::Zlib);
    assert_eq!(
        tree.root.unwrap().get("Level").and_then(|level| {
            let Tag::Compound(level) = level else {
                return None;
            };
            level.get("Health").cloned()
        }),
        Some(Tag::Short(15))
    );
}

#[test]
fn negative_tag_path_indices_select_the_last_list_element() {
    let dir = TempDir::new("negative-index");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Nums[-1]",
            "--print",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["type"], "int");
    assert_eq!(value["results"][0]["value"], 2);
}

#[test]
fn long_array_elements_support_direct_edit_and_negative_indices() {
    let dir = TempDir::new("long-array-index");
    let mut tree = sample_tree();
    if let Some(Tag::Compound(level)) = tree.root.as_mut().unwrap().get_mut("Level") {
        level.set("Longs", Tag::LongArray(vec![5, 6, 7, 8, 9, 10, 11]));
    }
    let path = dir.path().join("arrays.nbt");
    save_tree_file(&path, CompressionType::None, &tree).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "arrays.nbt",
            "--tag-path",
            "$.Level.Longs[5]",
            "--set",
            "42L",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["type"], "long");
    assert_eq!(value["results"][0]["value"], "42");
    assert_eq!(value["results"][0]["validated"], true);

    let output = run(
        dir.path(),
        &[
            "--path",
            "arrays.nbt",
            "--tag-path",
            "$.Level.Longs[-1]",
            "--setvalue",
            "99",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["value"], "99");

    let output = run(
        dir.path(),
        &[
            "--path",
            "arrays.nbt",
            "--tag-path",
            "$.Level.Longs[-1]",
            "--print",
            "--types",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(stdout(&output).contains("<l> 99"), "{output:?}");

    let before_invalid = std::fs::read(&path).unwrap();
    for (tag_path, value) in [("$.Level.Longs[99]", "1L"), ("$.Level.Longs[0]", "1")] {
        let output = run(
            dir.path(),
            &[
                "--path",
                "arrays.nbt",
                "--tag-path",
                tag_path,
                "--set",
                value,
                "--machine-json",
            ],
        );
        assert!(!output.status.success(), "{tag_path}: {output:?}");
        assert_eq!(std::fs::read(&path).unwrap(), before_invalid);
    }

    let loaded = nbt_format::load_tree_file(&path, CompressionType::None).unwrap();
    assert_eq!(
        loaded.root.unwrap().get("Level").and_then(|level| {
            let Tag::Compound(level) = level else {
                return None;
            };
            level.get("Longs").cloned()
        }),
        Some(Tag::LongArray(vec![5, 6, 7, 8, 9, 42, 99]))
    );
}

#[test]
fn no_op_edit_preserves_empty_end_list_bytes() {
    let dir = TempDir::new("empty-end-list");
    let mut root = TagCompound::new();
    root.add("empty", Tag::List(TagList::new(TagType::End)));
    root.add("x", Tag::Int(42));
    let tree = NbtTree::with_root("", root);
    let path = dir.path().join("raw.nbt");
    save_tree_file(&path, CompressionType::None, &tree).unwrap();
    let before = std::fs::read(&path).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "raw.nbt",
            "--tag-path",
            "$.x",
            "--set",
            "42",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn create_command_creates_a_missing_nbt_file() {
    let dir = TempDir::new("create-file");
    let output = run(
        dir.path(),
        &[
            "--path",
            "new.dat",
            "--create",
            "{LevelName:\"New World\"}",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["command"], "create");
    assert_eq!(value["results"][0]["type"], "compound");

    let (tree, compression) =
        nbt_format::compression::load_tree_file_auto(dir.path().join("new.dat")).unwrap();
    assert_eq!(compression, CompressionType::GZip);
    assert_eq!(
        tree.root.unwrap().get("LevelName"),
        Some(&Tag::String("New World".into()))
    );
}

#[test]
fn set_and_merge_create_missing_intermediate_compounds() {
    let dir = TempDir::new("missing-intermediate");
    write_fixture(&dir, "test.dat", CompressionType::GZip);

    for (tag_path, command, value, expected_path) in [
        ("$.New.Nested.Value", "--set", "42", "$.New.Nested.Value"),
        (
            "$.Merged.Deep",
            "--merge",
            "{Flag:1b}",
            "$.Merged.Deep.Flag",
        ),
    ] {
        let output = run(
            dir.path(),
            &["--path", "test.dat", "--tag-path", tag_path, command, value],
        );
        assert!(output.status.success(), "{output:?}");
        let output = run(
            dir.path(),
            &[
                "--path",
                "test.dat",
                "--tag-path",
                expected_path,
                "--print",
                "--machine-json",
            ],
        );
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn machine_json_preserves_large_long_values_as_strings() {
    let dir = TempDir::new("machine-long");
    let mut root = TagCompound::new();
    root.add("Big", Tag::Long(9_007_199_254_740_993));
    root.add("Longs", Tag::LongArray(vec![i64::MAX]));
    let path = dir.path().join("big.nbt");
    save_tree_file(&path, CompressionType::None, &NbtTree::with_root("", root)).unwrap();
    let output = run(
        dir.path(),
        &["--path", "big.nbt", "--print", "--machine-json"],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["value"]["Big"], "9007199254740993");
    assert_eq!(
        value["results"][0]["value"]["Longs"],
        serde_json::json!(["9223372036854775807"])
    );
}

#[test]
fn max_output_limits_printtree_and_machine_values() {
    let dir = TempDir::new("max-output");
    let mut root = TagCompound::new();
    for index in 0..100 {
        root.add(format!("Key{index}"), Tag::String("x".repeat(100)));
    }
    let path = dir.path().join("large.nbt");
    save_tree_file(&path, CompressionType::None, &NbtTree::with_root("", root)).unwrap();

    let output = run(
        dir.path(),
        &["--path", "large.nbt", "--printtree", "--max-output", "256"],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(
        stdout(&output).chars().count() <= 256,
        "{}",
        stdout(&output)
    );

    let output = run(
        dir.path(),
        &[
            "--path",
            "large.nbt",
            "--print",
            "--machine-json",
            "--max-output",
            "1024",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.len() <= 1024, "{}", output.stdout.len());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["output_truncated"], true);
}

#[test]
fn concurrent_edits_to_the_same_file_keep_every_update() {
    use std::process::{Command as ProcessCommand, Stdio};

    let dir = TempDir::new("concurrent-edits");
    write_fixture(&dir, "test.dat", CompressionType::None);
    let mut children = Vec::new();
    for index in 0..8 {
        children.push(
            ProcessCommand::new(env!("CARGO_BIN_EXE_nbtutil"))
                .current_dir(dir.path())
                .args([
                    "--path",
                    "test.dat",
                    "--tag-path",
                    "$.Concurrent",
                    "--merge",
                    &format!("{{Key{index}:{index}}}"),
                    "--backup",
                    "never",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for child in children {
        assert!(child.wait_with_output().unwrap().status.success());
    }
    let tree =
        nbt_format::load_tree_file(dir.path().join("test.dat"), CompressionType::None).unwrap();
    let root = tree.root.unwrap();
    let Tag::Compound(concurrent) = root.get("Concurrent").unwrap() else {
        panic!("Concurrent is not a compound");
    };
    for index in 0..8 {
        assert_eq!(
            concurrent.get(&format!("Key{index}")),
            Some(&Tag::Int(index))
        );
    }
}

#[test]
fn create_supports_compression_root_name_and_explicit_overwrite() {
    let dir = TempDir::new("create-options");
    for (name, compression) in [
        ("raw.nbt", CompressionType::None),
        ("zlib.nbt", CompressionType::Zlib),
        ("deflate.nbt", CompressionType::Deflate),
    ] {
        let output = run(
            dir.path(),
            &[
                "--path",
                name,
                "--create",
                "{Value:42}",
                "--compression",
                match compression {
                    CompressionType::None => "none",
                    CompressionType::Zlib => "zlib",
                    CompressionType::Deflate => "deflate",
                    _ => unreachable!(),
                },
                "--root-name",
                "custom",
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let (tree, actual) =
            nbt_format::compression::load_tree_file_auto(dir.path().join(name)).unwrap();
        assert_eq!(actual, compression);
        assert_eq!(tree.name, "custom");
    }

    let path = write_fixture(&dir, "existing.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();
    let output = run(
        dir.path(),
        &["--path", "existing.dat", "--create", "{Value:42}"],
    );
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let output = run(
        dir.path(),
        &[
            "--path",
            "existing.dat",
            "--create",
            "{Value:42}",
            "--overwrite",
            "--compression",
            "none",
            "--root-name",
            "replacement",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let (tree, compression) =
        nbt_format::compression::load_tree_file_auto(dir.path().join("existing.dat")).unwrap();
    assert_eq!(compression, CompressionType::None);
    assert_eq!(tree.name, "replacement");
    assert_eq!(tree.root.unwrap().get("Value"), Some(&Tag::Int(42)));
}

#[test]
fn large_snbt_can_be_read_from_a_file() {
    let dir = TempDir::new("large-snbt");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let payload = format!("\"{}\"", "x".repeat(40_000));
    std::fs::write(dir.path().join("payload.snbt"), &payload).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Blob",
            "--set",
            "@payload.snbt",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let tree =
        nbt_format::load_tree_file(dir.path().join("test.dat"), CompressionType::GZip).unwrap();
    let root = tree.root.unwrap();
    let Some(Tag::String(blob)) = root.get("Blob") else {
        panic!(
            "Blob has unexpected type: {:?}",
            root.get("Blob").map(Tag::tag_type)
        );
    };
    assert_eq!(blob.len(), 40_000);
    assert!(blob.chars().all(|ch| ch == 'x'));

    use std::process::{Command as ProcessCommand, Stdio};
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_nbtutil"))
        .current_dir(dir.path())
        .args([
            "--path",
            "test.dat",
            "--tag-path",
            "$.FromStdin",
            "--set",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
}

#[test]
fn recognizable_little_endian_nbt_is_auto_detected_and_preserved() {
    let dir = TempDir::new("little-endian-auto");
    let bytes = [10, 0, 0, 3, 1, 0, b'x', 42, 0, 0, 0, 0];
    let path = dir.path().join("little.nbt");
    std::fs::write(&path, bytes).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "little.nbt",
            "--tag-path",
            "$.x",
            "--set",
            "43",
            "--byte-order",
            "auto",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["results"][0]["validated"], true);
    assert_eq!(value["results"][0]["value"], 43);

    let (loaded, compression, order) = nbt_format::load_tree_file_auto_detect(&path).unwrap();
    assert_eq!(compression, CompressionType::None);
    assert_eq!(order, nbt_format::ByteOrder::Little);
    assert_eq!(loaded.root.unwrap().get("x"), Some(&Tag::Int(43)));
}

#[test]
fn explicit_big_endian_still_rejects_recognizable_little_endian_nbt() {
    let dir = TempDir::new("little-endian-explicit-big");
    let bytes = [10, 0, 0, 3, 1, 0, b'x', 42, 0, 0, 0, 0];
    let path = dir.path().join("little.nbt");
    std::fs::write(&path, bytes).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "little.nbt",
            "--tag-path",
            "$.x",
            "--set",
            "43",
            "--byte-order",
            "big",
            "--machine-json",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert!(value["error"]["message"]
        .as_str()
        .unwrap()
        .contains("little-endian NBT"));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn explicit_little_endian_files_round_trip_without_changing_byte_order() {
    let dir = TempDir::new("little-endian-explicit");
    let path = dir.path().join("little.nbt");
    let mut tree = sample_tree();
    tree.name = "root".into();
    nbt_format::save_tree_file_with_order(
        &path,
        CompressionType::None,
        &tree,
        Default::default(),
        nbt_format::ByteOrder::Little,
    )
    .unwrap();
    let before = std::fs::read(&path).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "little.nbt",
            "--tag-path",
            "$.Level.Health",
            "--print",
            "--byte-order",
            "little",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["value"], 20);

    let output = run(
        dir.path(),
        &[
            "--path",
            "little.nbt",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "42s",
            "--byte-order",
            "little",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let (loaded, compression) = nbt_format::compression::load_tree_file_auto_with_order(
        &path,
        nbt_format::ByteOrder::Little,
    )
    .unwrap();
    assert_eq!(compression, CompressionType::None);
    assert_eq!(
        loaded.root.unwrap().get("Level").and_then(|level| {
            let Tag::Compound(level) = level else {
                return None;
            };
            level.get("Health").cloned()
        }),
        Some(Tag::Short(42))
    );
    assert_ne!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn little_endian_create_honors_explicit_byte_order() {
    let dir = TempDir::new("little-endian-create");
    let output = run(
        dir.path(),
        &[
            "--path",
            "new.nbt",
            "--create",
            "{Value:16909060}",
            "--byte-order",
            "little",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let bytes = nbt_format::decompress_bytes(
        CompressionType::GZip,
        &std::fs::read(dir.path().join("new.nbt")).unwrap(),
    )
    .unwrap();
    assert!(bytes
        .windows(4)
        .any(|window| window == 16909060i32.to_le_bytes()));
    assert!(!bytes
        .windows(4)
        .any(|window| window == 16909060i32.to_be_bytes()));
    let (tree, _) = nbt_format::compression::load_tree_file_auto_with_order(
        dir.path().join("new.nbt"),
        nbt_format::ByteOrder::Little,
    )
    .unwrap();
    assert_eq!(tree.root.unwrap().get("Value"), Some(&Tag::Int(16909060)));
}

#[test]
fn quoted_root_keys_work_with_tag_path_print() {
    let dir = TempDir::new("quoted-root-key");
    let mut root = TagCompound::new();
    root.add("weird.key", Tag::String("ok".into()));
    let path = dir.path().join("quoted.nbt");
    save_tree_file(&path, CompressionType::None, &NbtTree::with_root("", root)).unwrap();
    let output = run(
        dir.path(),
        &[
            "--path",
            "quoted.nbt",
            "--tag-path",
            "$[\"weird.key\"]",
            "--print",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["value"], "ok");
}

#[test]
fn unsupported_float_array_snbt_fails_without_creating_a_file() {
    let dir = TempDir::new("float-array-rejected");
    for value in ["[F;1.5f]", "[D;]"] {
        let output = run(
            dir.path(),
            &["--path", "new.nbt", "--create", value, "--machine-json"],
        );
        assert!(!output.status.success(), "{value}: {output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["ok"], false);
        assert!(result["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("is not supported"));
        assert!(!dir.path().join("new.nbt").exists());
    }
}

#[test]
fn agent_print_returns_typed_full_document_tree() {
    let dir = TempDir::new("agent-print");
    write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--print",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["mode"], "agent");
    assert_eq!(value["command"], "print");
    assert_eq!(value["results"][0]["type"], "short");
    assert_eq!(value["results"][0]["value"], 20);

    let tree = &value["results"][0]["tree"];
    assert_eq!(tree["name"], "root");
    assert_eq!(tree["type"], "compound");
    let children = tree["children"].as_array().unwrap();
    let level_name = children
        .iter()
        .find(|node| node["name"] == "LevelName")
        .unwrap();
    assert_eq!(level_name["type"], "string");
    assert_eq!(level_name["value"], "Test World");
    let level = children
        .iter()
        .find(|node| node["name"] == "Level")
        .unwrap();
    let health = level["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Health")
        .unwrap();
    assert_eq!(health["type"], "short");
    assert_eq!(health["value"], 20);
    let nums = level["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Nums")
        .unwrap();
    assert_eq!(nums["type"], "list");
    assert_eq!(nums["element_type"], "int");
    assert_eq!(nums["children"][0]["name"], "0");
    assert_eq!(nums["children"][1]["value"], 2);
    let bytes = level["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Bytes")
        .unwrap();
    assert_eq!(bytes["type"], "byte_array");
    assert_eq!(bytes["value"], serde_json::json!([1, 2, 3]));
}

#[test]
fn agent_edit_echoes_the_saved_full_tree_even_for_a_nested_target() {
    let dir = TempDir::new("agent-edit");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Health",
            "--setvalue",
            "42",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let result = &value["results"][0];
    assert!(result["path"]
        .as_str()
        .unwrap()
        .ends_with("/test.dat/Level/Health"));
    assert_eq!(result["validated"], true);
    assert_eq!(result["value"], 42);
    let level = result["tree"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Level")
        .unwrap();
    assert_eq!(
        level["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["name"] == "Health")
            .unwrap()["value"],
        42
    );
    assert!(result["tree"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["name"] == "LevelName"));

    let loaded = nbt_format::load_tree_file(path, CompressionType::GZip).unwrap();
    assert_eq!(
        loaded.root.unwrap().get("Level").and_then(|level| {
            let Tag::Compound(level) = level else {
                return None;
            };
            level.get("Health").cloned()
        }),
        Some(Tag::Short(42))
    );
}

#[test]
fn agent_failures_remain_structured_without_uncommitted_tree_echo() {
    let dir = TempDir::new("agent-failure");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--set",
            "128b",
            "--agent",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["mode"], "agent");
    assert_eq!(value["command"], "set");
    assert_eq!(value["summary"]["failed"], 1);
    assert!(value["results"][0]["error"].is_string());
    assert!(value["results"][0].get("tree").is_none());
    assert!(value.get("error").is_none());
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn agent_remove_and_create_echo_the_resulting_document_tree() {
    let dir = TempDir::new("agent-remove-create");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--remove",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let result = &value["results"][0];
    assert_eq!(result["removed"], true);
    let level = result["tree"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Level")
        .unwrap();
    assert!(!level["children"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["name"] == "Health"));

    let output = run(
        dir.path(),
        &[
            "--path",
            "new.dat",
            "--create",
            "{LevelName:\"New World\"}",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let tree = &value["results"][0]["tree"];
    assert_eq!(tree["type"], "compound");
    assert_eq!(tree["children"][0]["name"], "LevelName");
    assert_eq!(tree["children"][0]["value"], "New World");
    assert!(dir.path().join("new.dat").is_file());
    assert!(path.is_file());
}

#[test]
fn agent_option_errors_are_single_json_objects() {
    let dir = TempDir::new("agent-option-error");
    let output = run(dir.path(), &["--agent", "--bogus"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).is_empty(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["mode"], "agent");
    assert_eq!(value["error"]["code"], "invalid_options");
}

#[test]
fn agent_mode_is_opt_in_and_help_lists_it() {
    let dir = TempDir::new("agent-compat");
    write_fixture(&dir, "test.dat", CompressionType::GZip);

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat",
            "--tag-path",
            "$.Level.Health",
            "--print",
            "--machine-json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(value.get("mode").is_none());
    assert!(value["results"][0].get("tree").is_none());

    let output = run(dir.path(), &["--help"]);
    assert!(stdout(&output).contains("-agent"), "{output:?}");
}

#[test]
fn agent_int64_values_are_strings_to_preserve_javascript_precision() {
    let dir = TempDir::new("agent-int64");
    let mut root = TagCompound::new();
    root.add("Big", Tag::Long(9_007_199_254_740_993));
    root.add("Longs", Tag::LongArray(vec![i64::MAX, i64::MIN]));
    let mut longs = TagList::new(TagType::Long);
    longs.add(Tag::Long(9_007_199_254_740_995));
    root.add("LongList", Tag::List(longs));
    let path = dir.path().join("big.nbt");
    save_tree_file(&path, CompressionType::None, &NbtTree::with_root("", root)).unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "big.nbt",
            "--tag-path",
            "$.Big",
            "--print",
            "--agent",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["type"], "long");
    assert_eq!(value["results"][0]["value"], "9007199254740993");
    let children = value["results"][0]["tree"]["children"].as_array().unwrap();
    assert_eq!(
        children.iter().find(|node| node["name"] == "Big").unwrap()["value"],
        "9007199254740993"
    );
    assert_eq!(
        children
            .iter()
            .find(|node| node["name"] == "Longs")
            .unwrap()["value"],
        serde_json::json!(["9223372036854775807", "-9223372036854775808"])
    );
    assert_eq!(
        children
            .iter()
            .find(|node| node["name"] == "LongList")
            .unwrap()["children"][0]["value"],
        "9007199254740995"
    );
}

#[test]
fn agent_tree_budget_truncates_large_trees_and_can_be_disabled() {
    let dir = TempDir::new("agent-tree-budget");
    let mut root = TagCompound::new();
    root.add("Bytes", Tag::ByteArray(vec![7; 600_000]));
    let path = dir.path().join("large.nbt");
    save_tree_file(&path, CompressionType::None, &NbtTree::with_root("", root)).unwrap();

    let output = run(dir.path(), &["--path", "large.nbt", "--print", "--agent"]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        output.stdout.len() < 10_000,
        "stdout bytes: {}",
        output.stdout.len()
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["tree_truncated"], true);
    assert_eq!(value["results"][0]["tree"]["type"], "compound");
    assert_eq!(value["results"][0]["tree_budget_bytes"], 1024 * 1024);
    let children = value["results"][0]["tree"]["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "Bytes");
    assert_eq!(children[0]["truncated"], true);
    assert!(children[0].get("value").is_none());

    let output = run(
        dir.path(),
        &[
            "--path",
            "large.nbt",
            "--print",
            "--agent",
            "--max-tree-bytes",
            "0",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(value["results"][0].get("tree_truncated").is_none());
    assert_eq!(
        value["results"][0]["tree"]["children"][0]["value"]
            .as_array()
            .unwrap()
            .len(),
        600_000
    );
}

#[test]
fn agent_paths_are_absolute_and_match_tree_paths_for_same_named_files() {
    let dir = TempDir::new("agent-paths");
    std::fs::create_dir_all(dir.path().join("one")).unwrap();
    std::fs::create_dir_all(dir.path().join("two")).unwrap();
    let one = dir.path().join("one/pf.nbt");
    let two = dir.path().join("two/pf.nbt");
    save_tree_file(&one, CompressionType::None, &sample_tree()).unwrap();
    save_tree_file(&two, CompressionType::None, &sample_tree()).unwrap();

    for path in [&one, &two] {
        let output = run(
            dir.path(),
            &["--path", &path.to_string_lossy(), "--print", "--agent"],
        );
        assert!(output.status.success(), "{output:?}");
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["results"][0]["path"], normalized_path(path));
        assert_eq!(value["results"][0]["tree_path"], normalized_path(path));
    }

    let output = run(
        dir.path(),
        &["--path", "./one/../one/pf.nbt", "--print", "--agent"],
    );
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"][0]["path"], normalized_path(&one));
    assert_eq!(value["results"][0]["tree_path"], normalized_path(&one));

    let output = run(dir.path(), &["--path", "*/pf.nbt", "--print", "--agent"]);
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut paths = value["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| result["path"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    paths.sort();
    let mut expected = vec![normalized_path(&one), normalized_path(&two)];
    expected.sort();
    assert_eq!(paths, expected);
    for result in value["results"].as_array().unwrap() {
        assert_eq!(result["path"], result["tree_path"]);
        assert!(result["tree"].is_object());
    }
}

#[test]
fn agent_directory_and_recursive_wildcards_return_documents_not_tags() {
    let dir = TempDir::new("agent-directory-glob");
    std::fs::create_dir_all(dir.path().join("sub/deep")).unwrap();
    let root_file = dir.path().join("a.nbt");
    let nested_file = dir.path().join("sub/b.nbt");
    let deep_file = dir.path().join("sub/deep/c.nbt");
    let dat_file = dir.path().join("ignored.dat");
    for path in [&root_file, &nested_file, &deep_file, &dat_file] {
        save_tree_file(path, CompressionType::None, &sample_tree()).unwrap();
    }

    let output = run(dir.path(), &["--path", "*.nbt", "--print", "--agent"]);
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["summary"]["succeeded"], 1);
    assert_eq!(value["results"][0]["path"], normalized_path(&root_file));

    for (pattern, expected_paths) in [
        (
            "**",
            vec![
                normalized_path(&root_file),
                normalized_path(&nested_file),
                normalized_path(&deep_file),
                normalized_path(&dat_file),
            ],
        ),
        (
            "**/*.nbt",
            vec![
                normalized_path(&root_file),
                normalized_path(&nested_file),
                normalized_path(&deep_file),
            ],
        ),
    ] {
        let output = run(dir.path(), &["--path", pattern, "--print", "--agent"]);
        assert!(output.status.success(), "{pattern}: {output:?}");
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            value["summary"]["succeeded"],
            expected_paths.len(),
            "{pattern}: {value}"
        );
        assert_eq!(value["summary"]["failed"], 0, "{pattern}: {value}");
        let mut paths = value["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|result| result["path"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        paths.sort();
        let mut expected = expected_paths;
        expected.sort();
        assert_eq!(paths, expected, "{pattern}");
    }

    let output = run(dir.path(), &["--path", ".", "--print", "--agent"]);
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["summary"]["succeeded"], 4, "{value}");
    for result in value["results"].as_array().unwrap() {
        assert!(result["tree"].is_object(), "{result}");
        assert_eq!(result["path"], result["tree_path"]);
    }
}

#[test]
fn agent_global_and_operation_failures_use_distinct_envelopes() {
    let dir = TempDir::new("agent-error-envelopes");

    for (path, code) in [("missing.nbt", "no_targets"), ("*.missing", "no_targets")] {
        let output = run(dir.path(), &["--path", path, "--print", "--agent"]);
        assert!(!output.status.success(), "{output:?}");
        assert!(stderr(&output).is_empty(), "{output:?}");
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["ok"], false);
        assert_eq!(value["mode"], "agent");
        assert_eq!(value["error"]["code"], code);
        assert!(value.get("command").is_none(), "{value}");
        assert!(value.get("results").is_none(), "{value}");
        assert!(value.get("summary").is_none(), "{value}");
    }

    let output = run(
        dir.path(),
        &["--path", "missing.nbt", "--delete-file", "--agent"],
    );
    assert!(!output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["mode"], "agent");
    assert_eq!(value["command"], "delete_file");
    assert_eq!(value["summary"]["failed"], 1);
    assert_eq!(
        value["results"][0]["path"],
        normalized_path(&dir.path().join("missing.nbt"))
    );
    assert!(value.get("error").is_none(), "{value}");
}

#[test]
fn agent_save_failure_is_an_operation_result_and_keeps_the_file_unchanged() {
    let dir = TempDir::new("agent-save-failure");
    let path = write_fixture(&dir, "test.dat", CompressionType::GZip);
    let before = std::fs::read(&path).unwrap();
    std::fs::write(dir.path().join("blocked"), b"not a directory").unwrap();

    let output = run(
        dir.path(),
        &[
            "--path",
            "test.dat/Level/Health",
            "--setvalue",
            "42",
            "--backup-dir",
            "blocked",
            "--agent",
        ],
    );
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["mode"], "agent");
    assert_eq!(value["command"], "setvalue");
    assert_eq!(value["summary"]["failed"], 1);
    assert!(value["results"][0]["error"].is_string(), "{value}");
    assert!(value.get("error").is_none(), "{value}");
    assert_eq!(std::fs::read(path).unwrap(), before);
}
