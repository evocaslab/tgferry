//! The chat pickers: find one chat by a search box instead of loading every dialog of the account.
//!
//! Telegram limits how often an account may ask (`FLOOD_WAIT`), so a search box must not send a request per key. The
//! UI waits until typing pauses; this module decides what a query costs:
//!
//! - an empty query: the recent dialogs (one page, pinned first), asked once and kept for [`TTL`];
//! - an `@username` or `t.me` link: one [`Account::resolve`], kept like a search;
//! - a numeric id: the chat with that id among every dialog (see below), plus the dialogs whose title or id holds the
//!   digits. An id alone cannot be asked from Telegram: the access hash a call needs comes from the dialog list;
//! - fewer than [`MIN_QUERY`] characters: the recent dialogs filtered here, no request;
//! - otherwise: the recent dialogs filtered here plus one [`Account::search_chats`], kept per query for [`TTL`]
//!   (at most [`CACHED_QUERIES`] queries).
//!
//! The recent page holds [`RECENT_LIMIT`] dialogs; an older chat that the server search cannot find (a deleted
//! account has no name and no username, so `contacts.search` never returns it) is reached through every dialog:
//! [`ChatSearch::find_all`] (the picker's "search all my chats" button, or a numeric id) lists them once
//! ([`Account::chats`], paged by the client, which sleeps through a short `FLOOD_WAIT` itself and hands a long one
//! back) and keeps the list for [`ALL_TTL`]; while it is kept, every query filters it instead of the recent page.
//! A deleted account also matches the word "deleted" ([`chat_ref::DELETED_NAMES`]).
//!
//! Every chat shown is remembered by id ([`ChatSearch::chat`]), so the preview and the transfer check the picked
//! chats without listing the dialogs again; a start asks for them once more ([`ChatSearch::fresh_chat`]).
//!
//! The server search also finds chats the account is not in (strangers, public channels never joined). They come
//! back with `member: false`: shown, marked, and refused as a source or a destination.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use crate::chat_ref::{self, ChatRef};
use crate::model::{ChatId, ChatInfo, ContentStats};
use crate::traits::{Account, CallResult, TransferError};

/// Shortest query sent to the server.
pub const MIN_QUERY: usize = 2;
/// Dialogs asked for the recent list: one page of `messages.getDialogs`.
pub const RECENT_LIMIT: usize = 100;
/// Most chats one answer shows.
pub const SHOWN: usize = 30;
/// How long a fetched list is reused.
pub const TTL: Duration = Duration::from_secs(120);
/// Most queries kept.
pub const CACHED_QUERIES: usize = 32;
/// How long the list of every dialog is reused: listing it is many requests on a big account.
pub const ALL_TTL: Duration = Duration::from_secs(600);

/// Where an answer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoundBy {
    /// The query was empty: the recent dialogs.
    Recent,
    /// The query was too short for the server: the recent dialogs that match it.
    TooShort,
    /// An id, a username or a link.
    Reference,
    /// The recent dialogs that match plus the server's search.
    Search,
}

/// One answer of the search box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The chats, the closest first.
    pub chats: Vec<ChatInfo>,
    /// How they were found.
    pub by: FoundBy,
    /// Every dialog of the account is listed and kept: a query filters all of them, not only the recent page.
    pub every_dialog: bool,
}

#[derive(Debug, Clone)]
struct Kept {
    at: Instant,
    chats: Vec<ChatInfo>,
}

impl Kept {
    fn fresh(&self, now: Instant) -> bool {
        self.fresh_for(now, TTL)
    }

    fn fresh_for(&self, now: Instant, ttl: Duration) -> bool {
        now.saturating_duration_since(self.at) < ttl
    }
}

/// The picker state of one logged-in account: the cached lists and every chat seen.
#[derive(Debug, Clone, Default)]
pub struct ChatSearch {
    recent: Option<Kept>,
    /// Every dialog, once the user asked for them ([`ChatSearch::find_all`] or a numeric id).
    all: Option<Kept>,
    queries: VecDeque<(String, Kept)>,
    seen: BTreeMap<ChatId, ChatInfo>,
    /// Starred ids that a listing of every dialog did not hold (another account's, or a chat gone).
    gone: BTreeSet<ChatId>,
}

