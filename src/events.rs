//! What the package tells the application, and the members' browsers, when a conversation changes.
//!
//! Every event is dispatched in the transaction of its change: listeners and broadcasts wait for the commit, and a
//! rollback drops them. A broadcast goes to the own channel of each member it is for,
//! `private-chat.members.{kind}.{id}` such as `private-chat.members.person.12`, which only they may subscribe to.
//!
//! There is no channel of a conversation: Reverb checks who may listen only when a page subscribes, so a member who
//! left would go on hearing one on a page still open. Each change reads the conversation's members after its lock
//! instead, and who left before it isn't among them.

use std::fmt;

use laravel::broadcast::{Broadcast, Channel};
use laravel::event::Event;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::body::Redacted;
use crate::{
    AttachmentId, Body, ConversationId, ConversationKind, Document, Emoji, Member, Message, MessageId, Status,
};

/// A message was sent: the message as stored.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MessageSent {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message: Message,
    /// Its text as blocks and inlines, as a page renders it; nothing for a message without text.
    pub document: Option<Document>,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A message's text was changed by its author: the message as it is now.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MessageEdited {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message after the change.
    pub message: Message,
    /// Its text as blocks and inlines, as a page renders it; nothing for a message without text.
    pub document: Option<Document>,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// Text was added to the end of a message its author is still writing, such as an agent's answer as it comes: the
/// message's whole text as it is now.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MessageAppended {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message_id: MessageId,
    /// Its whole text after the addition.
    pub body: Body,
    /// Its whole text as blocks and inlines, as a page renders it.
    pub document: Document,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A message was deleted. It stays as a tombstone without its text.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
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
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A voice message was written down: the words of one of its recordings.
#[derive(Clone, Event)]
#[event(broadcast)]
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
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// Shows only the first character of the transcript, as [`Body`](crate::Body) does of a message's text.
impl fmt::Debug for MessageTranscribed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageTranscribed")
            .field("conversation_id", &self.conversation_id)
            .field("message_id", &self.message_id)
            .field("attachment_id", &self.attachment_id)
            .field("transcript", &Redacted(&self.transcript))
            .field("recipients", &self.recipients)
            .finish()
    }
}

