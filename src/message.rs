//! A message and what is sent to make one.

use std::fmt;

use laravel::time::Timestamp;
use laravel::{Enum, Newtype};
use serde::{Deserialize, Serialize};

use crate::{Body, ConversationId, Emoji, Member, ParseError};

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
pub enum MessageKind {
    /// Written by its author.
    Text,
    /// Written by the conversation itself, without an author, such as who joined.
    System,
    /// What was said in a meeting, written down.
    Transcript,
    /// Spoken, with its words written down.
    Voice,
}

/// A message, with the reactions to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Message {
    /// The message's key.
    pub id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// Who wrote it; nothing for a system message.
    pub author: Option<Member>,
    /// What kind of message it is.
    pub kind: MessageKind,
    /// Its text; nothing once it was deleted.
    pub body: Option<Body>,
    /// The message whose thread it replies in.
    pub thread_root_id: Option<MessageId>,
    /// How many replies its thread has.
    pub thread_reply_count: u32,
    /// When the newest reply in its thread was sent.
    pub thread_last_reply_at: Option<Timestamp>,
    /// When its text last changed.
    pub edited_at: Option<Timestamp>,
    /// When it was deleted: it stays as a tombstone, without its text, so its thread keeps its place.
    pub deleted_at: Option<Timestamp>,
    /// The key its author gave it, under which sending it again finds it.
    pub client_ref: Option<ClientRef>,
    /// When it was sent.
    pub created_at: Timestamp,
    /// The reactions, by emoji in the order they were first given.
    pub reactions: Vec<Reactions>,
}

/// The members who reacted to a message with one emoji, in the order they did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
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
    pub(crate) body: Body,
    pub(crate) thread_root: Option<MessageId>,
    pub(crate) client_ref: Option<ClientRef>,
}

impl NewMessage {
    /// A message of `body`.
    pub const fn text(body: Body) -> Self {
        Self {
            kind: MessageKind::Text,
            body,
            thread_root: None,
            client_ref: None,
        }
    }

    /// What was said in a meeting, written down as `body`.
    pub const fn transcript(body: Body) -> Self {
        Self {
            kind: MessageKind::Transcript,
            body,
            thread_root: None,
            client_ref: None,
        }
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
