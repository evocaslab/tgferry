//! Tests of `present.rs`.

use super::*;
use crate::model::ContentKind;

fn file(id: i32, uid: &str, size: u64, name: Option<&str>) -> Message {
    Message {
        chat: 9,
        id,
        unique_id: uid.to_owned(),
        kind: ContentKind::Document,
        size,
        expired: false,
        grouped_id: None,
        date: 0,
        caption: None,
        file_name: name.map(str::to_owned),
    }
}

#[test]
fn the_same_unique_id_is_present_whatever_the_name() {
    let present = Present::from_messages(&[file(1, "doc:1", 50, None)]);
    assert!(present.holds(&file(7, "doc:1", 50, None)));
    assert!(!present.holds(&file(7, "doc:2", 50, None)));
}

#[test]
fn a_new_id_with_the_same_size_and_name_is_a_re_uploaded_copy() {
    let present = Present::from_messages(&[file(1, "doc:9", 50, Some("a.pdf"))]);
    assert!(present.holds(&file(7, "doc:1", 50, Some("a.pdf"))));
    // The name or the size differs, or there is no name: a different file.
    assert!(!present.holds(&file(7, "doc:1", 51, Some("a.pdf"))));
    assert!(!present.holds(&file(7, "doc:1", 50, Some("b.pdf"))));
    assert!(!present.holds(&file(7, "doc:1", 50, None)));
}

#[test]
fn text_and_empty_files_never_match() {
    let text = Message {
        kind: ContentKind::Text,
        ..file(1, "msg:9:1", 0, Some("x"))
    };
    let present = Present::from_messages(&[text.clone(), file(2, "doc:2", 0, Some("e.txt"))]);
    assert!(!present.holds(&text));
    assert!(!present.holds(&file(3, "doc:3", 0, Some("e.txt"))));
    assert!(Present::from_messages(&[text]).is_empty());
}
