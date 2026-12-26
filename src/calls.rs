//! A call between the two members of a direct conversation, as a line in it that each reads in their own language.

use std::fmt;

use laravel::db::{self, col, values};
use laravel::time::Timestamp;
use laravel::{Enum, Newtype};
use serde::{Deserialize, Serialize};

use crate::conversations::{now_newest, open_direct};
use crate::events::MessageSent;
use crate::locking::{ATTEMPTS, as_stored, hearing, members_now, now};
use crate::rows::{MessageRow, loaded};
use crate::{ConversationId, Member, Message, MessageId, MessageKind, Sent};

/// The application's own key of a call, such as of the meeting it was: the chat only tells calls apart by it.
///
/// ```
/// use laravel_rust_chat::CallId;
///
/// assert_eq!(CallId::new(7).get(), 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct CallId(i64);

impl CallId {
    /// The key `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for CallId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// How a call went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatCallOutcome"))]
pub enum CallOutcome {
    /// Nobody took it.
    Missed,
}

/// The call a message of the kind [`Call`](MessageKind::Call) tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatCall"))]
pub struct Call {
    /// The application's key of the call.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: CallId,
    /// Who called; the other member of the direct conversation was called.
    pub caller: Member,
    /// How it went.
    pub outcome: CallOutcome,
    /// When it rang, which can be before the message that tells of it was written.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub at: Timestamp,
}

/// A call to write into the direct conversation of who called and who was called, with [`post_call`].
///
/// ```
/// use laravel_rust_chat::{CallId, CallRecord, Member};
///
/// let rang_at = "2026-12-26T14:02:00Z".parse()?;
/// let call = CallRecord::missed(CallId::new(7), Member::Person(1), Member::Person(2), rang_at);
/// # Ok::<(), laravel::Error>(())
/// ```
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct CallRecord {
    call: Call,
    other: Member,
}

impl CallRecord {
    /// The call `id` of `caller` to the `other` member, which rang `at` a time and nobody took.
    pub const fn missed(id: CallId, caller: Member, other: Member, at: Timestamp) -> Self {
        Self {
            call: Call {
                id,
                caller,
                outcome: CallOutcome::Missed,
                at,
            },
            other,
        }
    }
}

/// Writes `call` into the direct conversation of its two members, which is opened when it isn't there yet.
///
/// The message has no author and no text: a page says what happened and when it rang in its reader's language. It
/// stands where it was written, after what was said since the call. Whoever was called has
/// one more unread message, the caller doesn't. The members' pages hear of it as [`MessageSent`]; the application's
/// [`ChatEvents`](crate::ChatEvents) and webhooks don't, as whoever rang the call tells of it already.
///
/// A call is written once per conversation: called again with the same [`CallId`], as by a job that runs again, it
/// finds the message.
///
/// Like [`open_direct`], it locks the one row all openings share first, then the conversation: call it first in a
/// transaction of your own, or better in a queued job after yours committed. Whether the two may write to each other is
/// the application's to check, as it did before it let the call ring.
///
/// # Errors
///
/// - A validation error (`422`) under `member` when both are the same member.
/// - `404` when one of them was [forgotten](crate::forget_member) in their conversation.
/// - The database's error.
pub async fn post_call(call: CallRecord) -> laravel::Result<Sent> {
    let CallRecord { call, other } = call;
    let call = Call {
        at: as_stored(call.at)?,
        ..call
    };
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = open_direct(call.caller, other).await?.id;
        let members = members_now(conversation).await?;
        laravel::abort_unless(members.contains(&call.caller) && members.contains(&other), 404)?;
        if let Some(message) = posted_before(conversation, call).await? {
            return Ok(Sent { message, is_new: false });
        }

        let now = now()?;
        let id = MessageId::new(
            db::table("chat_messages")
                .insert_get_id(
                    values! {
                        conversation_id: conversation,
                        kind: MessageKind::Call,
                        call_id: call.id,
                        caller_kind: call.caller.kind(),
                        caller_id: call.caller.id(),
                        call_outcome: call.outcome,
                        called_at: call.at,
                        created_at: now,
                    },
                    "id",
                )
                .await?,
        );
        db::table("chat_members")
            .filter(col("conversation_id").eq(conversation))
            .filter(other.is_in_columns("member"))
            .update(values! { unread_count: col("unread_count") + 1 })
            .await?;
        now_newest(conversation, id, now).await?;

        let message = Message {
            call: Some(call),
            ..Message::just_sent(id, conversation, MessageKind::Call, now)
        };
        MessageSent {
            conversation_id: conversation,
            message: message.clone(),
            document: None,
            recipients: hearing(members).await?,
        }
        .dispatch()
        .await?;
        Ok(Sent { message, is_new: true })
    }))
    .await
}

/// The message that tells of `call` in the conversation already, if any.
async fn posted_before(conversation: ConversationId, call: Call) -> laravel::Result<Option<Message>> {
    let row: Option<MessageRow> = db::table("chat_messages")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("call_id").eq(call.id))
        .first()
        .await?;
    match row {
        Some(row) => Ok(loaded(vec![row], call.caller).await?.pop()),
        None => Ok(None),
    }
}
