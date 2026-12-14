//! `/status`: the user's own status, which who shares a conversation with them sees.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::time::Timestamp;

use super::parsed;
use crate::{Availability, ChatUser, Member, Status, StatusNote};

/// A status to set.
#[laravel::input]
pub(crate) struct StatusInput {
    /// `available`, `busy`, `away` or `do_not_disturb`.
    #[validate(required)]
    availability: Availability,
    /// A few words to it, at most 80 characters on one line.
    note: Option<String>,
    /// When it ends by itself.
    until: Option<Timestamp>,
}

/// `PUT /status`: sets the user's status, in place of the one they had.
pub(crate) async fn update<U: ChatUser>(user: Authenticated<U>, request: Request) -> laravel::Result<Response> {
    Ok(Json(set(user.member(), request.parse()?).await?).into_response())
}

/// `member`'s status, set as `input` says.
pub(crate) async fn set(member: Member, input: StatusInput) -> laravel::Result<Status> {
    let mut status = Status::new(input.availability);
    if let Some(note) = input.note.as_deref().filter(|note| !note.trim().is_empty()) {
        status = status.with_note(parsed("note", StatusNote::parse(note))?);
    }
    if let Some(until) = input.until {
        status = status.until(until);
    }
    crate::set_status(member, status).await
}

/// `DELETE /status`: takes the user's status away.
pub(crate) async fn destroy<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<NoContent> {
    crate::clear_status(user.member()).await?;
    Ok(NoContent)
}
