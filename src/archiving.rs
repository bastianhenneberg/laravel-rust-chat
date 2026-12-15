//! Archiving a conversation for everyone, bringing it back, and deleting it for everyone.

use laravel::db::{self, col, values};

use crate::conversations::touch;
use crate::erasing::erase_conversation;
use crate::events::{ConversationArchived, ConversationDeleted, ConversationUnarchived};
use crate::locking::{ATTEMPTS, locked, membership, now, recipients};
use crate::messages::{DIRECT_STAYS, ONLY_OWNERS_ARCHIVE};
use crate::refused::refused;
use crate::rows::ConversationRow;
use crate::{Context, Conversation, ConversationId, ConversationKind, Member, Role, channel_of};

/// Archives the group or channel for everyone, as its owner `by`.
///
/// Nobody writes in it any more, adds members, reacts or pins, and it is deleted once the
/// [`Retention`](crate::Retention) for archived conversations ran out. Its members still read it, in their archive.
/// Archiving it again changes nothing.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `by` isn't a member of it.
/// - [`Refused`](crate::Refused) (`403`) for a direct conversation, which each member archives only for themselves,
///   or when `by` doesn't own it.
/// - The database's error.
pub async fn archive(conversation: ConversationId, by: Member) -> laravel::Result<Conversation> {
    set_archived(conversation, Some(by), Acting::Owner, true).await
}

/// Archives the group or channel for everyone as [`archive`] does, as `moderator`, who needn't own it: the
/// application lets only who may moderate do it. A moderator is a member of the conversation.
///
/// # Errors
///
/// As [`archive`], without the refusal for not owning it.
pub async fn archive_as_moderator(conversation: ConversationId, moderator: Member) -> laravel::Result<Conversation> {
    set_archived(conversation, Some(moderator), Acting::Moderator, true).await
}

/// Brings the group or channel back from the archive of everyone, as its owner `by`: its retention starts again from
/// its messages, and it can be written in again.
///
/// # Errors
///
/// As [`archive`].
pub async fn unarchive(conversation: ConversationId, by: Member) -> laravel::Result<Conversation> {
    set_archived(conversation, Some(by), Acting::Owner, false).await
}

/// Brings the group or channel back as [`unarchive`] does, as `moderator`, who needn't own it.
///
/// # Errors
///
/// As [`archive_as_moderator`].
pub async fn unarchive_as_moderator(conversation: ConversationId, moderator: Member) -> laravel::Result<Conversation> {
    set_archived(conversation, Some(moderator), Acting::Moderator, false).await
}

/// Archives the channel of `context` for everyone, when the context itself is archived.
///
/// The application calls it when, say, a project is finished: from then on the [`Retention`](crate::Retention) for
/// archived conversations runs. Nothing when the context has no channel.
///
/// # Errors
///
/// The database's error.
pub async fn archive_context(context: &Context) -> laravel::Result<Option<Conversation>> {
    match channel_of(context).await? {
        Some(channel) => Ok(Some(set_archived(channel, None, Acting::Application, true).await?)),
        None => Ok(None),
    }
}

/// Brings the channel of `context` back, as the application does when the context comes back from its archive.
/// Nothing when the context has no channel.
///
/// # Errors
///
/// The database's error.
pub async fn unarchive_context(context: &Context) -> laravel::Result<Option<Conversation>> {
    match channel_of(context).await? {
        Some(channel) => Ok(Some(set_archived(channel, None, Acting::Application, false).await?)),
        None => Ok(None),
    }
}

/// Deletes the group or channel for everyone, as `moderator`.
///
/// Its members, messages, mentions, reactions, pins, bookmarks and files are gone for good. The application lets only
/// who may moderate do it. A moderator is a member of the conversation.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `moderator` isn't a member of it.
/// - [`Refused`](crate::Refused) (`403`) for a direct conversation.
/// - The database's error.
pub async fn delete_conversation(conversation: ConversationId, moderator: Member) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        membership(conversation.id, moderator).await?;
        if conversation.kind == ConversationKind::Direct {
            return Err(refused(DIRECT_STAYS));
        }
        let recipients = recipients(conversation.id).await?;
        let (messages, files) = erase_conversation(conversation.id).await?;
        ConversationDeleted {
            conversation_id: conversation.id,
            kind: conversation.kind,
            by: moderator,
            messages,
            files,
            recipients,
        }
        .dispatch()
        .await
    })
    .await
}

/// Who archives a conversation or brings it back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acting {
    /// A member, who must own it.
    Owner,
    /// A member the application lets moderate.
    Moderator,
    /// The application, for the channel of a context.
    Application,
}

async fn set_archived(
    conversation: ConversationId,
    by: Option<Member>,
    acting: Acting,
    is_archived: bool,
) -> laravel::Result<Conversation> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let mut conversation: ConversationRow = locked(conversation).await?;
        if let Some(by) = by {
            let by_row = membership(conversation.id, by).await?;
            if acting == Acting::Owner && by_row.role != Role::Owner {
                return Err(refused(ONLY_OWNERS_ARCHIVE));
            }
        }
        if conversation.kind == ConversationKind::Direct {
            return Err(refused(DIRECT_STAYS));
        }
        if conversation.archived_at.is_some() == is_archived {
            return conversation.into_conversation();
        }

        let archived_at = if is_archived { Some(now()?) } else { None };
        db::table("chat_conversations")
            .filter(col("id").eq(conversation.id))
            .update(values! { archived_at: archived_at })
            .await?;
        touch(conversation.id).await?;
        conversation.archived_at = archived_at;
        let recipients = recipients(conversation.id).await?;
        if is_archived {
            ConversationArchived {
                conversation_id: conversation.id,
                kind: conversation.kind,
                by,
                recipients,
            }
            .dispatch()
            .await?;
        } else {
            ConversationUnarchived {
                conversation_id: conversation.id,
                kind: conversation.kind,
                by,
                recipients,
            }
            .dispatch()
            .await?;
        }
        conversation.into_conversation()
    })
    .await
}
