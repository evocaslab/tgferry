//! How a user names a chat in a picker: a numeric id, a `@username`, a `t.me` link, or a piece of the title. Pure
//! functions over the chat list; the real client resolves a username that is not among the dialogs by itself.

use crate::model::{ChatId, ChatInfo};

/// What the user typed, understood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatRef {
    /// A numeric chat id (Bot API form: `-100...` for channels and supergroups).
    Id(ChatId),
    /// A public username, lowercase, without `@`.
    Username(String),
}

/// Usernames are 4 to 32 characters of letters, digits and `_` (the lower bound is relaxed to 3 for old names).
fn is_username(s: &str) -> bool {
    (3..=32).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parse a reference: `123`, `-1001234567890`, `@name`, `name`, `t.me/name`, `https://t.me/name/45`,
/// `t.me/c/1234567890/45` (a private channel link: the channel id gets the `-100` prefix). `None` when the text is
/// none of these (it is then a title search).
#[must_use]
pub fn parse(text: &str) -> Option<ChatRef> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(id) = text.parse::<ChatId>() {
        return Some(ChatRef::Id(id));
    }
    let link = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let path = link
        .strip_prefix("t.me/")
        .or_else(|| link.strip_prefix("telegram.me/"));
    if let Some(path) = path {
        let mut parts = path.split(['/', '?', '#']).filter(|p| !p.is_empty());
        let first = parts.next()?;
        if first == "c" {
            let channel: i64 = parts.next()?.parse().ok()?;
            return format!("-100{channel}").parse().ok().map(ChatRef::Id);
        }
        let name = first.trim_start_matches('@');
        return is_username(name).then(|| ChatRef::Username(name.to_ascii_lowercase()));
    }
    let name = text.strip_prefix('@')?;
    is_username(name).then(|| ChatRef::Username(name.to_ascii_lowercase()))
}

/// The chat a reference names, among `chats`.
#[must_use]
pub fn find<'a>(chats: &'a [ChatInfo], reference: &ChatRef) -> Option<&'a ChatInfo> {
    chats.iter().find(|c| match reference {
        ChatRef::Id(id) => c.id == *id,
        ChatRef::Username(name) => c
            .username
            .as_deref()
            .is_some_and(|u| u.eq_ignore_ascii_case(name)),
    })
}

/// The names Telegram apps show for a deleted account (English, Ukrainian, Russian), lowercase. A deleted person has
/// no name and no username of its own, so a search for one of these words is the only way to find it by text.
pub const DELETED_NAMES: [&str; 4] = [
    "deleted account",
    "видалений акаунт",
    "удалённый аккаунт",
    "удаленный аккаунт",
];

/// The chats a search box matches: the title, the username or the id contains `query` (case-insensitive); a deleted
/// account also matches a piece of [`DELETED_NAMES`] ("deleted", "видалений"). An empty query matches every chat.
#[must_use]
pub fn search<'a>(chats: &'a [ChatInfo], query: &str) -> Vec<&'a ChatInfo> {
    let q = query.trim().trim_start_matches('@').to_lowercase();
    chats
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.title.to_lowercase().contains(&q)
                || c.username
                    .as_deref()
                    .is_some_and(|u| u.to_lowercase().contains(&q))
                || c.id.to_string().contains(&q)
                || (c.deleted && DELETED_NAMES.iter().any(|name| name.contains(&q)))
        })
        .collect()
}

#[cfg(test)]
#[path = "chat_ref_test.rs"]
mod tests;
