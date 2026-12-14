//! `/conversations`: the list, opening and creating conversations, one conversation, joining the channel of a context,
//! the member's settings and draft, the members, reading, typing and the pinned messages.

use laravel::broadcast;
use laravel::http::{Created, NoContent};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

use super::{Profiled, application, member_of, parsed};
use crate::events::Typing;
use crate::locking::{membership, recipients};
use crate::messages::{CHANNEL_NEEDS_TITLE, CONTEXT_KIND_INVALID};
use crate::refused::invalid;
use crate::{
    ChatAbility, ChatUser, Context, ContextLink, ConversationId, Draft, Listed, Member, MessageId, NewChannel,
    NewGroup, Notify, Preferences, Present, Role, Shelf, Title,
};

/// Which page of the list: the archive or not, and after which conversation.
#[laravel::query]
pub(crate) struct ListQuery {
    /// The conversations the member put away instead of the list.
    #[default]
    archive: bool,
    /// The last conversation of the page before, with `after_activity`.
    after: Option<ConversationId>,
    /// When the last conversation of the page before was last active.
    after_activity: Option<Timestamp>,
}

/// `GET /conversations`: a page of the user's conversations, the most recently active first.
pub(crate) async fn index<U: ChatUser>(
    user: Authenticated<U>,
    Query(asked): Query<ListQuery>,
) -> laravel::Result<Json<Vec<Listed>>> {
    let mut shelf = if asked.archive {
        Shelf::archive()
    } else {
        Shelf::inbox()
    };
    if let (Some(id), Some(at)) = (asked.after, asked.after_activity) {
        shelf = shelf.after_activity(at, id);
    }
    Ok(Json(crate::conversations_of(user.member(), shelf).await?))
}

/// Whom to write to.
#[laravel::input]
pub(crate) struct DirectInput {
    /// The other member, such as `p:12`.
    #[validate(required)]
    member: String,
}

/// `POST /directs`: the direct conversation of the user and another member, opened if it isn't there yet.
pub(crate) async fn store_direct<U: ChatUser>(user: Authenticated<U>, request: Request) -> laravel::Result<Response> {
    let DirectInput { member } = request.parse()?;
    let other = parsed("member", member.parse::<Member>())?;
    application()
        .await?
        .check_reachable("member", user.member(), &[other])
        .await?;
    let conversation = crate::open_direct(user.member(), other).await?;
    Ok(Json(conversation).into_response())
}

/// A group or a channel to create.
#[laravel::input]
pub(crate) struct NewConversationInput {
    /// Its title.
    title: Option<String>,
    /// Its members besides the user, such as `p:12`.
    members: Option<Vec<String>>,
    /// The kind of the context a channel belongs to, such as `project`.
    context_kind: Option<String>,
    /// The key of the context a channel belongs to.
    context_id: Option<i64>,
}

impl NewConversationInput {
    fn members(&self) -> laravel::Result<Vec<Member>> {
        members_of(self.members.as_deref().unwrap_or_default())
    }

    /// The context the input names, if any; `422` under `context_kind` for half of one or a kind that is none.
    fn context(&self) -> laravel::Result<Option<Context>> {
        match (&self.context_kind, self.context_id) {
            (None, None) => Ok(None),
            (Some(kind), Some(id)) => parsed("context_kind", Context::new(kind, id)).map(Some),
            _ => Err(invalid("context_kind", CONTEXT_KIND_INVALID)),
        }
    }
}

/// `POST /groups`: a new group the user owns.
pub(crate) async fn store_group<U: ChatUser>(user: Authenticated<U>, request: Request) -> laravel::Result<Response> {
    let input: NewConversationInput = request.parse()?;
    let members = input.members()?;
    application()
        .await?
        .check_reachable("members", user.member(), &members)
        .await?;
    let mut group = NewGroup::new().with_members(members);
    if let Some(title) = title_of(input.title.as_deref())? {
        group = group.titled(title);
    }
    Ok(Created(crate::create_group(user.member(), group).await?).into_response())
}

