//! A message and what is sent to make one.

use std::fmt;

use laravel::time::Timestamp;
use laravel::{Enum, Newtype};
use serde::{Deserialize, Serialize};

use crate::{Attachment, Body, Call, ConversationId, Emoji, Member, NewAttachment, ParseError};

/// The key of a message. Within a conversation, a later message has a greater key.
///
/// ```
/// use laravel_rust_chat::MessageId;
///
/// assert_eq!(MessageId::new(7).get(), 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct MessageId(i64);

impl MessageId {
    /// The key `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for MessageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What kind of message it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatMessageKind"))]
pub enum MessageKind {
    /// Written by its author.
    Text,
    /// Written by the conversation itself, without an author, such as who joined.
    System,
    /// What was said in a meeting, written down.
    Transcript,
    /// Spoken, with its words written down.
    Voice,
    /// A call between the two members of a direct conversation, without an author or a text: [`Message::call`].
    Call,
}

/// A message, with the reactions to it and the files sent with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatMessage"))]
pub struct Message {
    /// The message's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: MessageId,
    /// Its conversation.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub conversation_id: ConversationId,
    /// Who wrote it; nothing for a system message or a call.
    pub author: Option<Member>,
    /// What kind of message it is.
    pub kind: MessageKind,
    /// Its text; nothing for a message of only files, and once it was deleted.
    pub body: Option<Body>,
    /// The call it tells of; nothing for any other message, and once it was deleted.
    pub call: Option<Call>,
    /// The message whose thread it replies in.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub thread_root_id: Option<MessageId>,
    /// How many replies its thread has.
    pub thread_reply_count: u32,
    /// When the newest reply in its thread was sent.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub thread_last_reply_at: Option<Timestamp>,
    /// When its text last changed.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub edited_at: Option<Timestamp>,
    /// When it was deleted: it stays as a tombstone, without its text, so its thread keeps its place.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub deleted_at: Option<Timestamp>,
    /// The key its author gave it, under which sending it again finds it: only for the author, who reads it with their
    /// own messages. No other member reads it, and neither a broadcast nor a webhook carries it; the application's own
    /// listeners get the whole event, the key included.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub client_ref: Option<ClientRef>,
    /// When it was sent.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub created_at: Timestamp,
    /// The reactions, by emoji in the order they were first given.
    pub reactions: Vec<Reactions>,
    /// The files sent with it, in the order they were sent; none once it was deleted.
    pub attachments: Vec<Attachment>,
    /// The members its text mentions whose account is gone since, as [`forget_member`](crate::forget_member) took
    /// them out: a page shows them as a deleted account.
    pub forgotten: Vec<Member>,
}

impl Message {
    /// A message sent `now`, with nothing in it yet.
    pub(crate) const fn just_sent(
        id: MessageId,
        conversation_id: ConversationId,
        kind: MessageKind,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            conversation_id,
            author: None,
            kind,
            body: None,
            call: None,
            thread_root_id: None,
            thread_reply_count: 0,
            thread_last_reply_at: None,
            edited_at: None,
            deleted_at: None,
            client_ref: None,
            created_at: now,
            reactions: Vec::new(),
            attachments: Vec::new(),
            forgotten: Vec::new(),
        }
    }
}

/// The members who reacted to a message with one emoji, in the order they did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatReactions"))]
pub struct Reactions {
    /// The emoji.
    pub emoji: Emoji,
    /// Who reacted with it.
    pub members: Vec<Member>,
}

/// A message to send.
///
/// ```
/// use laravel_rust_chat::{Body, ClientRef, MessageId, NewMessage};
///
/// let reply = NewMessage::text(Body::parse("Agreed")?)
///     .in_thread_of(MessageId::new(41))
///     .with_client_ref(ClientRef::parse("0193b2c4-7d1e-7c3a-9f00-5a1b2c3d4e5f")?);
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct NewMessage {
    pub(crate) kind: MessageKind,
    pub(crate) body: Option<Body>,
    pub(crate) attachments: Vec<NewAttachment>,
    pub(crate) thread_root: Option<MessageId>,
    pub(crate) client_ref: Option<ClientRef>,
}

impl NewMessage {
    /// A message of `body`.
    pub const fn text(body: Body) -> Self {
        Self::of(MessageKind::Text, Some(body), Vec::new())
    }

    /// A message of only `files`, without text.
    pub const fn files(files: Vec<NewAttachment>) -> Self {
        Self::of(MessageKind::Text, None, files)
    }

    /// A voice message: the sound file `recording`, which is transcribed once it is sent when the application gave the
    /// chat a [`Transcriber`](crate::Transcriber).
    pub fn voice(recording: NewAttachment) -> Self {
        Self::of(MessageKind::Voice, None, vec![recording])
    }

    /// What was said in a meeting, written down as `body`.
    pub const fn transcript(body: Body) -> Self {
        Self::of(MessageKind::Transcript, Some(body), Vec::new())
    }

    const fn of(kind: MessageKind, body: Option<Body>, attachments: Vec<NewAttachment>) -> Self {
        Self {
            kind,
            body,
            attachments,
            thread_root: None,
            client_ref: None,
        }
    }

    /// The message with `files` besides its text.
    pub fn with_attachments(mut self, files: Vec<NewAttachment>) -> Self {
        self.attachments.extend(files);
        self
    }

    /// The message as a reply in the thread of `root`.
    pub const fn in_thread_of(mut self, root: MessageId) -> Self {
        self.thread_root = Some(root);
        self
    }

    /// The message under the author's own key, so that sending it again, after a lost answer, finds it instead of
    /// sending it twice.
    pub fn with_client_ref(mut self, client_ref: ClientRef) -> Self {
        self.client_ref = Some(client_ref);
        self
    }
}

/// The key an author gives a message, such as a UUID: up to 64 letters, digits and `-`, `_`, `.` or `:`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct ClientRef(String);

const MAX_CLIENT_REF: usize = 64;

impl ClientRef {
    /// Reads `text` as a key.
    ///
    /// # Errors
    ///
    /// [`ParseError::ClientRef`] for anything else.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let is_key = !text.is_empty()
            && text.len() <= MAX_CLIENT_REF
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'));
        if is_key {
            Ok(Self(text.to_owned()))
        } else {
            Err(ParseError::ClientRef)
        }
    }

    /// The key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_ref_has_up_to_64_characters_of_its_own() {
        ClientRef::parse(&"a".repeat(MAX_CLIENT_REF)).unwrap();
        for text in ["", &"a".repeat(MAX_CLIENT_REF + 1), "a b", "a/b", "ä"] {
            assert_eq!(ClientRef::parse(text), Err(ParseError::ClientRef), "{text:?}");
        }
    }
}
