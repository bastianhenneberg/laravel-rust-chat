//! What a member says about whether they can be reached: available, busy, away or not to be disturbed, with a short
//! note and until when.
//!
//! A member has one status, which a change overwrites: the chat keeps no history of who was reachable when. Only who
//! shares a conversation with the member learns it, from [`statuses_for`] and on their own channel when it changes;
//! there is no directory of everyone's status.

use std::collections::HashMap;
use std::fmt;

use laravel::Enum;
use laravel::db::{self, Condition, FromRow, col, values};
use laravel::time::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::events::StatusChanged;
use crate::locking::{ATTEMPTS, now};
use crate::member::{MemberKind, any_of};
use crate::messages::STATUS_UNTIL_PAST;
use crate::refused::invalid;
use crate::{Member, ParseError};

/// Whether a member can be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatAvailability"))]
#[non_exhaustive]
pub enum Availability {
    /// Glad to hear from anyone.
    Available,
    /// At work on something else; answers later.
    Busy,
    /// Not at their desk.
    Away,
    /// Wants no notifications.
    DoNotDisturb,
}

/// A member's few words about their status, such as "On holiday until Monday": one line of at most 80 characters.
///
/// ```
/// use laravel_rust_chat::StatusNote;
///
/// assert_eq!(StatusNote::parse("  In a workshop  ")?.as_str(), "In a workshop");
/// assert!(StatusNote::parse("").is_err());
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "ChatStatusNote", type = "string")
)]
pub struct StatusNote(String);

/// The most characters a [`StatusNote`] has.
pub const MAX_STATUS_NOTE_CHARS: usize = 80;

impl StatusNote {
    /// Reads `text` as a note.
    ///
    /// # Errors
    ///
    /// - [`ParseError::StatusNote`] for text that shows nothing, is longer than [`MAX_STATUS_NOTE_CHARS`] or has a
    ///   control character.
    /// - [`ParseError::TurnedAround`] for a bidi embedding, override or isolate, which turns the text after it around.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.trim();
        if !crate::visible::shows_anything(text)
            || text.chars().count() > MAX_STATUS_NOTE_CHARS
            || text.chars().any(char::is_control)
        {
            return Err(ParseError::StatusNote);
        }
        if crate::visible::reorders(text) {
            return Err(ParseError::TurnedAround);
        }
        Ok(Self(text.to_owned()))
    }

    /// The note.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StatusNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for StatusNote {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for StatusNote {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A member's status.
///
/// ```
/// use laravel_rust_chat::{Availability, Status, StatusNote};
///
/// let workshop = Status::new(Availability::Busy).with_note(StatusNote::parse("In a workshop")?);
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatStatus"))]
#[non_exhaustive]
pub struct Status {
    /// Whether they can be reached.
    pub availability: Availability,
    /// What they add to it.
    pub note: Option<StatusNote>,
    /// When it ends by itself; until they change it when there is none.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub until: Option<Timestamp>,
}

impl Status {
    /// `availability`, without a note, until it is changed.
    #[must_use]
    pub const fn new(availability: Availability) -> Self {
        Self {
            availability,
            note: None,
            until: None,
        }
    }

    /// With `note`.
    #[must_use]
    pub fn with_note(mut self, note: StatusNote) -> Self {
        self.note = Some(note);
        self
    }

    /// Ending by itself at `until`.
    #[must_use]
    pub const fn until(mut self, until: Timestamp) -> Self {
        self.until = Some(until);
        self
    }
}

/// Sets `member`'s status, in place of the one they had, and tells who shares a conversation with them.
///
/// # Errors
///
/// - A validation error (`422`) under `until` for a moment that has passed.
/// - The database's error.
pub async fn set_status(member: Member, status: Status) -> laravel::Result<Status> {
    let now = now()?;
    if status.until.is_some_and(|until| until <= now) {
        return Err(invalid("until", STATUS_UNTIL_PAST));
    }
    db::transaction_with_attempts(ATTEMPTS, async |_| {
        db::table("chat_statuses")
            .upsert(
                [values! {
                    member_kind: member.kind(),
                    member_id: member.id(),
                    availability: status.availability,
                    note: status.note.as_ref().map(StatusNote::as_str),
                    until: status.until,
                    updated_at: now,
                }],
                ["member_kind", "member_id"],
                ["availability", "note", "until", "updated_at"],
            )
            .await?;
        changed(member, Some(status.clone())).await
    })
    .await?;
    Ok(status)
}

