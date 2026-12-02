//! English messages are defined alongside their keys. Catalogs override only
//! the messages they translate.
mod catalog;
mod keys;

pub use keys::Key;
use std::fmt::{Display, Write};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Lang {
    #[default]
    En,
}

#[derive(Clone, Copy, Debug)]
pub struct I18n {
    catalog: &'static [(Key, &'static str)],
}

impl I18n {
    pub const fn new(lang: Lang) -> Self {
        match lang {
            Lang::En => Self::with_catalog(catalog::EN),
        }
    }

    pub const fn with_catalog(catalog: &'static [(Key, &'static str)]) -> Self {
        Self { catalog }
    }

    pub fn text(self, key: Key) -> &'static str {
        self.catalog
            .iter()
            .find(|(k, _)| *k == key)
            .map_or_else(|| key.english(), |(_, value)| *value)
    }

    /// Substitute numbered slots in the template once. Inserted tag names,
    /// values and paths are opaque, even when they contain braces.
    pub fn format(self, key: Key, args: &[&dyn Display]) -> String {
        let mut template = self.text(key);
        let mut out = String::with_capacity(template.len());
        while let Some((prefix, rest)) = template.split_once('{') {
            out.push_str(prefix);
            if let Some((slot, tail)) = rest.split_once('}') {
                if let Some(arg) = slot.parse::<usize>().ok().and_then(|i| args.get(i)) {
                    write!(out, "{arg}").expect("writing to a String");
                    template = tail;
                    continue;
                }
            }
            out.push('{');
            template = rest;
        }
        out.push_str(template);
        out
    }
}

impl Default for I18n {
    fn default() -> Self {
        Self::new(Lang::default())
    }
}
