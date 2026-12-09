use nbt_text::{I18n, Key, Lang};
use std::collections::BTreeSet;

fn slots(mut template: &str) -> BTreeSet<usize> {
    let mut result = BTreeSet::new();
    while let Some((literal, tail)) = template.split_once('{') {
        assert!(
            !literal.contains('}'),
            "unmatched closing brace in {template}"
        );
        let (index, rest) = tail.split_once('}').expect("unclosed slot");
        result.insert(index.parse().expect("expected a numbered slot"));
        template = rest;
    }
    assert!(
        !template.contains('}'),
        "unmatched closing brace in {template}"
    );
    result
}
#[test]
fn branding_uses_the_fork_name() {
    for &lang in Lang::ALL {
        let catalog = I18n::new(lang);
        assert_eq!(catalog.text(Key::AppName), "NBTPluere");
        assert!(catalog.text(Key::AboutBody).starts_with("NBTPluere {0}"));
        assert!(catalog
            .text(Key::UpstreamProjectPage)
            .contains("NBTExplorer"));
    }
}

#[test]
fn all_catalogs_have_complete_templates() {
    for &lang in Lang::ALL {
        let catalog = I18n::new(lang);
        assert_eq!(Lang::from_code(lang.code()), Some(lang));
        for &key in Key::ALL {
            let template = catalog.text(key);
            assert!(!template.trim().is_empty(), "{lang:?} {key:?}");
            let expected = slots(key.english());
            assert!(
                expected.iter().copied().eq(0..expected.len()),
                "{key:?} skips a slot"
            );
            assert_eq!(slots(template), expected, "{lang:?} {key:?}");
        }
    }
}
