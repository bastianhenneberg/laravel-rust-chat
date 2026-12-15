//! Reading conversations and their messages, a page at a time, each only for its members.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::locking::membership;
use crate::rows::{ConversationRow, MemberRow, MessageRow, forgotten_mentions, loaded};
use crate::{Conversation, ConversationId, Member, Membership, Message, MessageId};

/// How many messages, or conversations, a page holds.
pub const PER_PAGE: u64 = 50;

/// Which page of messages to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Page {
    /// The newest messages.
    Latest,
    /// The messages just before this one, to read further back.
    Before(MessageId),
    /// The messages just after this one, to catch up.
    After(MessageId),
}

/// A page of messages, oldest first.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatMessages"))]
pub struct Messages {
    /// The messages, the oldest first.
    pub messages: Vec<Message>,
    /// Whether there are more in the direction the page was read in.
    pub has_more: bool,
}

/// A thread: the message it replies to, and a page of its replies, oldest first.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatThread"))]
pub struct Thread {
    /// The message the thread replies to.
    pub root: Message,
    /// A page of replies.
    pub replies: Messages,
}

/// A conversation as a member's list shows it.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatListed"))]
pub struct Listed {
    /// The conversation.
    pub conversation: Conversation,
    /// The member's place in it, with their unread counts.
    pub membership: Membership,
    /// Its newest message, without reactions or files.
    pub last_message: Option<Message>,
}

/// Which of a member's conversations to list, and from where.
///
/// ```
/// use laravel_rust_chat::Shelf;
///
/// let first_page = Shelf::inbox();
/// let put_away = Shelf::archive();
/// ```
#[derive(Clone, Copy, Debug, Default)]
#[must_use]
pub struct Shelf {
    is_archive: bool,
    after: Option<(Timestamp, ConversationId)>,
}

impl Shelf {
    /// The conversations in the member's list, the most recently active first.
    pub fn inbox() -> Self {
        Self::default()
    }

    /// The conversations the member put away, and those archived for everyone, the most recently active first.
    pub fn archive() -> Self {
        Self {
            is_archive: true,
            after: None,
        }
    }

    /// The page after `last`, the last conversation of the page before.
    pub const fn after(self, last: &Conversation) -> Self {
        self.after_activity(last.last_activity_at, last.id)
    }

    /// The page after the conversation `id`, last active at `at`: the last one of the page before.
    pub const fn after_activity(mut self, at: Timestamp, id: ConversationId) -> Self {
        self.after = Some((at, id));
        self
    }
}

/// A page of `member`'s conversations from `shelf`: [`PER_PAGE`] of them, in three queries.
///
/// # Errors
///
/// The database's error.
pub async fn conversations_of(member: Member, shelf: Shelf) -> laravel::Result<Vec<Listed>> {
    let mut query = db::table("chat_members")
        .join(
            "chat_conversations",
            col("chat_conversations.id").eq(col("chat_members.conversation_id")),
        )
        .filter(member.is_in_columns("chat_members.member"))
        .filter(col("chat_members.left_at").is_null())
        .filter(if shelf.is_archive {
            col("chat_members.archived_at").is_not_null() | col("chat_conversations.archived_at").is_not_null()
        } else {
            col("chat_members.archived_at").is_null() & col("chat_conversations.archived_at").is_null()
        });
    if let Some((activity, id)) = shelf.after {
        query = query.filter(
            col("chat_conversations.last_activity_at").lt(activity)
                | (col("chat_conversations.last_activity_at").eq(activity) & col("chat_conversations.id").lt(id)),
        );
    }
    let memberships: Vec<MemberRow> = query
        .select(["chat_members.*"])
        .order_by(col("chat_conversations.last_activity_at").desc())
        .order_by(col("chat_conversations.id").desc())
        .limit(PER_PAGE)
        .get()
        .await?;
    if memberships.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<ConversationId> = memberships.iter().map(|row| row.conversation_id).collect();
    let mut conversations: HashMap<ConversationId, ConversationRow> = db::table("chat_conversations")
        .filter(col("id").is_in(&ids))
        .get::<ConversationRow>()
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let last_ids: Vec<MessageId> = conversations.values().filter_map(|row| row.last_message_id).collect();
    let mut last_messages: HashMap<ConversationId, Message> = if last_ids.is_empty() {
        HashMap::new()
    } else {
        let rows: Vec<MessageRow> = db::table("chat_messages")
            .filter(col("id").is_in(&last_ids))
            .get()
            .await?;
        let mut forgotten = forgotten_mentions(&rows).await?;
        rows.into_iter()
            .map(|row| {
                let forgotten = forgotten.remove(&row.id).unwrap_or_default();
                (
                    row.conversation_id,
                    row.into_message(member, Vec::new(), Vec::new(), forgotten),
                )
            })
            .collect()
    };

    memberships
        .into_iter()
        .map(|membership| {
            let conversation = conversations
                .remove(&membership.conversation_id)
                .or_abort(404)?
                .into_conversation()?;
            Ok(Listed {
                last_message: last_messages.remove(&conversation.id),
                conversation,
                membership: membership.into_membership(),
            })
        })
        .collect()
}

/// A page of the conversation's messages for `viewer`, a member of it: [`PER_PAGE`] of them, without the replies in
/// threads, with their reactions and files, in four queries.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `viewer` isn't a member of it.
/// - The database's error.
pub async fn messages(conversation: ConversationId, viewer: Member, page: Page) -> laravel::Result<Messages> {
    membership(conversation, viewer).await?;
    messages_of_member(conversation, viewer, page).await
}

