//! Forgetting a member whose account is gone (GDPR Art. 17): their messages become tombstones of a deleted account,
//! and nothing else of theirs stays.

use laravel::db::{self, col, values};
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::conversations::{LeftHow, hand_over};
use crate::erasing::{count_unread_again, erase_if_abandoned, remove_files_after_commit};
use crate::events::{MemberForgotten, MembersChanged, MessagesForgotten};
use crate::locking::{ATTEMPTS, locked_if_there, now, recipients};
use crate::rows::{MemberRow, attachments_of};
use crate::{ConversationId, Member, MessageId, Notify, Role};

/// How many of a member's messages one transaction turns into tombstones: a message sent meanwhile waits for one batch.
const MESSAGES_PER_BATCH: u64 = 500;

/// What [`forget_member`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Forgotten {
    /// The member's messages that became tombstones.
    pub messages: u64,
    /// The files of those messages, deleted.
    pub files: u64,
    /// The conversations they were taken out of.
    pub conversations: u64,
}

/// Forgets `member`, whose account the application deleted.
///
/// Each of their messages becomes a tombstone without text, author or files, so that threads keep their place and the
/// others' replies stay readable: a page shows it as a message of a deleted account. Their mentions, reactions, pins,
/// bookmarks, drafts, settings, status and presence go; when they owned a group or a channel, the member who joined
/// first takes over. Of their place in a conversation only an empty row stays, marked as forgotten, so that
/// [`sync_channel`](crate::sync_channel) never brings them back, even while the application's
/// [`ChatContext::members`](crate::ChatContext::members) still names them. The text of others' messages stays as it
/// was written, a mention of them included, which a page shows as a deleted account. A direct conversation, a group or
/// a channel without a context in which nobody is left goes whole, as nobody could read it any more: the application
/// hears of it by [`ConversationAbandoned`](crate::ConversationAbandoned).
///
/// Each conversation is locked while its part is changed, at most 500 messages at a time: they are taken out first,
/// so that a message they still send meanwhile is refused or becomes a tombstone, too. Running it again changes
/// nothing more, and finishes what a run that failed left. End the account's sessions and tokens before: a queued
/// announcement or webhook may still carry a text of theirs it was given before. The application calls it, or queues
/// [`ForgetMember`], when an account is deleted; it hears of it by [`MemberForgotten`].
///
/// # Errors
///
/// The database's error.
pub async fn forget_member(member: Member) -> laravel::Result<Forgotten> {
    let conversations: Vec<ConversationId> = db::table("chat_members")
        .filter(member.is_in_columns("member"))
        .order_by("conversation_id")
        .pluck("conversation_id")
        .await?;
    let mut forgotten = Forgotten::default();
    for conversation in conversations {
        // Out first: a message they still send meanwhile is refused, or was sent before and becomes a tombstone.
        match take_out(conversation, member).await? {
            Place::LeftBefore => {}
            Place::TakenOut => forgotten.conversations += 1,
            Place::GoneWithConversation => {
                forgotten.conversations += 1;
                continue;
            }
        }
        loop {
            let (messages, files) = turn_into_tombstones(conversation, member).await?;
            forgotten.messages += messages;
            forgotten.files += files;
            if messages < MESSAGES_PER_BATCH {
                break;
            }
        }
    }
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        for table in ["chat_statuses", "chat_presence"] {
            db::table(table).filter(member.is_in_columns("member")).delete().await?;
        }
        MemberForgotten {
            member,
            messages: forgotten.messages,
            files: forgotten.files,
        }
        .dispatch()
        .await
    })
    .await?;
    Ok(forgotten)
}

/// Forgets a member whose account is gone, as [`forget_member`] does, in a queued job: for the application's listener
/// of its own event that an account was deleted.
///
/// ```ignore
/// ForgetMember::new(Member::Person(user.id)).dispatch().await?;
/// ```
#[derive(Debug, Serialize, Deserialize, Queueable)]
#[non_exhaustive]
pub struct ForgetMember {
    /// The member whose account is gone.
    pub member: Member,
}

impl ForgetMember {
    /// The job that forgets `member`.
    #[must_use]
    pub const fn new(member: Member) -> Self {
        Self { member }
    }
}

#[job(name = "chat.forget_member", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl ForgetMember {
    async fn handle(self) -> laravel::Result<()> {
        forget_member(self.member).await.map(|_| ())
    }
}

