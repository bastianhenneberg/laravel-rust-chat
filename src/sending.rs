//! Sending, changing and deleting messages, with the unread counts of every member kept in step.

use laravel::db::{self, Condition, Values, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::attachment::is_recording;
use crate::conversations::touch;
use crate::erasing::remove_files_after_commit;
use crate::events::{MessageAppended, MessageDeleted, MessageEdited, MessageSent};
use crate::http::parsed;
use crate::locking::{ATTEMPTS, conversation_of, hearing, locked, membership, now, recipients, still_open};
use crate::member::any_of;
use crate::messages::{
    APPEND_NEW_MENTION, APPEND_TOO_LATE, MENTIONED_NOT_A_MEMBER, NOTHING_TO_SEND, ONLY_THE_AUTHOR, THREAD_ROOT_INVALID,
    VOICE_HAS_NO_TEXT, VOICE_NEEDS_ONE_RECORDING,
};
use crate::refused::{invalid, refused};
use crate::rows::{MemberRow, MessageRow, attachments_of, loaded};
use crate::{
    Attachment, Body, ClientRef, ConversationId, Member, Message, MessageId, MessageKind, NewAttachment, NewMessage,
};
use crate::{application, transcription};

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
/// in its thread. `<@all>` mentions every other member: the application lets only who may mention everyone send it.
/// A message with a client's key that `author` sent before is that message, sent once, even in a conversation archived
/// since. A voice message is transcribed once it is sent, when the application gave the chat a
/// [`Transcriber`](crate::Transcriber). The files of a message must be stored already; they belong to it once it is
/// sent. A message with text to the conversation, not to a thread, takes the place of the author's draft there, which
/// is cleared.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `author` isn't a member of it.
/// - A validation error (`422`) under `body` for a mention of someone who isn't a member, under `thread_root` for a
///   reply to a message that isn't in the conversation, is a reply itself or was deleted, or under `files` for a
///   message without text or files, or a voice message that isn't one sound file.
/// - The database's error.
pub async fn send(conversation: ConversationId, author: Member, message: NewMessage) -> laravel::Result<Sent> {
    check_content(&message)?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let (author_row, others) = members_of(conversation.id, author).await?;
        // A message sent before is found even in a conversation archived since: an author who sends again only
        // because the answer was lost learns that it arrived.
        if let Some(message) = sent_before(conversation.id, author, message.client_ref.as_ref()).await? {
            return Ok(Sent { message, is_new: false });
        }
        still_open(&conversation)?;
        let mentioned = mentioned_among(&others, message.body.as_ref(), author)?;
        if let Some(root) = message.thread_root {
            check_thread_root(conversation.id, root).await?;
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
                        body: message.body.as_ref(),
                        search_text: search_text(message.body.as_ref(), message.attachments.iter().map(|file| file.name.as_str())),
                        thread_root_id: message.thread_root,
                        client_ref: message.client_ref.as_ref(),
                        created_at: now,
                    },
                    "id",
                )
                .await?,
        );
        insert_mentions(id, &mentioned.iter().map(|row| row.member()).collect::<Vec<_>>()).await?;
        let attachments = insert_attachments(id, &message.attachments, now).await?;
        db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(col("left_at").is_null())
            .filter(col("id").ne(author_row.id))
            .update(unread_change(message.thread_root, 1))
            .await?;
        if message.thread_root.is_none() && message.body.is_some() && author_row.has_draft() {
            db::table("chat_members")
                .filter(col("id").eq(author_row.id))
                .update(values! { draft: None::<String> })
                .await?;
        }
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
            body: message.body,
            thread_root_id: message.thread_root,
            thread_reply_count: 0,
            thread_last_reply_at: None,
            edited_at: None,
            deleted_at: None,
            client_ref: message.client_ref,
            created_at: now,
            reactions: Vec::new(),
            attachments,
            forgotten: Vec::new(),
        };
        let hearing = hearing(std::iter::once(author).chain(others.iter().map(MemberRow::member)).collect()).await?;
        MessageSent {
            conversation_id: conversation.id,
            document: sent.body.as_ref().map(Body::document),
            message: sent.clone(),
            recipients: hearing.clone(),
        }
        .dispatch()
        .await?;
        // Both wait for the commit and then go in this order: a transcript heard before its message would be lost
        // on a page, as it would be with a queue that runs the job at once.
        if sent.kind == MessageKind::Voice {
            transcription::queue(&sent).await?;
        }
        application::announce(&sent, &others, &hearing, &mentioned, now).await?;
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
/// - A validation error (`422`) under `body` for a new mention of someone who isn't a member, or for a voice message,
///   which has no text; a mention the message had stays, even of a member who has left since.
/// - The database's error.
pub async fn edit(id: MessageId, editor: Member, body: Body) -> laravel::Result<Message> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, editor).await?;
        still_open(&conversation)?;
        let before = own_message(id, editor).await?;
        if before.kind == MessageKind::Voice {
            return Err(invalid("body", VOICE_HAS_NO_TEXT));
        }
        if before.body.as_ref() == Some(&body) {
            return Ok(loaded(vec![before], editor).await?.remove(0));
        }
        let mut mentioned_now = mentions_of_others(&body, editor);
        if body.mentions_everyone() {
            for row in others_in(conversation.id, editor).await? {
                if !mentioned_now.contains(&row.member()) {
                    mentioned_now.push(row.member());
                }
            }
        }
        let mentioned_before = mentions_of(id).await?;
        // A mention in the text before without its row is of a member who was forgotten: it stays, but as nobody.
        let forgotten: Vec<Member> = before
            .body
            .as_ref()
            .map_or_else(Vec::new, |body| mentions_of_others(body, editor))
            .into_iter()
            .filter(|member| !mentioned_before.contains(member))
            .collect();
        mentioned_now.retain(|member| !forgotten.contains(member));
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

        let files = attachments_of(&[id]).await?;
        let words = search_text(
            Some(&body),
            files
                .iter()
                .flat_map(|file| std::iter::once(file.name.as_str()).chain(file.transcript.as_deref())),
        );
        db::table("chat_messages")
            .filter(col("id").eq(id))
            .update(values! { body: &body, search_text: words, edited_at: now()? })
            .await?;
        db::table("chat_mentions")
            .filter(col("message_id").eq(id))
            .delete()
            .await?;
        insert_mentions(id, &mentioned_now).await?;
        change_unread_mentions(conversation.id, id, &added, 1).await?;
        change_unread_mentions(conversation.id, id, &dropped, -1).await?;

        let message = loaded(vec![own_message(id, editor).await?], editor).await?.remove(0);
        MessageEdited {
            conversation_id: conversation.id,
            document: message.body.as_ref().map(Body::document),
            message: message.clone(),
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await?;
        Ok(message)
    })
    .await
}

