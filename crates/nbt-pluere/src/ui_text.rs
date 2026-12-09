use nbt_model::NodeText;
pub(crate) use nbt_text::Key as TextKey;
use nbt_text::{I18n, Lang};

// egui draws one app on this thread. Workers receive an explicit renderer snapshot.
thread_local! { static LANGUAGE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::En) }; }
pub(crate) fn set_language(lang: Lang) {
    LANGUAGE.set(lang)
}
pub(crate) fn renderer() -> I18n {
    I18n::new(LANGUAGE.get())
}

pub(crate) fn tr(key: TextKey) -> &'static str {
    renderer().text(key)
}

pub(crate) fn breadcrumb_label(node: &NodeText, i18n: I18n) -> String {
    let mut label = node.render(i18n);
    if let Some((end, _)) = label.char_indices().nth(24) {
        label.truncate(end);
        label.push_str("...");
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumb_truncates_the_rendered_text_at_a_character_boundary() {
        let i18n = I18n::with_catalog(&[(TextKey::ChunkPosition, "区块 {0}, {1}")]);
        let chunk = NodeText::Chunk {
            x: 1,
            z: 2,
            world: None,
        };
        assert_eq!(breadcrumb_label(&chunk, i18n), "区块 1, 2");
        let full = "界".repeat(24);
        assert_eq!(
            breadcrumb_label(&NodeText::Name(full.clone()), renderer()),
            full
        );
        assert_eq!(
            breadcrumb_label(&NodeText::Name(format!("{full}末")), renderer()),
            format!("{full}...")
        );
    }
}
