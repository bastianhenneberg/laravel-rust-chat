//! Sending, changing and deleting messages, with the unread counts of every member kept in step.

use laravel::db::{self, Condition, Values, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::conversations::touch;
use crate::events::{MessageDeleted, MessageEdited, MessageSent};
use crate::locking::{ATTEMPTS, conversation_of, locked, membership, now};
use crate::member::any_of;
use crate::messages::{MENTIONED_NOT_A_MEMBER, ONLY_THE_AUTHOR, THREAD_ROOT_INVALID};
use crate::refused::{invalid, refused};
use crate::rows::{MemberRow, MessageRow, with_reactions};
use crate::{Body, ConversationId, Member, Message, MessageId, NewMessage};

/// A message as [`send`] left it: just sent, or found under its client's key.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Sent {
    /// The message.
    pub message: Message,
    /// Whether this call sent it; `false` when its client's key found it sent before.
    pub is_new: bool,
}

/// Sends `message` to the conversation as `author`.
///
/// Every other member has one more unread message, and each member it mentions one more unread mention; a reply counts
/// in its thread. A message with a client's key that `author` sent before is that message, sent once.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `author` isn't a member of it.
/// - A validation error (`422`) under `body` for a mention of someone who isn't a member, or under `thread_root` for a
///   reply to a message that isn't in the conversation, is a reply itself or was deleted.
/// - The database's error.
pub async fn send(conversation: ConversationId, author: Member, message: NewMessage) -> laravel::Result<Sent> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let author_row = membership(conversation.id, author).await?;
        if let Some(client_ref) = &message.client_ref {
            let sent_before: Option<MessageRow> = db::table("chat_messages")
                .filter(col("conversation_id").eq(conversation.id))
                .filter(author.is_in_columns("author"))
                .filter(col("client_ref").eq(client_ref))
                .first()
                .await?;
            if let Some(row) = sent_before {
                let message = with_reactions(vec![row]).await?.remove(0);
                return Ok(Sent { message, is_new: false });
            }
        }
        let mentioned = mentioned_members(conversation.id, &mentions_of_others(&message.body, author)).await?;
        if let Some(root) = message.thread_root {
            let is_root = db::table("chat_messages")
                .filter(col("id").eq(root))
                .filter(col("conversation_id").eq(conversation.id))
                .filter(col("thread_root_id").is_null())
                .filter(col("deleted_at").is_null())
                .exists()
                .await?;
            if !is_root {
                return Err(invalid("thread_root", THREAD_ROOT_INVALID));
            }
        }

        let now = now()?;
        let id = MessageId::new(
            db::table("chat_messages")
                .insert_get_id(
                    values! {
                        conversation_id: conversation.id,
                        author_kind: author.kind(),
                        author_id: author.id(),
                        kind: message.kind,
                        body: &message.body,
                        thread_root_id: message.thread_root,
                        client_ref: message.client_ref.as_ref(),
                        created_at: now,
                    },
                    "id",
                )
                .await?,
        );
        insert_mentions(id, &mentioned.iter().map(MemberRow::member).collect::<Vec<_>>()).await?;
        db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(col("left_at").is_null())
            .filter(col("id").ne(author_row.id))
            .update(unread_change(message.thread_root, 1))
            .await?;
        change_mentions(&mentioned, 1).await?;
        if let Some(root) = message.thread_root {
            db::table("chat_messages")
                .filter(col("id").eq(root))
                .update(values! { thread_reply_count: col("thread_reply_count") + 1, thread_last_reply_at: now })
                .await?;
        }
        db::table("chat_conversations")
            .filter(col("id").eq(conversation.id))
            .update(values! {
                last_message_id: id,
                last_activity_at: now,
                updated_at: now,
            })
            .await?;

        let sent = Message {
            id,
            conversation_id: conversation.id,
            author: Some(author),
            kind: message.kind,
            body: Some(message.body),
            thread_root_id: message.thread_root,
            thread_reply_count: 0,
            thread_last_reply_at: None,
            edited_at: None,
            deleted_at: None,
            client_ref: message.client_ref,
            created_at: now,
            reactions: Vec::new(),
        };
        MessageSent {
            conversation_id: conversation.id,
            message: sent.clone(),
        }
        .dispatch()
        .await?;
        Ok(Sent {
            message: sent,
            is_new: true,
        })
    })
    .await
}

/// Changes the text of the message `id` into `body`, as its author `editor`. A member it mentions now, who hasn't read
/// it, has one more unread mention, and one it no longer mentions one fewer.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `editor` isn't a member of its conversation.
/// - [`Refused`](crate::Refused) (`403`) when `editor` didn't write it.
/// - A validation error (`422`) under `body` for a new mention of someone who isn't a member; a mention the message
///   had stays, even of a member who has left since.
/// - The database's error.
pub async fn edit(id: MessageId, editor: Member, body: Body) -> laravel::Result<Message> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, editor).await?;
        let before = own_message(id, editor).await?;
        if before.body.as_ref() == Some(&body) {
            return Ok(with_reactions(vec![before]).await?.remove(0));
        }
        let mentioned_now = mentions_of_others(&body, editor);
        let mentioned_before = mentions_of(id).await?;
        let added: Vec<Member> = mentioned_now
            .iter()
            .copied()
            .filter(|member| !mentioned_before.contains(member))
            .collect();
        let dropped: Vec<Member> = mentioned_before
            .iter()
            .copied()
            .filter(|member| !mentioned_now.contains(member))
            .collect();
        // Only a new mention has to be of a member: one the message had stays when its member has left since.
        mentioned_members(conversation.id, &added).await?;

        db::table("chat_messages")
            .filter(col("id").eq(id))
            .update(values! { body: &body, edited_at: now()? })
            .await?;
        db::table("chat_mentions")
            .filter(col("message_id").eq(id))
            .delete()
            .await?;
        insert_mentions(id, &mentioned_now).await?;
        change_unread_mentions(conversation.id, id, &added, 1).await?;
        change_unread_mentions(conversation.id, id, &dropped, -1).await?;

        let message = with_reactions(vec![own_message(id, editor).await?]).await?.remove(0);
        MessageEdited {
            conversation_id: conversation.id,
            message: message.clone(),
        }
        .dispatch()
        .await?;
        Ok(message)
    })
    .await
}

