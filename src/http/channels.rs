//! Who may listen to the chat's channels.

use laravel::broadcast;
use laravel::prelude::*;
use serde_json::json;

use crate::{ChatAbility, ChatUser};

/// A person's own channel, named by their key as the chat writes it (`12`, not `012`): for them alone, while they may
/// use the chat.
pub(crate) async fn person<U: ChatUser>(
    Params(person): Params<String>,
    user: Authenticated<U>,
) -> laravel::Result<bool> {
    Ok(person == user.auth_id().to_string() && user.may(ChatAbility::Use).await?)
}

/// Who is online: everyone who may use the chat, shown as their kind and key.
pub(crate) async fn presence<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Option<broadcast::Member>> {
    if !user.may(ChatAbility::Use).await? {
        return Ok(None);
    }
    let member = user.member();
    Ok(Some(broadcast::Member::new(member.to_string(), json!(member))?))
}
