use nbt_text::{I18n, Key, Lang};

const EN: I18n = I18n::new(Lang::En);

#[test]
fn every_key_has_an_english_fallback() {
    for &key in Key::ALL {
        assert!(!EN.text(key).is_empty(), "{key:?}");
        assert_eq!(EN.text(key), key.english());
    }
}

#[test]
fn english_ui_labels_and_messages() {
    for (key, expected) in [
        (Key::OpenFolderDialog, "Open Folder..."),
        (Key::EditValueTitle, "Edit Value..."),
        (Key::SearchRoot, "Search root:"),
        (Key::AnyCoordinate, "(ANY)"),
        (Key::SelectAll, "SelectAll"),
        (Key::UpdatingTree, "Updating tree..."),
        (Key::EndOfResults, "End of results"),
        (Key::EndOfReplaceResults, "End of Results"),
    ] {
        assert_eq!(EN.text(key), expected);
    }
    assert_eq!(EN.format(Key::CoordinateRange, &[&-32, &-1]), "(-32 to -1)");
    assert_eq!(
        EN.format(Key::ImportFailed, &[&"a{1}.dat", &"read error"]),
        "Failed to import data from \"a{1}.dat\"\n\nException: read error"
    );
}

#[test]
fn sparse_catalog_can_reorder_and_repeat_arguments() {
    let i18n = I18n::with_catalog(&[(Key::NamedValue, "{1} ({0}, {0})")]);
    assert_eq!(i18n.text(Key::Cancel), "Cancel");
    assert_eq!(
        i18n.format(Key::NamedValue, &[&"{1}", &"名"]),
        "名 ({1}, {1})"
    );
}
