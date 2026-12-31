//! What the destination chat already holds, so a re-run after an interrupt does not send a file twice.
//!
//! The resume state only knows what this tool moved itself ([`crate::resume::State::copied`]). A transfer that was cut
//! off, or a file put there by hand, leaves files the state never saw. [`Present`] is built from a bounded window of
//! the destination's newest messages ([`crate::traits::Account::recent_messages`]); the plan asks it, as pure data,
//! whether a source message is already there.
//!
//! A source file counts as present when a media message of the window has
//!
//! - the same file unique id (a forward keeps it), or
//! - the same size and the same file name (a copy re-uploads the file, which gives it a new unique id but keeps its
//!   name and size). A message without a name (a photo) is matched by the id only, and an empty file never by size.
//!
//! An album is present only when every one of its members is: [`crate::plan::build_skipping`] decides that.

use std::collections::BTreeSet;
use std::ops::ControlFlow;

use crate::model::{ChatId, Message};
use crate::traits::{Account, CallResult, DESTINATION_WINDOW};

/// Read the newest [`DESTINATION_WINDOW`] messages of `destination` and keep their files.
///
/// # Errors
/// Whatever the client's [`Account::recent_messages`] call fails with.
pub fn read(account: &mut dyn Account, destination: ChatId) -> CallResult<Present> {
    read_watched(account, destination, &mut |_| ControlFlow::Continue(()))
}

/// [`read`], telling `watch` how many messages are read so far; [`ControlFlow::Break`] ends the read.
///
/// # Errors
/// As [`read`], and [`crate::traits::TransferError::Cancelled`] when `watch` breaks.
pub fn read_watched(
    account: &mut dyn Account,
    destination: ChatId,
    watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
) -> CallResult<Present> {
    account
        .recent_messages_watched(destination, DESTINATION_WINDOW, watch)
        .map(|window| Present::from_messages(&window))
}

/// The files found in a destination window, by unique id and by (size, name).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Present {
    ids: BTreeSet<String>,
    named: BTreeSet<(u64, String)>,
}

impl Present {
    /// The files of `window` (media messages only; text and links carry no file).
    #[must_use]
    pub fn from_messages(window: &[Message]) -> Self {
        let mut present = Self::default();
        for m in window.iter().filter(|m| m.kind.has_file()) {
            present.ids.insert(m.unique_id.clone());
            if let (Some(name), true) = (&m.file_name, m.size > 0) {
                present.named.insert((m.size, name.clone()));
            }
        }
        present
    }

    /// Nothing found: the destination holds no file of the window.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether the file of `message` is already in the window.
    #[must_use]
    pub fn holds(&self, message: &Message) -> bool {
        if !message.kind.has_file() {
            return false;
        }
        if self.ids.contains(&message.unique_id) {
            return true;
        }
        message.size > 0
            && message
                .file_name
                .as_ref()
                .is_some_and(|name| self.named.contains(&(message.size, name.clone())))
    }
}

#[cfg(test)]
#[path = "present_test.rs"]
mod tests;
