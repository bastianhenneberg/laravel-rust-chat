//! `/presence`: the beat of the user's page while it is seen, and its goodbye when it is closed.

use laravel::http::NoContent;
use laravel::prelude::*;

use crate::ChatUser;

/// `PUT /presence`: the user's page is seen.
pub(crate) async fn update<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<NoContent> {
    crate::beat(user.member()).await?;
    Ok(NoContent)
}

/// `DELETE /presence`: the user's page was closed.
pub(crate) async fn destroy<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<NoContent> {
    crate::leave(user.member()).await?;
    Ok(NoContent)
}
