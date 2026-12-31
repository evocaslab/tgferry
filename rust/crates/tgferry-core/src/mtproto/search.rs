//! One page of a server-side search, oldest first, one request per page (`messages.search`, or `messages.getHistory`
//! when the query narrows nothing). Building the request and reading the answer's ids are network-free.
//!
//! Telegram may only narrow the answer, never decide it: every message is checked again with [`Query::matches`]. So a
//! server filter is used only when it returns every message of the ticked kinds.

use grammers_client::tl;

use crate::chunk::Query;
use crate::model::{ContentFilter, ContentKind, MessageId};

/// Telegram answers at most this many messages per request.
const SERVER_PAGE: usize = 100;

/// The one request of a page.
#[derive(Debug)]
pub(super) enum PageRequest {
    /// The query narrows by kind, date or text.
    Search(Box<tl::functions::messages::Search>),
    /// Everything is asked for.
    History(tl::functions::messages::GetHistory),
}

/// The server filter that holds every message of the ticked kinds; `Empty` (no narrowing by kind) when there is no
/// single one: texts, stickers and other media have none, and polls and locations need two.
fn server_filter(filter: &ContentFilter) -> tl::enums::MessagesFilter {
    use ContentKind as K;
    use tl::enums::MessagesFilter as F;
    let ticked: Vec<K> = K::ALL.into_iter().filter(|k| filter.allows(*k)).collect();
    match ticked.as_slice() {
        [K::Photo] => F::InputMessagesFilterPhotos,
        [K::Video] => F::InputMessagesFilterVideo,
        [a, b] if matches!((a, b), (K::Photo, K::Video) | (K::Video, K::Photo)) => {
            F::InputMessagesFilterPhotoVideo
        }
        [K::Document] => F::InputMessagesFilterDocument,
        [K::VoiceNote] => F::InputMessagesFilterRoundVoice,
        [K::Audio] => F::InputMessagesFilterMusic,
        [K::Link] => F::InputMessagesFilterUrl,
        _ => F::InputMessagesFilterEmpty,
    }
}

/// A date bound as Telegram takes it (0: no bound). Widened by a second on the open side, as Telegram's bounds may be
/// exclusive and the query's are inclusive.
fn bound(at: Option<i64>, widen: i64) -> i32 {
    at.map_or(0, |s| {
        i32::try_from(s.saturating_add(widen).max(0)).unwrap_or(i32::MAX)
    })
}

/// The request for the `limit` matches that follow `after`. A negative `add_offset` turns Telegram's newest-first
/// answer into the page just above the offset id.
pub(super) fn page_request(
    peer: tl::enums::InputPeer,
    query: &Query,
    after: Option<MessageId>,
    limit: usize,
) -> PageRequest {
    let limit = i32::try_from(limit.clamp(1, SERVER_PAGE)).unwrap_or(1);
    // With nothing read yet the page starts at message 1, which it includes.
    let (offset_id, add_offset, min_id) = match after {
        Some(id) => (id, -limit, id),
        None => (1, 1 - limit, 0),
    };
    let filter = server_filter(&query.filter);
    let q = query.text.as_deref().map_or("", str::trim).to_owned();
    let min_date = bound(query.since, -1);
    let max_date = bound(query.until, 1);
    if filter == tl::enums::MessagesFilter::InputMessagesFilterEmpty
        && q.is_empty()
        && min_date == 0
        && max_date == 0
    {
        return PageRequest::History(tl::functions::messages::GetHistory {
            peer,
            offset_id,
            offset_date: 0,
            add_offset,
            limit,
            max_id: 0,
            min_id,
            hash: 0,
        });
    }
    PageRequest::Search(Box::new(tl::functions::messages::Search {
        peer,
        q,
        from_id: None,
        saved_peer_id: None,
        saved_reaction: None,
        top_msg_id: None,
        filter,
        min_date,
        max_date,
        offset_id,
        add_offset,
        limit,
        max_id: 0,
        min_id,
        hash: 0,
    }))
}

/// Where the next page starts: above the highest id Telegram answered, matching or not. `None` only when it answered
/// nothing new: a short page does not mean the end.
pub(super) fn next_after(
    ids: impl IntoIterator<Item = MessageId>,
    after: Option<MessageId>,
) -> Option<MessageId> {
    ids.into_iter()
        .max()
        .filter(|newest| after.is_none_or(|a| *newest > a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(kinds: &[ContentKind]) -> Query {
        Query::of_kinds(ContentFilter::only(kinds.iter().copied()))
    }

    fn search(request: PageRequest) -> tl::functions::messages::Search {
        match request {
            PageRequest::Search(s) => *s,
            PageRequest::History(h) => panic!("expected a search, got {h:?}"),
        }
    }

    fn peer() -> tl::enums::InputPeer {
        tl::enums::InputPeer::PeerSelf
    }

    #[test]
    fn a_query_for_everything_reads_the_history_from_the_first_message() {
        let everything = Query::of_kinds(ContentFilter::all());
        let PageRequest::History(first) = page_request(peer(), &everything, None, 500) else {
            panic!("expected the history");
        };
        assert_eq!(
            (first.offset_id, first.add_offset, first.min_id, first.limit),
            (1, -99, 0, 100)
        );
        let PageRequest::History(later) = page_request(peer(), &everything, Some(70), 20) else {
            panic!("expected the history");
        };
        assert_eq!(
            (later.offset_id, later.add_offset, later.min_id, later.limit),
            (70, -20, 70, 20)
        );
    }

    #[test]
    fn kinds_dates_and_text_go_to_the_server() {
        let mut q = query(&[ContentKind::Photo]);
        q.since = Some(1000);
        q.until = Some(2000);
        q.text = Some("  trip ".to_owned());
        let got = search(page_request(peer(), &q, Some(5), 100));
        assert_eq!(
            got.filter,
            tl::enums::MessagesFilter::InputMessagesFilterPhotos
        );
        assert_eq!(
            (got.q.as_str(), got.min_date, got.max_date),
            ("trip", 999, 2001)
        );
        assert_eq!((got.offset_id, got.add_offset, got.min_id), (5, -100, 5));
    }

    #[test]
    fn only_a_filter_that_holds_every_ticked_kind_is_used() {
        use tl::enums::MessagesFilter as F;
        let cases: [(&[ContentKind], F); 6] = [
            (
                &[ContentKind::Photo, ContentKind::Video],
                F::InputMessagesFilterPhotoVideo,
            ),
            (&[ContentKind::VoiceNote], F::InputMessagesFilterRoundVoice),
            (&[ContentKind::StickerGif], F::InputMessagesFilterEmpty),
            (&[ContentKind::PollOrLocation], F::InputMessagesFilterEmpty),
            (&[ContentKind::Text], F::InputMessagesFilterEmpty),
            (
                &[ContentKind::Photo, ContentKind::Audio],
                F::InputMessagesFilterEmpty,
            ),
        ];
        for (kinds, filter) in cases {
            assert_eq!(server_filter(&query(kinds).filter), filter, "{kinds:?}");
        }
    }

    #[test]
    fn the_next_page_starts_above_the_highest_answered_id() {
        assert_eq!(next_after([9, 12, 10], Some(8)), Some(12));
        assert_eq!(next_after([3], None), Some(3));
        assert_eq!(next_after([], Some(8)), None);
        // A server that answers nothing newer must not loop.
        assert_eq!(next_after([8], Some(8)), None);
    }
}
