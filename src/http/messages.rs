//! The messages: reading pages and threads, sending with files, changing and deleting, reactions, pins and bookmarks,
//! the search, the unread count for the bell, and finding people to mention.

use laravel::db::{self, col};
use laravel::http::{Created, NoContent, UploadedFile};
use laravel::prelude::*;
use laravel::storage;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;

use super::shown::{Found, ShownMessage, ShownMessages, ShownThread};
use super::{Profiled, conversation_seen_by, member_of, parsed};
use crate::messages::{
    FILE_TOO_LARGE, MENTION_EVERYONE_NOT_ALLOWED, TOO_MANY_FILES, VOICE_DURATION_INVALID, VOICE_HAS_NO_TEXT,
    VOICE_NEEDS_ONE_RECORDING, VOICE_NOT_ALLOWED,
};
use crate::refused::{invalid, refused};
use crate::rows::MessageRow;
use crate::{
    Body, ChatAbility, ChatAccount, ChatUser, ClientRef, ConversationId, Emoji, FileName, Member, Message, MessageId,
    Messages, NewAttachment, NewMessage, Page, Search, Sent, Uploads,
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
    pub(crate) const fn page(&self) -> Page {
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
    Ok(Json(ShownMessages::from(
        crate::messages(id, user.member(), asked.page()).await?,
    ))
    .into_response())
}

/// `GET /messages/{message}/thread`: the message and a page of its replies.
pub(crate) async fn thread<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
    Query(asked): Query<PageQuery>,
) -> laravel::Result<Response> {
    Ok(Json(ShownThread::from(crate::thread(id, user.member(), asked.page()).await?)).into_response())
}

/// A message to send: its text, its files, or one recording as a voice message. Who sends it the route decides: the
/// signed-in user, or the member a signed address names.
#[laravel::input]
#[validate(anyone)]
pub(crate) struct NewMessageInput {
    /// Its text, as `CommonMark`.
    body: Option<String>,
    /// Its files, `files[]` in a form.
    files: Sometimes<Vec<UploadedFile>>,
    /// Whether the one file is a voice message.
    voice: Option<bool>,
    /// How long the voice message plays, in milliseconds.
    duration_ms: Option<u32>,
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
    let sent = sent(id, &*user, input.into()).await?;
    Ok(answered(sent))
}

/// `201` with a message just sent, `200` with one sent before under the same `client_ref`.
pub(crate) fn answered(sent: Sent) -> Response {
    let message = ShownMessage::from(sent.message);
    if sent.is_new {
        Created(message).into_response()
    } else {
        Json(message).into_response()
    }
}

/// A message to send, however it came: from a page, a signed address or a tool.
#[derive(Default)]
pub(crate) struct Outgoing {
    pub(crate) body: Option<String>,
    pub(crate) files: Vec<UploadedFile>,
    pub(crate) is_voice: bool,
    pub(crate) duration_ms: Option<u32>,
    pub(crate) thread_root: Option<MessageId>,
    pub(crate) client_ref: Option<String>,
}

impl From<NewMessageInput> for Outgoing {
    fn from(input: NewMessageInput) -> Self {
        Self {
            body: input.body,
            files: input.files.present().cloned().unwrap_or_default(),
            is_voice: input.voice == Some(true),
            duration_ms: input.duration_ms,
            thread_root: input.thread_root,
            client_ref: input.client_ref,
        }
    }
}

