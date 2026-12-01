//! The source histories the app already read, per chat, so a preview or a plan list after the first one (another
//! tick, a date, a limit) does not read the chat again. Kept while the app runs: dropped on logout, at a new login and
//! after a transfer or a delete that changed the chat.

use std::collections::VecDeque;
use std::sync::Arc;

use tgferry_core::model::ChatId;
use tgferry_core::overview::History;

/// How many chats' histories are kept; the one used longest ago goes first.
pub const KEEP: usize = 4;

/// The read histories, newest use first, and a generation that every drop raises: a read that started before a drop
/// does not store its (now out of date) result.
#[derive(Debug, Default)]
pub struct Histories {
    entries: VecDeque<(ChatId, Arc<History>)>,
    generation: u64,
}

impl Histories {
    /// The history of `chat`, when read (marked as the newest use).
    pub fn get(&mut self, chat: ChatId) -> Option<Arc<History>> {
        let at = self.entries.iter().position(|(id, _)| *id == chat)?;
        let entry = self.entries.remove(at)?;
        let history = Arc::clone(&entry.1);
        self.entries.push_front(entry);
        Some(history)
    }

    /// The current generation, to pass back to [`Histories::put`].
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Keep `history` for `chat`, unless something was dropped since `generation` was read, or the kept one knows
    /// more (a complete history over a partial one, a longer partial one over a shorter one).
    pub fn put(&mut self, generation: u64, chat: ChatId, history: Arc<History>) {
        if generation != self.generation {
            return;
        }
        if let Some(at) = self.entries.iter().position(|(id, _)| *id == chat) {
            let Some((_, kept)) = self.entries.get(at) else {
                return;
            };
            let better = !kept.complete
                && (history.complete || history.messages.len() > kept.messages.len());
            if !better {
                return;
            }
            self.entries.remove(at);
        }
        self.entries.push_front((chat, history));
        self.entries.truncate(KEEP);
    }

    /// Drop the history of `chat` (its messages changed).
    pub fn forget(&mut self, chat: ChatId) {
        self.entries.retain(|(id, _)| *id != chat);
        self.generation += 1;
    }

    /// Drop every history (logout, another account).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.generation += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgferry_core::fake::FakeAccount;

    fn history(n: usize, complete: bool) -> Arc<History> {
        let mut fake = FakeAccount::default();
        fake.add_chat(1, "x", tgferry_core::model::ChatKind::Group, false, n);
        Arc::new(History {
            messages: fake.messages.remove(&1).unwrap_or_default(),
            complete,
        })
    }

    #[test]
    fn a_kept_history_is_replaced_only_by_one_that_knows_more() {
        let mut h = Histories::default();
        let g = h.generation();
        h.put(g, 1, history(3, false));
        h.put(g, 1, history(2, false));
        assert_eq!(h.get(1).map(|x| x.messages.len()), Some(3));
        h.put(g, 1, history(5, true));
        h.put(g, 1, history(9, false));
        let kept = h.get(1).expect("kept");
        assert_eq!((kept.messages.len(), kept.complete), (5, true));
    }

    #[test]
    fn a_drop_wins_over_a_read_that_started_before_it_and_old_chats_go_first() {
        let mut h = Histories::default();
        let g = h.generation();
        h.forget(7);
        h.put(g, 1, history(3, true));
        assert!(h.get(1).is_none());
        let g = h.generation();
        for chat in 1..=i64::try_from(KEEP + 1).unwrap_or(5) {
            h.put(g, chat, history(1, true));
        }
        assert!(h.get(1).is_none(), "the oldest use went first");
        assert!(h.get(2).is_some());
        h.clear();
        assert!(h.get(2).is_none());
    }
}
