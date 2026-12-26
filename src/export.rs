//! A member's own data, for their right of access and to data portability (GDPR Art. 15 and 20): a JSON document and
//! their files, in one ZIP archive.
//!
//! The export holds what is the member's: their messages and files, their calls, where they were mentioned, their
//! reactions, bookmarks, places in conversations, drafts and status. Of others it holds only what a mention of the
//! member says, the mentioning message's text without its author, and that someone called, not who. Others' replies, reactions and the members of a conversation
//! stay out, as the rights of others ask (Art. 15(4)).

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::console::{Console, command};
use laravel::db::{self, FromRow, col};
use laravel::storage;
use laravel::stream::{Stream, StreamExt, try_stream};
use laravel::time::Timestamp;
use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::events::ChatExported;
use crate::rows::{AttachmentRow, MessageRow};
use crate::{
    Attachment, Body, CallOutcome, ConversationId, ConversationKind, Draft, Emoji, Member, MessageId, MessageKind,
    Notify, Role, Status, Title,
};

/// Everything the chat holds of one member, as [`export`] gathers it.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct Export {
    /// Whose data it is.
    pub member: Member,
    /// When it was gathered.
    pub exported_at: Timestamp,
    /// Their places in conversations, those they left included.
    pub conversations: Vec<ExportedConversation>,
    /// The messages they wrote and didn't delete, with their files.
    pub messages: Vec<ExportedMessage>,
    /// The calls they made and got.
    pub calls: Vec<ExportedCall>,
    /// Where they were mentioned.
    pub mentions: Vec<ExportedMention>,
    /// Their reactions.
    pub reactions: Vec<ExportedReaction>,
    /// The messages they bookmarked.
    pub bookmarks: Vec<ExportedBookmark>,
    /// Their status, when they set one.
    pub status: Option<Status>,
}

/// A member's place in a conversation, in an [`Export`].
#[derive(Clone, Debug, Serialize, FromRow)]
#[non_exhaustive]
pub struct ExportedConversation {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// What kind of conversation it is.
    pub kind: ConversationKind,
    /// A group's or a channel's title.
    pub title: Option<Title>,
    /// The kind of record of the application a channel belongs to, such as `project`.
    pub context_kind: Option<String>,
    /// The key of that record.
    pub context_id: Option<i64>,
    /// Whether they could change its members.
    pub role: Role,
    /// What they were notified of.
    pub notify: Notify,
    /// What they started to write there.
    pub draft: Option<Draft>,
    /// When they put it in their archive.
    pub archived_at: Option<Timestamp>,
    /// When they joined.
    pub joined_at: Timestamp,
    /// When they left.
    pub left_at: Option<Timestamp>,
}

/// A message a member wrote, in an [`Export`].
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct ExportedMessage {
    /// The message.
    pub id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// What kind of message it is.
    pub kind: MessageKind,
    /// Its text.
    pub body: Option<Body>,
    /// The message whose thread it replies in; only its key, the message is someone else's.
    pub thread_root_id: Option<MessageId>,
    /// When its text last changed.
    pub edited_at: Option<Timestamp>,
    /// When it was sent.
    pub created_at: Timestamp,
    /// The files sent with it.
    pub files: Vec<ExportedFile>,
}

/// A file a member sent, in an [`Export`]: described in the JSON document, and in the archive at [`path`](Self::path).
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct ExportedFile {
    /// The file as it was sent.
    #[serde(flatten)]
    pub attachment: Attachment,
    /// Where it is in the archive: `files/{id}-{name}`.
    pub path: String,
}

/// A call of a member or to them, in an [`Export`]: without who the other one was.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct ExportedCall {
    /// The message that tells of it.
    pub message_id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// Whether they called or were called.
    pub direction: CallDirection,
    /// How it went.
    pub outcome: CallOutcome,
    /// When it rang.
    pub at: Timestamp,
    /// When it was written into the conversation.
    pub created_at: Timestamp,
}

/// Whether a member called or was called, in an [`ExportedCall`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CallDirection {
    /// They called.
    Outgoing,
    /// They were called.
    Incoming,
}