/// Turns up to [`MESSAGES_PER_BATCH`] of `member`'s messages in the conversation into tombstones of a deleted account,
/// in one transaction. Returns how many messages and files.
async fn turn_into_tombstones(conversation: ConversationId, member: Member) -> laravel::Result<(u64, u64)> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let Some(conversation) = locked_if_there(conversation).await? else {
            return Ok((0, 0));
        };
        let ids: Vec<MessageId> = db::table("chat_messages")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(member.is_in_columns("author"))
            .order_by("id")
            .limit(MESSAGES_PER_BATCH)
            .pluck("id")
            .await?;
        let Some(&newest) = ids.iter().max() else {
            return Ok((0, 0));
        };
        let files = attachments_of(&ids).await?;
        let roots: Vec<MessageId> = db::table("chat_messages")
            .filter(col("id").is_in(&ids))
            .filter(col("thread_root_id").is_not_null())
            .distinct()
            .pluck("thread_root_id")
            .await?;

        db::table("chat_messages")
            .filter(col("id").is_in(&ids))
            .update(values! {
                author_kind: None::<String>,
                author_id: None::<i64>,
                client_ref: None::<String>,
                body: None::<String>,
                search_text: None::<String>,
            })
            .await?;
        db::table("chat_messages")
            .filter(col("id").is_in(&ids))
            .filter(col("deleted_at").is_null())
            .update(values! { deleted_at: now()? })
            .await?;
        for table in [
            "chat_mentions",
            "chat_reactions",
            "chat_pins",
            "chat_bookmarks",
            "chat_attachments",
        ] {
            db::table(table).filter(col("message_id").is_in(&ids)).delete().await?;
        }
        count_replies_again(&roots).await?;
        count_unread_again(conversation.id, newest).await?;

        let counted = (ids.len() as u64, files.len() as u64);
        remove_files_after_commit(files).await?;
        MessagesForgotten {
            conversation_id: conversation.id,
            message_ids: ids,
            recipients: others_than(conversation.id, member).await?,
        }
        .dispatch()
        .await?;
        Ok(counted)
    })
    .await
}

/// The conversation's members besides `member`, whose account is gone.
async fn others_than(conversation: ConversationId, member: Member) -> laravel::Result<Vec<Member>> {
    let mut members = recipients(conversation).await?;
    members.retain(|other| *other != member);
    Ok(members)
}

/// Counts the replies of the threads of `roots` again, and when the last was sent, without the tombstones.
async fn count_replies_again(roots: &[MessageId]) -> laravel::Result<()> {
    for root in roots {
        let replies = db::table("chat_messages")
            .filter(col("thread_root_id").eq(*root))
            .filter(col("deleted_at").is_null());
        let count = replies.count().await?;
        let last_reply: Option<laravel::time::Timestamp> = replies.max("created_at").await?;
        db::table("chat_messages")
            .filter(col("id").eq(*root))
            .update(values! { thread_reply_count: i64::try_from(count).unwrap_or(i64::MAX), thread_last_reply_at: last_reply })
            .await?;
    }
    Ok(())
}

/// Takes `member` out of the conversation with what they left in it: mentions of them, their reactions, pins and
/// bookmarks, their settings and draft, handing it over when they owned it. Their place stays, empty and marked
/// [`LeftHow::Forgotten`], so that a channel following its context never brings them back. A conversation without a
/// context that has nobody left goes whole.
async fn take_out(conversation: ConversationId, member: Member) -> laravel::Result<Place> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let Some(conversation) = locked_if_there(conversation).await? else {
            return Ok(Place::LeftBefore);
        };
        let messages_here = || {
            db::table("chat_messages")
                .select(["id"])
                .filter(col("conversation_id").eq(conversation.id))
        };
        for table in ["chat_mentions", "chat_reactions", "chat_bookmarks"] {
            db::table(table)
                .filter(member.is_in_columns("member"))
                .filter(col("message_id").is_in(messages_here()))
                .delete()
                .await?;
        }
        db::table("chat_pins")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(member.is_in_columns("pinned_by"))
            .delete()
            .await?;
        let place: Option<MemberRow> = db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(member.is_in_columns("member"))
            .first()
            .await?;
        let Some(place) = place.filter(|place| place.left_how != Some(LeftHow::Forgotten)) else {
            return Ok(Place::LeftBefore);
        };
        db::table("chat_members")
            .filter(col("id").eq(place.id))
            .update(values! {
                role: Role::Member,
                notify: Notify::Everything,
                muted_until: None::<Timestamp>,
                unread_count: 0,
                unread_replies: 0,
                unread_mentions: 0,
                is_pinned: false,
                archived_at: None::<Timestamp>,
                draft: None::<String>,
                left_at: place.left_at.map_or_else(now, Ok)?,
                left_how: LeftHow::Forgotten,
            })
            .await?;
        if place.left_at.is_none() {
            if place.role == Role::Owner {
                hand_over(conversation.id).await?;
            }
            MembersChanged {
                conversation_id: conversation.id,
                kind: conversation.kind,
                added: Vec::new(),
                removed: vec![member],
                by: None,
                opened: false,
                by_moderator: false,
                recipients: recipients(conversation.id).await?,
            }
            .dispatch()
            .await?;
        }
        if erase_if_abandoned(&conversation).await? {
            return Ok(Place::GoneWithConversation);
        }
        Ok(Place::TakenOut)
    })
    .await
}

/// What [`take_out`] found of a forgotten member's place in a conversation.
enum Place {
    /// Forgotten by a run before, or the conversation is gone.
    LeftBefore,
    /// Taken out now, empty and marked forgotten.
    TakenOut,
    /// Taken out now, and the conversation went with it, as nobody was left.
    GoneWithConversation,
}