/// Deletes the message `id`, as its author `by`, and leaves a tombstone.
///
/// The tombstone has no text, reactions, pins or bookmarks, and keeps the message's place in its thread. Whoever
/// hadn't read the message has one unread message fewer.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `by` isn't a member of its conversation.
/// - [`Refused`](crate::Refused) (`403`) when `by` didn't write it.
/// - The database's error.
pub async fn delete(id: MessageId, by: Member) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let author_row = membership(conversation.id, by).await?;
        let message = own_message(id, by).await?;
        let mentioned = mentions_of(id).await?;

        db::table("chat_messages")
            .filter(col("id").eq(id))
            .update(values! { body: None::<String>, deleted_at: now()? })
            .await?;
        for table in ["chat_mentions", "chat_reactions", "chat_pins", "chat_bookmarks"] {
            db::table(table).filter(col("message_id").eq(id)).delete().await?;
        }
        change_unread_mentions(conversation.id, id, &mentioned, -1).await?;
        db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(col("left_at").is_null())
            .filter(col("id").ne(author_row.id))
            .filter(not_read(id))
            .update(unread_change(message.thread_root_id, -1))
            .await?;
        if let Some(root) = message.thread_root_id {
            let last_reply: Option<Timestamp> = db::table("chat_messages")
                .filter(col("thread_root_id").eq(root))
                .filter(col("deleted_at").is_null())
                .max("created_at")
                .await?;
            db::table("chat_messages")
                .filter(col("id").eq(root))
                .update(values! {
                    thread_reply_count: col("thread_reply_count") - 1,
                    thread_last_reply_at: last_reply,
                })
                .await?;
        }
        touch(conversation.id).await?;
        MessageDeleted {
            conversation_id: conversation.id,
            message_id: id,
            deleted_by: by,
        }
        .dispatch()
        .await
    })
    .await
}

/// The message `id`, locked, when it is there and `author` wrote it; `404` for a deleted one, [`Refused`] for one of
/// someone else.
async fn own_message(id: MessageId, author: Member) -> laravel::Result<MessageRow> {
    let message: MessageRow = db::table("chat_messages")
        .filter(col("id").eq(id))
        .filter(col("deleted_at").is_null())
        .lock_for_update()
        .first()
        .await?
        .or_abort(404)?;
    if message.author() != Some(author) {
        return Err(refused(ONLY_THE_AUTHOR));
    }
    Ok(message)
}

/// The members `body` mentions besides `author`.
fn mentions_of_others(body: &Body, author: Member) -> Vec<Member> {
    body.mentions().into_iter().filter(|member| *member != author).collect()
}

/// The rows of `mentioned`, each an active member of the conversation; a validation error under `body` when one
/// isn't.
async fn mentioned_members(conversation: ConversationId, mentioned: &[Member]) -> laravel::Result<Vec<MemberRow>> {
    if mentioned.is_empty() {
        return Ok(Vec::new());
    }
    let members: Vec<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .filter(any_of(mentioned, "member"))
        .get()
        .await?;
    if members.len() != mentioned.len() {
        return Err(invalid("body", MENTIONED_NOT_A_MEMBER));
    }
    Ok(members)
}

/// The members the message `id` mentions.
async fn mentions_of(id: MessageId) -> laravel::Result<Vec<Member>> {
    let rows: Vec<(crate::member::MemberKind, i64)> = db::table("chat_mentions")
        .filter(col("message_id").eq(id))
        .select(["member_kind", "member_id"])
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, id)| Member::from_columns(kind, id))
        .collect())
}

async fn insert_mentions(id: MessageId, members: &[Member]) -> laravel::Result<()> {
    if members.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = members
        .iter()
        .map(|member| values! { message_id: id, member_kind: member.kind(), member_id: member.id() })
        .collect();
    db::table("chat_mentions").insert(rows).await?;
    Ok(())
}

/// Changes the unread mentions of the members of `rows` by `by`: a new message, which none of them read.
async fn change_mentions(rows: &[MemberRow], by: i64) -> laravel::Result<()> {
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    db::table("chat_members")
        .filter(col("id").is_in(&ids))
        .update(values! { unread_mentions: col("unread_mentions") + by })
        .await?;
    Ok(())
}

/// Changes by `by` the unread mentions of those of `members` who haven't read the message `id`.
async fn change_unread_mentions(
    conversation: ConversationId,
    id: MessageId,
    members: &[Member],
    by: i64,
) -> laravel::Result<()> {
    if members.is_empty() {
        return Ok(());
    }
    db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .filter(any_of(members, "member"))
        .filter(not_read(id))
        .update(values! { unread_mentions: col("unread_mentions") + by })
        .await?;
    Ok(())
}

/// The change by `by` of the unread messages of a member, or of their unread replies for a reply in the thread of
/// `thread_root`.
fn unread_change(thread_root: Option<MessageId>, by: i64) -> Values {
    let counter = if thread_root.is_some() {
        "unread_replies"
    } else {
        "unread_count"
    };
    Values::new().set(counter, col(counter) + by)
}

/// The condition that a member hasn't read the message `id`.
fn not_read(id: MessageId) -> Condition {
    col("last_read_message_id").is_null() | col("last_read_message_id").lt(id)
}
