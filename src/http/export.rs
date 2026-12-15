//! `/export`: the user's own data, for their right of access and to data portability, as one ZIP archive.

use laravel::http::Download;
use laravel::prelude::*;

use crate::{ChatUser, Export};

/// `GET /export`: the user's messages, files, mentions, reactions, bookmarks, places and status as one ZIP archive.
pub(crate) async fn show<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Download> {
    Ok(downloaded(crate::export(user.member()).await?))
}

/// `export` as the download of one ZIP archive, named after the day it was gathered.
pub(crate) fn downloaded(export: Export) -> Download {
    let name = format!("chat-export-{}.zip", export.exported_at.strftime("%Y-%m-%d"));
    Download::try_stream(name, export.into_zip())
}
