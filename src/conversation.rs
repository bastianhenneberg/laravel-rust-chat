//! A conversation and what each member keeps of it.

use std::fmt;

use laravel::time::Timestamp;
use laravel::{Enum, Newtype};
use serde::{Deserialize, Serialize};

use crate::{Context, Draft, Member, MessageId, Title};

/// The key of a conversation.
///
/// ```
/// use laravel_rust_chat::ConversationId;
///
/// assert_eq!(ConversationId::new(7).get(), 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct ConversationId(i64);

impl ConversationId {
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

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What kind of conversation it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatConversationKind"))]
pub enum ConversationKind {
    /// Two members, one conversation per pair.
    Direct,
    /// A closed circle: its owners add and remove members.
    Group,
    /// A channel, of a [`Context`] of the application or of its own.
    Channel,
}

/// A conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatConversation"))]
pub struct Conversation {
    /// The conversation's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: ConversationId,
    /// What kind of conversation it is.
    pub kind: ConversationKind,
    /// A group's or a channel's title; a direct conversation is named after the other member.
    pub title: Option<Title>,
    /// The record of the application a channel belongs to.
    pub context: Option<Context>,
    /// The newest message, a reply in a thread included.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub last_message_id: Option<MessageId>,
    /// When the conversation was opened or its newest message was sent.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub last_activity_at: Timestamp,
    /// When the conversation was opened.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub created_at: Timestamp,
    /// When it was archived for everyone: nobody writes in it any more, and it is deleted once its retention runs out.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub archived_at: Option<Timestamp>,
}

impl Conversation {
    /// Whether it was archived for everyone.
    #[must_use]
    pub const fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }
}

/// Whether a member may change who else belongs to a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatRole"))]
pub enum Role {
    /// Adds and removes members. Whoever opens a group or a channel owns it, and when the last owner leaves, the
    /// member who joined first takes over.
    Owner,
    /// Takes part.
    Member,
}

/// What a member is notified of in a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatNotify"))]
pub enum Notify {
    /// Every message.
    #[serde(rename = "all")]
    Everything,
    /// Messages that mention them.
    #[serde(rename = "mentions")]
    Mentions,
    /// Nothing.
    #[serde(rename = "none")]
    Nothing,
}

/// A member's place in a conversation: their role, what they read and what they chose for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatMembership"))]
pub struct Membership {
    /// The conversation.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub conversation_id: ConversationId,
    /// The member.
    pub member: Member,
    /// Whether they may change the members.
    pub role: Role,
    /// What they are notified of.
    pub notify: Notify,
    /// Until when they hear nothing of the conversation, whatever `notify` says.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub muted_until: Option<Timestamp>,
    /// The newest message they read.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub last_read_message_id: Option<MessageId>,
    /// The messages of others they haven't read: those after `last_read_message_id` that weren't deleted, without the
    /// replies in threads.
    pub unread_count: u32,
    /// The replies in threads they haven't read, counted apart, so that following a thread can decide later which of
    /// them count.
    pub unread_replies: u32,
    /// How many of the unread messages and replies mention them.
    pub unread_mentions: u32,
    /// Whether they keep the conversation at the top of their list.
    pub is_pinned: bool,
    /// When they put the conversation away; a new message doesn't bring it back.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub archived_at: Option<Timestamp>,
    /// What they started to write.
    pub draft: Option<Draft>,
    /// When they joined.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub joined_at: Timestamp,
}
