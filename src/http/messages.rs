//! The messages: reading pages and threads, sending with files, changing and deleting, reactions, pins and bookmarks,
//! the search, the unread count for the bell, and finding people to mention.

use laravel::db::{self, col};
use laravel::http::{Created, NoContent, UploadedFile};
use laravel::prelude::*;
use laravel::storage;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;

use super::{Profiled, conversation_seen_by, member_of, parsed};
use crate::messages::{
    FILE_TOO_LARGE, MENTION_EVERYONE_NOT_ALLOWED, TOO_MANY_FILES, VOICE_HAS_NO_TEXT, VOICE_NEEDS_ONE_RECORDING,
    VOICE_NOT_ALLOWED,
};
use crate::refused::{invalid, refused};
use crate::rows::MessageRow;
use crate::{
    Body, ChatAbility, ChatUser, ClientRef, ConversationId, Emoji, FileName, Member, MessageId, NewAttachment,
    NewMessage, Page, Search, Uploads,
};

/// Which page of messages: the newest, or before or after a message.
#[laravel::query]
pub(crate) struct PageQuery {
    /// The messages just before this one.
    before: Option<MessageId>,
    /// The messages just after this one.
    after: Option<MessageId>,
}

impl PageQuery {
    const fn page(&self) -> Page {
        match (self.before, self.after) {
            (Some(before), _) => Page::Before(before),
            (None, Some(after)) => Page::After(after),
            (None, None) => Page::Latest,
        }
    }
}

/// `GET /conversations/{conversation}/messages`: a page of the conversation's messages, oldest first.
pub(crate) async fn index<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    Query(asked): Query<PageQuery>,
) -> laravel::Result<Response> {
    Ok(Json(crate::messages(id, user.member(), asked.page()).await?).into_response())
}

/// `GET /messages/{message}/thread`: the message and a page of its replies.
pub(crate) async fn thread<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
    Query(asked): Query<PageQuery>,
) -> laravel::Result<Response> {
    Ok(Json(crate::thread(id, user.member(), asked.page()).await?).into_response())
}

/// A message to send: its text, its files, or one recording as a voice message.
#[laravel::input]
#[validate(authenticated)]
pub(crate) struct NewMessageInput {
    /// Its text, as `CommonMark`.
    body: Option<String>,
    /// Its files, `files[]` in a form.
    files: Sometimes<Vec<UploadedFile>>,
    /// Whether the one file is a voice message.
    voice: Option<bool>,
    /// The message it replies to in a thread.
    thread_root: Option<MessageId>,
    /// The author's own key for it, so that sending it again finds it.
    client_ref: Option<String>,
}

/// `POST /conversations/{conversation}/messages`: sends a message, as JSON or as a form with files; `201` with it, or
/// `200` with the message sent before under the same `client_ref`.
///
/// The size and number of the files are checked once the form is read, before any is stored, so that a browser
/// hears why (an answer before the body is read looks like a broken connection to it).
pub(crate) async fn store<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<Response> {
    member_of(id, user.member()).await?;
    let input: NewMessageInput = request.validate().await?;
    let uploaded = input.files.present().cloned().unwrap_or_default();
    let uploads = laravel::resolve::<Uploads>().await?;
    check_files(&uploaded, &uploads)?;
    let is_voice = input.voice == Some(true);
    if is_voice {
        if !user.may(ChatAbility::UseVoice).await? {
            return Err(refused(VOICE_NOT_ALLOWED));
        }
        if uploaded.len() != 1 {
            return Err(invalid("files", VOICE_NEEDS_ONE_RECORDING));
        }
        if input.body.is_some() {
            return Err(invalid("body", VOICE_HAS_NO_TEXT));
        }
    }
    let body = input
        .body
        .as_deref()
        .map(|text| parsed("body", Body::parse(text)))
        .transpose()?;
    if body.as_ref().is_some_and(Body::mentions_everyone) && !user.may(ChatAbility::MentionEveryone).await? {
        return Err(refused(MENTION_EVERYONE_NOT_ALLOWED));
    }
    let client_ref = input
        .client_ref
        .as_deref()
        .map(|text| parsed("client_ref", ClientRef::parse(text)))
        .transpose()?;
    let names = uploaded
        .iter()
        .map(|file| parsed("files", FileName::parse(file.client_name())))
        .collect::<laravel::Result<Vec<_>>>()?;

    let files = store_files(&uploaded, names, uploads.disk).await?;
    let mut message = match (is_voice, body) {
        (true, _) => NewMessage::voice(files[0].clone()),
        (false, Some(body)) => NewMessage::text(body).with_attachments(files.clone()),
        (false, None) => NewMessage::files(files.clone()),
    };
    if let Some(root) = input.thread_root {
        message = message.in_thread_of(root);
    }
    if let Some(client_ref) = client_ref {
        message = message.with_client_ref(client_ref);
    }
    match crate::send(id, user.member(), message).await {
        Ok(sent) if sent.is_new => Ok(Created(sent.message).into_response()),
        Ok(sent) => {
            remove_stored(&files).await;
            Ok(Json(sent.message).into_response())
        }
        Err(error) => {
            remove_stored(&files).await;
            Err(error)
        }
    }
}

