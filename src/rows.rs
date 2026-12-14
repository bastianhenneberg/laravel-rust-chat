//! The rows of the package's tables as they are read, and the values made of them.

use std::collections::HashMap;

use laravel::db::{self, FromRow, col};
use laravel::time::Timestamp;

use crate::member::MemberKind;
use crate::{
    Body, ClientRef, Context, Conversation, ConversationId, ConversationKind, Draft, Emoji, Member, Membership,
    Message, MessageId, MessageKind, Notify, Reactions, Role, Title,
};

#[derive(Debug, FromRow)]
pub(crate) struct ConversationRow {
    pub(crate) id: ConversationId,
    pub(crate) kind: ConversationKind,
    title: Option<Title>,
    context_kind: Option<String>,
    context_id: Option<i64>,
    pub(crate) last_message_id: Option<MessageId>,
    last_activity_at: Timestamp,
    created_at: Timestamp,
}

impl ConversationRow {
    pub(crate) fn into_conversation(self) -> laravel::Result<Conversation> {
        let context = match (self.context_kind, self.context_id) {
            (Some(kind), Some(id)) => Some(
                Context::new(&kind, id)
                    .map_err(|error| laravel::Error::msg(format!("a stored context no longer reads: {error}")))?,
            ),
            _ => None,
        };
        Ok(Conversation {
            id: self.id,
            kind: self.kind,
            title: self.title,
            context,
            last_message_id: self.last_message_id,
            last_activity_at: self.last_activity_at,
            created_at: self.created_at,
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
}

impl MemberRow {
    pub(crate) const fn member(&self) -> Member {
        Member::from_columns(self.member_kind, self.member_id)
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
    kind: MessageKind,
    pub(crate) body: Option<Body>,
    pub(crate) thread_root_id: Option<MessageId>,
    thread_reply_count: u32,
    thread_last_reply_at: Option<Timestamp>,
    edited_at: Option<Timestamp>,
    pub(crate) deleted_at: Option<Timestamp>,
    client_ref: Option<ClientRef>,
    created_at: Timestamp,
}

impl MessageRow {
    pub(crate) fn author(&self) -> Option<Member> {
        Some(Member::from_columns(self.author_kind?, self.author_id?))
    }

    pub(crate) fn into_message(self, reactions: Vec<Reactions>) -> Message {
        Message {
            id: self.id,
            conversation_id: self.conversation_id,
            author: self.author(),
            kind: self.kind,
            body: self.body,
            thread_root_id: self.thread_root_id,
            thread_reply_count: self.thread_reply_count,
            thread_last_reply_at: self.thread_last_reply_at,
            edited_at: self.edited_at,
            deleted_at: self.deleted_at,
            client_ref: self.client_ref,
            created_at: self.created_at,
            reactions,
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

/// The messages of `rows` with their reactions, read in one query.
pub(crate) async fn with_reactions(rows: Vec<MessageRow>) -> laravel::Result<Vec<Message>> {
    let ids: Vec<MessageId> = rows.iter().map(|row| row.id).collect();
    let reactions: Vec<ReactionRow> = if ids.is_empty() {
        Vec::new()
    } else {
        db::table("chat_reactions")
            .filter(col("message_id").is_in(&ids))
            .order_by("id")
            .get()
            .await?
    };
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
    Ok(rows
        .into_iter()
        .map(|row| {
            let reactions = by_message.remove(&row.id).unwrap_or_default();
            row.into_message(reactions)
        })
        .collect())
}
