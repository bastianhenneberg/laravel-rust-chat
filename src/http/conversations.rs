//! `/conversations`: the list, opening and creating conversations, one conversation, joining the channel of a context,
//! the member's settings and draft, the members, reading, typing and the pinned messages.

use laravel::broadcast;
use laravel::db;
use laravel::http::{Created, NoContent};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

use super::shown::{ShownMessage, profiled};
use super::{Profiled, application, member_of, parsed};
use crate::conversations::Ask;
use crate::events::Typing;
use crate::locking::{ATTEMPTS, Opening, locked_for_opening, membership, recipients};
use crate::messages::{CHANNEL_NEEDS_TITLE, CONTEXT_KIND_INVALID};
use crate::refused::invalid;
use crate::{
    ChatAbility, ChatAccount, ChatUser, Context, ContextLink, Conversation, ConversationId, Draft, Listed, Member,
    Membership, MessageId, NewChannel, NewGroup, Notify, Preferences, Present, Role, Shelf, Title,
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
    Ok(Json(listed(user.member(), asked).await?))
}

/// The page of `member`'s conversations that `asked` names.
pub(crate) async fn listed(member: Member, asked: ListQuery) -> laravel::Result<Vec<Listed>> {
    let mut shelf = if asked.archive {
        Shelf::archive()
    } else {
        Shelf::inbox()
    };
    if let (Some(id), Some(at)) = (asked.after, asked.after_activity) {
        shelf = shelf.after_activity(at, id);
    }
    crate::conversations_of(member, shelf).await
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
    Ok(Json(opened_direct(user.member(), request.parse()?).await?).into_response())
}

/// The direct conversation of `member` and the one `input` names, opened if it isn't there yet.
pub(crate) async fn opened_direct(member: Member, input: DirectInput) -> laravel::Result<Conversation> {
    let other = parsed("member", input.member.parse::<Member>())?;
    application().await?.check_reachable("member", member, &[other]).await?;
    crate::open_direct(member, other).await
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
    Ok(Created(created_group(user.member(), request.parse()?).await?).into_response())
}

/// A new group `owner` owns, as `input` describes it.
pub(crate) async fn created_group(owner: Member, input: NewConversationInput) -> laravel::Result<Conversation> {
    let members = input.members()?;
    application().await?.check_reachable("members", owner, &members).await?;
    let mut group = NewGroup::new().with_members(members);
    if let Some(title) = title_of(input.title.as_deref())? {
        group = group.titled(title);
    }
    crate::create_group(owner, group).await
}

/// `POST /channels`: a new channel the user owns, or the channel of a context, which the user joins when it is there
/// already. The application says whether they may, and who besides them takes part in the context.
pub(crate) async fn store_channel<U: ChatUser>(user: Authenticated<U>, request: Request) -> laravel::Result<Response> {
    let input: NewConversationInput = request.parse()?;
    let owner = user.member();
    // The opening's lock first, as the MCP tool takes it: whether the user may open the channel, and who takes part in
    // the context, are then read as they are when it opens, and a sync after a change of the context waits for it.
    let opening = input.context()?.map(Opening::Context);
    let channel = Box::pin(db::transaction_with_attempts(ATTEMPTS, async |_| {
        if let Some(opening) = &opening {
            locked_for_opening(opening).await?;
        }
        opened_channel(owner, &input).await
    }))
    .await?;
    Ok(Created(channel).into_response())
}