/// `422` under `files` for more files than `uploads` lets a message have, or a file larger than it lets one be.
fn check_files(files: &[UploadedFile], uploads: &Uploads) -> laravel::Result<()> {
    if files.len() > uploads.max_files {
        return Err(invalid("files", TOO_MANY_FILES));
    }
    if files.iter().any(|file| file.size() > uploads.max_file_bytes) {
        return Err(invalid("files", FILE_TOO_LARGE));
    }
    Ok(())
}

/// Keeps `files` on `disk` under random names, each with the type its content shows; the ones kept already are
/// deleted again when one can't be.
async fn store_files(
    files: &[UploadedFile],
    names: Vec<FileName>,
    disk: &'static str,
) -> laravel::Result<Vec<NewAttachment>> {
    let mut stored = Vec::with_capacity(files.len());
    for (file, name) in files.iter().zip(names) {
        let media_type = file.content_type().unwrap_or("application/octet-stream");
        match file.store("chat").disk(disk).await {
            Ok(path) => stored.push(NewAttachment::stored(disk, &path, name, media_type, file.size())),
            Err(error) => {
                remove_stored(&stored).await;
                return Err(error);
            }
        }
    }
    Ok(stored)
}

/// Deletes the files of a message that wasn't sent. One that can't be deleted is reported: nothing points to it.
async fn remove_stored(files: &[NewAttachment]) {
    for file in files {
        let deleted = match storage::disk(&file.disk) {
            Ok(disk) => disk.delete(&file.path).await,
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            laravel::report(error);
        }
    }
}

/// The new text of a message.
#[laravel::input]
pub(crate) struct EditInput {
    #[validate(required)]
    body: String,
}

/// `PUT /messages/{message}`: its author changes the message's text.
pub(crate) async fn update<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
    request: Request,
) -> laravel::Result<Response> {
    conversation_seen_by(id, user.member()).await?;
    let EditInput { body } = request.parse()?;
    let body = parsed("body", Body::parse(&body))?;
    if body.mentions_everyone() && !user.may(ChatAbility::MentionEveryone).await? {
        return Err(refused(MENTION_EVERYONE_NOT_ALLOWED));
    }
    Ok(Json(crate::edit(id, user.member(), body).await?).into_response())
}

/// `DELETE /messages/{message}`: its author deletes the message, or a moderator who is a member of its conversation.
pub(crate) async fn destroy<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    conversation_seen_by(id, user.member()).await?;
    let author = db::table("chat_messages")
        .filter(col("id").eq(id))
        .first::<MessageRow>()
        .await?
        .and_then(|message| message.author());
    let moderates = author != Some(user.member()) && user.may(ChatAbility::Moderate).await?;
    if moderates {
        crate::delete_as_moderator(id, user.member()).await?;
    } else {
        crate::delete(id, user.member()).await?;
    }
    Ok(NoContent)
}

/// The emoji of a reaction, as the path names it, or `422` under `emoji`.
async fn reaction_of(id: MessageId, member: Member, emoji: &str) -> laravel::Result<Emoji> {
    conversation_seen_by(id, member).await?;
    parsed("emoji", Emoji::parse(emoji))
}

/// `PUT /messages/{message}/reactions/{emoji}`: the user reacts to the message.
pub(crate) async fn store_reaction<U: ChatUser>(
    user: Authenticated<U>,
    Params((id, emoji)): Params<(MessageId, String)>,
) -> laravel::Result<NoContent> {
    let emoji = reaction_of(id, user.member(), &emoji).await?;
    crate::react(id, user.member(), emoji).await?;
    Ok(NoContent)
}

