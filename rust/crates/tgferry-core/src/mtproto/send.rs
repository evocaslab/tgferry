//! The three send requests with ids chosen by the caller, and what Telegram's answer to them means. The library's own
//! `forward_messages`, `send_message` and `send_album` pick a new `random_id` on every call, so a retry after a lost
//! answer would deliver the message a second time. Building a request and reading an answer are network-free.

use grammers_client::media::{Attribute, Uploaded};
use grammers_client::session::types::PeerRef;
use grammers_client::{InvocationError, tl};

use super::map_error;
use crate::model::MessageId;
use crate::traits::{CallResult, SendId, TransferError};

/// The text of a copy: the message or the caption, with its formatting.
#[derive(Debug, Clone)]
pub(super) struct Text {
    pub(super) text: String,
    pub(super) entities: Option<Vec<tl::enums::MessageEntity>>,
}

/// One `messages.forwardMessages`: `sends` holds one id per message, in the same order.
pub(super) fn forward_request(
    source: PeerRef,
    messages: &[MessageId],
    sends: &[SendId],
    destination: PeerRef,
) -> tl::functions::messages::ForwardMessages {
    tl::functions::messages::ForwardMessages {
        silent: false,
        background: false,
        with_my_score: false,
        drop_author: false,
        drop_media_captions: false,
        noforwards: false,
        allow_paid_floodskip: false,
        from_ephemeral: false,
        from_peer: source.into(),
        id: messages.to_vec(),
        random_id: sends.to_vec(),
        to_peer: destination.into(),
        top_msg_id: None,
        reply_to: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        video_timestamp: None,
        allow_paid_stars: None,
        suggested_post: None,
    }
}

/// One `messages.sendMessage` without a link preview.
pub(super) fn text_request(
    text: Text,
    send: SendId,
    destination: PeerRef,
) -> tl::functions::messages::SendMessage {
    tl::functions::messages::SendMessage {
        no_webpage: true,
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: destination.into(),
        reply_to: None,
        message: text.text,
        random_id: send,
        reply_markup: None,
        entities: text.entities,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
        rich_message: None,
    }
}

/// One `messages.sendMedia` with the caption `text`.
pub(super) fn media_request(
    media: tl::enums::InputMedia,
    text: Text,
    send: SendId,
    destination: PeerRef,
) -> tl::functions::messages::SendMedia {
    tl::functions::messages::SendMedia {
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: destination.into(),
        reply_to: None,
        media,
        message: text.text,
        random_id: send,
        reply_markup: None,
        entities: text.entities,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
    }
}

/// One item of [`album_request`].
pub(super) fn album_item(
    media: tl::enums::InputMedia,
    text: Text,
    send: SendId,
) -> tl::enums::InputSingleMedia {
    tl::types::InputSingleMedia {
        media,
        random_id: send,
        message: text.text,
        entities: text.entities,
    }
    .into()
}

/// One `messages.sendMultiMedia`.
pub(super) fn album_request(
    items: Vec<tl::enums::InputSingleMedia>,
    destination: PeerRef,
) -> tl::functions::messages::SendMultiMedia {
    tl::functions::messages::SendMultiMedia {
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: destination.into(),
        reply_to: None,
        multi_media: items,
        schedule_date: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
    }
}

/// An uploaded file as a photo.
pub(super) fn photo(file: Uploaded) -> tl::enums::InputMedia {
    tl::types::InputMediaUploadedPhoto {
        spoiler: false,
        live_photo: false,
        file: file.raw,
        stickers: None,
        ttl_seconds: None,
        video: None,
    }
    .into()
}

/// An uploaded file as a document named `name`, with the attributes of the original.
pub(super) fn document(
    file: Uploaded,
    name: String,
    mime: Option<String>,
    attributes: Vec<Attribute>,
) -> tl::enums::InputMedia {
    let named = tl::types::DocumentAttributeFilename { file_name: name }.into();
    tl::types::InputMediaUploadedDocument {
        nosound_video: false,
        force_file: false,
        spoiler: false,
        file: file.raw,
        thumb: None,
        mime_type: mime.unwrap_or_else(|| "application/octet-stream".to_owned()),
        attributes: std::iter::once(named)
            .chain(attributes.into_iter().map(Into::into))
            .collect(),
        stickers: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    }
    .into()
}

