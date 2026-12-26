//! Deleting for good: threads whose retention ran out, conversations deleted for everyone or left without members, with
//! everything that hangs on their messages, and their files once the deletion is committed.

use laravel::db::{self, Values, col, values};
use laravel::storage;
use laravel::time::Timestamp;

use crate::events::ConversationAbandoned;
use crate::locking::now;
use crate::reading::count_unread;
use crate::rows::{ConversationRow, MemberRow, attachments_of};
use crate::{Attachment, ConversationId, MessageId};

/// Deletes the threads of `roots`, roots and replies, in the conversation, which the caller locked: their mentions,
/// reactions, pins, bookmarks and files go with them. The members who hadn't read all of them have their unread
/// counted again, and the conversation's newest message is the newest one left. The files are deleted from their disks
/// once the transaction commits.
///
/// Returns how many messages and files were deleted.
pub(crate) async fn erase_threads(conversation: ConversationId, roots: &[MessageId]) -> laravel::Result<(u64, u64)> {
    if roots.is_empty() {
        return Ok((0, 0));
    }
    let in_threads = col("id").is_in(roots) | col("thread_root_id").is_in(roots);
    let messages: Vec<MessageId> = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(in_threads)
        .pluck("id")
        .await?;
    let files = attachments_of(&messages).await?;
    let newest_erased = messages.iter().max().copied();

    // Replies first: a database that checks foreign keys row by row would otherwise refuse a root its replies still
    // point at, before the cascade reaches them.
    db::table("chat_messages")
        .filter(col("thread_root_id").is_in(roots))
        .delete()
        .await?;
    db::table("chat_messages")
        .filter(col("id").is_in(roots))
        .delete()
        .await?;

    if let Some(newest_erased) = newest_erased {
        count_unread_again(conversation, newest_erased).await?;
    }
    let newest: Option<MessageId> = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .max("id")
        .await?;
    db::table("chat_conversations")
        .filter(col("id").eq(conversation))
        .update(values! { last_message_id: newest })
        .await?;
    let erased = (messages.len() as u64, files.len() as u64);
    remove_files_after_commit(files).await?;
    Ok(erased)
}

/// Deletes the conversation, which the caller locked, with its members, its messages and everything that hangs on them.
/// Its files are deleted from their disks once the transaction commits.
///
/// Returns how many messages and files were deleted.
pub(crate) async fn erase_conversation(conversation: ConversationId) -> laravel::Result<(u64, u64)> {
    let messages: Vec<MessageId> = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .pluck("id")
        .await?;
    let files = attachments_of(&messages).await?;
    db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("thread_root_id").is_not_null())
        .delete()
        .await?;
    db::table("chat_conversations")
        .filter(col("id").eq(conversation))
        .delete()
        .await?;
    let erased = (messages.len() as u64, files.len() as u64);
    remove_files_after_commit(files).await?;
    Ok(erased)
}

/// Deletes the conversation, which the caller locked, when no member is left in it and none can come back, and tells
/// the application by [`ConversationAbandoned`]: nobody could read it any more. The channel of a context stays, as the
/// application may bring members back into it. Returns whether it was deleted.
pub(crate) async fn erase_if_abandoned(conversation: &ConversationRow) -> laravel::Result<bool> {
    if !is_abandoned(conversation).await? {
        return Ok(false);
    }
    let (messages, files) = erase_conversation(conversation.id).await?;
    ConversationAbandoned {
        conversation_id: conversation.id,
        kind: conversation.kind,
        messages,
        files,
    }
    .dispatch()
    .await?;
    Ok(true)
}

/// Whether the conversation, which the caller locked, has no member left and belongs to no context.
async fn is_abandoned(conversation: &ConversationRow) -> laravel::Result<bool> {
    if conversation.belongs_to_context() {
        return Ok(false);
    }
    let anyone_left = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation.id))
        .filter(col("left_at").is_null())
        .exists()
        .await?;
    Ok(!anyone_left)
}

/// What a message that isn't deleted yet becomes when it is: a tombstone without its text or call.
pub(crate) fn tombstone_values() -> laravel::Result<Values> {
    Ok(values! {
        body: None::<String>,
        search_text: None::<String>,
        call_id: None::<i64>,
        caller_kind: None::<String>,
        caller_id: None::<i64>,
        call_outcome: None::<String>,
        called_at: None::<Timestamp>,
        deleted_at: now()?,
    })
}

/// Counts again what the members who hadn't read up to `newest_erased` haven't read: some of it is gone.
pub(crate) async fn count_unread_again(conversation: ConversationId, newest_erased: MessageId) -> laravel::Result<()> {
    let behind: Vec<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .filter(col("last_read_message_id").is_null() | col("last_read_message_id").lt(newest_erased))
        .get()
        .await?;
    for row in behind {
        let (unread_count, unread_replies, unread_mentions) =
            count_unread(conversation, row.member(), row.last_read_message_id).await?;
        db::table("chat_members")
            .filter(col("id").eq(row.id))
            .update(values! {
                unread_count: unread_count,
                unread_replies: unread_replies,
                unread_mentions: unread_mentions,
            })
            .await?;
    }
    Ok(())
}

/// Deletes the files of `attachments` from their disks once the transaction commits; a rollback keeps them.
pub(crate) async fn remove_files_after_commit(attachments: Vec<Attachment>) -> laravel::Result<()> {
    if attachments.is_empty() {
        return Ok(());
    }
    db::after_commit(async move || {
        remove_files(&attachments).await;
        Ok(())
    })
    .await
}

/// Deletes the files of `attachments` from their disks. A file that can't be deleted is reported, not answered: its
/// message is gone, and the file is no longer handed out.
async fn remove_files(attachments: &[Attachment]) {
    for attachment in attachments {
        let deleted = match storage::disk(&attachment.disk) {
            Ok(disk) => disk.delete(&attachment.path).await,
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            laravel::report(error);
        }
    }
}