/// How long after sending a message its author may still [`append`] to it: an answer written as it comes, not a
/// later change, which [`edit`] makes and marks.
pub const APPEND_WINDOW_SECONDS: i64 = 120;

/// Adds `text` to the end of the message `id`, as its author `author`, while they are still writing it: an agent's
/// answer, sent as it comes. Each member's page gets the whole text again as [`MessageAppended`].
///
/// `text` is joined to the text as stored, which ends without whitespace: a part starts with the space or line breaks
/// that separate it from the text before. The message isn't marked as edited, and nobody has a further unread message
/// or mention: a part may not mention anyone the message didn't mention when it was sent.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `author` isn't a member of its conversation.
/// - [`Refused`](crate::Refused) (`403`) when `author` didn't write it.
/// - A validation error (`422`) under `message` when it was sent more than [`APPEND_WINDOW_SECONDS`] ago, and under
///   `text` for a voice message, which has no text, for a new mention, or when the whole text isn't a message's
///   [`Body`], such as one longer than [`MAX_BODY_CHARS`](crate::MAX_BODY_CHARS).
/// - The database's error.
pub async fn append(id: MessageId, author: Member, text: &str) -> laravel::Result<Message> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, author).await?;
        still_open(&conversation)?;
        let before = own_message(id, author).await?;
        if before.kind == MessageKind::Voice {
            return Err(invalid("text", VOICE_HAS_NO_TEXT));
        }
        if before.created_at.diff_in_seconds(&now()?) > APPEND_WINDOW_SECONDS {
            return Err(invalid("message", APPEND_TOO_LATE));
        }
        let so_far = before.body.as_ref().map_or("", Body::as_str);
        let body = parsed("text", Body::parse(&format!("{so_far}{text}")))?;
        if before.body.as_ref() == Some(&body) {
            return Ok(loaded(vec![before], author).await?.remove(0));
        }
        let mentioned_before = before.body.as_ref().map_or_default(Body::mentions);
        let everyone_before = before.body.as_ref().is_some_and(Body::mentions_everyone);
        let is_new_mention = body.mentions().iter().any(|member| !mentioned_before.contains(member))
            || (body.mentions_everyone() && !everyone_before);
        if is_new_mention {
            return Err(invalid("text", APPEND_NEW_MENTION));
        }

        let mut message = loaded(vec![before], author).await?.remove(0);
        let words = search_text(
            Some(&body),
            message
                .attachments
                .iter()
                .flat_map(|file| std::iter::once(file.name.as_str()).chain(file.transcript.as_deref())),
        );
        db::table("chat_messages")
            .filter(col("id").eq(id))
            .update(values! { body: &body, search_text: words })
            .await?;
        MessageAppended {
            conversation_id: conversation.id,
            message_id: id,
            document: body.document(),
            body: body.clone(),
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await?;
        message.body = Some(body);
        Ok(message)
    })
    .await
}