/// `POST /channels`: a new channel the user owns, or the channel of a context, which the user joins when it is there
/// already. The application says whether they may, and who besides them takes part in the context.
pub(crate) async fn store_channel<U: ChatUser>(user: Authenticated<U>, request: Request) -> laravel::Result<Response> {
    let input: NewConversationInput = request.parse()?;
    let context = input.context()?;
    let application = application().await?;
    if let Some(context) = &context {
        laravel::abort_unless(application.may_open(user.member(), context).await?, 403)?;
    }
    let mut members = input.members()?;
    let title = title_of(input.title.as_deref())?;
    application.check_reachable("members", user.member(), &members).await?;
    let mut channel = match context {
        Some(context) => {
            members.extend(application.members_of(&context).await?);
            members.retain(|member| *member != user.member());
            NewChannel::of(context).or_join()
        }
        None => match title.clone() {
            Some(title) => NewChannel::titled(title),
            None => return Err(invalid("title", CHANNEL_NEEDS_TITLE)),
        },
    };
    if let Some(title) = title {
        channel = channel.with_title(title);
    }
    let conversation = crate::open_channel(user.member(), channel.with_members(members)).await?;
    Ok(Created(conversation).into_response())
}

/// A conversation with its members' profiles, in the order they joined, and its context, as the application shows
/// them.
#[derive(Serialize)]
pub(crate) struct Shown {
    #[serde(flatten)]
    present: Present,
    profiles: Vec<Profiled>,
    context_link: Option<ContextLink>,
}

/// `GET /conversations/{conversation}`: the conversation, the user's place in it, its members with their profiles,
/// and its context.
pub(crate) async fn show<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Json<Shown>> {
    let present = crate::conversation(id, user.member()).await?;
    let application = application().await?;
    let mut profiles = application.profiles(&present.members).await?;
    let profiles = present
        .members
        .iter()
        .filter_map(|member| Some(Profiled::new(*member, profiles.remove(member)?)))
        .collect();
    let context_link = match &present.conversation.context {
        Some(context) => application
            .describe(std::slice::from_ref(context))
            .await?
            .remove(context),
        None => None,
    };
    Ok(Json(Shown {
        present,
        profiles,
        context_link,
    }))
}

/// `POST /conversations/{conversation}/join`: the user joins the channel of a context, when the application lets them
/// take part in the context; `404` for any other conversation, as for one they may not see.
pub(crate) async fn join<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Response> {
    let context = crate::context_of(id).await?.or_abort(404)?;
    laravel::abort_unless(application().await?.may_open(user.member(), &context).await?, 404)?;
    Ok(Json(crate::join_channel(id, user.member()).await?).into_response())
}

/// The user's settings for a conversation; what the request leaves out stays as it is.
#[laravel::input]
pub(crate) struct PreferencesInput {
    /// What they are notified of: `all`, `mentions` or `none`.
    notify: Sometimes<Notify>,
    /// Until when they hear nothing of it; empty to hear of it again.
    muted_until: Sometimes<Option<Timestamp>>,
    /// Whether it stays at the top of their list.
    is_pinned: Sometimes<bool>,
    /// Whether it is put away in their archive.
    is_archived: Sometimes<bool>,
}

/// `PUT /conversations/{conversation}/preferences`: changes the user's settings for the conversation.
pub(crate) async fn update_preferences<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<Response> {
    member_of(id, user.member()).await?;
    let input: PreferencesInput = request.parse()?;
    let mut preferences = Preferences::new();
    if let Some(notify) = input.notify.present().copied() {
        preferences = preferences.notify(notify);
    }
    match input.muted_until.present().copied() {
        Some(Some(until)) => preferences = preferences.muted_until(until),
        Some(None) => preferences = preferences.unmuted(),
        None => {}
    }
    match input.is_pinned.present().copied() {
        Some(true) => preferences = preferences.pinned(),
        Some(false) => preferences = preferences.unpinned(),
        None => {}
    }
    match input.is_archived.present().copied() {
        Some(true) => preferences = preferences.archived(),
        Some(false) => preferences = preferences.unarchived(),
        None => {}
    }
    Ok(Json(crate::set_preferences(id, user.member(), preferences).await?).into_response())
}