/// A member is typing in a conversation. Nothing is stored; it goes to the other members, sent right away, without a
/// queue.
#[derive(Clone, Debug, Event)]
#[event(broadcast(immediately))]
#[non_exhaustive]
pub struct Typing {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// Who is typing.
    pub member: Member,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A member reacted to a message, or took a reaction back.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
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
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A message was pinned to its conversation, or unpinned.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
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
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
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
/// It goes to the members after the change and to who left, so that their lists show the conversation or drop it.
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
    /// Who made the change; nothing when a conversation of two was opened, or when the members of a context's channel
    /// were brought in line with the context by [`sync_channel`](crate::sync_channel).
    pub by: Option<Member>,
    /// Whether the conversation was opened with this change, its first members joining it.
    pub opened: bool,
    /// Whether a moderator added or took out members, rather than an owner, or a member who left.
    pub by_moderator: bool,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A member's status changed, or they took it away: it goes to them and to everyone who shares a conversation with
/// them, each on their own channel.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct StatusChanged {
    /// Whose status it is.
    pub member: Member,
    /// The status now; nothing once they took it away.
    pub status: Option<Status>,
    /// Who hears of it: the member and who shares a conversation with them when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A member's page said they are there, or that it was closed: it goes to them and to everyone who shares a
/// conversation with them, each on their own channel.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct PresenceChanged {
    /// Who it is.
    pub member: Member,
    /// Until when they are online unless their page says so again; nothing once it was closed.
    pub until: Option<Timestamp>,
    /// When their page said it: the beat that was written, or the goodbye. Broadcasts may arrive out of order, so a
    /// page keeps what it heard last by this, not by when it heard it.
    pub at: Timestamp,
    /// Who hears of it: the member and who shares a conversation with them when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A group or a channel was archived for everyone: nobody writes in it any more. It goes to its members, whose pages
/// close its composer.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ConversationArchived {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// What kind of conversation it is.
    pub kind: ConversationKind,
    /// Who archived it; nothing when the application archived the channel of a context.
    pub by: Option<Member>,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A group or a channel came back from the archive of everyone: it can be written in again.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ConversationUnarchived {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// What kind of conversation it is.
    pub kind: ConversationKind,
    /// Who brought it back; nothing when the application brought back the channel of a context.
    pub by: Option<Member>,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A group or a channel was deleted for everyone, with all its messages and files. It goes to who were its members,
/// whose pages drop it.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ConversationDeleted {
    /// The conversation, which is gone.
    pub conversation_id: ConversationId,
    /// What kind of conversation it was.
    pub kind: ConversationKind,
    /// The moderator who deleted it.
    pub by: Member,
    /// How many messages were deleted with it.
    pub messages: u64,
    /// How many files were deleted with it.
    pub files: u64,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A conversation was deleted with all its messages and files, as its last member left or was forgotten.
///
/// It was a direct conversation, a group or a channel without a context, into which nobody can be brought back, so
/// nobody could read it any more. The numbers only, for the application's audit log; it isn't broadcast, as nobody is
/// left to hear it.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct ConversationAbandoned {
    /// The conversation, which is gone.
    pub conversation_id: ConversationId,
    /// What kind of conversation it was.
    pub kind: ConversationKind,
    /// How many messages were deleted with it, tombstones included.
    pub messages: u64,
    /// How many files were deleted with it.
    pub files: u64,
}

/// [`prune`](crate::prune) deleted what the chat's retention no longer keeps: the numbers only, for the application's
/// audit log. It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct ChatPruned {
    /// Conversations deleted whole.
    pub conversations: u64,
    /// Messages, replies in threads included.
    pub messages: u64,
    /// Files of those messages.
    pub files: u64,
}

/// Messages of a member whose account is gone became tombstones without text and author. It goes to the members of
/// the conversation, whose pages show them as messages of a deleted account.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MessagesForgotten {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The messages.
    pub message_ids: Vec<MessageId>,
    /// Who hears of it, each on their own channel: the conversation's members when it happened.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// [`forget_member`](crate::forget_member) forgot a member whose account is gone, for the application's audit log.
/// It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct MemberForgotten {
    /// The member.
    pub member: Member,
    /// Their messages that became tombstones.
    pub messages: u64,
    /// The files of those messages, deleted.
    pub files: u64,
}

/// A member's own data was exported, for the application's audit log. It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct ChatExported {
    /// Whose data, and who asked for it: in the chat, each person exports only their own.
    pub member: Member,
    /// Whether it was exported on the console, such as for someone who no longer signs in.
    pub on_the_console: bool,
    /// How many messages it holds.
    pub messages: u64,
    /// How many files it holds.
    pub files: u64,
}

/// The events of a conversation go to the own channels of their recipients.
macro_rules! heard_by_their_recipients {
    ($($event:ty),*) => {
        $(
            impl Broadcast for $event {
                fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
                    self.recipients.iter().map(|member| member_channel(*member)).collect()
                }
            }
        )*
    };
}

heard_by_their_recipients!(
    ConversationArchived,
    ConversationUnarchived,
    ConversationDeleted,
    MessagesForgotten,
    MessageDeleted,
    Typing,
    ReactionChanged,
    PinChanged,
    MembersChanged,
    StatusChanged,
    PresenceChanged
);

/// The most a message's broadcast holds with its text or transcript.
///
/// Reverb takes 10 000 bytes in one call by default, the names of up to 100 channels among them, and Pusher as much in
/// one event; a message's text or a transcript alone may be longer. Above this the broadcast leaves the text out and
/// says `"abridged": true`, and a page that hears it reads the message from the routes. Listeners get the whole event
/// either way.
pub const BROADCAST_TEXT_BYTES: usize = 4_000;

