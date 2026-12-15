//! The channel of a context following the context: who takes part in it joins, who no longer may leaves.

use laravel::db::{self, col};
use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::application::Application;
use crate::conversations::{How, LeftHow, join, leave, members_changed, rejoin, touch};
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
/// As the application's [`ChatContext`](crate::ChatContext) answers now, a person who takes part in it and never
/// belonged to the channel joins it, and a person who may no longer open it is taken out, such as someone who left a
/// project's team. Who was taken out so and takes part again, such as someone back on the team, comes back. Nothing
/// when the context has no channel yet, or the application gave the chat no contexts.
///
/// Who left the channel themselves, or whom an owner or a moderator took out, isn't brought back: they join again
/// when they want to, while the context lets them. Agents stay as they are, also when
/// [`ChatContext::members`](crate::ChatContext::members) names one; the application adds and removes them itself.
/// An archived channel stays as it is, as nobody joins or is added to it any more.
///
/// It takes the lock all openings share, then the channel's: call it first in a transaction of your own. When nobody
/// joined or left, nobody hears of it; otherwise [`MembersChanged`](crate::MembersChanged) tells of it without `by`:
/// once of who was taken out, heard by them too, then once of who joined, heard only by the members after it.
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
        if channel.archived_at.is_some() {
            return Ok(Some(Synced {
                conversation_id: channel.id,
                added: Vec::new(),
                removed: Vec::new(),
            }));
        }
        let rows: Vec<MemberRow> = db::table("chat_members")
            .filter(col("conversation_id").eq(channel.id))
            .get()
            .await?;

        let mut taking_part: Vec<Member> = application
            .members_of(&context)
            .await?
            .into_iter()
            .filter(|member| matches!(member, Member::Person(_)))
            .collect();
        taking_part.sort_unstable();
        taking_part.dedup();
        let returning: Vec<i64> = rows
            .iter()
            .filter(|row| row.left_how == Some(LeftHow::BySync) && taking_part.contains(&row.member()))
            .map(|row| row.id)
            .collect();
        let new: Vec<(Member, Role)> = taking_part
            .iter()
            .filter(|member| !rows.iter().any(|row| row.member() == **member))
            .map(|member| (*member, Role::Member))
            .collect();
        // Who takes part in the context may open its channel: the application is asked only about the others.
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
        let added: Vec<Member> = rows
            .iter()
            .filter(|row| returning.contains(&row.id))
            .map(MemberRow::member)
            .chain(new.iter().map(|(member, _)| *member))
            .collect();
        let removed: Vec<Member> = leaving.iter().map(|row| row.member()).collect();

        // Who was taken out hears of it before anyone joins, and so learns no names of who joins.
        if !removed.is_empty() {
            for row in &leaving {
                leave(channel.id, row, LeftHow::BySync).await?;
            }
            let removed = removed.clone();
            members_changed(channel.id, channel.kind, Vec::new(), removed, None, How::Changed).await?;
        }
        if !added.is_empty() {
            let now = now()?;
            rejoin(&returning, channel.last_message_id, now).await?;
            join(channel.id, &new, channel.last_message_id, now).await?;
            members_changed(channel.id, channel.kind, added.clone(), Vec::new(), None, How::Changed).await?;
        }
        if !(added.is_empty() && removed.is_empty()) {
            touch(channel.id).await?;
        }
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
