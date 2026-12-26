//! The rows of the package's tables as they are read, and the values made of them.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, FromRow, col};
use laravel::time::Timestamp;

use crate::conversations::LeftHow;
use crate::member::MemberKind;
use crate::{
    Attachment, AttachmentId, Body, Call, CallId, CallOutcome, ClientRef, Context, Conversation, ConversationId,
    ConversationKind, Draft, Emoji, FileName, Member, Membership, Message, MessageId, MessageKind, Notify, Reactions,
    ReadUpTo, Role, Title,
};

#[derive(Debug, FromRow)]
pub(crate) struct ConversationRow {
    pub(crate) id: ConversationId,
    pub(crate) kind: ConversationKind,
    title: Option<Title>,
    context_kind: Option<String>,
    context_id: Option<i64>,
    pub(crate) last_message_id: Option<MessageId>,
    pub(crate) last_activity_at: Timestamp,
    created_at: Timestamp,
    pub(crate) archived_at: Option<Timestamp>,
}

impl ConversationRow {
    /// The context the conversation belongs to, when it does.
    pub(crate) fn context(&self) -> laravel::Result<Option<Context>> {
        match (&self.context_kind, self.context_id) {
            (Some(kind), Some(id)) => Context::new(kind, id)
                .map(Some)
                .map_err(|error| laravel::Error::msg(format!("a stored context no longer reads: {error}"))),
            _ => Ok(None),
        }
    }

    /// Whether the conversation keeps its messages only for the [`Retention`](crate::Retention) after their last one: a
    /// direct conversation, a group or a channel without a context, while it isn't archived for everyone.
    pub(crate) fn keeps_messages_for_a_time(&self) -> bool {
        self.archived_at.is_none() && (self.kind != ConversationKind::Channel || self.context_kind.is_none())
    }

    /// Whether the conversation belongs to a context, whose channel takes members back when the application says
    /// so; into any other only a member brings someone.
    pub(crate) const fn belongs_to_context(&self) -> bool {
        self.context_kind.is_some()
    }

    pub(crate) fn into_conversation(self) -> laravel::Result<Conversation> {
        let context = self.context()?;
        Ok(Conversation {
            id: self.id,
            kind: self.kind,
            title: self.title,
            context,
            last_message_id: self.last_message_id,
            last_activity_at: self.last_activity_at,
            created_at: self.created_at,
            archived_at: self.archived_at,
        })
    }
}

#[derive(Debug, FromRow)]
pub(crate) struct MemberRow {
    pub(crate) id: i64,
    pub(crate) conversation_id: ConversationId,
    member_kind: MemberKind,
    member_id: i64,
    pub(crate) role: Role,
    notify: Notify,
    muted_until: Option<Timestamp>,
    pub(crate) last_read_message_id: Option<MessageId>,
    unread_count: u32,
    unread_replies: u32,
    unread_mentions: u32,
    is_pinned: bool,
    archived_at: Option<Timestamp>,
    draft: Option<Draft>,
    joined_at: Timestamp,
    pub(crate) left_at: Option<Timestamp>,
    pub(crate) left_how: Option<LeftHow>,
}

impl MemberRow {
    /// The row as `read` left it, without reading it again.
    pub(crate) const fn having_read(mut self, read: &ReadUpTo) -> Self {
        self.last_read_message_id = Some(read.up_to);
        self.unread_count = read.unread_count;
        self.unread_replies = read.unread_replies;
        self.unread_mentions = read.unread_mentions;
        self
    }

    pub(crate) const fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    pub(crate) const fn member(&self) -> Member {
        Member::from_columns(self.member_kind, self.member_id)
    }

    pub(crate) const fn notify(&self) -> Notify {
        self.notify
    }

    /// Whether the member muted the conversation until after `now`.
    pub(crate) fn is_muted_at(&self, now: Timestamp) -> bool {
        self.muted_until.is_some_and(|until| until > now)
    }

    pub(crate) fn into_membership(self) -> Membership {
        Membership {
            conversation_id: self.conversation_id,
            member: self.member(),
            role: self.role,
            notify: self.notify,
            muted_until: self.muted_until,
            last_read_message_id: self.last_read_message_id,
            unread_count: self.unread_count,
            unread_replies: self.unread_replies,
            unread_mentions: self.unread_mentions,
            is_pinned: self.is_pinned,
            archived_at: self.archived_at,
            draft: self.draft,
            joined_at: self.joined_at,
        }
    }
}

#[derive(Debug, FromRow)]
pub(crate) struct MessageRow {
    pub(crate) id: MessageId,
    pub(crate) conversation_id: ConversationId,
    author_kind: Option<MemberKind>,
    author_id: Option<i64>,
    pub(crate) kind: MessageKind,
    pub(crate) body: Option<Body>,
    pub(crate) thread_root_id: Option<MessageId>,
    thread_reply_count: u32,
    thread_last_reply_at: Option<Timestamp>,
    pub(crate) edited_at: Option<Timestamp>,
    pub(crate) deleted_at: Option<Timestamp>,
    client_ref: Option<ClientRef>,
    pub(crate) created_at: Timestamp,
    call_id: Option<CallId>,
    caller_kind: Option<MemberKind>,
    caller_id: Option<i64>,
    call_outcome: Option<CallOutcome>,
    called_at: Option<Timestamp>,
}

impl MessageRow {
    pub(crate) fn author(&self) -> Option<Member> {
        Some(Member::from_columns(self.author_kind?, self.author_id?))
    }

    pub(crate) fn call(&self) -> Option<Call> {
        Some(Call {
            id: self.call_id?,
            caller: Member::from_columns(self.caller_kind?, self.caller_id?),
            outcome: self.call_outcome?,
            at: self.called_at?,
        })
    }

