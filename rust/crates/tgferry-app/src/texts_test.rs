//! Tests of `texts.rs`.

use super::*;

#[test]
fn parses_pairs_comments_and_line_breaks() {
    let t = parse("# c\n\na = b = c\nx=1\\n2\n");
    assert_eq!(t["a"], "b = c");
    assert_eq!(t["x"], "1\n2");
    assert_eq!(t.len(), 2);
}

#[test]
fn both_languages_have_exactly_the_same_keys() {
    let ua = table(Lang::Ua);
    let en = table(Lang::En);
    let missing_in_en: Vec<_> = ua.keys().filter(|k| !en.contains_key(*k)).collect();
    let missing_in_ua: Vec<_> = en.keys().filter(|k| !ua.contains_key(*k)).collect();
    assert!(
        missing_in_en.is_empty(),
        "keys missing in en.txt: {missing_in_en:?}"
    );
    assert!(
        missing_in_ua.is_empty(),
        "keys missing in ua.txt: {missing_in_ua:?}"
    );
    assert!(ua.len() > 20, "the table is read");
}

#[test]
fn no_text_is_empty_and_placeholders_match_between_languages() {
    let ua = table(Lang::Ua);
    let en = table(Lang::En);
    for (key, ua_text) in &ua {
        let en_text = &en[key];
        assert!(!ua_text.is_empty(), "{key} is empty in ua.txt");
        assert!(!en_text.is_empty(), "{key} is empty in en.txt");
        for n in 0..4 {
            let p = format!("{{{n}}}");
            assert_eq!(
                ua_text.contains(&p),
                en_text.contains(&p),
                "{key}: placeholder {p} differs between languages"
            );
        }
    }
}

#[test]
fn keys_are_lowercase_dotted_names() {
    for key in table(Lang::En).keys() {
        assert!(
            key.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'),
            "bad key {key}"
        );
    }
}