fn normalized(query: &str) -> String {
    query.trim().to_lowercase()
}

fn merge(first: Vec<ChatInfo>, then: Vec<ChatInfo>) -> Vec<ChatInfo> {
    let mut out = first;
    for c in then {
        if !out.iter().any(|o| o.id == c.id) {
            out.push(c);
        }
    }
    out.truncate(SHOWN);
    out
}

impl ChatSearch {
    /// An empty state (after a login or a logout).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Remember the chats shown. A global text search answer (`global`) never takes back a membership seen before:
    /// it may list a chat of the dialogs as a stranger. Every other answer (the dialog list, a chat resolved by id or
    /// name, [`Self::fresh_chat`]) is the account's own word and replaces it, so a chat left since is no longer offered.
    fn remember(&mut self, chats: &mut [ChatInfo], global: bool) {
        for c in chats {
            if global && !c.member && self.seen.get(&c.id).is_some_and(|old| old.member) {
                c.member = true;
            }
            // A search answer does not say what is pinned: keep what the dialog list said.
            if global {
                c.pinned |= self.seen.get(&c.id).is_some_and(|old| old.pinned);
            }
            self.seen.insert(c.id, c.clone());
        }
    }

    /// The membership of every chat as last seen: a cached list may be older than a start that found the account
    /// no longer in a chat ([`Self::fresh_chat`]).
    fn as_seen(&self, mut found: Found) -> Found {
        for c in &mut found.chats {
            if let Some(seen) = self.seen.get(&c.id) {
                c.member = seen.member;
            }
        }
        found
    }

    fn recent(&mut self, account: &mut dyn Account, now: Instant) -> CallResult<Vec<ChatInfo>> {
        if let Some(kept) = self.recent.as_ref().filter(|k| k.fresh(now)) {
            return Ok(kept.chats.clone());
        }
        let mut chats = account.recent_chats(RECENT_LIMIT)?;
        self.remember(&mut chats, false);
        self.recent = Some(Kept {
            at: now,
            chats: chats.clone(),
        });
        Ok(chats)
    }

    /// Every dialog is listed and still fresh.
    fn has_all(&self, now: Instant) -> bool {
        self.all.as_ref().is_some_and(|k| k.fresh_for(now, ALL_TTL))
    }

    /// Every dialog: kept for [`ALL_TTL`], else listed once ([`Account::chats`]).
    fn all_dialogs(
        &mut self,
        account: &mut dyn Account,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        if let Some(kept) = self.all.as_ref().filter(|k| k.fresh_for(now, ALL_TTL)) {
            return Ok(kept.chats.clone());
        }
        let mut chats = account.chats_watched(watch)?;
        self.remember(&mut chats, false);
        self.all = Some(Kept {
            at: now,
            chats: chats.clone(),
        });
        Ok(chats)
    }

    /// The dialogs a query is matched against here: every dialog when listed, else the recent page.
    fn dialogs(&mut self, account: &mut dyn Account, now: Instant) -> CallResult<Vec<ChatInfo>> {
        if self.has_all(now) {
            // Kept and fresh: nothing is listed, so there is nothing to watch.
            self.all_dialogs(account, now, &mut |_| ControlFlow::Continue(()))
        } else {
            self.recent(account, now)
        }
    }

    fn cached(&self, key: &str, now: Instant) -> Option<Vec<ChatInfo>> {
        self.queries
            .iter()
            .find(|(k, kept)| k == key && kept.fresh(now))
            .map(|(_, kept)| kept.chats.clone())
    }

    /// Cache the answer to `key` and remember its chats (`global`: see [`Self::remember`]).
    fn keep(&mut self, key: String, chats: &mut [ChatInfo], global: bool, now: Instant) {
        self.remember(chats, global);
        self.queries
            .retain(|(k, kept)| *k != key && kept.fresh(now));
        if self.queries.len() >= CACHED_QUERIES {
            self.queries.pop_front();
        }
        self.queries.push_back((
            key,
            Kept {
                at: now,
                chats: chats.to_vec(),
            },
        ));
    }