/// `DELETE /messages/{message}/reactions/{emoji}`: the user takes their reaction back.
pub(crate) async fn destroy_reaction<U: ChatUser>(
    user: Authenticated<U>,
    Params((id, emoji)): Params<(MessageId, String)>,
) -> laravel::Result<NoContent> {
    let emoji = reaction_of(id, user.member(), &emoji).await?;
    crate::unreact(id, user.member(), emoji).await?;
    Ok(NoContent)
}

/// `PUT /messages/{message}/pin`: pins the message in its conversation.
pub(crate) async fn store_pin<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    crate::pin(id, user.member()).await?;
    Ok(NoContent)
}

/// `DELETE /messages/{message}/pin`: unpins the message.
pub(crate) async fn destroy_pin<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    crate::unpin(id, user.member()).await?;
    Ok(NoContent)
}

/// `PUT /messages/{message}/bookmark`: the user keeps the message among their bookmarks.
pub(crate) async fn store_bookmark<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    crate::bookmark(id, user.member()).await?;
    Ok(NoContent)
}

/// `DELETE /messages/{message}/bookmark`: the user takes the message out of their bookmarks.
pub(crate) async fn destroy_bookmark<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    crate::unbookmark(id, user.member()).await?;
    Ok(NoContent)
}

/// Which page of bookmarks or search results: the newest, or older than a message.
#[laravel::query]
pub(crate) struct OlderQuery {
    before: Option<MessageId>,
}

/// `GET /bookmarks`: a page of the user's bookmarks, the newest first.
pub(crate) async fn bookmarks<U: ChatUser>(
    user: Authenticated<U>,
    Query(asked): Query<OlderQuery>,
) -> laravel::Result<Response> {
    Ok(Json(crate::bookmarks_of(user.member(), asked.before).await?).into_response())
}

/// What to search for, and where.
#[laravel::query]
pub(crate) struct SearchQuery {
    /// The words.
    #[default]
    q: String,
    /// Only in this conversation.
    conversation: Option<ConversationId>,
    /// Only by this member, such as `p:12`.
    author: Option<String>,
    /// Only sent at or after this moment.
    from: Option<Timestamp>,
    /// Only sent before this moment.
    until: Option<Timestamp>,
    /// Only messages with files.
    #[default]
    attachments: bool,
    /// The page after this message, the last one found.
    before: Option<MessageId>,
}

/// `GET /search`: the messages with the words, among the conversations the user is a member of, the newest first.
pub(crate) async fn search<U: ChatUser>(
    user: Authenticated<U>,
    Query(asked): Query<SearchQuery>,
) -> laravel::Result<Response> {
    let mut search = Search::words(&asked.q)?;
    if let Some(conversation) = asked.conversation {
        search = search.in_conversation(conversation);
    }
    if let Some(author) = &asked.author {
        search = search.by(parsed("author", author.parse::<Member>())?);
    }
    if let Some(from) = asked.from {
        search = search.sent_after(from);
    }
    if let Some(until) = asked.until {
        search = search.sent_before(until);
    }
    if asked.attachments {
        search = search.with_files();
    }
    if let Some(before) = asked.before {
        search = search.before(before);
    }
    Ok(Json(crate::search(user.member(), search).await?).into_response())
}

/// `GET /unread`: what the user hasn't read, as the bell counts it.
pub(crate) async fn unread<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Response> {
    Ok(Json(crate::unread_of(user.member()).await?).into_response())
}

/// How many people a search for whom to mention or add finds at most.
const PEOPLE_FOUND: usize = 20;

/// Whom to find.
#[laravel::query]
pub(crate) struct PeopleQuery {
    #[default]
    q: String,
}

/// `GET /people`: up to twenty people and agents whose names match, as the application's directory finds them.
pub(crate) async fn people<U: ChatUser>(
    user: Authenticated<U>,
    Query(asked): Query<PeopleQuery>,
) -> laravel::Result<Response> {
    let text = crate::search::searched(&asked.q)?;
    let found = super::application()
        .await?
        .find(user.member(), text, PEOPLE_FOUND)
        .await?;
    let found: Vec<Profiled> = found
        .into_iter()
        .map(|(member, profile)| Profiled::new(member, profile))
        .collect();
    Ok(Json(found).into_response())
}