/// A message that mentions a member, in an [`Export`]: what it says of them, without who wrote it.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct ExportedMention {
    /// The message.
    pub message_id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// Its text.
    pub body: Option<Body>,
    /// When it was sent.
    pub created_at: Timestamp,
}

/// A member's reaction, in an [`Export`].
#[derive(Clone, Debug, Serialize, FromRow)]
#[non_exhaustive]
pub struct ExportedReaction {
    /// The message they reacted to.
    pub message_id: MessageId,
    /// The emoji.
    pub emoji: Emoji,
    /// When they reacted.
    pub created_at: Timestamp,
}

/// A member's bookmark, in an [`Export`].
#[derive(Clone, Debug, Serialize, FromRow)]
#[non_exhaustive]
pub struct ExportedBookmark {
    /// The message they bookmarked.
    pub message_id: MessageId,
    /// When they bookmarked it.
    pub created_at: Timestamp,
}

/// Gathers what the chat holds of `member`, for their own request of access or to take it along, and tells the
/// application by [`ChatExported`].
///
/// The application lets each person export only their own data; [`Export::into_zip`] writes it as one archive.
///
/// # Errors
///
/// The database's error.
pub async fn export(member: Member) -> laravel::Result<Export> {
    gather(member, Requested::ThroughTheChat).await
}

/// Where an export was requested.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Requested {
    /// By the member, through a page or an MCP tool.
    ThroughTheChat,
    /// On the console, such as for a former employee.
    OnTheConsole,
}

/// Writes the export of a person's own chat data as one ZIP archive, such as for someone who no longer signs in.
#[command("chat:export")]
pub async fn export_command(
    /// The person's key: the key of their account.
    #[arg(long)]
    person: i64,
    /// Where to write the archive; a file that is there already is kept.
    #[arg(long)]
    to: PathBuf,
    console: &mut Console,
) -> laravel::Result<()> {
    let export = gather(Member::Person(person), Requested::OnTheConsole).await?;
    let mut file = File::create_new(&to)?;
    let mut chunks = pin!(export.into_zip());
    while let Some(chunk) = chunks.next().await {
        file.write_all(&chunk?)?;
    }
    console.success(format!("Wrote the chat export of p:{person} to {}.", to.display()));
    Ok(())
}

async fn gather(member: Member, requested: Requested) -> laravel::Result<Export> {
    let conversations = places_of(member).await?;
    let messages = written_by(member).await?;
    let calls = calls_of(member).await?;
    let mentions = mentioning(member).await?;
    let reactions = db::table("chat_reactions")
        .filter(member.is_in_columns("member"))
        .select(["message_id", "emoji", "created_at"])
        .order_by("id")
        .get()
        .await?;
    let bookmarks = db::table("chat_bookmarks")
        .filter(member.is_in_columns("member"))
        .select(["message_id", "created_at"])
        .order_by("id")
        .get()
        .await?;
    let status = crate::statuses_for(member, &[member]).await?.remove(&member);

    let export = Export {
        member,
        exported_at: laravel::now().timestamp(),
        conversations,
        messages,
        calls,
        mentions,
        reactions,
        bookmarks,
        status,
    };
    ChatExported {
        member,
        on_the_console: requested == Requested::OnTheConsole,
        messages: export.messages.len() as u64,
        files: export.messages.iter().map(|message| message.files.len() as u64).sum(),
    }
    .dispatch()
    .await?;
    Ok(export)
}

/// `member`'s places in conversations, those they left included.
async fn places_of(member: Member) -> laravel::Result<Vec<ExportedConversation>> {
    db::table("chat_members")
        .join(
            "chat_conversations",
            col("chat_conversations.id").eq(col("chat_members.conversation_id")),
        )
        .filter(member.is_in_columns("chat_members.member"))
        .select([
            "chat_members.conversation_id",
            "chat_conversations.kind",
            "chat_conversations.title",
            "chat_conversations.context_kind",
            "chat_conversations.context_id",
            "chat_members.role",
            "chat_members.notify",
            "chat_members.draft",
            "chat_members.archived_at",
            "chat_members.joined_at",
            "chat_members.left_at",
        ])
        .order_by("chat_members.conversation_id")
        .get()
        .await
}

