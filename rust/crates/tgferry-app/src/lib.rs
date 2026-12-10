//! The API of the desktop app: DTOs, the one command table, texts and the guide. No UI code, no Tauri: the shell in
//! `app/src-tauri` only forwards `call(name, args)` to [`commands::dispatch`].

pub mod activity;
pub mod app;
pub mod bindings;
pub mod commands;
pub mod dto;
pub mod guide;
pub mod histories;
pub mod pending;
mod rate;
pub mod session;
pub mod texts;

pub use app::App;