/// A new channel `owner` owns, or the channel of the context `input` names, which `owner` joins when it is there
/// already.
pub(crate) async fn opened_channel(owner: Member, input: &NewConversationInput) -> laravel::Result<Conversation> {
    let context = input.context()?;
    let application = application().await?;
    if let Some(context) = &context {
        laravel::abort_unless(application.may_open(owner, context).await?, 403)?;
    }
    let mut members = input.members()?;
    let title = title_of(input.title.as_deref())?;
    application.check_reachable("members", owner, &members).await?;
    let mut channel = match context {
        Some(context) => {
            members.extend(application.members_of(&context).await?);
            members.retain(|member| *member != owner);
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
    crate::open_channel(owner, channel.with_members(members)).await
}

/// A conversation with its members' profiles, in the order they joined, and its context, as the application shows
/// them.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatShown"))]
pub(crate) struct Shown {
    #[serde(flatten)]
    #[cfg_attr(feature = "typescript", ts(flatten))]
    present: Present,
    profiles: Vec<Profiled>,
    context_link: Option<ContextLink>,
}

impl Shown {
    /// The conversation's active members.
    #[cfg(feature = "ui")]
    pub(crate) fn members(&self) -> &[Member] {
        &self.present.members
    }
}

/// `GET /conversations/{conversation}`: the conversation, the user's place in it, its members with their profiles,
/// and its context. With the feature `ui`, [`pages::show`](super::pages::show) answers instead, with this for JSON.
#[cfg(not(feature = "ui"))]
pub(crate) async fn show<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Json<Shown>> {
    Ok(Json(shown(id, user.member()).await?))
}

/// The conversation `id` as `viewer` sees it, with its members' profiles and its context.
pub(crate) async fn shown(id: ConversationId, viewer: Member) -> laravel::Result<Shown> {
    let present = crate::conversation(id, viewer).await?;
    let profiles = profiled(&present.members).await?;
    let context_link = match &present.conversation.context {
        Some(context) => application()
            .await?
            .describe(std::slice::from_ref(context))
            .await?
            .remove(context),
        None => None,
    };
    Ok(Shown {
        present,
        profiles,
        context_link,
    })
}

/// `POST /conversations/{conversation}/join`: the user joins the channel of a context, when the application lets them
/// take part in the context; `404` for any other conversation, as for one they may not see.
pub(crate) async fn join<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Response> {
    Ok(Json(joined(id, user.member()).await?).into_response())
}

/// `member` joins the channel of a context `id`, when the application lets them take part in the context; `404` for
/// any other conversation.
pub(crate) async fn joined(id: ConversationId, member: Member) -> laravel::Result<Conversation> {
    crate::conversations::join_channel_of_context(id, member, Ask::Application).await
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
    Ok(Json(preferred(id, user.member(), request.parse()?).await?).into_response())
}

/// `member`'s settings for the conversation `id`, changed as `input` says.
pub(crate) async fn preferred(
    id: ConversationId,
    member: Member,
    input: PreferencesInput,
) -> laravel::Result<Membership> {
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
    crate::set_preferences(id, member, preferences).await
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
    Ok(Json(drafted(id, user.member(), request.parse()?).await?).into_response())
}

/// Keeps the draft `input` holds as `member`'s in the conversation `id`.
pub(crate) async fn drafted(id: ConversationId, member: Member, input: DraftInput) -> laravel::Result<()> {
    let draft = input
        .draft
        .map(|text| parsed("draft", Draft::parse(&text)))
        .transpose()?;
    crate::save_draft(id, member, draft).await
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
    added(id, user.member(), request.parse()?).await?;
    Ok(NoContent)
}

/// `owner` adds the members `input` names to the conversation `id`.
pub(crate) async fn added(id: ConversationId, owner: Member, input: MembersInput) -> laravel::Result<()> {
    let members = members_of(&input.members)?;
    application().await?.check_reachable("members", owner, &members).await?;
    crate::add_members(id, owner, members).await
}

/// `DELETE /conversations/{conversation}/members/{member}`: the user leaves, an owner takes a member out, or a
/// moderator who is a member does.
pub(crate) async fn destroy_member<U: ChatUser>(
    user: Authenticated<U>,
    Params((id, member)): Params<(ConversationId, String)>,
) -> laravel::Result<NoContent> {
    let own = membership(id, user.member()).await?;
    let member = member.parse::<Member>().ok().or_abort(404)?;
    removed(id, &*user, own.role, member).await?;
    Ok(NoContent)
}

/// `actor`, a member of the conversation `id` as `role`, takes `member` out: themselves, as an owner, or as a
/// moderator.
pub(crate) async fn removed(
    id: ConversationId,
    actor: &impl ChatAccount,
    role: Role,
    member: Member,
) -> laravel::Result<()> {
    let moderates = member != actor.member() && role != Role::Owner && actor.may(ChatAbility::Moderate).await?;
    if moderates {
        crate::remove_member_as_moderator(id, actor.member(), member).await
    } else {
        crate::remove_member(id, actor.member(), member).await
    }
}

/// `PUT /conversations/{conversation}/archive`: archives the group or channel for everyone, as its owner or as a
/// moderator.
pub(crate) async fn store_archive<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Json<Conversation>> {
    let own = membership(id, user.member()).await?;
    Ok(Json(archived(id, &*user, own.role).await?))
}

/// `DELETE /conversations/{conversation}/archive`: brings the group or channel back for everyone, as its owner or as a
/// moderator.
pub(crate) async fn destroy_archive<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Json<Conversation>> {
    let own = membership(id, user.member()).await?;
    Ok(Json(unarchived(id, &*user, own.role).await?))
}

/// `actor`, a member of the conversation `id` as `role`, archives it for everyone: as an owner, or as a moderator.
pub(crate) async fn archived(
    id: ConversationId,
    actor: &impl ChatAccount,
    role: Role,
) -> laravel::Result<Conversation> {
    if role != Role::Owner && actor.may(ChatAbility::Moderate).await? {
        crate::archive_as_moderator(id, actor.member()).await
    } else {
        crate::archive(id, actor.member()).await
    }
}

/// `actor`, a member of the conversation `id` as `role`, brings it back for everyone: as an owner, or as a moderator.
pub(crate) async fn unarchived(
    id: ConversationId,
    actor: &impl ChatAccount,
    role: Role,
) -> laravel::Result<Conversation> {
    if role != Role::Owner && actor.may(ChatAbility::Moderate).await? {
        crate::unarchive_as_moderator(id, actor.member()).await
    } else {
        crate::unarchive(id, actor.member()).await
    }
}

/// `DELETE /conversations/{conversation}`: deletes the group or channel for everyone, as a moderator.
pub(crate) async fn destroy<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<NoContent> {
    crate::delete_conversation(id, user.member()).await?;
    Ok(NoContent)
}

/// Up to which message the user read.
#[laravel::input]
pub(crate) struct ReadInput {
    #[validate(required)]
    pub(crate) up_to: MessageId,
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
    member_of(id, user.member()).await?;
    typed(id, user.member()).await?;
    Ok(NoContent)
}

/// Tells the other members of the conversation `id` that `typing` is typing.
pub(crate) async fn typed(id: ConversationId, typing: Member) -> laravel::Result<()> {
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
    Ok(())
}

/// `GET /conversations/{conversation}/pins`: the conversation's pinned messages.
pub(crate) async fn pins<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
) -> laravel::Result<Response> {
    let pins = crate::pins_of(id, user.member()).await?;
    Ok(Json(pins.into_iter().map(ShownMessage::from).collect::<Vec<_>>()).into_response())
}

/// The members `texts` name, or `422` under `members` for one that names none.
fn members_of(texts: &[String]) -> laravel::Result<Vec<Member>> {
    texts.iter().map(|text| parsed("members", text.parse())).collect()
}

/// The title `text` holds, if any, or `422` under `title`.
fn title_of(text: Option<&str>) -> laravel::Result<Option<Title>> {
    text.map(|text| parsed("title", Title::parse(text))).transpose()
}
