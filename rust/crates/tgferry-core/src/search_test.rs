//! Tests of `search.rs`.

use super::*;
use crate::fake::{Calls, FakeAccount};
use crate::model::ChatKind;

fn ids(found: &Found) -> Vec<ChatId> {
    found.chats.iter().map(|c| c.id).collect()
}

#[test]
fn an_empty_query_shows_the_recent_dialogs_and_asks_once() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search.find(&mut account, "  ", t0).expect("recent");
    assert_eq!(found.by, FoundBy::Recent);
    assert_eq!(ids(&found), [1, 2, 3, 4, 5]);
    search
        .find(&mut account, "", t0 + Duration::from_secs(5))
        .expect("again");
    assert_eq!(
        account.calls,
        Calls {
            recent: 1,
            ..Calls::default()
        }
    );
}

#[test]
fn a_short_query_filters_the_recent_dialogs_without_a_request() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search.find(&mut account, "f", t0).expect("short");
    assert_eq!(found.by, FoundBy::TooShort);
    assert_eq!(ids(&found), [1, 2]);
    assert_eq!(account.calls.search, 0);
}

#[test]
fn a_query_is_searched_once_then_reused_until_it_gets_old() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search.find(&mut account, "Fam", t0).expect("search");
    assert_eq!(found.by, FoundBy::Search);
    assert_eq!(ids(&found), [1]);
    for typed in ["fam", " FAM ", "fam"] {
        search
            .find(&mut account, typed, t0 + Duration::from_secs(30))
            .expect("cached");
    }
    assert_eq!(account.calls.search, 1);
    search
        .find(&mut account, "fam", t0 + TTL + Duration::from_secs(1))
        .expect("old");
    assert_eq!(account.calls.search, 2);
    assert_eq!(account.calls.chats, 0, "never lists every dialog");
}

#[test]
fn server_results_outside_the_recent_page_are_added_once() {
    let mut account = FakeAccount::default();
    account.add_chat(1, "Work notes", ChatKind::Group, false, 1);
    account.add_chat(2, "Holiday", ChatKind::Group, false, 1);
    account.add_chat(3, "Old work", ChatKind::Channel, false, 1);
    let mut search = ChatSearch::new();
    // The recent page holds the first chat only, as if the account had many more.
    search.recent = Some(Kept {
        at: Instant::now(),
        chats: vec![account.chats[0].clone()],
    });
    let found = search
        .find(&mut account, "work", Instant::now())
        .expect("search");
    assert_eq!(ids(&found), [1, 3]);
}

#[test]
fn a_reference_resolves_once_and_an_unknown_one_is_an_empty_answer() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search
        .find(&mut account, "t.me/archive_chat", t0)
        .expect("link");
    assert_eq!((found.by, ids(&found)), (FoundBy::Reference, vec![5]));
    let again = search
        .find(&mut account, "@archive_chat", t0)
        .expect("seen");
    assert_eq!(ids(&again), [5]);
    let none = search.find(&mut account, "@nobody_here", t0).expect("none");
    assert_eq!(ids(&none), Vec::<ChatId>::new());
    search
        .find(&mut account, "@nobody_here", t0)
        .expect("cached none");
    assert_eq!(account.calls.resolve, 2);
}

#[test]
fn a_flood_wait_reaches_the_caller_and_is_not_cached() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    account
        .script
        .push_back(TransferError::FloodWait { seconds: 7 });
    assert_eq!(
        search.find(&mut account, "old", t0),
        Err(TransferError::FloodWait { seconds: 7 })
    );
    let found = search.find(&mut account, "old", t0).expect("later");
    assert_eq!(ids(&found), [2]);
}

#[test]
fn picked_chats_are_known_by_id_without_listing_the_dialogs() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    assert_eq!(search.chat(&mut account, 3).map(|c| c.id), Ok(3));
    assert_eq!(account.calls.resolve, 0);
    search.clear();
    assert_eq!(search.chat(&mut account, 3).map(|c| c.id), Ok(3));
    assert_eq!(account.calls.resolve, 1);
    assert!(matches!(
        search.chat(&mut account, 99),
        Err(TransferError::Unsupported(_))
    ));
}

#[test]
fn a_server_result_outside_the_dialogs_is_found_but_marked_not_a_member() {
    let mut account = FakeAccount::demo();
    account.add_stranger(77, "Family recipes", ChatKind::Channel, 2);
    let mut search = ChatSearch::new();
    let found = search
        .find(&mut account, "family", Instant::now())
        .expect("search");
    let members: Vec<(ChatId, bool)> = found.chats.iter().map(|c| (c.id, c.member)).collect();
    assert_eq!(members, [(1, true), (77, false)]);
}

#[test]
fn a_global_result_never_takes_back_a_membership_seen_but_a_start_check_does() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    // The server's search now says the account is not in "Family" (the global part of the answer).
    account.chats[0].member = false;
    search.find(&mut account, "family", t0).expect("search");
    assert_eq!(search.chat(&mut account, 1).map(|c| c.member), Ok(true));
    assert_eq!(
        search.fresh_chat(&mut account, 1).map(|c| c.member),
        Ok(false)
    );
    assert_eq!(search.chat(&mut account, 1).map(|c| c.member), Ok(false));
}

