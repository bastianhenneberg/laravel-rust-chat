//! Who may listen to the chat's channels.

use laravel::broadcast;
use laravel::prelude::*;
use serde_json::json;

use crate::locking::membership;
use crate::{ChatAbility, ChatUser, ConversationId};

/// A conversation's channel: for its active members who may use the chat.
pub(crate) async fn conversation<U: ChatUser>(
    Params(id): Params<ConversationId>,
    user: Authenticated<U>,
) -> laravel::Result<bool> {
    if !user.may(ChatAbility::Use).await? {
        return Ok(false);
    }
    match membership(id, user.member()).await {
        Ok(_) => Ok(true),
        Err(error) if error.status() == StatusCode::NOT_FOUND => Ok(false),
        Err(error) => Err(error),
    }
}

/// A person's own channel: for them alone, while they may use the chat.
pub(crate) async fn person<U: ChatUser>(Params(person): Params<i64>, user: Authenticated<U>) -> laravel::Result<bool> {
    Ok(person == user.auth_id() && user.may(ChatAbility::Use).await?)
}

/// Who is online: everyone who may use the chat, shown as their kind and key.
pub(crate) async fn presence<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Option<broadcast::Member>> {
    if !user.may(ChatAbility::Use).await? {
        return Ok(None);
    }
    let member = user.member();
    Ok(Some(broadcast::Member::new(member.to_string(), json!(member))?))
}