/// Telegram has seen one of the ids before: an earlier attempt arrived and its answer was lost.
fn seen_before(error: &InvocationError) -> bool {
    matches!(error, InvocationError::Rpc(e) if e.name == "RANDOM_ID_DUPLICATE")
}

/// The result of a request that Telegram takes whole or refuses (one message, an album).
pub(super) fn sent<T>(answer: Result<T, InvocationError>) -> CallResult<()> {
    match answer {
        Ok(_) => Ok(()),
        Err(e) if seen_before(&e) => Ok(()),
        Err(e) => Err(map_error(&e)),
    }
}

/// The result of a forward, which may deliver only some of its messages.
pub(super) fn forwarded(
    answer: Result<tl::enums::Updates, InvocationError>,
    sends: &[SendId],
) -> CallResult<()> {
    let updates = match answer {
        Ok(updates) => updates,
        Err(e) if seen_before(&e) && sends.len() == 1 => return Ok(()),
        Err(e) if seen_before(&e) => {
            return Err(TransferError::Partial(
                "an earlier attempt reached Telegram, how many messages arrived is unknown"
                    .to_owned(),
            ));
        }
        Err(e) => return Err(map_error(&e)),
    };
    let confirmed = confirmed(&updates);
    let arrived = sends.iter().filter(|id| confirmed.contains(id)).count();
    if arrived == sends.len() {
        Ok(())
    } else if arrived == 0 {
        Err(TransferError::Transient(
            "Telegram forwarded nothing".to_owned(),
        ))
    } else {
        Err(TransferError::Partial(format!(
            "{arrived} of {} messages were forwarded",
            sends.len()
        )))
    }
}

/// The send ids Telegram gave a message to.
fn confirmed(updates: &tl::enums::Updates) -> Vec<SendId> {
    let updates = match updates {
        tl::enums::Updates::Updates(u) => &u.updates,
        tl::enums::Updates::Combined(u) => &u.updates,
        _ => return Vec::new(),
    };
    updates
        .iter()
        .filter_map(|update| match update {
            tl::enums::Update::MessageId(u) => Some(u.random_id),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(code: i32, name: &str) -> InvocationError {
        InvocationError::Rpc(grammers_client::sender::RpcError {
            code,
            name: name.to_owned(),
            value: None,
            caused_by: None,
        })
    }

    fn answer(ids: &[SendId]) -> tl::enums::Updates {
        tl::types::Updates {
            updates: (1..)
                .zip(ids)
                .map(|(id, random_id)| {
                    tl::types::UpdateMessageId {
                        id,
                        random_id: *random_id,
                    }
                    .into()
                })
                .collect(),
            users: Vec::new(),
            chats: Vec::new(),
            date: 0,
            seq: 0,
        }
        .into()
    }

    #[test]
    fn a_repeated_id_is_a_message_that_arrived_earlier() {
        let twice = || rpc(500, "RANDOM_ID_DUPLICATE");
        assert_eq!(sent::<()>(Err(twice())), Ok(()));
        assert_eq!(forwarded(Err(twice()), &[5]), Ok(()));
        assert!(matches!(
            forwarded(Err(twice()), &[5, 6]),
            Err(TransferError::Partial(_))
        ));
    }

    #[test]
    fn a_forward_is_moved_only_when_every_message_is_confirmed() {
        assert_eq!(forwarded(Ok(answer(&[6, 5])), &[5, 6]), Ok(()));
        assert!(matches!(
            forwarded(Ok(answer(&[5])), &[5, 6]),
            Err(TransferError::Partial(_))
        ));
        assert!(matches!(
            forwarded(Ok(answer(&[])), &[5, 6]),
            Err(TransferError::Transient(_))
        ));
    }

    #[test]
    fn other_errors_keep_their_meaning() {
        assert_eq!(
            forwarded(Err(rpc(400, "CHAT_FORWARDS_RESTRICTED")), &[5]),
            Err(TransferError::ForwardRestricted)
        );
        assert!(matches!(
            sent::<()>(Err(rpc(500, "INTERNAL"))),
            Err(TransferError::Transient(_))
        ));
    }
}
