//! The one order every change keeps: transaction, lock the conversation's row, read, check, write.
//!
//! Every change of a conversation, of its members, messages, reactions, pins or a member's own settings, locks the
//! conversation's row first. Two changes of one conversation then take turns, and none waits for a row the other
//! holds while holding one it needs: a message raises the unread counts of every other member, which a lock of the
//! author's own row would leave open to a deadlock between two authors.

use laravel::db::{self, Driver, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::application::Application;
use crate::messages::CONVERSATION_ARCHIVED;
use crate::refused::refused;
use crate::rows::{ConversationRow, MemberRow};
use crate::{Context, ConversationId, Member, MessageId};

/// How often a change runs again when the database cancels its transaction for another one, such as MySQL for a
/// deadlock, or SQLite when its busy timeout runs out.
pub(crate) const ATTEMPTS: u32 = 5;

/// The conversation `id`, locked against other changes until the transaction ends; `404` when it isn't there.
pub(crate) async fn locked(id: ConversationId) -> laravel::Result<ConversationRow> {
    lock_on_sqlite(id).await?;
    db::table("chat_conversations")
        .filter(col("id").eq(id))
        .lock_for_update()
        .first()
        .await?
        .or_abort(404)
}

/// The conversation `id`, locked as [`locked`] does, when it is still there: for a change of many conversations, which
/// passes over one deleted meanwhile.
pub(crate) async fn locked_if_there(id: ConversationId) -> laravel::Result<Option<ConversationRow>> {
    lock_on_sqlite(id).await?;
    db::table("chat_conversations")
        .filter(col("id").eq(id))
        .lock_for_update()
        .first()
        .await
}

/// The conversation's members now who hear of a change of it: read after its lock, so that who left before the change
/// doesn't hear of it, and as the application's [`ChatDirectory::who_may_hear`](crate::ChatDirectory::who_may_hear)
/// lets them.
pub(crate) async fn recipients(conversation: ConversationId) -> laravel::Result<Vec<Member>> {
    hearing(members_now(conversation).await?).await
}

/// The conversation's members now, read after its lock, whoever of them hears of a change.
pub(crate) async fn members_now(conversation: ConversationId) -> laravel::Result<Vec<Member>> {
    let members: Vec<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .order_by(col("id").asc())
        .get()
        .await?;
    Ok(members.iter().map(MemberRow::member).collect())
}

/// Who of `members` hear of a change, as the application's
/// [`ChatDirectory::who_may_hear`](crate::ChatDirectory::who_may_hear) says.
pub(crate) async fn hearing(members: Vec<Member>) -> laravel::Result<Vec<Member>> {
    laravel::resolve::<Application>().await?.who_may_hear(members).await
}

/// The conversation of the message `id`; `404` when it isn't there.
///
/// A change of a message calls it before its transaction, which then locks the conversation first. Read in the
/// transaction before the lock, it would fix what MySQL's and MariaDB's transaction sees, and open SQLite's read,
/// before the change waits for the lock: the change would then read what was true before the one it waited for. A
/// message never moves to another conversation, so the key read before stays right.
pub(crate) async fn conversation_of(id: MessageId) -> laravel::Result<ConversationId> {
    db::table("chat_messages")
        .filter(col("id").eq(id))
        .value("conversation_id")
        .await?
        .or_abort(404)
}

/// [`Refused`](crate::Refused) once the conversation was archived for everyone: nobody writes in it any more, adds
/// members, reacts or pins. Reading, leaving, deleting one's own messages and one's own settings stay.
pub(crate) fn still_open(conversation: &ConversationRow) -> laravel::Result<()> {
    if conversation.archived_at.is_some() {
        return Err(refused(CONVERSATION_ARCHIVED));
    }
    Ok(())
}

/// `member`'s place in the conversation, when they are a member; `404` otherwise, so that who isn't a member learns
/// nothing of the conversation, not even that it exists.
pub(crate) async fn membership(conversation: ConversationId, member: Member) -> laravel::Result<MemberRow> {
    db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(member.is_in_columns("member"))
        .filter(col("left_at").is_null())
        .first()
        .await?
        .or_abort(404)
}

/// Takes SQLite's lock for a change of the conversation `id` before anything else in the transaction reads. SQLite has
/// no row locks and ignores `for update`, and a transaction that reads first and writes later is canceled when another
/// wrote in between. A write that changes nothing takes the database's lock first, waiting for it as long as the busy
/// timeout allows; for a conversation not yet there, `0` matches no row and still takes it.
pub(crate) async fn lock_on_sqlite(id: ConversationId) -> laravel::Result<()> {
    if db::default_connection()?.driver() == Driver::Sqlite {
        db::table("chat_conversations")
            .filter(col("id").eq(id))
            .update(values! { id: col("id") })
            .await?;
    }
    Ok(())
}

/// Locks the conversation `id`, when it is there, as the first thing a transaction does. An MCP tool that changes
/// something runs in a transaction its server opened: a read before the lock would fix what MySQL's and MariaDB's
/// transaction sees, and open SQLite's read, before the tool waits for the lock, and the change would then read what
/// was true before the one it waited for. A conversation that isn't there leaves the answer to the change itself.
#[cfg(feature = "mcp")]
pub(crate) async fn lock_ahead(id: ConversationId) -> laravel::Result<()> {
    lock_on_sqlite(id).await?;
    db::table("chat_conversations")
        .filter(col("id").eq(id))
        .lock_for_update()
        .first::<ConversationRow>()
        .await?;
    Ok(())
}

/// What is opened when the conversation it opens may not be there yet: the direct conversation of a pair, or the
/// channel of a context.
pub(crate) enum Opening {
    /// The direct conversation with this `direct_key`, see [`direct_key`].
    Direct(String),
    /// The channel of this context.
    Context(Context),
}

/// The key that makes the direct conversation of `one` and `other` unique, whoever opens it.
pub(crate) fn direct_key(one: Member, other: Member) -> String {
    let (lower, higher) = if one < other { (one, other) } else { (other, one) };
    format!("{lower}/{higher}")
}

/// Locks the row `opening` of `chat_locks`, then the conversation `opening` opens when it is there, as the first
/// things a transaction does.
///
/// A conversation that isn't there yet has no row to lock, and a lock of its key in an index would lock the gap
/// around it on MySQL and MariaDB, where two openings of neighboring keys then wait for each other. Every opening
/// therefore takes its turn on one row that is always there: an opening is short, and only openings wait for it. The
/// conversation is then locked before the change reads anything, so that MySQL's and MariaDB's transaction sees what
/// the opening before it left, also in a transaction the change didn't open, such as an MCP tool's.
pub(crate) async fn locked_for_opening(opening: &Opening) -> laravel::Result<()> {
    lock_on_sqlite(ConversationId::new(0)).await?;
    let lock: Option<String> = db::table("chat_locks")
        .filter(col("name").eq("opening"))
        .lock_for_update()
        .value("name")
        .await?;
    lock.ok_or_else(|| laravel::Error::msg("the table `chat_locks` has no row `opening`: run the chat's migrations"))?;
    let conversation = db::table("chat_conversations");
    let conversation = match opening {
        Opening::Direct(key) => conversation.filter(col("direct_key").eq(key.as_str())),
        Opening::Context(context) => conversation
            .filter(col("context_kind").eq(context.kind()))
            .filter(col("context_id").eq(context.id())),
    };
    conversation.lock_for_update().first::<ConversationRow>().await?;
    Ok(())
}

/// `404` unless the message `id` is there and wasn't deleted.
pub(crate) async fn message_not_deleted(id: MessageId) -> laravel::Result<()> {
    let is_there = db::table("chat_messages")
        .filter(col("id").eq(id))
        .filter(col("deleted_at").is_null())
        .exists()
        .await?;
    is_there.then_some(()).or_abort(404)
}

/// Now, as the database stores it.
pub(crate) fn now() -> laravel::Result<Timestamp> {
    as_stored(laravel::now().timestamp())
}

/// `time` as the database stores it: cut to the connection's precision, so that what a change returns equals what a
/// read gives back later.
pub(crate) fn as_stored(time: Timestamp) -> laravel::Result<Timestamp> {
    let precision = db::default_connection()?.configuration().time_precision.min(9);
    let step = 10_i128.pow(9 - u32::from(precision));
    let nanos = time.as_nanosecond();
    Ok(Timestamp::from_nanosecond(nanos - nanos.rem_euclid(step))?)
}