/// Sends `outgoing` to the conversation `id` as `actor`, with its files stored first: the message as sent, or as sent
/// before under the same `client_ref`. The files of a message that isn't sent are deleted again.
pub(crate) async fn sent(id: ConversationId, actor: &impl ChatAccount, outgoing: Outgoing) -> laravel::Result<Sent> {
    let uploaded = outgoing.files;
    let uploads = laravel::resolve::<Uploads>().await?;
    check_files(&uploaded, &uploads)?;
    let is_voice = outgoing.is_voice;
    if is_voice {
        if !actor.may(ChatAbility::UseVoice).await? {
            return Err(refused(VOICE_NOT_ALLOWED));
        }
        if uploaded.len() != 1 {
            return Err(invalid("files", VOICE_NEEDS_ONE_RECORDING));
        }
        if outgoing.body.is_some() {
            return Err(invalid("body", VOICE_HAS_NO_TEXT));
        }
    }
    if outgoing
        .duration_ms
        .is_some_and(|ms| !is_voice || !(1..=MAX_VOICE_MS).contains(&ms))
    {
        return Err(invalid("duration_ms", VOICE_DURATION_INVALID));
    }
    let body = outgoing
        .body
        .as_deref()
        .map(|text| parsed("body", Body::parse(text)))
        .transpose()?;
    if body.as_ref().is_some_and(Body::mentions_everyone) && !actor.may(ChatAbility::MentionEveryone).await? {
        return Err(refused(MENTION_EVERYONE_NOT_ALLOWED));
    }
    let client_ref = outgoing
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
        (true, _) => NewMessage::voice(match outgoing.duration_ms {
            Some(ms) => files[0].clone().lasting(ms),
            None => files[0].clone(),
        }),
        (false, Some(body)) => NewMessage::text(body).with_attachments(files.clone()),
        (false, None) => NewMessage::files(files.clone()),
    };
    if let Some(root) = outgoing.thread_root {
        message = message.in_thread_of(root);
    }
    if let Some(client_ref) = client_ref {
        message = message.with_client_ref(client_ref);
    }
    let sent = crate::send(id, actor.member(), message).await;
    if !sent.as_ref().is_ok_and(|sent| sent.is_new) {
        remove_stored(&files).await;
    }
    sent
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
    Ok(Json(ShownMessage::from(edited(id, &*user, request.parse()?).await?)).into_response())
}

/// `actor` changes the text of their message `id` into the one `input` holds.
pub(crate) async fn edited(id: MessageId, actor: &impl ChatAccount, input: EditInput) -> laravel::Result<Message> {
    let body = parsed("body", Body::parse(&input.body))?;
    if body.mentions_everyone() && !actor.may(ChatAbility::MentionEveryone).await? {
        return Err(refused(MENTION_EVERYONE_NOT_ALLOWED));
    }
    crate::edit(id, actor.member(), body).await
}

/// `DELETE /messages/{message}`: its author deletes the message, or a moderator who is a member of its conversation.
pub(crate) async fn destroy<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<MessageId>,
) -> laravel::Result<NoContent> {
    conversation_seen_by(id, user.member()).await?;
    deleted(id, &*user).await?;
    Ok(NoContent)
}

/// `actor` deletes the message `id`: their own, or another member's as a moderator.
pub(crate) async fn deleted(id: MessageId, actor: &impl ChatAccount) -> laravel::Result<()> {
    let author = db::table("chat_messages")
        .filter(col("id").eq(id))
        .first::<MessageRow>()
        .await?
        .and_then(|message| message.author());
    let moderates = author != Some(actor.member()) && actor.may(ChatAbility::Moderate).await?;
    if moderates {
        crate::delete_as_moderator(id, actor.member()).await
    } else {
        crate::delete(id, actor.member()).await
    }
}

/// The emoji of a reaction, as the path names it, or `422` under `emoji`.
pub(crate) async fn reaction_of(id: MessageId, member: Member, emoji: &str) -> laravel::Result<Emoji> {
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
    pub(crate) before: Option<MessageId>,
}

/// `GET /bookmarks`: a page of the user's bookmarks, the newest first.
pub(crate) async fn bookmarks<U: ChatUser>(
    user: Authenticated<U>,
    Query(asked): Query<OlderQuery>,
) -> laravel::Result<Response> {
    Ok(Json(Found::of(crate::bookmarks_of(user.member(), asked.before).await?).await?).into_response())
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
    Ok(Json(Found::of(found(user.member(), asked).await?).await?).into_response())
}

/// The messages `asked` searches for, among the conversations `member` is a member of.
pub(crate) async fn found(member: Member, asked: SearchQuery) -> laravel::Result<Messages> {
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
    crate::search(member, search).await
}

/// `GET /unread`: what the user hasn't read, as the bell counts it.
pub(crate) async fn unread<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Response> {
    Ok(Json(crate::unread_of(user.member()).await?).into_response())
}

/// The longest voice message, in milliseconds: an hour.
const MAX_VOICE_MS: u32 = 60 * 60 * 1000;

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
    Ok(Json(people_found(user.member(), &asked).await?).into_response())
}

/// Up to twenty people and agents whose names match `asked`, whom `viewer` may write to.
pub(crate) async fn people_found(viewer: Member, asked: &PeopleQuery) -> laravel::Result<Vec<Profiled>> {
    let text = crate::search::searched(&asked.q)?;
    let found = super::application().await?.find(viewer, text, PEOPLE_FOUND).await?;
    Ok(found
        .into_iter()
        .map(|(member, profile)| Profiled::new(member, profile))
        .collect())
}
