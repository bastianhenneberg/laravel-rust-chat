//! How long conversations are kept, and deleting what is older: every day, through the application's scheduler.

use std::collections::BTreeMap;

use laravel::console::{Console, command};
use laravel::db::{self, Condition, col};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::erasing::{erase_conversation, erase_threads};
use crate::events::ChatPruned;
use crate::locking::{ATTEMPTS, locked_if_there};
use crate::{ConversationId, ConversationKind, MessageId};

/// How long the chat keeps what was written, as the GDPR's storage limitation asks (Art. 5(1)(e)).
///
/// Give it to the chat with [`ChatServiceProvider::retention`](crate::ChatServiceProvider::retention). [`prune`]
/// deletes what is older every day at 03:00 UTC, when the application runs its scheduler.
///
/// ```
/// use laravel_rust_chat::Retention;
///
/// let shorter = Retention { months_after_last_message: 12, ..Retention::default() };
///
/// assert_eq!(shorter.months_after_archived, 12);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    /// How many months a thread of a direct conversation, a group or a channel without a context is kept after its last
    /// message: 24 by default. The channel of a context keeps its messages while it isn't archived.
    pub months_after_last_message: u16,
    /// How many months a conversation archived for everyone is kept after it was archived: 12 by default.
    pub months_after_archived: u16,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            months_after_last_message: 24,
            months_after_archived: 12,
        }
    }
}

/// What [`prune`] deleted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Pruned {
    /// Conversations deleted whole: archived ones whose retention ran out, and those left without messages or without
    /// members.
    pub conversations: u64,
    /// Messages, replies in threads included.
    pub messages: u64,
    /// Files of those messages.
    pub files: u64,
}

impl Pruned {
    /// Whether nothing was deleted.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.conversations == 0 && self.messages == 0 && self.files == 0
    }

    fn add(&mut self, (messages, files): (u64, u64)) {
        self.messages += messages;
        self.files += files;
    }
}

/// How many threads one transaction deletes at most: a message sent meanwhile waits for one batch, not for all.
const THREADS_PER_BATCH: u64 = 500;

/// Deletes for good, with their mentions, reactions, pins, bookmarks and files, what the chat's [`Retention`] no longer
/// keeps:
///
/// - each thread of a direct conversation, a group or a channel without a context whose last message is older than
///   [`months_after_last_message`](Retention::months_after_last_message), and the conversation once it has no message
///   left;
/// - each conversation archived for everyone longer than [`months_after_archived`](Retention::months_after_archived);
/// - each conversation without a context that has no member left: since version 0.3.1 one goes at once when its last
///   member leaves or is forgotten, so only one left before can be found here.
///
/// Each conversation is locked while its part is deleted, at most 500 threads at a time, so that a message sent
/// meanwhile waits for one batch and a reply keeps its thread. The files go once their deletion is committed. When
/// anything was deleted, it tells the application by [`ChatPruned`], with the numbers only.
///
/// # Errors
///
/// The database's error, or a retention too long to count back from today.
pub async fn prune() -> laravel::Result<Pruned> {
    let retention = laravel::resolve::<Retention>().await?;
    let now = laravel::now();
    let thread_deadline = now
        .checked_sub(i64::from(retention.months_after_last_message).months())?
        .timestamp();
    let archive_deadline = now
        .checked_sub(i64::from(retention.months_after_archived).months())?
        .timestamp();

    let mut pruned = Pruned::default();
    prune_archived(archive_deadline, &mut pruned).await?;
    prune_threads(thread_deadline, &mut pruned).await?;
    prune_empty(thread_deadline, &mut pruned).await?;
    prune_abandoned(&mut pruned).await?;
    if !pruned.is_empty() {
        ChatPruned {
            conversations: pruned.conversations,
            messages: pruned.messages,
            files: pruned.files,
        }
        .dispatch()
        .await?;
    }
    Ok(pruned)
}

/// Deletes the messages and conversations the chat's retention no longer keeps.
#[command("chat:prune")]
pub async fn prune_command(console: &mut Console) -> laravel::Result<()> {
    let pruned = in_own_task(prune).await?;
    console.success(format!(
        "Deleted {} conversations, {} messages and {} files.",
        pruned.conversations, pruned.messages, pruned.files
    ));
    Ok(())
}

/// Starts `work` in a task of its own, which begins at the foot of a thread's stack, and waits for it. The scheduler
/// runs a command deep in its own frames, which in a debug build of laravel-rust 0.4 take most of the 2 MiB of a
/// runtime's or a test's thread, and pruning on top of them went past it. The work's future is made and boxed only in
/// the new task: made here, it would take a frame of its size on the deep stack first.
async fn in_own_task<T, Work>(work: impl FnOnce() -> Work + Send + 'static) -> laravel::Result<T>
where
    T: Send + 'static,
    Work: Future<Output = laravel::Result<T>> + Send + 'static,
{
    laravel::task::spawn(async move { Box::pin(work()).await }).await?
}

/// The conversations archived for everyone before `deadline`, deleted whole.
async fn prune_archived(deadline: Timestamp, pruned: &mut Pruned) -> laravel::Result<()> {
    let due = || col("archived_at").lt(deadline);
    let ids: Vec<ConversationId> = db::table("chat_conversations")
        .filter(due())
        .order_by("id")
        .pluck("id")
        .await?;
    for id in ids {
        let erased = db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let Some(conversation) = locked_if_there(id).await? else {
                return Ok(None);
            };
            if conversation.archived_at.is_none_or(|at| at >= deadline) {
                return Ok(None);
            }
            erase_conversation(conversation.id).await.map(Some)
        })
        .await?;
        if let Some(erased) = erased {
            pruned.conversations += 1;
            pruned.add(erased);
        }
    }
    Ok(())
}

