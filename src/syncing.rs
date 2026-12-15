//! The channel of a context following the context: who takes part in it joins, who no longer may leaves.

use laravel::db::{self, FromRow, col};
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

/// The contexts of all channels that were opened, oldest channel first.
///
/// An application lets them all follow a change that may touch any of them, such as a role's rights, with a
/// [`SyncChannel`] each.
///
/// It reads all of them in one query; with many channels, read them page by page with [`opened_channels_after`].
///
/// # Errors
///
/// The database's error, and a stored context that no longer reads.
pub async fn opened_channels() -> laravel::Result<Vec<Context>> {
    contexts_of(db::table("chat_conversations").filter(col("context_kind").is_not_null())).await
}

/// One page of the contexts of the channels that were opened, oldest channel first, and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenedChannels {
    /// The contexts of the page's channels.
    pub contexts: Vec<Context>,
    /// What to pass as `after` for the next page; `None` on the last one.
    pub next: Option<ConversationId>,
}

/// Up to `limit` contexts of the channels that were opened after the channel `after`, of the kind `kind` alone when
/// it is given, oldest channel first.
///
/// An application with many channels lets them follow a change page by page, with a [`SyncChannel`] each, instead of
/// reading all of them at once with [`opened_channels`]: start with `after` as `None`, and pass each page's `next` on
/// until it is `None`. A channel opened meanwhile comes on a later page.
///
/// It reads one page in one query, of the channels' keys and contexts alone.
///
/// # Errors
///
/// The database's error, and a stored context that no longer reads.
pub async fn opened_channels_after(
    after: Option<ConversationId>,
    kind: Option<&str>,
    limit: usize,
) -> laravel::Result<OpenedChannels> {
    let mut channels = db::table("chat_conversations")
        .filter(col("context_kind").is_not_null())
        .select(["id", "context_kind", "context_id"])
        .order_by(col("id").asc())
        .limit(u64::try_from(limit).unwrap_or(u64::MAX));
    if let Some(after) = after {
        channels = channels.filter(col("id").gt(after));
    }
    if let Some(kind) = kind {
        channels = channels.filter(col("context_kind").eq(kind));
    }
    let rows: Vec<ChannelColumns> = channels.get().await?;
    let next = (rows.len() == limit).then(|| rows.last().map(|row| row.id)).flatten();
    let contexts = rows
        .into_iter()
        .map(|row| {
            Context::new(&row.context_kind, row.context_id)
                .map_err(|error| laravel::Error::msg(format!("a stored context no longer reads: {error}")))
        })
        .collect::<laravel::Result<_>>()?;

    Ok(OpenedChannels { contexts, next })
}

#[derive(Debug, FromRow)]
struct ChannelColumns {
    id: ConversationId,
    context_kind: String,
    context_id: i64,
}

/// The contexts of the channels `member` has a place in, or had one, oldest channel first.
///
/// Those they left or were taken out of count too, so a [`SyncChannel`] after a change of their rights takes them out
/// or brings them back.
///
/// It reads them in one query; it says nothing of who may open them, which the chat asks
/// [`ChatContext::may_open`](crate::ChatContext::may_open) when someone does.
///
/// # Errors
///
/// The database's error, and a stored context that no longer reads.
pub async fn channels_of(member: Member) -> laravel::Result<Vec<Context>> {
    let places = db::table("chat_members")
        .filter(member.is_in_columns("member"))
        .select(["conversation_id"]);

    contexts_of(
        db::table("chat_conversations")
            .filter(col("context_kind").is_not_null())
            .filter(col("id").is_in(places)),
    )
    .await
}

async fn contexts_of(channels: db::Builder) -> laravel::Result<Vec<Context>> {
    let rows: Vec<ConversationRow> = channels.order_by(col("id").asc()).get().await?;

    rows.iter().filter_map(|row| row.context().transpose()).collect()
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
/// project's team. Who was taken out so comes back once they take part or may open it again, such as someone back on
/// the team, or someone who joined of their own accord and has their rights back; having read up to the channel's
/// last message, as one who joins. Nothing when the context has no channel yet, or the application gave the chat no
/// contexts.
///
/// Who left the channel themselves, or whom an owner or a moderator took out, isn't brought back: they join again
/// when they want to, while the context lets them. Who doesn't take part, among the members and those taken out so,
/// the chat asks [`ChatContext::who_may_open`](crate::ChatContext::who_may_open) about, once. Agents stay as they
/// are, also when [`ChatContext::members`](crate::ChatContext::members) names one; the application adds and removes
/// them itself.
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
        // Who the sync took out didn't leave themselves, and who is in may stay: who takes part in the context may
        // open its channel, and the application is asked about the others all at once.
        let in_question: Vec<&MemberRow> = rows
            .iter()
            .filter(|row| row.left_at.is_none() || row.left_how == Some(LeftHow::BySync))
            .filter(|row| matches!(row.member(), Member::Person(_)) && !taking_part.contains(&row.member()))
            .collect();
        let asked: Vec<Member> = in_question.iter().map(|row| row.member()).collect();
        let allowed = application.who_may_open(&asked, &context).await?;
        let may_open = |row: &MemberRow| taking_part.contains(&row.member()) || allowed.contains(&row.member());

        let returning: Vec<i64> = rows
            .iter()
            .filter(|row| row.left_how == Some(LeftHow::BySync) && may_open(row))
            .map(|row| row.id)
            .collect();
        let new: Vec<(Member, Role)> = taking_part
            .iter()
            .filter(|member| !rows.iter().any(|row| row.member() == **member))
            .map(|member| (*member, Role::Member))
            .collect();
        let leaving: Vec<&MemberRow> = in_question
            .into_iter()
            .filter(|row| row.left_at.is_none() && !may_open(row))
            .collect();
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
