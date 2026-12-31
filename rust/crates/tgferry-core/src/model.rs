//! Plain data: chats, messages, content kinds and their counts.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Telegram chat id (users, groups and channels share one signed 64-bit space here).
pub type ChatId = i64;
/// Message id inside one chat.
pub type MessageId = i32;

/// What a message holds: the content types the user can tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// A plain text message.
    Text,
    /// A photo.
    Photo,
    /// A video or round video.
    Video,
    /// Any other file.
    Document,
    /// A voice message or a video note.
    VoiceNote,
    /// Music or an audio file.
    Audio,
    /// A sticker or a GIF (animation).
    StickerGif,
    /// A message that carries a link (web page preview).
    Link,
    /// A poll or a location.
    PollOrLocation,
    /// Anything else (contacts, dice, games, service messages that can be moved).
    Other,
}

/// The kind is not one of the known names.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown content kind: {0}")]
pub struct UnknownKind(String);

impl ContentKind {
    /// Every kind, in the order the UI lists them.
    pub const ALL: [Self; 10] = [
        Self::Text,
        Self::Photo,
        Self::Video,
        Self::Document,
        Self::VoiceNote,
        Self::Audio,
        Self::StickerGif,
        Self::Link,
        Self::PollOrLocation,
        Self::Other,
    ];

    /// Messages of this kind carry a file of their own (a photo, a video, a document, a voice note, audio, a sticker
    /// or GIF); text, links, polls and the rest do not.
    #[must_use]
    pub const fn has_file(self) -> bool {
        matches!(
            self,
            Self::Photo
                | Self::Video
                | Self::Document
                | Self::VoiceNote
                | Self::Audio
                | Self::StickerGif
        )
    }

    /// The `snake_case` name (the same as in JSON).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Document => "document",
            Self::VoiceNote => "voice_note",
            Self::Audio => "audio",
            Self::StickerGif => "sticker_gif",
            Self::Link => "link",
            Self::PollOrLocation => "poll_or_location",
            Self::Other => "other",
        }
    }
}

impl FromStr for ContentKind {
    type Err = UnknownKind;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| UnknownKind(s.to_owned()))
    }
}

/// The content kinds a transfer moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentFilter {
    kinds: BTreeSet<ContentKind>,
}

impl ContentFilter {
    /// Every kind (the default: "move the chat").
    #[must_use]
    pub fn all() -> Self {
        Self {
            kinds: ContentKind::ALL.into_iter().collect(),
        }
    }

    /// Only the given kinds.
    #[must_use]
    pub fn only(kinds: impl IntoIterator<Item = ContentKind>) -> Self {
        Self {
            kinds: kinds.into_iter().collect(),
        }
    }

    /// Whether messages of `kind` are moved.
    #[must_use]
    pub fn allows(&self, kind: ContentKind) -> bool {
        self.kinds.contains(&kind)
    }

    /// No kind is ticked: nothing would move.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
}

impl Default for ContentFilter {
    fn default() -> Self {
        Self::all()
    }
}

/// Kind of a dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    /// A one-to-one chat.
    Private,
    /// A group or supergroup.
    Group,
    /// A broadcast channel.
    Channel,
    /// An end-to-end secret chat: its history is not reachable by another client and is never copied.
    Secret,
}

/// Count and bytes of one content kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindStat {
    /// Messages of the kind.
    pub count: u64,
    /// Their size in bytes (0 for text).
    pub bytes: u64,
}

/// Count and size per content kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentStats {
    kinds: BTreeMap<ContentKind, KindStat>,
}

impl ContentStats {
    /// Count one more message of `kind` and `bytes`.
    pub fn add(&mut self, kind: ContentKind, bytes: u64) {
        let stat = self.kinds.entry(kind).or_default();
        stat.count += 1;
        stat.bytes += bytes;
    }

    /// The stat of one kind (zero when absent).
    #[must_use]
    pub fn get(&self, kind: ContentKind) -> KindStat {
        self.kinds.get(&kind).copied().unwrap_or_default()
    }

    /// Messages of all kinds.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.kinds.values().map(|s| s.count).sum()
    }

    /// Bytes of all kinds.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.kinds.values().map(|s| s.bytes).sum()
    }
}

/// One dialog of the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about a chat (protected, member, deleted, pinned), not a state machine"
)]
pub struct ChatInfo {
    /// Chat id.
    pub id: ChatId,
    /// Title shown to the user.
    pub title: String,
    /// Public username without the `@`, when the chat has one (a picker can find the chat by it).
    pub username: Option<String>,
    /// Kind of dialog.
    pub kind: ChatKind,
    /// "Restrict saving content" is on: forwarding is refused, download and re-send is the fallback.
    pub protected: bool,
    /// Messages in the chat, by content kind.
    pub content: ContentStats,
    /// The account is in this chat (a dialog, a joined group or channel, a contact). A global search result, such
    /// as a stranger or a public channel never joined, is not: it can be neither a source nor a destination.
    #[serde(default = "member_default")]
    pub member: bool,
    /// A person's account is deleted: its history can still be read and forwarded, but nothing can be sent to it.
    #[serde(default)]
    pub deleted: bool,
    /// Pinned in Telegram's main chat list. Only a dialog listing says so; a search or a lookup does not.
    #[serde(default)]
    pub pinned: bool,
}

const fn member_default() -> bool {
    true
}

/// What a chat is used as in a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Read from (and, after a transfer, maybe deleted from).
    Source,
    /// Sent to.
    Destination,
}