/// What the user started writing.
#[laravel::input]
pub(crate) struct DraftInput {
    /// The text; empty to throw the draft away.
    draft: Option<String>,
}

/// `PUT /conversations/{conversation}/draft`: keeps what the user started writing in the conversation.
pub(crate) async fn update_draft<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<Response> {
    member_of(id, user.member()).await?;
    let DraftInput { draft } = request.parse()?;
    let draft = draft.map(|text| parsed("draft", Draft::parse(&text))).transpose()?;
    Ok(Json(crate::save_draft(id, user.member(), draft).await?).into_response())
}

/// Whom to add.
#[laravel::input]
pub(crate) struct MembersInput {
    /// The members to add, such as `p:12`.
    #[validate(required)]
    members: Vec<String>,
}

/// `POST /conversations/{conversation}/members`: an owner adds members.
pub(crate) async fn store_members<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<NoContent> {
    crate::conversations::may_add_members(id, user.member()).await?;
    let MembersInput { members } = request.parse()?;
    let members = members_of(&members)?;
    application()
        .await?
        .check_reachable("members", user.member(), &members)
        .await?;
    crate::add_members(id, user.member(), members).await?;
    Ok(NoContent)
}

/// `DELETE /conversations/{conversation}/members/{member}`: the user leaves, an owner takes a member out, or a
/// moderator who is a member does.
pub(crate) async fn destroy_member<U: ChatUser>(
    user: Authenticated<U>,
    Params((id, member)): Params<(ConversationId, String)>,
) -> laravel::Result<NoContent> {
    let own = membership(id, user.member()).await?;
    let member = member.parse::<Member>().ok().or_abort(404)?;
    let moderates = member != user.member() && own.role != Role::Owner && user.may(ChatAbility::Moderate).await?;
    if moderates {
        crate::remove_member_as_moderator(id, user.member(), member).await?;
    } else {
        crate::remove_member(id, user.member(), member).await?;
    }
    Ok(NoContent)
}

/// Up to which message the user read.
#[laravel::input]
pub(crate) struct ReadInput {
    #[validate(required)]
    up_to: MessageId,
}

/// `PUT /conversations/{conversation}/read`: marks the conversation read up to a message.
pub(crate) async fn update_read<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<Response> {
    member_of(id, user.member()).await?;
    let ReadInput { up_to } = request.parse()?;
    Ok(Json(crate::mark_read(id, user.member(), up_to).await?).into_response())
}

/// `POST /conversations/{conversation}/typing`: tells the other members that the user is typing, with the user as the
/// session names them, so nobody types in someone else's name; nothing is kept.
pub(crate) async fn store_typing<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<NoContent> {
    let typing = user.member();
    member_of(id, typing).await?;
    let others = recipients(id)
        .await?
        .into_iter()
        .filter(|member| *member != typing)
        .collect();
    broadcast::event(Typing {
        conversation_id: id,
        member: typing,
        recipients: others,
    })
    .await?;
    Ok(NoContent)
}

/// `GET /conversations/{conversation}/pins`: the conversation's pinned messages.
pub(crate) async fn pins<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Response> {
    Ok(Json(crate::pins_of(id, user.member()).await?).into_response())
}

/// The members `texts` name, or `422` under `members` for one that names none.
fn members_of(texts: &[String]) -> laravel::Result<Vec<Member>> {
    texts.iter().map(|text| parsed("members", text.parse())).collect()
}

/// The title `text` holds, if any, or `422` under `title`.
fn title_of(text: Option<&str>) -> laravel::Result<Option<Title>> {
    text.map(|text| parsed("title", Title::parse(text))).transpose()
}
