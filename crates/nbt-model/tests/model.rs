//! Model-level behaviour tests: editing, save round-trips, region chunks and
//! search.  These exercise the same code paths as the GUI and CLI.

use std::path::PathBuf;

use nbt_format::{
    save_tree_file, CompressionType, NbtTree, RegionFile, Tag, TagCompound, TagList, TagType,
};
use nbt_model::search::{NumericOperator, Rule, StringOperator, StringRule};
use nbt_model::shared::tag_to_shared;
use nbt_model::shared::{shared_to_tag, TagValue};
use nbt_model::{NodeId, NodeKind, NodeStore};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "nbt-model-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sample_tree() -> NbtTree {
    let mut root = TagCompound::new();
    root.add("Name", Tag::String("World".into()));
    let mut level = TagCompound::new();
    level.add("Health", Tag::Short(20));
    level.add("Xp", Tag::Int(7));
    level.add("Owner", Tag::String("Steve".into()));
    let mut nums = TagList::new(TagType::Int);
    nums.add(Tag::Int(1));
    nums.add(Tag::Int(2));
    nums.add(Tag::Int(3));
    level.add("Nums", Tag::List(nums));
    root.add("Level", Tag::Compound(level));
    root.add("Bytes", Tag::ByteArray(vec![1, 2, 3, 4]));
    NbtTree::with_root("root", root)
}

fn write_sample(dir: &TempDir, name: &str) -> String {
    let path = dir.file(name);
    save_tree_file(&path, CompressionType::GZip, &sample_tree()).unwrap();
    path
}

fn open(path: &str) -> (NodeStore, NodeId) {
    let mut store = NodeStore::new();
    let failures = store.open_paths(&[path.to_string()]);
    assert_eq!(failures, 0);
    let root = store.roots()[0];
    (store, root)
}

