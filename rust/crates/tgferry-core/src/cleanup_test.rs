//! Tests of `cleanup.rs`.

use super::*;
use crate::fake::FakeAccount;
use crate::model::ContentKind;
use crate::resume::Failure;
use crate::traits::TransferError;

fn state(done: &[MessageId], failed: &[MessageId]) -> State {
    let mut s = State::default();
    for id in done {
        s.done.insert((1, *id));
    }
    for id in failed {
        s.failed.push(Failure {
            chat: 1,
            message: *id,
            reason: "transient".to_owned(),
        });
    }
    s
}

#[test]
fn only_moved_and_not_failed_messages_of_the_ticked_types_qualify() {
    let account = FakeAccount::demo();
    let history = &account.messages[&1];
    // Chat 1: ids 1 text, 2 photo, 3 photo, 4 video, 5 text ...
    let all = ContentFilter::all();
    assert_eq!(
        deletable(1, history, &all, &state(&[1, 2, 3], &[3])),
        vec![1, 2]
    );
    let photos = ContentFilter::only([ContentKind::Photo]);
    assert_eq!(
        deletable(1, history, &photos, &state(&[1, 2, 3, 4], &[])),
        vec![2, 3]
    );
    assert_eq!(deletable(1, history, &all, &State::default()).len(), 0);
    assert_eq!(deletable(2, history, &all, &state(&[1], &[])).len(), 0);
}

#[test]
fn a_deletion_removes_the_messages_and_keeps_the_counts_right() {
    let mut account = FakeAccount::demo();
    let report = delete_moved(&mut account, 1, &[1, 2]);
    assert_eq!(
        (report.requested, report.deleted, report.failed()),
        (2, 2, 0)
    );
    assert!(report.error.is_none());
    assert_eq!(account.messages[&1].len(), 10);
    assert_eq!(account.chats[0].content.total(), 10);
    assert_eq!(account.deleted, vec![(1, vec![1, 2])]);
}

#[test]
fn a_refused_call_stops_the_deletion_and_is_reported_not_retried() {
    let mut account = FakeAccount::demo();
    account
        .script
        .push_back(TransferError::Fatal("CHAT_ADMIN_REQUIRED".to_owned()));
    let report = delete_moved(&mut account, 1, &[1, 2]);
    assert_eq!((report.deleted, report.failed()), (0, 2));
    assert!(
        report
            .error
            .is_some_and(|e| e.contains("CHAT_ADMIN_REQUIRED"))
    );
    assert_eq!(account.messages[&1].len(), 12);
    assert_eq!(account.deleted.len(), 0);
}

#[test]
fn a_big_deletion_goes_in_batches_of_100() {
    let mut account = FakeAccount::default();
    account.add_chat(1, "big", crate::model::ChatKind::Group, false, 250);
    let ids: Vec<MessageId> = (1..=250).collect();
    let report = delete_moved(&mut account, 1, &ids);
    assert_eq!(report.deleted, 250);
    assert_eq!(account.deleted.len(), 3);
    assert_eq!(account.messages[&1].len(), 0);
}
