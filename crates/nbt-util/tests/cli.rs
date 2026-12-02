//! End-to-end tests for the `nbtutil` binary, mirroring `NBTUtil` usage.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nbt_format::{save_tree_file, CompressionType, NbtTree, Tag, TagCompound, TagList, TagType};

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
}

#[test]
fn missing_path_prints_error_and_usage() {
    let dir = TempDir::new("nopath");
    let output = run(dir.path(), &["--print"]);
    let text = stdout(&output);
    assert!(text.contains("Error: You must specify a path"));
    assert!(text.contains("Program Options:"));
    assert!(output.status.success());
}

#[test]
fn no_command_prints_error() {
    let dir = TempDir::new("nocmd");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["-path", "test.dat"]);
    let text = stdout(&output);
    assert!(text.contains("Error: No command specified"));
}

#[test]
fn invalid_options_for_command() {
    let dir = TempDir::new("invalidopts");
    write_fixture(&dir, "test.dat", CompressionType::GZip);
    let output = run(dir.path(), &["-path", "test.dat", "--setvalue="]);
    let text = stdout(&output);
    assert!(text.contains("Error: Invalid options specified for the given command"));
}

#[test]
fn unknown_option_crashes_like_ndesk() {
    let dir = TempDir::new("unknown");
    let output = run(dir.path(), &["--bogus"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("No option found for: --bogus"));
}

#[test]
fn missing_path_yields_zero_nodes() {
    let dir = TempDir::new("missing");
    let output = run(dir.path(), &["--path", "does-not-exist.dat", "--print"]);
    let text = stdout(&output);
    assert!(
        text.contains("Nodes succeeded: 0  Nodes failed: 0"),
        "output: {text}"
    );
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