#[test]
fn a_group_the_dialogs_report_forbidden_after_the_ttl_is_no_longer_offered() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search.find(&mut account, "", t0).expect("recent");
    assert!(found.chats.iter().any(|c| c.id == 1 && c.member));
    // The account was removed from "Family": the next dialog list reports it as `chatForbidden`.
    account.chats[0].member = false;
    let later = t0 + TTL;
    for query in ["", "family"] {
        let found = search
            .find(&mut account, query, later)
            .expect("listed again");
        let family = found.chats.iter().find(|c| c.id == 1).expect("listed");
        assert!(!family.member, "{query:?} still offers a chat left");
    }
    assert_eq!(search.chat(&mut account, 1).map(|c| c.member), Ok(false));
}

#[test]
fn after_a_start_finds_the_account_left_the_cached_lists_show_it_too() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    search.find(&mut account, "family", t0).expect("search");
    account.chats[0].member = false;
    assert_eq!(
        search.fresh_chat(&mut account, 1).map(|c| c.member),
        Ok(false)
    );
    let calls = account.calls;
    for query in ["", "f", "family"] {
        let found = search.find(&mut account, query, t0).expect("cached");
        let family = found.chats.iter().find(|c| c.id == 1).expect("listed");
        assert!(!family.member, "{query:?} still offers a chat left");
    }
    assert_eq!(account.calls, calls, "answered from the cached lists");
    // Named, a chat seen as left is asked again (one resolve), and stays left.
    let found = search
        .find(&mut account, "@family_group", t0)
        .expect("named");
    assert_eq!(found.chats.first().map(|c| c.member), Some(false));
}

#[test]
fn a_person_named_by_username_is_a_member_a_stranger_channel_is_not() {
    let mut account = FakeAccount::demo();
    account.add_stranger(78, "Bob", ChatKind::Private, 0);
    account.add_stranger(77, "Recipes", ChatKind::Channel, 0);
    for (chat, name) in account.strangers.iter_mut().zip(["bob_k", "recipes"]) {
        chat.username = Some(name.to_owned());
    }
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let members = |found: &Found| -> Vec<(ChatId, bool)> {
        found.chats.iter().map(|c| (c.id, c.member)).collect()
    };
    // Found by the global text search only: a stranger, not to be picked.
    let found = search.find(&mut account, "bob", t0).expect("search");
    assert_eq!(members(&found), [(78, false)]);
    // Named: a person (or a bot) to write to, contact or not; asked again although seen.
    let found = search.find(&mut account, "@bob_k", t0).expect("named");
    assert_eq!(members(&found), [(78, true)]);
    assert_eq!(
        search.fresh_chat(&mut account, 78).map(|c| c.member),
        Ok(true)
    );
    // A public channel never joined stays outside, however it is named.
    let found = search.find(&mut account, "@recipes", t0).expect("named");
    assert_eq!(members(&found), [(77, false)]);
}

#[test]
fn a_fresh_chat_is_asked_again_and_replaces_the_one_seen() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    account.chats[0].protected = true;
    account.chats[0].kind = ChatKind::Secret;
    assert_eq!(search.chat(&mut account, 1).map(|c| c.protected), Ok(false));
    let fresh = search.fresh_chat(&mut account, 1).expect("fresh");
    assert_eq!((fresh.kind, fresh.protected), (ChatKind::Secret, true));
    assert_eq!(account.calls.resolve, 1);
    assert_eq!(search.chat(&mut account, 1).map(|c| c.protected), Ok(true));
}

/// An account with more dialogs than the recent page, the last one a deleted account.
fn big_account_with_a_deleted_person() -> FakeAccount {
    let mut account = FakeAccount::default();
    for n in 1..=120 {
        account.add_chat(n, &format!("Chat {n}"), ChatKind::Group, false, 0);
    }
    account.add_deleted_person(777_001, 3);
    account
}

#[test]
fn a_deleted_account_outside_the_recent_page_is_found_through_every_dialog() {
    let mut account = big_account_with_a_deleted_person();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    // The recent page and the server search both miss it (no name, no username, not among the first 100).
    let found = search.find(&mut account, "deleted", t0).expect("search");
    assert_eq!(ids(&found), Vec::<ChatId>::new());
    assert!(!found.every_dialog);
    // "Search all my chats": every dialog, listed once.
    let found = search.find_all(&mut account, "deleted", t0).expect("all");
    assert_eq!(ids(&found), [777_001]);
    assert!(found.every_dialog);
    let chat = found.chats.first().expect("found");
    assert!(chat.deleted && chat.member);
    assert!(chat.usable_as(crate::model::Role::Source));
    assert!(!chat.usable_as(crate::model::Role::Destination));
    // While the list is kept, every query filters it, in any language, without listing again.
    for q in ["видалений", "Deleted Account", "de"] {
        let found = search
            .find(&mut account, q, t0 + Duration::from_secs(60))
            .expect("kept");
        assert_eq!(ids(&found), [777_001], "{q:?}");
        assert!(found.every_dialog);
    }
    assert_eq!(account.calls.chats, 1);
    // Picked, it is known by id without another request.
    assert_eq!(
        search.chat(&mut account, 777_001).map(|c| c.id),
        Ok(777_001)
    );
    assert_eq!(account.calls.resolve, 0);
    // Old, the full list is dropped: back to the recent page.
    let found = search
        .find(&mut account, "deleted", t0 + ALL_TTL)
        .expect("old");
    assert!(!found.every_dialog);
    assert_eq!(account.calls.chats, 1);
}