impl ChatInfo {
    /// Whether the account may use this chat as `role`: a chat the account is not in is neither; a deleted account
    /// is still a source (its history is there) but never a destination.
    #[must_use]
    pub const fn usable_as(&self, role: Role) -> bool {
        self.member
            && match role {
                Role::Source => true,
                Role::Destination => !self.deleted,
            }
    }
}

/// How a chat reached the app. Membership is in doubt only for a person the global text search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The dialog list, or the account's own part of a search (`my_results`).
    Mine,
    /// The user named it: an id, a `@username` or a `t.me` link (a bot, a person to write to).
    Named,
    /// The global part of a text search: strangers and public chats never joined.
    Global,
}

/// Whether the account may use a chat as a source or a destination.
///
/// `left`: a group or channel says the account left it, was removed, or the chat is gone; a person is gone without a
/// trace (an empty user). A deleted account is not `left`: [`ChatInfo::deleted`] limits it to a source.
/// `known`: a person is the account itself or a contact. Nothing `left` is a member. A group or channel is
/// one otherwise, however it was found; a person is one unless only the global search found it and it is no contact.
#[must_use]
pub fn is_member(kind: ChatKind, left: bool, known: bool, reach: Reach) -> bool {
    !left
        && match kind {
            ChatKind::Private | ChatKind::Secret => known || reach != Reach::Global,
            ChatKind::Group | ChatKind::Channel => true,
        }
}

/// One message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Chat it lives in.
    pub chat: ChatId,
    /// Message id in that chat (ids grow with time: the original order).
    pub id: MessageId,
    /// Telegram's file unique id for files (the same file has the same id in every chat; the dedupe key); for a
    /// message without a file, an id that is unique to the message.
    pub unique_id: String,
    /// What it is.
    pub kind: ContentKind,
    /// Size in bytes (0 for text).
    pub size: u64,
    /// The file expired on Telegram's servers (it cannot be downloaded or forwarded any more).
    pub expired: bool,
    /// Telegram's `grouped_id`: messages that share it were sent as one album and are moved as one unit.
    #[serde(default)]
    pub grouped_id: Option<i64>,
    /// When the message was sent (Unix seconds); 0 when unknown.
    #[serde(default)]
    pub date: i64,
    /// The text of a plain message, or the caption of a media message (Telegram keeps an album's caption on one
    /// message of the group).
    #[serde(default)]
    pub caption: Option<String>,
    /// The file name of a document (`None` for a photo and for a message without a file). A copy that re-uploads a
    /// file gets a new unique id but keeps its name, so name and size tell it apart from another file.
    #[serde(default)]
    pub file_name: Option<String>,
}

/// The most items Telegram accepts in one album.
pub const ALBUM_MAX: usize = 10;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stranger_from_the_global_search_or_a_left_chat_is_no_member() {
        use ChatKind::{Channel, Group, Private};
        // A person to write to, a bot: a member when named or in the dialogs, contact or not.
        assert!(is_member(Private, false, false, Reach::Named));
        assert!(is_member(Private, false, false, Reach::Mine));
        assert!(!is_member(Private, false, false, Reach::Global));
        assert!(is_member(Private, false, true, Reach::Global));
        // A person gone without a trace (an empty user), however it was found.
        for reach in [Reach::Mine, Reach::Named, Reach::Global] {
            assert!(!is_member(Private, true, false, reach));
        }
        // A group or channel: its own `left` flag decides, also in the dialog list (a group the account was removed
        // from stays there).
        for reach in [Reach::Mine, Reach::Named, Reach::Global] {
            assert!(is_member(Group, false, false, reach));
            assert!(!is_member(Group, true, false, reach));
            assert!(!is_member(Channel, true, true, reach));
        }
    }

    #[test]
    fn a_deleted_account_is_a_source_but_never_a_destination() {
        let chat = |member, deleted| ChatInfo {
            id: 1,
            title: "Deleted Account".to_owned(),
            username: None,
            kind: ChatKind::Private,
            protected: false,
            content: ContentStats::default(),
            member,
            deleted,
            pinned: false,
        };
        assert!(chat(true, false).usable_as(Role::Destination));
        assert!(chat(true, true).usable_as(Role::Source));
        assert!(!chat(true, true).usable_as(Role::Destination));
        for role in [Role::Source, Role::Destination] {
            assert!(!chat(false, false).usable_as(role));
        }
    }

    #[test]
    fn kind_names_round_trip_and_match_json() {
        for kind in ContentKind::ALL {
            assert_eq!(kind.as_str().parse::<ContentKind>(), Ok(kind));
            assert_eq!(
                serde_json::to_string(&kind).expect("json"),
                format!("\"{}\"", kind.as_str())
            );
        }
        assert!("nope".parse::<ContentKind>().is_err());
    }

    #[test]
    fn the_filter_defaults_to_everything() {
        let f = ContentFilter::default();
        assert!(ContentKind::ALL.into_iter().all(|k| f.allows(k)));
        let media = ContentFilter::only([ContentKind::Photo]);
        assert!(media.allows(ContentKind::Photo) && !media.allows(ContentKind::Text));
        assert!(ContentFilter::only([]).is_empty());
    }

    #[test]
    fn stats_sum_counts_and_bytes() {
        let mut s = ContentStats::default();
        s.add(ContentKind::Photo, 10);
        s.add(ContentKind::Photo, 5);
        s.add(ContentKind::Text, 0);
        assert_eq!(
            s.get(ContentKind::Photo),
            KindStat {
                count: 2,
                bytes: 15
            }
        );
        assert_eq!((s.total(), s.total_bytes()), (3, 15));
        assert_eq!(s.get(ContentKind::Video), KindStat::default());
    }
}
