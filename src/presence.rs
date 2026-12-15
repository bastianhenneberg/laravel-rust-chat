//! Who is online: a page that is open and seen says so, and only who shares a conversation with the member learns it,
//! by the rule of [`statuses_for`](crate::statuses_for).
//!
//! The page says it with a beat, [`beat`], while it is seen; the member counts as online for [`ONLINE_SECONDS`]
//! after the beat that was written. A beat writes at most once in [`BEAT_SECONDS`] and tells who shares a conversation
//! with the member when it does, so a page open all day costs one write and one broadcast a minute. Who hears of a
//! member lets them go when the time runs out, or at once when their page said goodbye with [`leave`]: that counts at
//! most once in [`BEAT_SECONDS`] as well, and the next beat after it is told at once, so a page that comes and goes
//! is told at most three times a minute.

use std::collections::HashMap;

use laravel::db::{self, FromRow, col, values};
use laravel::time::{SignedDuration, Timestamp};

use crate::Member;
use crate::events::PresenceChanged;
use crate::locking::now;
use crate::member::{MemberKind, any_of};
use crate::status::{audience_of, sharing_a_conversation_with};

/// How long a member counts as online after their page's beat was written.
pub const ONLINE_SECONDS: i64 = 120;

/// The least time between two beats of a member that are written and told.
pub const BEAT_SECONDS: i64 = 60;

/// Says `member`'s page is seen.
///
/// Writes it, and tells who shares a conversation with them until when they are online, only when the last beat written
/// is [`BEAT_SECONDS`] old, their page said goodbye since, or there is none.
///
/// # Errors
///
/// The database's error.
pub async fn beat(member: Member) -> laravel::Result<()> {
    let now = now()?;
    let renewed = db::table("chat_presence")
        .filter(member.is_in_columns("member"))
        .filter(col("gone").eq(true) | col("seen_at").le(ago(now, BEAT_SECONDS)?))
        .update(values! { seen_at: now, gone: false })
        .await?;
    let started = renewed == 0
        && db::table("chat_presence")
            .insert_or_ignore([values! {
                member_kind: member.kind(),
                member_id: member.id(),
                seen_at: now,
            }])
            .await?
            == 1;
    if renewed == 0 && !started {
        return Ok(());
    }
    told(member, Some(online_until(now)?), now).await
}

/// Says `member`'s page was closed: they are offline at once for who shares a conversation with them.
///
/// A page that said goodbye in the last [`BEAT_SECONDS`] already isn't told again; its member's time runs out.
///
/// # Errors
///
/// The database's error.
pub async fn leave(member: Member) -> laravel::Result<()> {
    let now = now()?;
    let left = db::table("chat_presence")
        .filter(member.is_in_columns("member"))
        .filter(col("gone").eq(false))
        .filter(col("left_at").is_null() | col("left_at").le(ago(now, BEAT_SECONDS)?))
        .update(values! { gone: true, left_at: now })
        .await?;
    if left == 0 {
        return Ok(());
    }
    told(member, None, now).await
}

/// Until when those among `members` who share a conversation with `viewer`, `viewer` included, are online, for each of
/// them who is: in one query, whatever their number.
///
/// # Errors
///
/// The database's error.
pub async fn online_of(viewer: Member, members: &[Member]) -> laravel::Result<HashMap<Member, Timestamp>> {
    if members.is_empty() {
        return Ok(HashMap::new());
    }
    let now = now()?;
    let rows: Vec<PresenceRow> = db::table("chat_presence")
        .filter(any_of(members, "member"))
        .filter(viewer.is_in_columns("member") | sharing_a_conversation_with(viewer))
        .filter(col("gone").eq(false))
        .filter(col("seen_at").gt(ago(now, ONLINE_SECONDS)?))
        .get()
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok((
                Member::from_columns(row.member_kind, row.member_id),
                online_until(row.seen_at)?,
            ))
        })
        .collect()
}

fn ago(now: Timestamp, seconds: i64) -> laravel::Result<Timestamp> {
    Ok(now.checked_sub(SignedDuration::from_secs(seconds))?)
}

fn online_until(seen_at: Timestamp) -> laravel::Result<Timestamp> {
    Ok(seen_at.checked_add(SignedDuration::from_secs(ONLINE_SECONDS))?)
}

async fn told(member: Member, until: Option<Timestamp>, at: Timestamp) -> laravel::Result<()> {
    PresenceChanged {
        member,
        until,
        at,
        recipients: audience_of(member).await?,
    }
    .dispatch()
    .await
}

#[derive(Debug, FromRow)]
struct PresenceRow {
    member_kind: MemberKind,
    member_id: i64,
    seen_at: Timestamp,
}
