//! Tests of `chat_ref.rs`.

use super::*;
use crate::fake::FakeAccount;

#[test]
fn ids_usernames_and_links_are_understood() {
    assert_eq!(parse(" 42 "), Some(ChatRef::Id(42)));
    assert_eq!(
        parse("-1001234567890"),
        Some(ChatRef::Id(-1_001_234_567_890))
    );
    assert_eq!(
        parse("@Family_Group"),
        Some(ChatRef::Username("family_group".into()))
    );
    assert_eq!(
        parse("t.me/some_name"),
        Some(ChatRef::Username("some_name".into()))
    );
    assert_eq!(
        parse("https://t.me/some_name/77?single"),
        Some(ChatRef::Username("some_name".into()))
    );
    assert_eq!(
        parse("https://t.me/c/1234567890/45"),
        Some(ChatRef::Id(-1_001_234_567_890))
    );
}

#[test]
fn plain_words_and_junk_are_not_references() {
    assert_eq!(parse(""), None);
    assert_eq!(parse("Family"), None);
    assert_eq!(parse("@a"), None);
    assert_eq!(parse("t.me/"), None);
    assert_eq!(parse("t.me/c/notanumber"), None);
    assert_eq!(parse("https://example.com/name"), None);
}

#[test]
fn find_and_search_use_the_chat_list() {
    let account = FakeAccount::demo();
    let chats = &account.chats;
    let by_name = parse("t.me/family_group").expect("ref");
    assert_eq!(find(chats, &by_name).map(|c| c.id), Some(1));
    assert_eq!(
        find(chats, &ChatRef::Id(5)).map(|c| c.title.as_str()),
        Some("Archive")
    );
    assert!(find(chats, &ChatRef::Id(77)).is_none());
    assert!(find(chats, &ChatRef::Username("nobody".into())).is_none());

    let titles = |q: &str| -> Vec<i64> { search(chats, q).iter().map(|c| c.id).collect() };
    assert_eq!(titles("").len(), chats.len());
    assert_eq!(titles("FAMIL"), vec![1]);
    assert_eq!(titles("@archive_chat"), vec![5]);
    assert_eq!(titles("3"), vec![3]);
}

#[test]
fn a_deleted_account_is_found_by_the_word_deleted_and_by_its_id() {
    let mut account = FakeAccount::demo();
    account.add_deleted_person(777_001, 2);
    let chats = &account.chats;
    let ids = |q: &str| -> Vec<i64> { search(chats, q).iter().map(|c| c.id).collect() };
    for q in [
        "deleted",
        "Deleted Account",
        "видалений",
        "удалённый",
        "777001",
    ] {
        assert_eq!(ids(q), vec![777_001], "{q:?}");
    }
    // The words find only deleted accounts, not a live chat whose name is empty.
    account.chats[1].title = String::new();
    assert_eq!(search(&account.chats, "account").len(), 1);
}
