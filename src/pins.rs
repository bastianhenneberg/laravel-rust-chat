//! Pinning messages to their conversation, and bookmarking them for oneself.

use laravel::db::{self, col, values};

use crate::events::{Change, PinChanged};
use crate::locking::{ATTEMPTS, conversation_of, locked, membership, message_not_deleted, now, recipients, still_open};
use crate::messages::{TOO_MANY_BOOKMARKS, TOO_MANY_PINS};
use crate::refused::invalid;
use crate::{Member, MessageId};

/// The most messages a conversation keeps pinned.
pub const MAX_PINS: u64 = 100;

/// The most messages a member keeps bookmarked.
pub const MAX_BOOKMARKS: u64 = 1_000;

/// Pins the message `id` to its conversation, as `by`, for every member to find. Pinning it again changes nothing.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `by` isn't a member of its conversation.
/// - A validation error (`422`) under `message` beyond [`MAX_PINS`] pinned messages.
/// - The database's error.
pub async fn pin(id: MessageId, by: Member) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, by).await?;
        still_open(&conversation)?;
        message_not_deleted(id).await?;
        let pins = db::table("chat_pins").filter(col("conversation_id").eq(conversation.id));
        if pins.clone().filter(col("message_id").eq(id)).exists().await? {
            return Ok(());
        }
        if pins.count().await? >= MAX_PINS {
            return Err(invalid("message", TOO_MANY_PINS));
        }
        db::table("chat_pins")
            .insert(values! {
                conversation_id: conversation.id,
                message_id: id,
                pinned_by_kind: by.kind(),
                pinned_by_id: by.id(),
                created_at: now()?,
            })
            .await?;
        PinChanged {
            conversation_id: conversation.id,
            message_id: id,
            by,
            change: Change::Added,
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await
    })
    .await
}

/// Unpins the message `id`, as `by`; a message that isn't pinned stays as it is.
///
/// # Errors
///
/// - `404` when the message isn't there or `by` isn't a member of its conversation.
/// - The database's error.
pub async fn unpin(id: MessageId, by: Member) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, by).await?;
        still_open(&conversation)?;
        let removed = db::table("chat_pins").filter(col("message_id").eq(id)).delete().await?;
        if removed == 0 {
            return Ok(());
        }
        PinChanged {
            conversation_id: conversation.id,
            message_id: id,
            by,
            change: Change::Removed,
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await
    })
    .await
}

/// Bookmarks the message `id` for `member` alone. Bookmarking it again changes nothing.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `member` isn't a member of its conversation.
/// - A validation error (`422`) under `message` beyond [`MAX_BOOKMARKS`] bookmarks.
/// - The database's error.
pub async fn bookmark(id: MessageId, member: Member) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, member).await?;
        message_not_deleted(id).await?;
        let bookmarks = db::table("chat_bookmarks").filter(member.is_in_columns("member"));
        if bookmarks.clone().filter(col("message_id").eq(id)).exists().await? {
            return Ok(());
        }
        if bookmarks.count().await? >= MAX_BOOKMARKS {
            return Err(invalid("message", TOO_MANY_BOOKMARKS));
        }
        db::table("chat_bookmarks")
            .insert(values! {
                member_kind: member.kind(),
                member_id: member.id(),
                message_id: id,
                created_at: now()?,
            })
            .await?;
        Ok(())
    })
    .await
}

/// Takes the bookmark of the message `id` away from `member`; without one, nothing changes.
///
/// # Errors
///
/// - `404` when the message isn't there or `member` isn't a member of its conversation.
/// - The database's error.
pub async fn unbookmark(id: MessageId, member: Member) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, member).await?;
        db::table("chat_bookmarks")
            .filter(member.is_in_columns("member"))
            .filter(col("message_id").eq(id))
            .delete()
            .await?;
        Ok(())
    })
    .await
}