/// The events that carry a message's text or transcript: heard by their recipients, without it when it is too long.
macro_rules! heard_abridged_when_long {
    ($($event:ty => $payload:expr),*) => {
        $(
            impl Broadcast for $event {
                fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
                    self.recipients.iter().map(|member| member_channel(*member)).collect()
                }

                fn broadcast_with(&self) -> laravel::Result<Value> {
                    let payload: fn(&$event) -> Value = $payload;
                    Ok(abridged_when_long(payload(self)))
                }
            }
        )*
    };
}

heard_abridged_when_long!(
    MessageSent => |sent| json!({
        "conversation_id": sent.conversation_id,
        "message": without_client_ref(&sent.message),
        "document": sent.document,
    }),
    MessageEdited => |edited| json!({
        "conversation_id": edited.conversation_id,
        "message": without_client_ref(&edited.message),
        "document": edited.document,
    }),
    MessageAppended => |appended| json!({
        "conversation_id": appended.conversation_id,
        "message_id": appended.message_id,
        "body": appended.body,
        "document": appended.document,
    }),
    MessageTranscribed => |transcribed| json!({
        "conversation_id": transcribed.conversation_id,
        "message_id": transcribed.message_id,
        "attachment_id": transcribed.attachment_id,
        "transcript": transcribed.transcript,
    })
);

/// `message` for every recipient: the key its author gave it stays with the author, who has it from sending.
fn without_client_ref(message: &Message) -> Message {
    Message {
        client_ref: None,
        ..message.clone()
    }
}

/// `payload` as it is, or without the text, its document, the transcript and the message's body, when it is longer
/// than [`BROADCAST_TEXT_BYTES`].
fn abridged_when_long(mut payload: Value) -> Value {
    if payload.to_string().len() <= BROADCAST_TEXT_BYTES {
        return payload;
    }
    if let Some(message) = payload.get_mut("message") {
        message["body"] = Value::Null;
    }
    for text in ["body", "document", "transcript"] {
        if let Some(value) = payload.get_mut(text) {
            *value = Value::Null;
        }
    }
    payload["abridged"] = Value::Bool(true);
    payload
}

/// A member's own channel, such as `chat.members.person.12`.
pub(crate) fn member_channel(member: Member) -> laravel::Result<Channel> {
    let kind = match member {
        Member::Person(_) => "person",
        Member::Agent(_) => "agent",
    };
    Channel::private(format!("chat.members.{kind}.{}", member.id()))
}

#[cfg(test)]
mod tests {
    use laravel::broadcast::Broadcast;
    use serde_json::json;

    use super::{BROADCAST_TEXT_BYTES, MessageTranscribed};
    use crate::{AttachmentId, ConversationId, Member, MessageId};

    fn transcribed(transcript: &str) -> MessageTranscribed {
        MessageTranscribed {
            conversation_id: ConversationId::new(1),
            message_id: MessageId::new(2),
            attachment_id: AttachmentId::new(3),
            transcript: transcript.to_owned(),
            recipients: vec![Member::Person(1)],
        }
    }

    #[test]
    fn a_transcript_shows_only_its_first_character_in_debug_output() {
        let shown = format!("{:?}", transcribed("Die Rechnungen sind bezahlt"));

        assert!(shown.contains("\"D…\"") && !shown.contains("bezahlt"), "{shown}");
    }

    #[test]
    fn a_long_transcript_stays_out_of_the_broadcast() -> laravel::Result<()> {
        let short = transcribed("Bezahlt").broadcast_with()?;
        let long = transcribed(&"ü".repeat(BROADCAST_TEXT_BYTES)).broadcast_with()?;

        assert_eq!(
            short,
            json!({ "conversation_id": 1, "message_id": 2, "attachment_id": 3, "transcript": "Bezahlt" })
        );
        assert_eq!(
            long,
            json!({ "conversation_id": 1, "message_id": 2, "attachment_id": 3, "transcript": null, "abridged": true })
        );
        Ok(())
    }
}
