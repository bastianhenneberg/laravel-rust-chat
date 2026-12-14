//! The files of messages: handed out only to members, through an address that is signed for one person and lasts
//! five minutes.

use laravel::http::header::{CACHE_CONTROL, HeaderValue};
use laravel::prelude::*;
use laravel::storage;
use laravel::url;

use crate::{AttachmentId, ChatUser};

/// How long the signed address of a file lasts.
const SIGNED_FOR_MINUTES: i64 = 5;

/// `GET /attachments/{attachment}`: leads a member of the message's conversation to the file's signed address.
pub(crate) async fn show<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<AttachmentId>,
) -> laravel::Result<Redirect> {
    crate::attachment(id, user.member()).await?;
    let address = url::temporary_signed_route(file::<U>, SIGNED_FOR_MINUTES.minutes(), (id, user.auth_id()))?;
    Ok(Redirect::to(address))
}

/// `GET /attachments/{attachment}/file/{viewer}`, signed: the file, for the person it was signed for while they are
/// still a member. Pictures and sounds a browser shows within a page; every other file, SVG and HTML included, it
/// saves. Never kept in a cache, never guessed at by the browser, and sandboxed when opened.
pub(crate) async fn file<U: ChatUser>(
    user: Authenticated<U>,
    Params((id, viewer)): Params<(AttachmentId, i64)>,
) -> laravel::Result<Response> {
    laravel::abort_unless(viewer == user.auth_id(), 403)?;
    let attachment = crate::attachment(id, user.member()).await?;
    let disk = storage::disk(&attachment.disk)?;
    let file = if attachment.is_shown_inline() {
        disk.response(&attachment.path)?
    } else {
        disk.download(&attachment.path)?
    };
    let mut response = file
        .name(attachment.name.as_str())
        .content_type(if attachment.is_shown_inline() {
            attachment.media_type.as_str()
        } else {
            "application/octet-stream"
        })
        .into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(response)
}
