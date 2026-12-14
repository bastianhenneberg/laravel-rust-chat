//! What the package tells the application, and the members' browsers, when a conversation changes.
//!
//! Every event is dispatched in the transaction of its change: listeners and broadcasts wait for the commit, and a
//! rollback drops them. A broadcast carries only what every subscriber of its channel may see: the conversation's
//! channel, `private-chat.conversations.{id}`, is for its members, and a member's own channel,
//! `private-chat.members.{kind}.{id}` such as `private-chat.members.person.12`, for them alone. Who may subscribe to
//! which channel the application decides.

use laravel::broadcast::{Broadcast, Channel};
use laravel::event::Event;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{AttachmentId, ConversationId, ConversationKind, Emoji, Member, Message, MessageId};

/// A message was sent: the message as stored.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct MessageSent {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message: Message,
}

/// A message's text was changed by its author: the message as it is now.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct MessageEdited {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message after the change.
    pub message: Message,
}

/// A message was deleted. It stays as a tombstone without its text.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct MessageDeleted {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message_id: MessageId,
    /// Who deleted it.
    pub deleted_by: Member,
    /// Whether a moderator deleted another member's message.
    pub by_moderator: bool,
}

/// A voice message was written down: the words of one of its recordings.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct MessageTranscribed {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The voice message.
    pub message_id: MessageId,
    /// The recording.
    pub attachment_id: AttachmentId,
    /// What it says.
    pub transcript: String,
}

/// A conversation has a new message: it goes to the own channel of every other member.
///
/// A page then shows the conversation at the top of their list and their unread counts anew. It carries no text and
/// no counts: a member's page asks for their own.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ConversationActive {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The new message.
    pub message_id: MessageId,
    /// Who the message is new to; not in the broadcast, which goes to each of them.
    pub members: Vec<Member>,
}

impl Broadcast for ConversationActive {
    fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
        self.members.iter().map(|member| member_channel(*member)).collect()
    }

    fn broadcast_with(&self) -> laravel::Result<Value> {
        Ok(json!({ "conversation_id": self.conversation_id, "message_id": self.message_id }))
    }
}

/// A member is typing in a conversation. Nothing is stored; it goes only to the conversation's channel, sent right
/// away, without a queue.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}", immediately))]
#[non_exhaustive]
pub struct Typing {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// Who is typing.
    pub member: Member,
}

/// A member reacted to a message, or took a reaction back.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct ReactionChanged {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message_id: MessageId,
    /// Who reacted.
    pub member: Member,
    /// With which emoji.
    pub emoji: Emoji,
    /// Whether the reaction was given or taken back.
    pub change: Change,
}

/// A message was pinned to its conversation, or unpinned.
#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "chat.conversations.{conversation_id}"))]
#[non_exhaustive]
pub struct PinChanged {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message_id: MessageId,
    /// Who pinned or unpinned it.
    pub by: Member,
    /// Whether it was pinned or unpinned.
    pub change: Change,
}

/// Whether something was added or taken away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Added.
    Added,
    /// Taken away.
    Removed,
}

/// A member read a conversation up to a message: their unread counts as they are now.
///
/// It goes to the member's own channel only. The others don't learn how far someone read.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ReadUpTo {
    /// Who read.
    pub member: Member,
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The newest message they read.
    pub up_to: MessageId,
    /// The messages they haven't read, without the replies in threads.
    pub unread_count: u32,
    /// The replies in threads they haven't read.
    pub unread_replies: u32,
    /// How many of the unread messages and replies mention them.
    pub unread_mentions: u32,
}

impl Broadcast for ReadUpTo {
    fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
        Ok(vec![member_channel(self.member)?])
    }
}

/// Members joined a conversation, or left it, or a conversation was opened with its first members.
///
/// It goes to the conversation's channel and to the own channel of each member who joined or left, so that their
/// lists show the conversation or drop it.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MembersChanged {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// What kind of conversation it is.
    pub kind: ConversationKind,
    /// Who joined.
    pub added: Vec<Member>,
    /// Who left or was removed.
    pub removed: Vec<Member>,
    /// Who made the change; nothing when a conversation of two was opened.
    pub by: Option<Member>,
}

impl Broadcast for MembersChanged {
    fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
        let mut channels = vec![Channel::private(format!(
            "chat.conversations.{}",
            self.conversation_id
        ))?];
        for member in self.added.iter().chain(&self.removed) {
            channels.push(member_channel(*member)?);
        }
        Ok(channels)
    }
}

/// A member's own channel, such as `chat.members.person.12`.
pub(crate) fn member_channel(member: Member) -> laravel::Result<Channel> {
    let kind = match member {
        Member::Person(_) => "person",
        Member::Agent(_) => "agent",
    };
    Channel::private(format!("chat.members.{kind}.{}", member.id()))
}
