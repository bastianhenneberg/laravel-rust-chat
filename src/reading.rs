//! Marking a conversation read, and counting what a member hasn't read.

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::events::ReadUpTo;
use crate::locking::{ATTEMPTS, locked, membership, now};
use crate::{ConversationId, Member, Membership, MessageId, Notify};

/// Marks the conversation read by `member` up to its message `up_to`, and counts again what they haven't read.
///
/// Unread are the messages of others after `up_to` that weren't deleted, their calls among them, the replies in threads
/// counted apart, and of both the ones that mention them.
/// Reading never goes back: a message before the one read already changes nothing.
///
/// # Errors
///
/// - `404` when the conversation isn't there, `member` isn't a member of it, or `up_to` isn't one of its messages.
/// - The database's error.
pub async fn mark_read(conversation: ConversationId, member: Member, up_to: MessageId) -> laravel::Result<Membership> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let row = membership(conversation.id, member).await?;
        let is_its_message = db::table("chat_messages")
            .filter(col("id").eq(up_to))
            .filter(col("conversation_id").eq(conversation.id))
            .exists()
            .await?;
        is_its_message.then_some(()).or_abort(404)?;
        if row.last_read_message_id.is_some_and(|read| read >= up_to) {
            return Ok(row.into_membership());
        }

        let (unread_count, unread_replies, unread_mentions) =
            count_unread(conversation.id, member, Some(up_to)).await?;
        db::table("chat_members")
            .filter(col("id").eq(row.id))
            .update(values! {
                last_read_message_id: up_to,
                unread_count: unread_count,
                unread_replies: unread_replies,
                unread_mentions: unread_mentions,
            })
            .await?;

        let read = ReadUpTo {
            member,
            conversation_id: conversation.id,
            up_to,
            unread_count,
            unread_replies,
            unread_mentions,
        };
        let membership = row.having_read(&read).into_membership();
        read.dispatch().await?;
        Ok(membership)
    })
    .await
}

/// `member`'s unread messages, replies and mentions in the conversation after the message `read_up_to`, or of all its
/// messages when they read none: the messages of others that weren't deleted.
pub(crate) async fn count_unread(
    conversation: ConversationId,
    member: Member,
    read_up_to: Option<MessageId>,
) -> laravel::Result<(u32, u32, u32)> {
    let mut unread = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("deleted_at").is_null())
        .filter(col("author_kind").is_null() | !member.is_in_columns("author"))
        .filter(col("caller_kind").is_null() | !member.is_in_columns("caller"));
    let mut mentions = db::table("chat_mentions")
        .join(
            "chat_messages",
            col("chat_messages.id").eq(col("chat_mentions.message_id")),
        )
        .filter(col("chat_messages.conversation_id").eq(conversation))
        .filter(member.is_in_columns("chat_mentions.member"));
    if let Some(read) = read_up_to {
        unread = unread.filter(col("id").gt(read));
        mentions = mentions.filter(col("chat_messages.id").gt(read));
    }
    let unread_count = counted(unread.clone().filter(col("thread_root_id").is_null())).await?;
    let unread_replies = counted(unread.filter(col("thread_root_id").is_not_null())).await?;
    let unread_mentions = counted(mentions).await?;
    Ok((unread_count, unread_replies, unread_mentions))
}

async fn counted(query: db::Builder) -> laravel::Result<u32> {
    Ok(u32::try_from(query.count().await?).unwrap_or(u32::MAX))
}

/// What a member hasn't read across their conversations, as a bell shows it: see [`unread_of`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatUnread"))]
pub struct Unread {
    /// The conversations with something unread for the bell.
    pub conversations: u32,
    /// The unread messages and replies for the bell.
    pub messages: u32,
    /// The unread messages and replies that mention the member.
    pub mentions: u32,
}

/// What `member` hasn't read in the conversations they are a member of, as the bell counts it, in one query.
///
/// Each conversation's [`Notify`] says what counts: every message, only mentions, or nothing. A muted conversation
/// counts nothing, nor does an archived one.
///
/// # Errors
///
/// The database's error.
pub async fn unread_of(member: Member) -> laravel::Result<Unread> {
    let now = now()?;
    let rows: Vec<(Notify, Option<Timestamp>, u32, u32, u32)> = db::table("chat_members")
        .filter(member.is_in_columns("member"))
        .filter(col("left_at").is_null())
        .filter(col("archived_at").is_null())
        .filter(col("unread_count").gt(0) | col("unread_replies").gt(0) | col("unread_mentions").gt(0))
        .select([
            "notify",
            "muted_until",
            "unread_count",
            "unread_replies",
            "unread_mentions",
        ])
        .get()
        .await?;
    let mut unread = Unread::default();
    for (notify, muted_until, count, replies, mentions) in rows {
        if muted_until.is_some_and(|until| until > now) {
            continue;
        }
        let messages = match notify {
            Notify::Everything => count + replies,
            Notify::Mentions => mentions,
            Notify::Nothing => 0,
        };
        let mentions = if notify == Notify::Nothing { 0 } else { mentions };
        if messages + mentions > 0 {
            unread.conversations += 1;
            unread.messages += messages;
            unread.mentions += mentions;
        }
    }
    Ok(unread)
}