/// The messages `member` wrote and didn't delete, with their files.
async fn written_by(member: Member) -> laravel::Result<Vec<ExportedMessage>> {
    let own = || {
        db::table("chat_messages")
            .filter(member.is_in_columns("chat_messages.author"))
            .filter(col("chat_messages.deleted_at").is_null())
    };
    let rows: Vec<MessageRow> = own().order_by("chat_messages.id").get().await?;
    let files: Vec<AttachmentRow> = own()
        .join(
            "chat_attachments",
            col("chat_attachments.message_id").eq(col("chat_messages.id")),
        )
        .select(["chat_attachments.*"])
        .order_by("chat_attachments.id")
        .get()
        .await?;
    let mut files_of: HashMap<MessageId, Vec<ExportedFile>> = HashMap::new();
    for file in files {
        let attachment = file.into_attachment();
        files_of.entry(attachment.message_id).or_default().push(ExportedFile {
            path: format!("files/{}-{}", attachment.id, attachment.name.as_str()),
            attachment,
        });
    }
    Ok(rows
        .into_iter()
        .map(|row| ExportedMessage {
            files: files_of.remove(&row.id).unwrap_or_default(),
            id: row.id,
            conversation_id: row.conversation_id,
            kind: row.kind,
            body: row.body,
            thread_root_id: row.thread_root_id,
            edited_at: row.edited_at,
            created_at: row.created_at,
        })
        .collect())
}

/// The calls between `member` and others that weren't deleted, without who the others were.
async fn calls_of(member: Member) -> laravel::Result<Vec<ExportedCall>> {
    let rows: Vec<MessageRow> = db::table("chat_messages")
        .join(
            "chat_members",
            col("chat_members.conversation_id").eq(col("chat_messages.conversation_id")),
        )
        .filter(member.is_in_columns("chat_members.member"))
        .filter(col("chat_messages.kind").eq(MessageKind::Call))
        .select(["chat_messages.*"])
        .order_by("chat_messages.id")
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let call = row.call()?;
            Some(ExportedCall {
                message_id: row.id,
                conversation_id: row.conversation_id,
                direction: if call.caller == member {
                    CallDirection::Outgoing
                } else {
                    CallDirection::Incoming
                },
                outcome: call.outcome,
                at: call.at,
                created_at: row.created_at,
            })
        })
        .collect())
}

/// The messages that mention `member`, without who wrote them.
async fn mentioning(member: Member) -> laravel::Result<Vec<ExportedMention>> {
    let mentioning: Vec<MessageRow> = db::table("chat_mentions")
        .join(
            "chat_messages",
            col("chat_messages.id").eq(col("chat_mentions.message_id")),
        )
        .filter(member.is_in_columns("chat_mentions.member"))
        .select(["chat_messages.*"])
        .order_by("chat_messages.id")
        .get()
        .await?;
    Ok(mentioning
        .into_iter()
        .map(|row| ExportedMention {
            message_id: row.id,
            conversation_id: row.conversation_id,
            body: row.body,
            created_at: row.created_at,
        })
        .collect())
}

impl Export {
    /// The export as one ZIP archive, a chunk at a time: `export.json`, and each file as it was sent at its
    /// [`path`](ExportedFile::path). Nothing is compressed, and only one file is held in memory at a time.
    pub fn into_zip(self) -> impl Stream<Item = laravel::Result<Vec<u8>>> + Send + 'static {
        try_stream! {
            let written = Written::default();
            let mut zip = ZipWriter::new_stream(written.clone());
            let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

            zip.start_file("export.json", stored)?;
            zip.write_all(&serde_json::to_vec_pretty(&self)?)?;
            yield written.take();
            for file in self.messages.iter().flat_map(|message| &message.files) {
                let attachment = &file.attachment;
                let bytes = storage::disk(&attachment.disk)?
                    .get_with_limit(&attachment.path, attachment.size)
                    .await?;
                zip.start_file(file.path.as_str(), stored)?;
                zip.write_all(&bytes)?;
                yield written.take();
            }
            zip.finish()?;
            yield written.take();
        }
    }
}

/// What the archive's writer wrote since it was last taken: the writer owns its side, the stream takes the bytes.
#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl Written {
    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for Written {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