    /// The member who never has it unread, as it came from them: its author, or who called.
    pub(crate) fn sender(&self) -> Option<Member> {
        self.author().or_else(|| self.call().map(|call| call.caller))
    }

    /// The message as `viewer` reads it: the key its author gave it only when `viewer` is the author.
    pub(crate) fn into_message(
        self,
        viewer: Member,
        reactions: Vec<Reactions>,
        attachments: Vec<Attachment>,
        forgotten: Vec<Member>,
    ) -> Message {
        let author = self.author();
        let call = self.call();
        Message {
            id: self.id,
            conversation_id: self.conversation_id,
            author,
            kind: self.kind,
            body: self.body,
            call,
            thread_root_id: self.thread_root_id,
            thread_reply_count: self.thread_reply_count,
            thread_last_reply_at: self.thread_last_reply_at,
            edited_at: self.edited_at,
            deleted_at: self.deleted_at,
            client_ref: self.client_ref.filter(|_| author == Some(viewer)),
            created_at: self.created_at,
            reactions,
            attachments,
            forgotten,
        }
    }
}

#[derive(Debug, FromRow)]
struct ReactionRow {
    message_id: MessageId,
    member_kind: MemberKind,
    member_id: i64,
    emoji: Emoji,
}

/// The messages of `rows` as `viewer` reads them, with their reactions, attachments and forgotten mentions: three
/// queries, however many messages.
pub(crate) async fn loaded(rows: Vec<MessageRow>, viewer: Member) -> laravel::Result<Vec<Message>> {
    let ids: Vec<MessageId> = rows.iter().map(|row| row.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let reactions: Vec<ReactionRow> = db::table("chat_reactions")
        .filter(col("message_id").is_in(&ids))
        .order_by("id")
        .get()
        .await?;
    let mut by_message: HashMap<MessageId, Vec<Reactions>> = HashMap::new();
    for reaction in reactions {
        let member = Member::from_columns(reaction.member_kind, reaction.member_id);
        let of_message = by_message.entry(reaction.message_id).or_default();
        match of_message
            .iter_mut()
            .find(|reactions| reactions.emoji == reaction.emoji)
        {
            Some(reactions) => reactions.members.push(member),
            None => of_message.push(Reactions {
                emoji: reaction.emoji,
                members: vec![member],
            }),
        }
    }
    let mut files: HashMap<MessageId, Vec<Attachment>> = HashMap::new();
    for attachment in attachments_of(&ids).await? {
        files.entry(attachment.message_id).or_default().push(attachment);
    }
    let mut forgotten = forgotten_mentions(&rows).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let reactions = by_message.remove(&row.id).unwrap_or_default();
            let attachments = files.remove(&row.id).unwrap_or_default();
            let forgotten = forgotten.remove(&row.id).unwrap_or_default();
            row.into_message(viewer, reactions, attachments, forgotten)
        })
        .collect())
}

/// The members each of `rows` mentions in its text whose account is gone since. A message keeps a row for each member
/// it mentions besides its author, from when it was sent or edited, until [`forget_member`](crate::forget_member)
/// takes it out with them: a mention without its row is of a forgotten member.
pub(crate) async fn forgotten_mentions(rows: &[MessageRow]) -> laravel::Result<HashMap<MessageId, Vec<Member>>> {
    let named: Vec<(MessageId, Vec<Member>)> = rows
        .iter()
        .filter_map(|row| {
            let author = row.author();
            let mentioned: Vec<Member> = row
                .body
                .as_ref()?
                .mentions()
                .into_iter()
                .filter(|member| Some(*member) != author)
                .collect();
            (!mentioned.is_empty()).then_some((row.id, mentioned))
        })
        .collect();
    if named.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<MessageId> = named.iter().map(|(id, _)| *id).collect();
    let kept: HashSet<(MessageId, Member)> = db::table("chat_mentions")
        .filter(col("message_id").is_in(&ids))
        .select(["message_id", "member_kind", "member_id"])
        .get::<(MessageId, MemberKind, i64)>()
        .await?
        .into_iter()
        .map(|(id, kind, member)| (id, Member::from_columns(kind, member)))
        .collect();
    Ok(named
        .into_iter()
        .filter_map(|(id, mentioned)| {
            let gone: Vec<Member> = mentioned
                .into_iter()
                .filter(|member| !kept.contains(&(id, *member)))
                .collect();
            (!gone.is_empty()).then_some((id, gone))
        })
        .collect())
}

/// The attachments of the messages `ids`, in the order they were sent.
pub(crate) async fn attachments_of(ids: &[MessageId]) -> laravel::Result<Vec<Attachment>> {
    let rows: Vec<AttachmentRow> = db::table("chat_attachments")
        .filter(col("message_id").is_in(ids))
        .order_by("id")
        .get()
        .await?;
    Ok(rows.into_iter().map(AttachmentRow::into_attachment).collect())
}

#[derive(Debug, FromRow)]
pub(crate) struct AttachmentRow {
    id: AttachmentId,
    pub(crate) message_id: MessageId,
    disk: String,
    path: String,
    name: FileName,
    media_type: String,
    size: i64,
    transcript: Option<String>,
    duration_ms: Option<i32>,
    created_at: Timestamp,
}

impl AttachmentRow {
    pub(crate) fn into_attachment(self) -> Attachment {
        Attachment {
            id: self.id,
            message_id: self.message_id,
            name: self.name,
            media_type: self.media_type,
            size: u64::try_from(self.size).unwrap_or_default(),
            transcript: self.transcript,
            duration_ms: self.duration_ms.and_then(|ms| u32::try_from(ms).ok()),
            created_at: self.created_at,
            disk: self.disk,
            path: self.path,
        }
    }
}
