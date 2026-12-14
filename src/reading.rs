//! Marking a conversation read.

use laravel::db::{self, col, values};
use laravel::prelude::*;

use crate::events::ReadUpTo;
use crate::locking::{ATTEMPTS, locked, membership};
use crate::{ConversationId, Member, Membership, MessageId};

/// Marks the conversation read by `member` up to its message `up_to`, and counts again what they haven't read.
///
/// Unread are the messages of others after `up_to` that weren't deleted, and of those the ones that mention them.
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

        let unread = db::table("chat_messages")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(col("id").gt(up_to))
            .filter(col("deleted_at").is_null())
            .filter(col("author_kind").is_null() | !member.is_in_columns("author"));
        let unread_count = u32::try_from(unread.count().await?).unwrap_or(u32::MAX);
        let unread_mentions = db::table("chat_mentions")
            .join(
                "chat_messages",
                col("chat_messages.id").eq(col("chat_mentions.message_id")),
            )
            .filter(col("chat_messages.conversation_id").eq(conversation.id))
            .filter(col("chat_messages.id").gt(up_to))
            .filter(member.is_in_columns("chat_mentions.member"))
            .count()
            .await?;
        let unread_mentions = u32::try_from(unread_mentions).unwrap_or(u32::MAX);
        db::table("chat_members")
            .filter(col("id").eq(row.id))
            .update(values! {
                last_read_message_id: up_to,
                unread_count: unread_count,
                unread_mentions: unread_mentions,
            })
            .await?;

        ReadUpTo {
            member,
            conversation_id: conversation.id,
            up_to,
            unread_count,
            unread_mentions,
        }
        .dispatch()
        .await?;
        Ok(membership(conversation.id, member).await?.into_membership())
    })
    .await
}
