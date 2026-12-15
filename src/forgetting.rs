//! Forgetting a member whose account is gone (GDPR Art. 17): their messages become tombstones of a deleted account,
//! and nothing else of theirs stays.

use laravel::db::{self, col, values};
use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::conversations::hand_over;
use crate::erasing::{count_unread_again, remove_files_after_commit};
use crate::events::{MemberForgotten, MembersChanged, MessagesForgotten};
use crate::locking::{ATTEMPTS, locked_if_there, now, recipients};
use crate::rows::attachments_of;
use crate::{ConversationId, Member, MessageId, Role};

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
/// bookmarks, drafts, status and presence go, and so does their place in every conversation; when they owned a group or
/// a channel, the member who joined first takes over. The text of others' messages stays as it was written, a mention
/// of them included, which the application no longer names.
///
/// Each conversation is locked while its part is changed, at most 500 messages at a time: they are taken out first,
/// so that a message they still send meanwhile is refused or becomes a tombstone, too. Running it again changes
/// nothing more, and finishes what a run that failed left. End the account's sessions and tokens before: a queued
/// announcement or webhook may still carry a text of theirs it was given before. The application calls it, or queues [`ForgetMember`], when an account is deleted; it hears of it by
/// [`MemberForgotten`].
///
/// # Errors
///
/// The database's error.
pub async fn forget_member(member: Member) -> laravel::Result<Forgotten> {
    let mut conversations: Vec<ConversationId> = db::table("chat_members")
        .filter(member.is_in_columns("member"))
        .pluck("conversation_id")
        .await?;
    let written_in: Vec<ConversationId> = db::table("chat_messages")
        .filter(member.is_in_columns("author"))
        .distinct()
        .pluck("conversation_id")
        .await?;
    conversations.extend(written_in);
    conversations.sort_unstable();
    conversations.dedup();
    let mut forgotten = Forgotten::default();
    for conversation in conversations {
        // Out first: a message they still send meanwhile is refused, or was sent before and becomes a tombstone.
        if take_out(conversation, member).await? {
            forgotten.conversations += 1;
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
/// bookmarks, and their place, handing it over when they owned it. Returns whether they had a place in it.
async fn take_out(conversation: ConversationId, member: Member) -> laravel::Result<bool> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let Some(conversation) = locked_if_there(conversation).await? else {
            return Ok(false);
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
        let place = db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(member.is_in_columns("member"));
        let was_active_owner: Option<(Role, Option<laravel::time::Timestamp>)> =
            place.clone().select(["role", "left_at"]).first().await?;
        let Some((role, left_at)) = was_active_owner else {
            return Ok(false);
        };
        place.delete().await?;
        if left_at.is_none() {
            if role == Role::Owner {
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
        Ok(true)
    })
    .await
}
