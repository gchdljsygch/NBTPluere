use nbt_format::{save_tree_file, CompressionType, NbtTree, Tag, TagCompound};
fn main() {
    let mut root = TagCompound::new();
    root.add("LevelName", Tag::String("Test World".into()));
    let mut level = TagCompound::new();
    level.add("Health", Tag::Short(20));
    level.add("Name", Tag::String("Steve".into()));
    root.add("Level", Tag::Compound(level));
    let path = std::env::args().nth(1).unwrap();
    save_tree_file(
        path,
        CompressionType::GZip,
        &NbtTree::with_root("root", root),
    )
    .unwrap();
}