/// Takes `member`'s status away, and tells who shares a conversation with them.
///
/// # Errors
///
/// The database's error.
pub async fn clear_status(member: Member) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async |_| {
        db::table("chat_statuses")
            .filter(member.is_in_columns("member"))
            .delete()
            .await?;
        changed(member, None).await
    })
    .await
}

/// The statuses of those among `members` who share a conversation with `viewer`, `viewer`'s own included, that haven't
/// ended: in two queries, whatever their number.
///
/// # Errors
///
/// The database's error.
pub async fn statuses_for(viewer: Member, members: &[Member]) -> laravel::Result<HashMap<Member, Status>> {
    if members.is_empty() {
        return Ok(HashMap::new());
    }
    let now = now()?;
    let rows: Vec<StatusRow> = db::table("chat_statuses")
        .filter(any_of(members, "member"))
        .filter(viewer.is_in_columns("member") | sharing_a_conversation_with(viewer))
        .filter(col("until").is_null() | col("until").gt(now))
        .get()
        .await?;
    Ok(rows.into_iter().map(StatusRow::into_pair).collect())
}

/// The condition that the columns `member_kind` and `member_id` hold a member who shares a conversation with
/// `viewer`: one subquery for each kind of member, so the statuses come in one statement.
pub(crate) fn sharing_a_conversation_with(viewer: Member) -> Condition {
    let of_kind = |kind: MemberKind| {
        let members = db::table("chat_members")
            .filter(col("conversation_id").is_in(conversations_of(viewer)))
            .filter(col("member_kind").eq(kind))
            .filter(col("left_at").is_null())
            .select(["member_id"]);
        col("member_kind").eq(kind) & col("member_id").is_in(members)
    };
    of_kind(MemberKind::Person) | of_kind(MemberKind::Agent)
}

/// The conversations `member` takes part in, as a query to match against.
fn conversations_of(member: Member) -> db::Builder {
    db::table("chat_members")
        .filter(member.is_in_columns("member"))
        .filter(col("left_at").is_null())
        .select(["conversation_id"])
}

/// Tells `member` and everyone who shares a conversation with them that their status is now `status`.
async fn changed(member: Member, status: Option<Status>) -> laravel::Result<()> {
    StatusChanged {
        member,
        status,
        recipients: audience_of(member).await?,
    }
    .dispatch()
    .await
}

/// `member` and everyone who shares a conversation with them: who hears of their status and whether they are online.
pub(crate) async fn audience_of(member: Member) -> laravel::Result<Vec<Member>> {
    let rows: Vec<MemberColumns> = db::table("chat_members")
        .filter(col("conversation_id").is_in(conversations_of(member)))
        .filter(col("left_at").is_null())
        .select(["member_kind", "member_id"])
        .get()
        .await?;
    let mut recipients: Vec<Member> = rows.into_iter().map(MemberColumns::member).collect();
    recipients.push(member);
    recipients.sort_unstable();
    recipients.dedup();
    crate::locking::hearing(recipients).await
}

#[derive(Debug, FromRow)]
struct MemberColumns {
    member_kind: MemberKind,
    member_id: i64,
}

impl MemberColumns {
    const fn member(self) -> Member {
        Member::from_columns(self.member_kind, self.member_id)
    }
}

#[derive(Debug, FromRow)]
struct StatusRow {
    member_kind: MemberKind,
    member_id: i64,
    availability: Availability,
    note: Option<String>,
    until: Option<Timestamp>,
}

impl StatusRow {
    fn into_pair(self) -> (Member, Status) {
        (
            Member::from_columns(self.member_kind, self.member_id),
            Status {
                availability: self.availability,
                note: self.note.map(StatusNote),
                until: self.until,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_line_of_up_to_80_characters() {
        assert_eq!(
            StatusNote::parse(&"ä".repeat(MAX_STATUS_NOTE_CHARS)).map(|note| note.as_str().chars().count()),
            Ok(MAX_STATUS_NOTE_CHARS)
        );
        assert_eq!(
            StatusNote::parse(&"ä".repeat(MAX_STATUS_NOTE_CHARS + 1)),
            Err(ParseError::StatusNote)
        );
        assert_eq!(StatusNote::parse("In a\nworkshop"), Err(ParseError::StatusNote));
        assert_eq!(StatusNote::parse(" \u{200B} "), Err(ParseError::StatusNote));
    }

    #[test]
    fn a_note_that_turns_around_is_refused() {
        assert_eq!(StatusNote::parse("back \u{202E}yadnom"), Err(ParseError::TurnedAround));
    }
}