/// Deletes the message `id`, as its author `by`, and leaves a tombstone.
///
/// The tombstone has no text, reactions, pins, bookmarks or files, and keeps the message's place in its thread. Its
/// files are deleted from their disk once the deletion is committed. Whoever hadn't read the message has one unread
/// message fewer.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `by` isn't a member of its conversation.
/// - [`Refused`](crate::Refused) (`403`) when `by` didn't write it.
/// - The database's error.
pub async fn delete(id: MessageId, by: Member) -> laravel::Result<()> {
    tombstone(id, by, Deleter::Author).await
}

/// Deletes another member's message `id`, as `moderator`, as [`delete`] does.
///
/// The application lets only who may moderate do it. A moderator is a member of the conversation: nobody deletes in a
/// conversation they can't read.
///
/// # Errors
///
/// - `404` when the message isn't there or was deleted, or `moderator` isn't a member of its conversation.
/// - The database's error.
pub async fn delete_as_moderator(id: MessageId, moderator: Member) -> laravel::Result<()> {
    tombstone(id, moderator, Deleter::Moderator).await
}

/// Who deletes a message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deleter {
    Author,
    Moderator,
}

async fn tombstone(id: MessageId, by: Member, deleter: Deleter) -> laravel::Result<()> {
    let conversation = conversation_of(id).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, by).await?;
        let message = match deleter {
            Deleter::Author => own_message(id, by).await?,
            Deleter::Moderator => any_message(id).await?,
        };
        let mentioned = mentions_of(id).await?;
        let files = attachments_of(&[id]).await?;

        db::table("chat_messages")
            .filter(col("id").eq(id))
            .update(values! { body: None::<String>, search_text: None::<String>, deleted_at: now()? })
            .await?;
        for table in [
            "chat_mentions",
            "chat_reactions",
            "chat_pins",
            "chat_bookmarks",
            "chat_attachments",
        ] {
            db::table(table).filter(col("message_id").eq(id)).delete().await?;
        }
        change_unread_mentions(conversation.id, id, &mentioned, -1).await?;
        let mut readers = db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(col("left_at").is_null())
            .filter(not_read(id));
        if let Some(author) = message.author() {
            readers = readers.filter(!author.is_in_columns("member"));
        }
        readers.update(unread_change(message.thread_root_id, -1)).await?;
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
        remove_files_after_commit(files).await?;
        MessageDeleted {
            conversation_id: conversation.id,
            message_id: id,
            deleted_by: by,
            by_moderator: deleter == Deleter::Moderator,
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await
    })
    .await
}

/// The message `id`, locked, when it is there; `404` for a deleted one.
async fn any_message(id: MessageId) -> laravel::Result<MessageRow> {
    db::table("chat_messages")
        .filter(col("id").eq(id))
        .filter(col("deleted_at").is_null())
        .lock_for_update()
        .first()
        .await?
        .or_abort(404)
}

/// The message `id`, locked, when it is there and `author` wrote it; `404` for a deleted one, [`Refused`] for one of
/// someone else.
async fn own_message(id: MessageId, author: Member) -> laravel::Result<MessageRow> {
    let message = any_message(id).await?;
    if message.author() != Some(author) {
        return Err(refused(ONLY_THE_AUTHOR));
    }
    Ok(message)
}

