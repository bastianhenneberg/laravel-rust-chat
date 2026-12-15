//! Who may listen to the chat's channels.

use laravel::prelude::*;

use crate::{ChatAbility, ChatUser};

/// A person's own channel, named by their key as the chat writes it (`12`, not `012`): for them alone, while they may
/// use the chat.
pub(crate) async fn person<U: ChatUser>(
    Params(person): Params<String>,
    user: Authenticated<U>,
) -> laravel::Result<bool> {
    Ok(person == user.auth_id().to_string() && user.may(ChatAbility::Use).await?)
}