#[test]
fn a_numeric_id_outside_the_recent_page_lists_every_dialog_once() {
    let mut account = big_account_with_a_deleted_person();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    let found = search.find(&mut account, "777001", t0).expect("id");
    assert_eq!((found.by, ids(&found)), (FoundBy::Reference, vec![777_001]));
    assert!(found.every_dialog);
    // A chat whose title holds the digits is offered after the exact id.
    let found = search.find(&mut account, "12", t0).expect("digits");
    assert_eq!(ids(&found).first(), Some(&12));
    assert!(ids(&found).contains(&112));
    search.find(&mut account, "777001", t0).expect("again");
    assert_eq!(account.calls.chats, 1);
    assert_eq!(account.calls.resolve, 0);
    // An id that is no dialog: an empty answer, not an error.
    let none = search.find(&mut account, "424242", t0).expect("none");
    assert_eq!(ids(&none), Vec::<ChatId>::new());
}

#[test]
fn a_flood_wait_while_listing_every_dialog_reaches_the_caller_and_keeps_nothing() {
    let mut account = big_account_with_a_deleted_person();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    account
        .script
        .push_back(TransferError::FloodWait { seconds: 30 });
    assert_eq!(
        search.find_all(&mut account, "deleted", t0),
        Err(TransferError::FloodWait { seconds: 30 })
    );
    assert!(search.all.is_none());
    let found = search.find_all(&mut account, "deleted", t0).expect("later");
    assert_eq!(ids(&found), [777_001]);
}

fn pins(found: &Found) -> Vec<(ChatId, bool)> {
    found.chats.iter().map(|c| (c.id, c.pinned)).collect()
}

#[test]
fn an_account_with_pins_lists_them_first_and_marked() {
    let mut account = FakeAccount::demo();
    account.pin(5);
    account.pin(3);
    let mut search = ChatSearch::new();
    let found = search
        .find(&mut account, "", Instant::now())
        .expect("recent");
    assert_eq!(
        pins(&found),
        [(5, true), (3, true), (1, false), (2, false), (4, false)]
    );
}

#[test]
fn an_account_without_pins_marks_none_and_keeps_telegram_s_order() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let found = search
        .find(&mut account, "", Instant::now())
        .expect("recent");
    assert_eq!(
        pins(&found),
        [(1, false), (2, false), (3, false), (4, false), (5, false)]
    );
}

#[test]
fn a_pin_outlives_a_server_search_and_a_fresh_check() {
    let mut account = FakeAccount::demo();
    account.pin(5);
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    search.find(&mut account, "", t0).expect("recent");
    // Neither a search answer nor a lookup says what is pinned.
    account
        .chats
        .iter_mut()
        .for_each(|chat| chat.pinned = false);
    search.find(&mut account, "archive", t0).expect("search");
    search.fresh_chat(&mut account, 5).expect("fresh");
    let found = search
        .find(&mut account, "@archive_chat", t0)
        .expect("named");
    assert_eq!(pins(&found), [(5, true)]);
}

#[test]
fn starred_chats_join_the_recent_list_and_an_unknown_one_needs_every_dialog_once() {
    let mut account = big_account_with_a_deleted_person();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    // 50 is in the recent page but not among the shown ones; 110 is older than the page; 999 is not this account's.
    let starred = [50, 110, 999];
    let mut found = search.find(&mut account, "", t0).expect("recent");
    assert!(search.add_starred(&mut found, &starred));
    assert_eq!(found.chats.len(), SHOWN + 1);
    assert_eq!(ids(&found).last(), Some(&50));
    let mut found = search.find_all(&mut account, "", t0).expect("all");
    assert!(!search.add_starred(&mut found, &starred));
    assert_eq!(ids(&found)[SHOWN..], [50, 110]);
    // Later, the full list gone: the chats are still known, and the missing one is not looked for again.
    let mut found = search.find(&mut account, "", t0 + ALL_TTL).expect("later");
    assert!(!search.add_starred(&mut found, &starred));
    assert_eq!(ids(&found)[SHOWN..], [50, 110]);
    assert_eq!(account.calls.chats, 1);
}

#[test]
fn the_cache_holds_a_bounded_number_of_queries() {
    let mut account = FakeAccount::demo();
    let mut search = ChatSearch::new();
    let t0 = Instant::now();
    for n in 0..(CACHED_QUERIES + 5) {
        search
            .find(&mut account, &format!("q{n}x"), t0)
            .expect("search");
    }
    assert_eq!(search.queries.len(), CACHED_QUERIES);
    search.refresh();
    assert_eq!(search.queries.len(), 0);
    assert!(search.recent.is_none());
}