/// The message `author` sent before in the conversation under `client_ref`, if any.
async fn sent_before(
    conversation: ConversationId,
    author: Member,
    client_ref: Option<&ClientRef>,
) -> laravel::Result<Option<Message>> {
    let Some(client_ref) = client_ref else {
        return Ok(None);
    };
    let row: Option<MessageRow> = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(author.is_in_columns("author"))
        .filter(col("client_ref").eq(client_ref))
        .first()
        .await?;
    match row {
        Some(row) => Ok(loaded(vec![row], author).await?.pop()),
        None => Ok(None),
    }
}

/// A validation error under `thread_root` unless `root` is a message of the conversation that isn't a reply itself
/// and wasn't deleted.
async fn check_thread_root(conversation: ConversationId, root: MessageId) -> laravel::Result<()> {
    let is_root = db::table("chat_messages")
        .filter(col("id").eq(root))
        .filter(col("conversation_id").eq(conversation))
        .filter(col("thread_root_id").is_null())
        .filter(col("deleted_at").is_null())
        .exists()
        .await?;
    if is_root {
        Ok(())
    } else {
        Err(invalid("thread_root", THREAD_ROOT_INVALID))
    }
}

/// The row of `author` among the conversation's active members, and the rows of the others; `404` when `author`
/// isn't one of them.
async fn members_of(conversation: ConversationId, author: Member) -> laravel::Result<(MemberRow, Vec<MemberRow>)> {
    let (mine, others): (Vec<MemberRow>, Vec<MemberRow>) = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .get::<MemberRow>()
        .await?
        .into_iter()
        .partition(|row| row.member() == author);
    let author_row = mine.into_iter().next().or_abort(404)?;
    Ok((author_row, others))
}

/// The rows among `others` of the members `body` mentions besides `author`: all of them for `<@all>`. A validation
/// error under `body` when one isn't among them.
fn mentioned_among<'a>(
    others: &'a [MemberRow],
    body: Option<&Body>,
    author: Member,
) -> laravel::Result<Vec<&'a MemberRow>> {
    let Some(body) = body else {
        return Ok(Vec::new());
    };
    let named = mentions_of_others(body, author);
    if named
        .iter()
        .any(|member| !others.iter().any(|row| row.member() == *member))
    {
        return Err(invalid("body", MENTIONED_NOT_A_MEMBER));
    }
    Ok(others
        .iter()
        .filter(|row| body.mentions_everyone() || named.contains(&row.member()))
        .collect())
}

/// The rows of the conversation's active members besides `member`.
async fn others_in(conversation: ConversationId, member: Member) -> laravel::Result<Vec<MemberRow>> {
    let rows: Vec<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .get()
        .await?;
    Ok(rows.into_iter().filter(|row| row.member() != member).collect())
}

/// What a search reads of a message: the words of `body` and `files`, the names and transcripts of its attachments,
/// in lowercase; nothing when there are none.
pub(crate) fn search_text<'a>(body: Option<&Body>, files: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let words: Vec<String> = body
        .map(|body| body.document().words())
        .into_iter()
        .chain(files.into_iter().map(str::to_lowercase))
        .filter(|words| !words.is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// A validation error under `files` for a message without text or files, or a voice message that isn't one sound file.
fn check_content(message: &NewMessage) -> laravel::Result<()> {
    if message.body.is_none() && message.attachments.is_empty() {
        return Err(invalid("files", NOTHING_TO_SEND));
    }
    let is_one_recording = matches!(message.attachments.as_slice(), [file] if is_recording(&file.media_type));
    if message.kind == MessageKind::Voice && !is_one_recording {
        return Err(invalid("files", VOICE_NEEDS_ONE_RECORDING));
    }
    Ok(())
}

/// Adds `files` to the message `id`, and answers them as they were stored: two queries for any number.
async fn insert_attachments(
    id: MessageId,
    files: &[NewAttachment],
    now: Timestamp,
) -> laravel::Result<Vec<Attachment>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<Values> = files
        .iter()
        .map(|file| {
            values! {
                message_id: id,
                disk: file.disk.as_str(),
                path: file.path.as_str(),
                name: &file.name,
                media_type: file.media_type.as_str(),
                size: i64::try_from(file.size).unwrap_or(i64::MAX),
                duration_ms: file.duration_ms.and_then(|ms| i32::try_from(ms).ok()),
                created_at: now,
            }
        })
        .collect();
    db::table("chat_attachments").insert(rows).await?;
    attachments_of(&[id]).await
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
async fn change_mentions(rows: &[&MemberRow], by: i64) -> laravel::Result<()> {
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
