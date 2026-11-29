//! Pure mappings from Telegram's own vocabulary to the core's: RPC error names to [`TransferError`], and what a message
//! carries to a [`ContentKind`]. No network and no grammers types, so the default gate tests them; the `mtproto`
//! client only extracts the plain facts and calls these functions.

use crate::model::ContentKind;
use crate::traits::TransferError;

/// Seconds to wait when Telegram says `FLOOD_WAIT` without a number.
const DEFAULT_FLOOD_SECONDS: u32 = 30;

/// Map an RPC error of a transfer call (`code`, the SCREAMING name without its number, and the number if any).
///
/// - `FLOOD_WAIT`, `FLOOD_PREMIUM_WAIT`, `SLOWMODE_WAIT`: [`TransferError::FloodWait`].
/// - `CHAT_FORWARDS_RESTRICTED`: [`TransferError::ForwardRestricted`] (the chat has "restrict saving content" on).
/// - Stale or empty media (`FILE_REFERENCE_*`, `MEDIA_EMPTY`): [`TransferError::Expired`].
/// - Faults of one message (`MESSAGE_ID_INVALID`, `MESSAGE_EMPTY`, a caption that is too long):
///   [`TransferError::Unsupported`], reported and skipped.
/// - Server trouble (code 500 and up, or negative such as -503): [`TransferError::Transient`], retried.
/// - A dead session or key (401, `AUTH_KEY_*`, `SESSION_*`, `USER_DEACTIVATED*`, `API_ID_*`) and every other
///   client error (a closed chat, missing rights): [`TransferError::Fatal`], the run stops with the name.
#[must_use]
pub fn rpc_error(code: i32, name: &str, value: Option<u32>) -> TransferError {
    if matches!(
        name,
        "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT" | "SLOWMODE_WAIT" | "FLOOD_TEST_PHONE_WAIT"
    ) {
        return TransferError::FloodWait {
            seconds: value.unwrap_or(DEFAULT_FLOOD_SECONDS),
        };
    }
    if name == "CHAT_FORWARDS_RESTRICTED" {
        return TransferError::ForwardRestricted;
    }
    if name.starts_with("FILE_REFERENCE_")
        || name == "MEDIA_EMPTY"
        || name == "FILEREF_UPGRADE_NEEDED"
    {
        return TransferError::Expired;
    }
    if matches!(
        name,
        "MESSAGE_ID_INVALID" | "MESSAGE_EMPTY" | "MEDIA_CAPTION_TOO_LONG" | "MESSAGE_TOO_LONG"
    ) {
        return TransferError::Unsupported(name.to_owned());
    }
    let dead_session = code == 401
        || name.starts_with("AUTH_KEY_")
        || name.starts_with("SESSION_")
        || name.starts_with("USER_DEACTIVATED")
        || name.starts_with("API_ID_");
    if dead_session {
        return TransferError::Fatal(name.to_owned());
    }
    if !(0..500).contains(&code) {
        return TransferError::Transient(format!("{name} ({code})"));
    }
    if (400..500).contains(&code) {
        return TransferError::Fatal(name.to_owned());
    }
    TransferError::Transient(format!("{name} ({code})"))
}

/// Map an RPC error of the login calls: a wait stays a wait, everything else is [`TransferError::Fatal`] with
/// Telegram's name (`PHONE_CODE_INVALID`, `PHONE_NUMBER_INVALID`, `PASSWORD_HASH_INVALID`, ...), which the user reads.
#[must_use]
pub fn login_rpc_error(name: &str, value: Option<u32>) -> TransferError {
    if name == "FLOOD_WAIT" || name == "FLOOD_PREMIUM_WAIT" {
        return TransferError::FloodWait {
            seconds: value.unwrap_or(DEFAULT_FLOOD_SECONDS),
        };
    }
    TransferError::Fatal(name.to_owned())
}

/// What a document (file) says about itself, from its attributes.
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per Telegram document attribute; a state machine would hide the mapping"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocFacts {
    /// Has the sticker attribute.
    pub sticker: bool,
    /// Has the animated attribute (a GIF).
    pub animated: bool,
    /// Has the video attribute.
    pub video: bool,
    /// The video attribute says round message (a video note).
    pub round: bool,
    /// Has the audio attribute.
    pub audio: bool,
    /// The audio attribute says voice message.
    pub voice: bool,
}

/// The media of a message, reduced to what decides its content kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaClass {
    /// A photo.
    Photo,
    /// A file, with its attributes.
    Document(DocFacts),
    /// A link with a web page preview.
    WebPage,
    /// A poll.
    Poll,
    /// A point, a venue or a live location.
    Location,
    /// A contact, a dice or anything else.
    Other,
}

