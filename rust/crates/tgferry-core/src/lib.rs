//! Move the content of one chat of a Telegram account to another chat of the same account.
//!
//! Everything that talks to Telegram sits behind the traits of [`traits`] ([`traits::Account`], [`login::Login`]); the plan, dedupe, resume state, backoff and the transfer loop are plain
//! code over those traits and are tested with the fakes of [`fake`] (no network). The real client is the optional
//! `mtproto` module (feature `mtproto`, grammers).
//!
//! The tool only acts on an account whose owner logged in themselves and agreed; see `docs/GUIDE.md`.

pub mod backoff;
pub mod chat_ref;
pub mod chunk;
pub mod cleanup;
pub mod config;
pub mod dedupe;
pub mod fake;
pub mod files;
pub mod logging;
pub mod login;
pub mod model;
pub mod overview;
pub mod pace;
pub mod paths;
pub mod plan;
pub mod present;
pub mod report;
pub mod resume;
pub mod search;
pub mod session_store;
pub mod telegram_map;
pub mod traits;
pub mod transfer;
pub mod version;
pub mod waits;

#[cfg(feature = "mtproto")]
pub mod mtproto;
