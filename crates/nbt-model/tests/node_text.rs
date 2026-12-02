use nbt_model::search::{matches_name_value, matches_name_value_in};
use nbt_model::{
    tag_to_shared, GroupRule, NodeKind, NodeStore, NodeText, Rule, StringOperator, StringRule, Tag,
};
use nbt_text::{I18n, Key};

#[test]
fn tag_summaries_preserve_english_display_and_sort_keys() {
    for (tag, expected) in [
        (Tag::Byte(255), "-1"),
        (Tag::Double(1.5), "1.5"),
        (Tag::String("a\nb".into()), "a¶b"),
        (Tag::ByteArray(vec![1]), "1 bytes"),
        (Tag::IntArray(vec![1, 2]), "2 integers"),
        (Tag::ShortArray(vec![]), "0 shorts"),
        (Tag::LongArray(vec![1]), "1 long integers"),
    ] {
        let text = NodeText::tag(None, &tag_to_shared(&tag));
        assert_eq!(text.render(I18n::default()), expected);
        assert_eq!(text.node_sort_key(), expected);
    }
}

#[test]
fn search_uses_the_rendered_label_and_sorting_keeps_its_canonical_key() {
    let i18n = I18n::with_catalog(&[(Key::OneEntry, "item({0})"), (Key::NamedValue, "{1}/{0}")]);
    let mut store = NodeStore::new();
    let mut child = nbt_format::TagCompound::new();
    child.add("x", Tag::Int(1));
    let mut root = nbt_format::TagCompound::new();
    root.add("{1}", Tag::Compound(child));
    let root = store.add_root(NodeKind::Tag {
        tag: tag_to_shared(&Tag::Compound(root)),
    });
    store.expand(root).unwrap();
    let id = store.children(root)[0];
    let text = store.node_text(id);
    assert_eq!(text.render(i18n), "item(1)/{1}");
    assert_eq!(text.node_sort_key(), "{1}: 1 entry");
    assert!(matches_name_value_in(
        &store,
        id,
        Some("{1}"),
        Some("ITEM(1)/{1}"),
        i18n
    ));
    assert!(!matches_name_value_in(&store, id, Some("item"), None, i18n));
    assert!(matches_name_value(&store, id, None, Some("1 ENTRY")));
}

#[test]
fn file_and_chunk_labels_keep_the_original_punctuation_and_spacing() {
    let file = NodeText::File {
        name: "world.dat".into(),
        root: "Level".into(),
        entries: 1,
    };
    let chunk = NodeText::Chunk {
        x: 2,
        z: 7,
        world: Some((-30, 39)),
    };
    assert_eq!(file.render(I18n::default()), "world.dat [Level: 1 entries]");
    assert_eq!(
        chunk.render(I18n::default()),
        "Chunk [2, 7]        in world at (-30, 39)"
    );
}

#[test]
fn rule_tree_translates_groups_and_operators_and_preserves_literals() {
    let i18n = I18n::with_catalog(&[(Key::SearchRules, "Règles"), (Key::Contains, "contient")]);
    let root = Rule::Root(GroupRule::new());
    let leaf = Rule::String(StringRule {
        name: "{2}".into(),
        value: "{0}".into(),
        operator: StringOperator::Contains,
    });
    assert_eq!(root.display_in(i18n), "Règles");
    assert_eq!(leaf.display_in(i18n), "{2} contient \"{0}\"");
    assert_eq!(leaf.node_display(), "{2} Contains \"{0}\"");
}