/// The content kind of a message: its media, or [`ContentKind::Text`] when there is none.
#[must_use]
pub const fn content_kind(media: Option<MediaClass>) -> ContentKind {
    match media {
        None => ContentKind::Text,
        Some(MediaClass::Photo) => ContentKind::Photo,
        Some(MediaClass::WebPage) => ContentKind::Link,
        Some(MediaClass::Poll | MediaClass::Location) => ContentKind::PollOrLocation,
        Some(MediaClass::Other) => ContentKind::Other,
        Some(MediaClass::Document(d)) => document_kind(d),
    }
}

/// The content kind of a document: stickers and GIFs together, video notes with voice notes, then video, audio and
/// the plain file.
#[must_use]
pub const fn document_kind(d: DocFacts) -> ContentKind {
    if d.sticker || d.animated {
        ContentKind::StickerGif
    } else if d.video && d.round {
        ContentKind::VoiceNote
    } else if d.video {
        ContentKind::Video
    } else if d.audio && d.voice {
        ContentKind::VoiceNote
    } else if d.audio {
        ContentKind::Audio
    } else {
        ContentKind::Document
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flood_waits_carry_their_seconds() {
        assert_eq!(
            rpc_error(420, "FLOOD_WAIT", Some(31)),
            TransferError::FloodWait { seconds: 31 }
        );
        assert_eq!(
            rpc_error(420, "SLOWMODE_WAIT", Some(5)),
            TransferError::FloodWait { seconds: 5 }
        );
        assert_eq!(
            rpc_error(420, "FLOOD_WAIT", None),
            TransferError::FloodWait {
                seconds: DEFAULT_FLOOD_SECONDS
            }
        );
    }

    #[test]
    fn a_protected_chat_is_a_forward_restriction_not_a_failure() {
        assert_eq!(
            rpc_error(400, "CHAT_FORWARDS_RESTRICTED", None),
            TransferError::ForwardRestricted
        );
    }

    #[test]
    fn stale_media_is_expired_and_a_bad_message_is_skipped() {
        for name in [
            "FILE_REFERENCE_EXPIRED",
            "FILE_REFERENCE_EMPTY",
            "MEDIA_EMPTY",
        ] {
            assert_eq!(rpc_error(400, name, None), TransferError::Expired, "{name}");
        }
        assert_eq!(
            rpc_error(400, "MESSAGE_ID_INVALID", None),
            TransferError::Unsupported("MESSAGE_ID_INVALID".to_owned())
        );
    }

    #[test]
    fn server_trouble_is_retried_and_a_dead_session_is_not() {
        assert!(matches!(
            rpc_error(500, "INTERNAL", None),
            TransferError::Transient(_)
        ));
        assert!(matches!(
            rpc_error(-503, "Timeout", None),
            TransferError::Transient(_)
        ));
        for (code, name) in [
            (401, "AUTH_KEY_UNREGISTERED"),
            (401, "SESSION_REVOKED"),
            (401, "USER_DEACTIVATED_BAN"),
            (400, "API_ID_INVALID"),
            (403, "CHAT_WRITE_FORBIDDEN"),
        ] {
            assert_eq!(
                rpc_error(code, name, None),
                TransferError::Fatal(name.to_owned()),
                "{name}"
            );
        }
    }

    #[test]
    fn login_errors_keep_telegrams_name() {
        assert_eq!(
            login_rpc_error("PHONE_CODE_INVALID", None),
            TransferError::Fatal("PHONE_CODE_INVALID".to_owned())
        );
        assert_eq!(
            login_rpc_error("FLOOD_WAIT", Some(900)),
            TransferError::FloodWait { seconds: 900 }
        );
    }

    #[test]
    fn media_maps_to_one_kind_each() {
        let doc = |f: DocFacts| Some(MediaClass::Document(f));
        let base = DocFacts::default();
        let cases = [
            (None, ContentKind::Text),
            (Some(MediaClass::Photo), ContentKind::Photo),
            (Some(MediaClass::WebPage), ContentKind::Link),
            (Some(MediaClass::Poll), ContentKind::PollOrLocation),
            (Some(MediaClass::Location), ContentKind::PollOrLocation),
            (Some(MediaClass::Other), ContentKind::Other),
            (doc(base), ContentKind::Document),
            (
                doc(DocFacts {
                    sticker: true,
                    ..base
                }),
                ContentKind::StickerGif,
            ),
            (
                doc(DocFacts {
                    video: true,
                    animated: true,
                    ..base
                }),
                ContentKind::StickerGif,
            ),
            (
                doc(DocFacts {
                    video: true,
                    ..base
                }),
                ContentKind::Video,
            ),
            (
                doc(DocFacts {
                    video: true,
                    round: true,
                    ..base
                }),
                ContentKind::VoiceNote,
            ),
            (
                doc(DocFacts {
                    audio: true,
                    voice: true,
                    ..base
                }),
                ContentKind::VoiceNote,
            ),
            (
                doc(DocFacts {
                    audio: true,
                    ..base
                }),
                ContentKind::Audio,
            ),
        ];
        for (media, kind) in cases {
            assert_eq!(content_kind(media), kind, "{media:?}");
        }
    }
}
