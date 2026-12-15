//! The channel of a context following the context: who takes part in it joins, who no longer may leaves.

use laravel::db::{self, col};
use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::application::Application;
use crate::conversations::{How, join, leave, members_changed, touch};
use crate::locking::{ATTEMPTS, Opening, locked_for_opening, now};
use crate::rows::{ConversationRow, MemberRow};
use crate::{Context, ConversationId, Member, Role};

/// The channel of `context`, when it was opened.
///
/// It says only whether there is one: who may open or join it, the chat asks
/// [`ChatContext::may_open`](crate::ChatContext::may_open) when they do, and who isn't a member sees nothing of it.
///
/// # Errors
///
/// The database's error.
pub async fn channel_of(context: &Context) -> laravel::Result<Option<ConversationId>> {
    db::table("chat_conversations")
        .filter(col("context_kind").eq(context.kind()))
        .filter(col("context_id").eq(context.id()))
        .value("id")
        .await
}

/// What [`sync_channel`] changed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Synced {
    /// The channel.
    pub conversation_id: ConversationId,
    /// Who joined it.
    pub added: Vec<Member>,
    /// Who was taken out of it.
    pub removed: Vec<Member>,
}

/// Brings the members of `context`'s channel in line with the context.
///
/// As the application's [`ChatContext`](crate::ChatContext) answers now, who takes part in it and never belonged to
/// the channel joins it, and a person who may no longer open it is taken out, such as someone who left a project's
/// team. Nothing when the context has no channel yet, or the application gave the chat no contexts.
///
/// Who left the channel themselves, or was taken out of it, isn't brought back: they join again when they want to,
/// while the context lets them. Agents stay as they are; the application adds and removes them itself.
///
/// It takes the lock all openings share, then the channel's: call it first in a transaction of your own. When nobody
/// joined or left, nobody hears of it; otherwise [`MembersChanged`](crate::MembersChanged) tells of it without `by`.
/// The application calls it from its own events, when someone joins or leaves what the context is, best through
/// [`SyncChannel`], so the change that caused it doesn't wait.
///
/// # Errors
///
/// The database's error, and the application's.
pub async fn sync_channel(context: &Context) -> laravel::Result<Option<Synced>> {
    let application = laravel::resolve::<Application>().await?;
    if !application.knows_contexts() {
        return Ok(None);
    }
    let context = context.clone();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked_for_opening(&Opening::Context(context.clone())).await?;
        let channel: Option<ConversationRow> = db::table("chat_conversations")
            .filter(col("context_kind").eq(context.kind()))
            .filter(col("context_id").eq(context.id()))
            .first()
            .await?;
        let Some(channel) = channel else {
            return Ok(None);
        };
        let rows: Vec<MemberRow> = db::table("chat_members")
            .filter(col("conversation_id").eq(channel.id))
            .get()
            .await?;

        let taking_part = application.members_of(&context).await?;
        let mut added: Vec<Member> = taking_part
            .iter()
            .copied()
            .filter(|member| !rows.iter().any(|row| row.member() == *member))
            .collect();
        added.sort_unstable();
        added.dedup();
        let mut leaving = Vec::new();
        for row in rows.iter().filter(|row| row.left_at.is_none()) {
            let member = row.member();
            if matches!(member, Member::Person(_))
                && !taking_part.contains(&member)
                && !application.may_open(member, &context).await?
            {
                leaving.push(row);
            }
        }
        if added.is_empty() && leaving.is_empty() {
            return Ok(Some(Synced {
                conversation_id: channel.id,
                added,
                removed: Vec::new(),
            }));
        }

        let joining: Vec<(Member, Role)> = added.iter().map(|member| (*member, Role::Member)).collect();
        join(channel.id, &joining, channel.last_message_id, now()?).await?;
        for row in &leaving {
            leave(channel.id, row).await?;
        }
        let removed: Vec<Member> = leaving.iter().map(|row| row.member()).collect();
        touch(channel.id).await?;
        members_changed(
            channel.id,
            channel.kind,
            added.clone(),
            removed.clone(),
            None,
            How::Changed,
        )
        .await?;
        Ok(Some(Synced {
            conversation_id: channel.id,
            added,
            removed,
        }))
    })
    .await
}

/// Runs [`sync_channel`] for a context on the queue, after the change that dispatched it.
///
/// ```no_run
/// use laravel::prelude::*;
/// use laravel_rust_chat::{Context, SyncChannel};
///
/// # async fn joined_team() -> laravel::Result<()> {
/// SyncChannel::of(Context::new("project", 12)?).dispatch().await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, Serialize, Deserialize, Queueable)]
pub struct SyncChannel {
    context: Context,
}

impl SyncChannel {
    /// The job that brings the channel of `context` in line with it.
    #[must_use]
    pub const fn of(context: Context) -> Self {
        Self { context }
    }
}

#[job(name = "chat.sync_channel", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl SyncChannel {
    async fn handle(self) -> laravel::Result<()> {
        sync_channel(&self.context).await.map(drop)
    }
}