fn child_named(store: &NodeStore, parent: NodeId, name: &str) -> NodeId {
    store
        .children(parent)
        .iter()
        .copied()
        .find(|&child| store.node_name(child).as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing child {name}"))
}

fn child_path_named(store: &NodeStore, parent: NodeId, name: &str) -> NodeId {
    store
        .children(parent)
        .iter()
        .copied()
        .find(|&child| store.node_path_name(child) == name)
        .unwrap_or_else(|| panic!("missing child {name}"))
}

fn reload(path: &str) -> NbtTree {
    nbt_format::load_tree_file(path, CompressionType::GZip).unwrap()
}

#[test]
fn rename_tag_persists() {
    let dir = TempDir::new("rename");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    assert!(store.expand(root).is_ok());
    let level = child_named(&store, root, "Level");
    assert!(store.rename_tag(level, "Level2"));
    assert_eq!(store.node_name(level).as_deref(), Some("Level2"));
    store.save_all_roots().unwrap();

    let tree = reload(&path);
    let root_tag = tree.root.unwrap();
    assert!(root_tag.contains_key("Level2"));
    assert!(!root_tag.contains_key("Level"));
}

#[test]
fn duplicate_rename_is_rejected() {
    let dir = TempDir::new("rename-dup");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    assert!(!store.rename_tag(level, "Bytes"));
}

#[test]
fn edit_scalar_persists() {
    let dir = TempDir::new("edit");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    let health = child_named(&store, level, "Health");
    assert!(store.set_tag_value(health, TagValue::Short(15)));
    assert!(store.is_modified(root));
    store.save_all_roots().unwrap();

    let tree = reload(&path);
    let level_tag = tree.root.unwrap().get("Level").unwrap().clone();
    let Tag::Compound(level) = level_tag else {
        panic!("not a compound")
    };
    assert_eq!(level.get("Health"), Some(&Tag::Short(15)));
}

#[test]
fn edit_value_must_match_type() {
    let dir = TempDir::new("edit-type");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    let health = child_named(&store, level, "Health");
    assert!(!store.set_tag_value(health, TagValue::Int(1)));
}

#[test]
fn create_array_with_size_and_save() {
    let dir = TempDir::new("create");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let tag = nbt_model::shared::tag_to_shared(&Tag::ByteArray(vec![0; 5]));
    store.create_tag_with(root, Some("NewArray"), tag).unwrap();
    store.save_all_roots().unwrap();

    let tree = reload(&path);
    let root_tag = tree.root.unwrap();
    assert_eq!(root_tag.get("NewArray"), Some(&Tag::ByteArray(vec![0; 5])));
}

#[test]
fn list_reorder_and_delete_persist() {
    let dir = TempDir::new("list");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    let nums = child_named(&store, level, "Nums");
    store.expand(nums).unwrap();
    assert_eq!(store.children(nums).len(), 3);
    let first = store.children(nums)[0];
    assert!(store.change_relative_position(first, 1));
    // Now the order is 2, 1, 3.
    store.save_all_roots().unwrap();

    let tree = reload(&path);
    let level_tag = tree.root.unwrap().get("Level").unwrap().clone();
    let Tag::Compound(level) = level_tag else {
        panic!()
    };
    let Tag::List(list) = level.get("Nums").unwrap().clone() else {
        panic!()
    };
    assert_eq!(list.items(), &[Tag::Int(2), Tag::Int(1), Tag::Int(3)]);
}

#[test]
fn clipboard_copy_uses_tag_name() {
    let dir = TempDir::new("paste");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    let copy = store.copy_node(level).unwrap();
    assert_eq!(copy.name.as_deref(), Some("Level"));
}

#[test]
fn copy_paste_tag_between_containers() {
    let dir = TempDir::new("paste2");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    let owner = child_named(&store, level, "Owner");
    let clipboard = store.copy_node(owner).unwrap();
    // Paste into Level: name exists, so " (Copy 1)" is appended.
    assert!(store.paste_into(level, &clipboard));
    store.expand(level).unwrap();
    assert!(store
        .children(level)
        .iter()
        .any(|&child| store.node_name(child).as_deref() == Some("Owner (Copy 1)")));
}

#[test]
fn delete_tag_persists() {
    let dir = TempDir::new("delete");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    assert!(store.delete_node(level));
    store.save_all_roots().unwrap();
    let tree = reload(&path);
    assert!(!tree.root.unwrap().contains_key("Level"));
}

#[test]
fn region_chunk_edit_round_trip() {
    let dir = TempDir::new("region");
    let path = dir.file("r.0.0.mca");
    {
        let mut region = RegionFile::open(&path).unwrap();
        let mut chunk = TagCompound::new();
        chunk.add("xPos", Tag::Int(0));
        chunk.add("zPos", Tag::Int(0));
        let mut level = TagCompound::new();
        level.add("Status", Tag::String("full".into()));
        chunk.add("Level", Tag::Compound(level));
        let tree = NbtTree::with_root("", chunk);
        region.write_chunk(0, 0, &tree.to_bytes().unwrap()).unwrap();
    }

    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let chunk = child_path_named(&store, root, "0.0");
    store.expand(chunk).unwrap();
    let level = child_named(&store, chunk, "Level");
    store.expand(level).unwrap();
    let status = child_named(&store, level, "Status");
    assert!(store.set_string_value(status, "partial"));
    store.save_all_roots().unwrap();

    // Re-open the region and parse the chunk.
    let mut region = RegionFile::open(&path).unwrap();
    let data = region.get_chunk_data(0, 0).unwrap().unwrap();
    let tree = NbtTree::read_from(&mut &data[..]).unwrap();
    let root = tree.root.unwrap();
    let Tag::Compound(chunk) = root.get("Level").unwrap().clone() else {
        panic!()
    };
    assert_eq!(chunk.get("Status"), Some(&Tag::String("partial".into())));
}

#[test]
fn region_chunk_delete_is_deferred_until_save() {
    let dir = TempDir::new("region-delete");
    let path = dir.file("r.0.0.mca");
    {
        let mut region = RegionFile::open(&path).unwrap();
        let tree = NbtTree::with_root("", TagCompound::new());
        region.write_chunk(1, 2, &tree.to_bytes().unwrap()).unwrap();
    }
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let chunk = child_path_named(&store, root, "1.2");
    assert!(store.delete_node(chunk));
    assert!(store.has_modifications());
    // Refresh discards the queued deletion and restores the chunk. A later
    // Save must leave it on disk until the user deletes it again.
    assert!(store.refresh(root));
    assert!(!store.has_modifications());
    let chunk = child_path_named(&store, root, "1.2");
    store.save_all_roots().unwrap();
    assert!(store.delete_node(chunk));
    {
        let region = RegionFile::open(&path).unwrap();
        assert_eq!(region.has_chunk(1, 2), Some(true));
    }
    store.save_all_roots().unwrap();
    let region = RegionFile::open(&path).unwrap();
    assert_eq!(region.has_chunk(1, 2), Some(false));
    assert!(!store.has_modifications());
}

#[test]
fn cubic_region_refresh_and_save_persist_only_confirmed_deletions() {
    let dir = TempDir::new("cubic-delete");
    let path = dir.file("r2.0.0.0.mca");
    let bytes = sample_tree().to_bytes().unwrap();
    {
        let mut region = RegionFile::open_cubic(&path).unwrap();
        region.write_chunk(1, 2, &bytes).unwrap();
        region.write_chunk(0, 4, &bytes).unwrap();
    }
    let (mut store, root) = open(&path);
    assert_eq!(store.children(root).len(), 2);
    let chunk = child_path_named(&store, root, "1.2");
    assert!(store.delete_node(chunk));
    assert!(store.refresh(root));
    store.save_all_roots().unwrap();
    let chunk = child_path_named(&store, root, "1.2");
    assert!(store.delete_node(chunk));
    assert_eq!(
        RegionFile::open_cubic(&path)
            .unwrap()
            .get_chunk_data(1, 2)
            .unwrap(),
        Some(bytes.clone())
    );
    store.save_all_roots().unwrap();
    let mut region = RegionFile::open_cubic(&path).unwrap();
    assert_eq!(region.has_chunk(1, 2), Some(false));
    assert_eq!(region.get_timestamp(1, 2), Some(0));
    assert_eq!(region.get_chunk_data(0, 4).unwrap(), Some(bytes));
    assert!(!store.has_modifications());
}

#[test]
fn failed_region_save_keeps_all_edits_and_deletions_for_retry() {
    let dir = TempDir::new("delete-retry");
    let path = dir.file("r.0.0.mca");
    {
        let mut region = RegionFile::open(&path).unwrap();
        for x in 0..4 {
            region
                .write_chunk(x, 0, &sample_tree().to_bytes().unwrap())
                .unwrap();
        }
    }
    // The last chunk is listed in the header, but its sector is missing.
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    let length = file.metadata().unwrap().len();
    file.set_len(length - 4096).unwrap();
    let (mut store, root) = open(&path);
    let before = std::fs::read(&path).unwrap();
    let chunk = child_path_named(&store, root, "2.0");
    store.expand(chunk).unwrap();
    let name = child_named(&store, chunk, "Name");
    assert!(store.set_string_value(name, "Changed"));
    for key in ["0.0", "3.0", "1.0"] {
        let chunk = child_path_named(&store, root, key);
        assert!(store.delete_node(chunk));
    }
    let error = store.save_all_roots().unwrap_err();
    assert!(
        matches!(&error,nbt_model::StoreError::Save {path: failed_path,source:nbt_format::NbtError::Region(nbt_format::RegionError::InvalidRange{x:3,z:0})} if failed_path == &path)
    );
    assert_eq!(
        error.render(nbt_text::I18n::new(nbt_text::Lang::ZhCn)),
        format!("无法保存 {path}：区块 (3, 0) 的扇区范围无效")
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(store.is_modified(chunk));
    assert!(store.has_modifications());
    let NodeKind::RegionFile {
        region: Some(region),
        delete_queue,
        ..
    } = store.kind(root)
    else {
        panic!()
    };
    assert_eq!(
        delete_queue.iter().map(|key| key.x).collect::<Vec<_>>(),
        [0, 3, 1]
    );
    assert_eq!(region.borrow().has_chunk(0, 0), Some(true));
    assert_eq!(region.borrow().has_chunk(1, 0), Some(true));
    file.set_len(length).unwrap();
    drop(file);
    *region.borrow_mut() = RegionFile::open(&path).unwrap();
    let repaired = std::fs::read(&path).unwrap();
    store.save_all_roots().unwrap();
    assert_eq!(std::fs::read(format!("{path}.bak")).unwrap(), repaired);
    assert!(!store.has_modifications());
    let mut on_disk = RegionFile::open(&path).unwrap();
    let payload = on_disk.get_chunk_data(2, 0).unwrap().unwrap();
    let tree = NbtTree::read_from(&mut &payload[..]).unwrap();
    assert_eq!(
        tree.root.unwrap().get("Name"),
        Some(&Tag::String("Changed".into()))
    );
    for x in [0, 1, 3] {
        assert_eq!(on_disk.has_chunk(x, 0), Some(false));
    }
}

#[test]
fn refresh_keeps_expanded_root() {
    let dir = TempDir::new("refresh");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    assert!(store.refresh(root));
    assert!(store.is_expanded(root));
    // Children were recreated.
    assert!(!store.children(root).is_empty());
}

#[test]
fn modified_flags_propagate_and_clear_after_save() {
    let dir = TempDir::new("modified");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    assert!(!store.is_modified(root));
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();
    let health = child_named(&store, level, "Health");
    store.set_tag_value(health, TagValue::Short(1));
    assert!(store.is_modified(root));
    assert!(store.has_modifications());
    store.save_all_roots().unwrap();
    assert!(!store.has_modifications());
}

#[test]
fn search_rules_and_walk() {
    let dir = TempDir::new("search");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();

    let rule = Rule::integral(TagType::Short, "Health", NumericOperator::Equals, 20);
    let mut matched = Vec::new();
    assert!(rule.matches(&store, level, &mut matched));
    assert_eq!(matched.len(), 1);

    let string_rule = Rule::String(StringRule {
        name: "Owner".into(),
        value: "Ste".into(),
        operator: StringOperator::Contains,
    });
    let mut matched = Vec::new();
    assert!(string_rule.matches(&store, level, &mut matched));

    // Name/value search walk finds the Owner tag.
    let mut results = Vec::new();
    let mut test = |store: &mut NodeStore, node: NodeId| {
        nbt_model::search::matches_name_value(store, node, Some("owner"), None)
    };
    let mut discover = |_store: &mut NodeStore, node: NodeId| results.push(node);
    let mut collapse = |_store: &mut NodeStore, _node: NodeId| {};
    nbt_model::search::walk(
        &mut store,
        root,
        false,
        &mut test,
        &mut discover,
        &mut collapse,
    );
    assert!(!results.is_empty());
}

#[test]
fn replacement_flow_adds_tags_and_syncs_children() {
    let dir = TempDir::new("replace");
    let path = write_sample(&dir, "level.dat");
    let (mut store, root) = open(&path);
    store.expand(root).unwrap();
    let level = child_named(&store, root, "Level");
    store.expand(level).unwrap();

    // Adding a duplicate name fails, like IDictionary.Add.
    let duplicate = tag_to_shared(&Tag::Short(30));
    assert!(!store.add_named_tag_copy(level, "Health", &duplicate));

    let armor = tag_to_shared(&Tag::String("iron".into()));
    assert!(store.add_named_tag_copy(level, "Armor", &armor));
    store.sync_tag(level);
    let armor_node = child_named(&store, level, "Armor");
    assert_eq!(
        shared_to_tag(&store.tag_node_of(armor_node).unwrap()),
        Tag::String("iron".into())
    );

    store.save_all_roots().unwrap();
    let tree = reload(&path);
    let Tag::Compound(level_tag) = tree.root.unwrap().get("Level").unwrap().clone() else {
        panic!()
    };
    assert_eq!(level_tag.get("Armor"), Some(&Tag::String("iron".into())));

    // Deleting through the model and syncing removes the child again.
    assert!(store.delete_node(armor_node));
    store.sync_tag(level);
    assert!(store
        .children(level)
        .iter()
        .all(|&child| store.node_name(child).as_deref() != Some("Armor")));
}

#[test]
fn file_type_registry_behaviour() {
    let dir = TempDir::new("registry");
    let path = write_sample(&dir, "custom.bin");
    let mut store = NodeStore::new();
    // Unknown extension: fallback NBT detection.
    let failures = store.open_paths(std::slice::from_ref(&path));
    assert_eq!(failures, 0);
    assert!(matches!(
        store.kind(store.roots()[0]),
        NodeKind::NbtFile { .. }
    ));

    std::fs::write(dir.file("notnbt.dat"), b"hello").unwrap();
    let mut store = NodeStore::new();
    let failures = store.open_paths(&[dir.file("notnbt.dat")]);
    assert_eq!(failures, 1);
}

#[test]
fn directory_probes_headers_and_explicit_open_reuses_validated_tree() {
    let dir = TempDir::new("lazy-load");
    let bad = dir.file("truncated.dat");
    std::fs::write(&bad, [10, 0]).unwrap();
    let (mut store, directory) = open(dir.0.to_str().unwrap());
    let candidate = child_path_named(&store, directory, "truncated.dat");
    assert!(store.compound_tag(candidate).is_none());
    assert!(store.expand(candidate).is_err());
    assert_eq!(store.open_paths(&[bad]), 1);

    let first = write_sample(&dir, "first.nbt");
    let second = write_sample(&dir, "second.dat");
    assert_eq!(store.open_paths(&[first, second.clone()]), 0);
    let id = store.roots()[1];
    std::fs::remove_file(second).unwrap();
    store.expand(id).unwrap();
    assert_eq!(
        store.node_display(child_named(&store, id, "Name")),
        "Name: World"
    );
}

#[test]
fn failed_backup_keeps_document_dirty_and_clean_save_preserves_backup() {
    let dir = TempDir::new("backup-retry");
    let path = write_sample(&dir, "level.dat");
    let original = std::fs::read(&path).unwrap();
    let backup = dir.file("level.dat.bak");
    let (mut store, root) = open(&path);
    let name = child_named(&store, root, "Name");
    store.set_string_value(name, "Changed");
    std::fs::create_dir(&backup).unwrap();
    assert!(store.save_all_roots().is_err());
    assert!(store.is_modified(name));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    std::fs::remove_dir(&backup).unwrap();
    store.save_all_roots().unwrap();
    store.save_all_roots().unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), original);
    assert_eq!(
        reload(&path).root.unwrap().get("Name"),
        Some(&Tag::String("Changed".into()))
    );
}
