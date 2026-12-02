//! Creates a small `r.0.0.mca` region file for manual smoke tests.

use nbt_format::{NbtTree, RegionFile, Tag, TagCompound, TagList, TagType};

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: make_region <path/to/r.0.0.mca>");
    let mut region = RegionFile::open(&path).expect("create region");

    for (x, z) in [(0, 0), (1, 0), (5, 7)] {
        let mut root = TagCompound::new();
        root.add("LevelName", Tag::String("Region Fixture".into()));
        let mut level = TagCompound::new();
        level.add("xPos", Tag::Int(x));
        level.add("zPos", Tag::Int(z));
        level.add("Sections", Tag::List(TagList::new(TagType::Compound)));
        root.add("Level", Tag::Compound(level.clone()));
        let tree = NbtTree::with_root("", root);
        region
            .write_chunk(x, z, &tree.to_bytes().expect("serialize chunk"))
            .expect("write chunk");
    }
    region.close();
    println!("wrote {path}");
}
