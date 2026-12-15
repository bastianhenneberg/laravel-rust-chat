//! Reacting to messages with emoji.

use laravel::db::{self, col, values};

use crate::events::{Change, ReactionChanged};
use crate::locking::{ATTEMPTS, conversation_of, locked, membership, message_not_deleted, now, recipients, still_open};
use crate::messages::TOO_MANY_REACTIONS;
use crate::refused::invalid;
use crate::{ConversationId, Emoji, Member, MessageId};

/// The most emoji one member reacts with to one message.
pub const MAX_REACTIONS: u64 = 20;

/// Reacts to the message `id` with `emoji`, as `member`. Reacting with the same emoji again changes nothing.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `member` isn't a member of its conversation.
/// - A validation error (`422`) under `emoji` beyond [`MAX_REACTIONS`] emoji of `member` on the message.
/// - The database's error.
pub async fn react(id: MessageId, member: Member, emoji: Emoji) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, member).await?;
        still_open(&conversation)?;
        message_not_deleted(id).await?;
        let reactions = db::table("chat_reactions")
            .filter(col("message_id").eq(id))
            .filter(member.is_in_columns("member"));
        if reactions.clone().filter(col("emoji").eq(&emoji)).exists().await? {
            return Ok(());
        }
        if reactions.count().await? >= MAX_REACTIONS {
            return Err(invalid("emoji", TOO_MANY_REACTIONS));
        }
        db::table("chat_reactions")
            .insert(values! {
                message_id: id,
                member_kind: member.kind(),
                member_id: member.id(),
                emoji: &emoji,
                created_at: now()?,
            })
            .await?;
        changed(conversation.id, id, member, emoji, Change::Added).await
    })
    .await
}

/// Takes back `member`'s reaction to the message `id` with `emoji`; without one, nothing changes.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `member` isn't a member of its conversation.
/// - The database's error.
pub async fn unreact(id: MessageId, member: Member, emoji: Emoji) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, member).await?;
        still_open(&conversation)?;
        message_not_deleted(id).await?;
        let removed = db::table("chat_reactions")
            .filter(col("message_id").eq(id))
            .filter(member.is_in_columns("member"))
            .filter(col("emoji").eq(&emoji))
            .delete()
            .await?;
        if removed == 0 {
            return Ok(());
        }
        changed(conversation.id, id, member, emoji, Change::Removed).await
    })
    .await
}

async fn changed(
    conversation_id: ConversationId,
    message_id: MessageId,
    member: Member,
    emoji: Emoji,
    change: Change,
) -> laravel::Result<()> {
    ReactionChanged {
        conversation_id,
        message_id,
        member,
        emoji,
        change,
        recipients: recipients(conversation_id).await?,
    }
    .dispatch()
    .await
}