    /// Answer the search box for `query` at `now`. A query answered within [`TTL`] costs no request.
    ///
    /// # Errors
    /// The account's error, `FLOOD_WAIT` included (the UI shows it; nothing is retried here).
    pub fn find(
        &mut self,
        account: &mut dyn Account,
        query: &str,
        now: Instant,
    ) -> CallResult<Found> {
        self.find_watched(account, query, now, &mut |_| ControlFlow::Continue(()))
    }

    /// [`Self::find`], telling `watch` how many chats are listed so far when the query needs every chat (an id not
    /// seen yet); [`ControlFlow::Break`] ends that listing.
    ///
    /// # Errors
    /// As [`Self::find`], and [`crate::traits::TransferError::Cancelled`] when `watch` breaks.
    pub fn find_watched(
        &mut self,
        account: &mut dyn Account,
        query: &str,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Found> {
        let mut found = self.find_cached(account, query, now, watch)?;
        found.every_dialog = self.has_all(now);
        Ok(self.as_seen(found))
    }

    /// [`Self::find`] over every dialog of the account: lists them first (once per [`ALL_TTL`]), so a chat outside
    /// the recent page that the server search cannot find (a deleted account) is matched too. Later queries filter
    /// that list as long as it is kept.
    ///
    /// # Errors
    /// The account's error, `FLOOD_WAIT` included (nothing is kept then; the user may ask again later).
    pub fn find_all(
        &mut self,
        account: &mut dyn Account,
        query: &str,
        now: Instant,
    ) -> CallResult<Found> {
        self.find_all_watched(account, query, now, &mut |_| ControlFlow::Continue(()))
    }

    /// [`Self::find_all`], telling `watch` how many chats are listed so far; [`ControlFlow::Break`] ends the listing.
    ///
    /// # Errors
    /// As [`Self::find_all`], and [`crate::traits::TransferError::Cancelled`] when `watch` breaks.
    pub fn find_all_watched(
        &mut self,
        account: &mut dyn Account,
        query: &str,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Found> {
        self.all_dialogs(account, now, watch)?;
        self.find(account, query, now)
    }

    fn find_cached(
        &mut self,
        account: &mut dyn Account,
        query: &str,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Found> {
        let key = normalized(query);
        if key.is_empty() {
            let mut chats = self.recent(account, now)?;
            // Telegram already lists the pinned ones first; this keeps them inside the shown page whatever it does.
            chats.sort_by_key(|c| !c.pinned);
            chats.truncate(SHOWN);
            return Ok(Found {
                chats,
                by: FoundBy::Recent,
                every_dialog: false,
            });
        }
        if let Some(reference) = chat_ref::parse(&key) {
            return self.find_reference(account, key, &reference, now, watch);
        }
        let dialogs = self.dialogs(account, now)?;
        let local: Vec<ChatInfo> = chat_ref::search(&dialogs, &key)
            .into_iter()
            .cloned()
            .collect();
        if key.chars().count() < MIN_QUERY {
            return Ok(Found {
                chats: merge(local, Vec::new()),
                by: FoundBy::TooShort,
                every_dialog: false,
            });
        }
        let server = if let Some(kept) = self.cached(&key, now) {
            kept
        } else {
            let mut found = account.search_chats(&key, SHOWN)?;
            self.keep(key, &mut found, true, now);
            found
        };
        Ok(Found {
            chats: merge(local, server),
            by: FoundBy::Search,
            every_dialog: false,
        })
    }

    fn find_reference(
        &mut self,
        account: &mut dyn Account,
        key: String,
        reference: &ChatRef,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Found> {
        if let ChatRef::Id(id) = reference {
            return self.find_id(account, &key, *id, now, watch);
        }
        let seen: Vec<ChatInfo> = self.seen.values().cloned().collect();
        // A username the global search showed as a stranger is asked again: a person named is one to write to.
        let hit = chat_ref::find(&seen, reference)
            .filter(|c| c.member || !matches!(reference, ChatRef::Username(_)));
        let chats = if let Some(hit) = hit {
            vec![hit.clone()]
        } else if let Some(kept) = self.cached(&key, now) {
            kept
        } else {
            let mut found = match account.resolve(&key) {
                Ok(chat) => vec![chat],
                // Not a chat of this account, or no such username: an empty answer, not an error.
                Err(TransferError::Unsupported(_)) => Vec::new(),
                Err(e) => return Err(e),
            };
            self.keep(key, &mut found, false, now);
            found
        };
        Ok(Found {
            chats,
            by: FoundBy::Reference,
            every_dialog: false,
        })
    }

    /// A numeric id: the chat seen with it, else every dialog is listed (once per [`ALL_TTL`]) and searched. The
    /// dialog list is where an id becomes usable: Telegram needs the access hash it carries. The dialogs whose title
    /// or id holds the digits follow (a title such as "Trip 2024" is typed as digits too).
    fn find_id(
        &mut self,
        account: &mut dyn Account,
        key: &str,
        id: ChatId,
        now: Instant,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Found> {
        let exact = if let Some(chat) = self.seen.get(&id) {
            vec![chat.clone()]
        } else {
            let all = self.all_dialogs(account, now, watch)?;
            all.into_iter().filter(|c| c.id == id).collect()
        };
        let dialogs = self.dialogs(account, now)?;
        let partial: Vec<ChatInfo> = chat_ref::search(&dialogs, key)
            .into_iter()
            .cloned()
            .collect();
        Ok(Found {
            chats: merge(exact, partial),
            by: FoundBy::Reference,
            every_dialog: false,
        })
    }

    /// The chat with `id`: one the pickers showed, else asked from the account by id (and remembered).
    ///
    /// # Errors
    /// [`TransferError::Unsupported`] when the account has no such chat, or the account's error.
    pub fn chat(&mut self, account: &mut dyn Account, id: ChatId) -> CallResult<ChatInfo> {
        if let Some(c) = self.seen.get(&id) {
            return Ok(c.clone());
        }
        let mut chat = account.resolve(&id.to_string())?;
        self.remember(std::slice::from_mut(&mut chat), false);
        Ok(chat)
    }

    /// The chat with `id` as it is now: asked from the account again (one request), so a start checks the current
    /// kind, protection and membership, not what a picker showed earlier. Updates the chat seen.
    ///
    /// # Errors
    /// [`TransferError::Unsupported`] when the account has no such chat, or the account's error.
    pub fn fresh_chat(&mut self, account: &mut dyn Account, id: ChatId) -> CallResult<ChatInfo> {
        let mut chat = account.fresh_chat(id)?;
        if let Some(old) = self.seen.get(&id) {
            // The fresh row carries no counts; keep the ones a preview filled.
            if chat.content == ContentStats::default() {
                chat.content = old.content.clone();
            }
            chat.pinned = old.pinned;
        }
        // The account's answer of now decides, also a membership lost since.
        self.seen.insert(id, chat.clone());
        Ok(chat)
    }

    /// Add to the recent list (an empty query) the chats starred in the app that it does not show: any chat listed
    /// or seen before, at no request. Returns whether some starred chat is still unknown and every dialog was never
    /// listed for it, so [`Self::find_all`] may bring it. A chat missing from a full listing is not asked for again.
    pub fn add_starred(&mut self, found: &mut Found, starred: &[ChatId]) -> bool {
        if found.by != FoundBy::Recent {
            return false;
        }
        let mut unknown = false;
        for id in starred {
            if let Some(chat) = self.seen.get(id) {
                if !found.chats.iter().any(|c| c.id == *id) {
                    found.chats.push(chat.clone());
                }
            } else if found.every_dialog {
                self.gone.insert(*id);
            } else if !self.gone.contains(id) {
                unknown = true;
            }
        }
        unknown
    }

    /// Drop the cached lists (after a transfer or a delete changed what the chats hold); the chats seen stay known.
    pub fn refresh(&mut self) {
        self.recent = None;
        self.all = None;
        self.queries.clear();
    }

    /// Forget everything (a logout).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
#[path = "search_test.rs"]
mod tests;