/// The threads whose last message is older than `deadline`, in conversations that keep their messages only that long,
/// a batch at a time.
async fn prune_threads(deadline: Timestamp, pruned: &mut Pruned) -> laravel::Result<()> {
    let mut after = MessageId::new(0);
    loop {
        let due: Vec<(MessageId, ConversationId)> = db::table("chat_messages")
            .join(
                "chat_conversations",
                col("chat_conversations.id").eq(col("chat_messages.conversation_id")),
            )
            .filter(col("chat_messages.id").gt(after))
            .filter(thread_due("chat_messages", deadline))
            .filter(rolling("chat_conversations"))
            .select(["chat_messages.id", "chat_messages.conversation_id"])
            .order_by("chat_messages.id")
            .limit(THREADS_PER_BATCH)
            .get()
            .await?;
        let Some(&(last, _)) = due.last() else {
            return Ok(());
        };
        after = last;

        let mut by_conversation: BTreeMap<ConversationId, Vec<MessageId>> = BTreeMap::new();
        for (root, conversation) in due {
            by_conversation.entry(conversation).or_default().push(root);
        }
        for (conversation, roots) in by_conversation {
            let erased = db::transaction_with_attempts(ATTEMPTS, async move |_| {
                let Some(conversation) = locked_if_there(conversation).await? else {
                    return Ok((0, 0));
                };
                if !conversation.keeps_messages_for_a_time() {
                    return Ok((0, 0));
                }
                let still_due: Vec<MessageId> = db::table("chat_messages")
                    .filter(col("id").is_in(&roots))
                    .filter(thread_due("chat_messages", deadline))
                    .pluck("id")
                    .await?;
                erase_threads(conversation.id, &still_due).await
            })
            .await?;
            pruned.add(erased);
        }
    }
}

/// The conversations that keep their messages for a time and have none left, quiet since before `deadline`, deleted
/// whole.
async fn prune_empty(deadline: Timestamp, pruned: &mut Pruned) -> laravel::Result<()> {
    let empty =
        || col("last_message_id").is_null() & col("last_activity_at").lt(deadline) & rolling("chat_conversations");
    let ids: Vec<ConversationId> = db::table("chat_conversations")
        .filter(empty())
        .order_by("id")
        .pluck("id")
        .await?;
    for id in ids {
        let erased = db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let Some(conversation) = locked_if_there(id).await? else {
                return Ok(None);
            };
            let is_still_empty = conversation.last_message_id.is_none()
                && conversation.last_activity_at < deadline
                && conversation.keeps_messages_for_a_time();
            if !is_still_empty {
                return Ok(None);
            }
            erase_conversation(id).await.map(Some)
        })
        .await?;
        if let Some(erased) = erased {
            pruned.conversations += 1;
            pruned.add(erased);
        }
    }
    Ok(())
}

/// The conversations without a context that have no member left, deleted whole.
async fn prune_abandoned(pruned: &mut Pruned) -> laravel::Result<()> {
    let members_left = db::table("chat_members")
        .select(["conversation_id"])
        .filter(col("left_at").is_null());
    let ids: Vec<ConversationId> = db::table("chat_conversations")
        .filter(col("context_kind").is_null())
        .filter(col("id").is_not_in(members_left))
        .order_by("id")
        .pluck("id")
        .await?;
    // Nobody brings anyone into such a conversation, so the list holds after it was read: only a deletion meanwhile
    // takes one away.
    for id in ids {
        let erased = db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let Some(conversation) = locked_if_there(id).await? else {
                return Ok(None);
            };
            erase_conversation(conversation.id).await.map(Some)
        })
        .await?;
        if let Some(erased) = erased {
            pruned.conversations += 1;
            pruned.add(erased);
        }
    }
    Ok(())
}

/// The condition that a message of `table` is the root of a thread whose last message is older than `deadline`.
fn thread_due(table: &str, deadline: Timestamp) -> Condition {
    let column = |name: &str| col(format!("{table}.{name}"));
    column("thread_root_id").is_null()
        & column("created_at").lt(deadline)
        & (column("thread_last_reply_at").is_null() | column("thread_last_reply_at").lt(deadline))
}

/// The condition that a conversation of `table` keeps its messages for a time: a direct conversation, a group or a
/// channel without a context, not archived for everyone.
fn rolling(table: &str) -> Condition {
    let column = |name: &str| col(format!("{table}.{name}"));
    column("archived_at").is_null()
        & (column("kind").is_in([ConversationKind::Direct, ConversationKind::Group])
            | (column("kind").eq(ConversationKind::Channel) & column("context_kind").is_null()))
}
