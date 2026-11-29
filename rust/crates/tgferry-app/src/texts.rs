//! UI texts: `assets/i18n/{ua,en}.txt` (`key = text`, `\n` for a line break), parsed here and nowhere else.
//! The Vue side fetches the key/value table of a language.

use std::collections::BTreeMap;

use crate::dto::Lang;

const UA_TXT: &str = include_str!("../../../../assets/i18n/ua.txt");
const EN_TXT: &str = include_str!("../../../../assets/i18n/en.txt");

/// Blank lines and `#` comments are skipped, the first `=` splits key and text.
#[must_use]
pub fn parse(text: &str) -> BTreeMap<String, String> {
    let mut table = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            table.insert(key.trim().to_owned(), value.trim().replace("\\n", "\n"));
        }
    }
    table
}

/// The table of one language.
#[must_use]
pub fn table(lang: Lang) -> BTreeMap<String, String> {
    parse(match lang {
        Lang::Ua => UA_TXT,
        Lang::En => EN_TXT,
    })
}

#[cfg(test)]
#[path = "texts_test.rs"]
mod tests;
