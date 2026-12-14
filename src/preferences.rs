//! What a member chooses for a conversation of theirs: notifications, its place in their list, their draft.

use laravel::db::{self, Values, col, values};
use laravel::time::Timestamp;

use crate::locking::{ATTEMPTS, locked, membership, now};
use crate::{ConversationId, Draft, Member, Membership, Notify};

/// A change of what a member chose for a conversation; what it doesn't name stays as it is.
///
/// ```
/// use laravel_rust_chat::{Notify, Preferences};
///
/// let quiet = Preferences::new().notify(Notify::Mentions).archived();
/// ```
#[derive(Clone, Debug, Default)]
#[must_use]
pub struct Preferences {
    notify: Option<Notify>,
    mute: Option<Mute>,
    is_pinned: Option<bool>,
    is_archived: Option<bool>,
}

impl Preferences {
    /// A change of nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Notified of `notify` from now on.
    pub const fn notify(mut self, notify: Notify) -> Self {
        self.notify = Some(notify);
        self
    }

    /// Hearing nothing of the conversation until `until`.
    pub const fn muted_until(mut self, until: Timestamp) -> Self {
        self.mute = Some(Mute::Until(until));
        self
    }

    /// Hearing of the conversation again, as `notify` says.
    pub const fn unmuted(mut self) -> Self {
        self.mute = Some(Mute::Off);
        self
    }

    /// The conversation at the top of the member's list.
    pub const fn pinned(mut self) -> Self {
        self.is_pinned = Some(true);
        self
    }

    /// The conversation in its place in the member's list again.
    pub const fn unpinned(mut self) -> Self {
        self.is_pinned = Some(false);
        self
    }

    /// The conversation put away; a new message doesn't bring it back.
    pub const fn archived(mut self) -> Self {
        self.is_archived = Some(true);
        self
    }

    /// The conversation back in the member's list.
    pub const fn unarchived(mut self) -> Self {
        self.is_archived = Some(false);
        self
    }
}

/// A change of when a member hears of a conversation again.
#[derive(Clone, Copy, Debug)]
enum Mute {
    Until(Timestamp),
    Off,
}

/// `member`'s place in the conversation, with their draft and unread counts.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `member` isn't a member of it.
/// - The database's error.
pub async fn membership_of(conversation: ConversationId, member: Member) -> laravel::Result<Membership> {
    Ok(membership(conversation, member).await?.into_membership())
}

/// Changes what `member` chose for the conversation.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `member` isn't a member of it.
/// - The database's error.
pub async fn set_preferences(
    conversation: ConversationId,
    member: Member,
    preferences: Preferences,
) -> laravel::Result<Membership> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let row = membership(conversation.id, member).await?;
        let mut changes = Values::new();
        if let Some(notify) = preferences.notify {
            changes = changes.set("notify", notify);
        }
        if let Some(mute) = preferences.mute {
            let until = match mute {
                Mute::Until(until) => Some(until),
                Mute::Off => None,
            };
            changes = changes.set("muted_until", until);
        }
        if let Some(is_pinned) = preferences.is_pinned {
            changes = changes.set("is_pinned", is_pinned);
        }
        if let Some(is_archived) = preferences.is_archived {
            changes = changes.set("archived_at", is_archived.then_some(now()?));
        }
        db::table("chat_members")
            .filter(col("id").eq(row.id))
            .update(changes)
            .await?;
        membership_of(conversation.id, member).await
    })
    .await
}

/// Keeps `draft` as what `member` started to write in the conversation, until they send a message with text to it.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `member` isn't a member of it.
/// - The database's error.
pub async fn save_draft(conversation: ConversationId, member: Member, draft: Option<Draft>) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let row = membership(conversation.id, member).await?;
        let draft = draft.filter(|draft| !draft.as_str().trim().is_empty());
        db::table("chat_members")
            .filter(col("id").eq(row.id))
            .update(values! { draft: draft.as_ref() })
            .await?;
        Ok(())
    })
    .await
}