/// A page of the conversation's messages, for `viewer`, whom the caller already found to be a member of it.
pub(crate) async fn messages_of_member(
    conversation: ConversationId,
    viewer: Member,
    page: Page,
) -> laravel::Result<Messages> {
    let query = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("thread_root_id").is_null());
    paged(query, page, viewer).await
}

/// The thread of the message `root` for `viewer`, a member of its conversation: the message and a page of
/// [`PER_PAGE`] replies, with their reactions and files, in four queries.
///
/// # Errors
///
/// - `404` when the message isn't there, is a reply itself, or `viewer` isn't a member of its conversation.
/// - The database's error.
pub async fn thread(root: MessageId, viewer: Member, page: Page) -> laravel::Result<Thread> {
    let root: MessageRow = db::table("chat_messages")
        .filter(col("id").eq(root))
        .filter(col("thread_root_id").is_null())
        .filter(db::exists(
            db::table("chat_members")
                .filter(col("chat_members.conversation_id").eq(col("chat_messages.conversation_id")))
                .filter(viewer.is_in_columns("chat_members.member"))
                .filter(col("chat_members.left_at").is_null()),
        ))
        .first()
        .await?
        .or_abort(404)?;
    let query = db::table("chat_messages")
        .filter(col("conversation_id").eq(root.conversation_id))
        .filter(col("thread_root_id").eq(root.id));
    let (rows, has_more) = page_of(query, page).await?;
    let mut messages = loaded(std::iter::once(root).chain(rows).collect(), viewer).await?;
    let root = messages.remove(0);
    Ok(Thread {
        root,
        replies: Messages { messages, has_more },
    })
}

/// The messages pinned to the conversation, for `viewer`, a member of it: the most recently pinned first, with their
/// reactions and files, in four queries.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `viewer` isn't a member of it.
/// - The database's error.
pub async fn pins_of(conversation: ConversationId, viewer: Member) -> laravel::Result<Vec<Message>> {
    membership(conversation, viewer).await?;
    let rows: Vec<MessageRow> = db::table("chat_messages")
        .join("chat_pins", col("chat_pins.message_id").eq(col("chat_messages.id")))
        .filter(col("chat_pins.conversation_id").eq(conversation))
        .select(["chat_messages.*"])
        .order_by(col("chat_pins.id").desc())
        .get()
        .await?;
    loaded(rows, viewer).await
}

/// The messages `member` bookmarked in the conversations they are still a member of.
///
/// The most recent message comes first, [`PER_PAGE`] of them, from before `before` when given, with their reactions
/// and files, in three queries.
///
/// # Errors
///
/// The database's error.
pub async fn bookmarks_of(member: Member, before: Option<MessageId>) -> laravel::Result<Messages> {
    let mut query = db::table("chat_messages")
        .join(
            "chat_bookmarks",
            col("chat_bookmarks.message_id").eq(col("chat_messages.id")),
        )
        .filter(member.is_in_columns("chat_bookmarks.member"))
        .filter(db::exists(
            db::table("chat_members")
                .filter(col("chat_members.conversation_id").eq(col("chat_messages.conversation_id")))
                .filter(member.is_in_columns("chat_members.member"))
                .filter(col("chat_members.left_at").is_null()),
        ));
    if let Some(before) = before {
        query = query.filter(col("chat_messages.id").lt(before));
    }
    newest_first(query, member).await
}

/// A page of the messages `query` finds, the newest first, as `viewer` reads them, with their reactions and files.
pub(crate) async fn newest_first(query: db::Builder, viewer: Member) -> laravel::Result<Messages> {
    let mut rows: Vec<MessageRow> = query
        .select(["chat_messages.*"])
        .order_by(col("chat_messages.id").desc())
        .limit(PER_PAGE + 1)
        .get()
        .await?;
    let has_more = rows.len() > page_size();
    rows.truncate(page_size());
    Ok(Messages {
        messages: loaded(rows, viewer).await?,
        has_more,
    })
}

/// The page of `query`'s messages as `viewer` reads them, with their reactions, oldest first.
async fn paged(query: db::Builder, page: Page, viewer: Member) -> laravel::Result<Messages> {
    let (rows, has_more) = page_of(query, page).await?;
    Ok(Messages {
        messages: loaded(rows, viewer).await?,
        has_more,
    })
}

/// The rows of the page of `query`, oldest first, and whether there are more.
async fn page_of(query: db::Builder, page: Page) -> laravel::Result<(Vec<MessageRow>, bool)> {
    let query = match page {
        Page::Latest => query.order_by(col("id").desc()),
        Page::Before(id) => query.filter(col("id").lt(id)).order_by(col("id").desc()),
        Page::After(id) => query.filter(col("id").gt(id)).order_by(col("id").asc()),
    };
    let mut rows: Vec<MessageRow> = query.limit(PER_PAGE + 1).get().await?;
    let has_more = rows.len() > page_size();
    rows.truncate(page_size());
    if !matches!(page, Page::After(_)) {
        rows.reverse();
    }
    Ok((rows, has_more))
}

fn page_size() -> usize {
    usize::try_from(PER_PAGE).unwrap_or(usize::MAX)
}
