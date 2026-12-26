//! Opening conversations and changing who belongs to them.

use laravel::db::{self, Values, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::application::Application;
use crate::erasing::erase_if_abandoned;
use crate::events::MembersChanged;
use crate::locking::{
    ATTEMPTS, Opening, direct_key, hearing, lock_on_sqlite, locked, locked_for_opening, members_now, membership, now,
    still_open,
};
use crate::member::any_of;
use crate::messages::{DIRECT_MEMBERS_FIXED, DIRECT_WITH_ONESELF, ONLY_OWNERS, TOO_MANY_MEMBERS};
use crate::refused::{invalid, refused};
use crate::rows::{ConversationRow, MemberRow};
use crate::{Context, Conversation, ConversationId, ConversationKind, Member, Membership, MessageId, Role, Title};

/// The most members [`add_members`] and the opening of a conversation take at once.
pub const MAX_MEMBERS_AT_ONCE: usize = 500;

/// A group to open: its title, and who besides its owner belongs to it.
///
/// ```
/// use laravel_rust_chat::{Member, NewGroup, Title};
///
/// let group = NewGroup::new()
///     .titled(Title::parse("Launch")?)
///     .with_members([Member::Person(2), Member::Agent(1)]);
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, Default)]
#[must_use]
pub struct NewGroup {
    title: Option<Title>,
    members: Vec<Member>,
}

impl NewGroup {
    /// A group without a title and without members besides its owner.
    pub fn new() -> Self {
        Self::default()
    }

    /// The group with `title`; without one, a page names it after its members.
    pub fn titled(mut self, title: Title) -> Self {
        self.title = Some(title);
        self
    }

    /// The group with `members` besides its owner.
    pub fn with_members(mut self, members: impl IntoIterator<Item = Member>) -> Self {
        self.members.extend(members);
        self
    }
}

/// A channel to open: what it belongs to, its title and who besides its owner belongs to it.
///
/// ```
/// use laravel_rust_chat::{Context, Member, NewChannel};
///
/// let channel = NewChannel::of(Context::new("project", 12)?).with_members([Member::Person(2)]);
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct NewChannel {
    context: Option<Context>,
    title: Option<Title>,
    members: Vec<Member>,
    joins: bool,
}

impl NewChannel {
    /// The channel of `context`, one per context: the application names it after the context.
    pub const fn of(context: Context) -> Self {
        Self {
            context: Some(context),
            title: None,
            members: Vec::new(),
            joins: false,
        }
    }

    /// A channel of its own, with `title`.
    pub const fn titled(title: Title) -> Self {
        Self {
            context: None,
            title: Some(title),
            members: Vec::new(),
            joins: false,
        }
    }

    /// The channel with `title`, whether it has a context or not.
    pub fn with_title(mut self, title: Title) -> Self {
        self.title = Some(title);
        self
    }

    /// The channel with `members` besides its owner.
    pub fn with_members(mut self, members: impl IntoIterator<Item = Member>) -> Self {
        self.members.extend(members);
        self
    }

    /// Lets the one who opens the channel of a context join it when it is there already: for someone the application
    /// lets take part in the context, as [`ChatContext::may_open`](crate::ChatContext::may_open) says.
    pub const fn or_join(mut self) -> Self {
        self.joins = true;
        self
    }
}

/// The direct conversation of `one` and `other`, opened when it isn't there yet.
///
/// There is one per pair, whoever opens it and however many open it at the same time: the database keeps it unique.
///
/// It locks the one row all openings share first, then the conversation: call it first in a transaction of your own,
/// before anything there locks a conversation, or two transactions may wait for each other.
///
/// # Errors
///
/// - A validation error (`422`) under `member` when both are the same member.
/// - The database's error.
pub async fn open_direct(one: Member, other: Member) -> laravel::Result<Conversation> {
    if one == other {
        return Err(invalid("member", DIRECT_WITH_ONESELF));
    }
    let (lower, higher) = if one < other { (one, other) } else { (other, one) };
    let direct_key = direct_key(one, other);

    db::transaction_with_attempts(ATTEMPTS, async |_| {
        locked_for_opening(&Opening::Direct(direct_key.clone())).await?;
        let now = now()?;
        let inserted = db::table("chat_conversations")
            .insert_or_ignore(
                conversation_row(ConversationKind::Direct, None, now).set("direct_key", direct_key.as_str()),
            )
            .await?;
        let conversation: ConversationRow = db::table("chat_conversations")
            .filter(col("direct_key").eq(direct_key.as_str()))
            .lock_for_update()
            .sole()
            .await?;
        if inserted > 0 {
            join(
                conversation.id,
                &[(lower, Role::Member), (higher, Role::Member)],
                None,
                now,
            )
            .await?;
            members_changed(
                conversation.id,
                ConversationKind::Direct,
                vec![lower, higher],
                Vec::new(),
                None,
                How::Opened,
            )
            .await?;
        }
        conversation.into_conversation()
    })
    .await
}

/// Opens a group owned by `owner`.
///
/// # Errors
///
/// - A validation error (`422`) under `members` for more than [`MAX_MEMBERS_AT_ONCE`] members.
/// - The database's error.
pub async fn create_group(owner: Member, group: NewGroup) -> laravel::Result<Conversation> {
    let members = others(owner, &group.members)?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let now = now()?;
        let mut row = conversation_row(ConversationKind::Group, None, now);
        if let Some(title) = &group.title {
            row = row.set("title", title);
        }
        let id = ConversationId::new(db::table("chat_conversations").insert_get_id(row, "id").await?);
        opened(id, owner, &members, now).await
    })
    .await
}

/// The channel of `channel`'s context, opened and owned by `owner` when it isn't there yet; a channel without a
/// context is always a new one.
///
/// A context has one channel, however many open it at the same time. When it is there already, it stays as it is,
/// and only a member of it is given it, or one who [joins](NewChannel::or_join): add members to it with
/// [`add_members`].
///
/// The channel of a context locks the one row all openings share first, then the conversation: call it first in a
/// transaction of your own, before anything there locks a conversation, or two transactions may wait for each other.
///
/// # Errors
///
/// - `404` when the channel of the context is there and `owner` isn't a member of it, nor joins it.
/// - [`Refused`](crate::Refused) (`403`) when `owner` would join it but it was archived for everyone.
/// - A validation error (`422`) under `members` for more than [`MAX_MEMBERS_AT_ONCE`] members.
/// - The database's error.
pub async fn open_channel(owner: Member, channel: NewChannel) -> laravel::Result<Conversation> {
    let members = others(owner, &channel.members)?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        match &channel.context {
            Some(context) => locked_for_opening(&Opening::Context(context.clone())).await?,
            None => lock_on_sqlite(ConversationId::new(0)).await?,
        }
        let now = now()?;
        let mut row = conversation_row(ConversationKind::Channel, channel.context.as_ref(), now);
        if let Some(title) = &channel.title {
            row = row.set("title", title);
        }
        let Some(context) = &channel.context else {
            let id = ConversationId::new(db::table("chat_conversations").insert_get_id(row, "id").await?);
            return opened(id, owner, &members, now).await;
        };

        let inserted = db::table("chat_conversations").insert_or_ignore(row).await?;
        let conversation: ConversationRow = db::table("chat_conversations")
            .filter(col("context_kind").eq(context.kind()))
            .filter(col("context_id").eq(context.id()))
            .lock_for_update()
            .sole()
            .await?;
        if inserted == 0 {
            if channel.joins {
                admit(&conversation, owner, now).await?;
            } else {
                membership(conversation.id, owner).await?;
            }
            return conversation.into_conversation();
        }
        opened(conversation.id, owner, &members, now).await
    })
    .await
}

/// Lets `member` join the channel `conversation`, which belongs to a context.
///
/// It is for someone the application lets take part in the context, as
/// [`ChatContext::may_open`](crate::ChatContext::may_open) says. A member stays as they are; one who joins has read
/// what came before.
///
/// # Errors
///
/// - `404` when the conversation isn't there or isn't the channel of a context.
/// - [`Refused`](crate::Refused) (`403`) when `member` isn't a member of it and it was archived for everyone.
/// - The database's error.
pub async fn join_channel(conversation: ConversationId, member: Member) -> laravel::Result<Conversation> {
    join_channel_of_context(conversation, member, Ask::Nobody).await
}

/// Whom joining a channel asks first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    /// The caller asked the application itself.
    Nobody,
    /// The application, under the channel's lock: a sync that takes the member out after the change of the context
    /// either waits for the join and takes them out again, or came first, and the application says no.
    Application,
}

/// [`join_channel`], when `ask` lets them: `404` when the application doesn't.
pub(crate) async fn join_channel_of_context(
    conversation: ConversationId,
    member: Member,
    ask: Ask,
) -> laravel::Result<Conversation> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let context = match conversation.kind {
            ConversationKind::Channel => conversation.context()?,
            _ => None,
        };
        let Some(context) = context else {
            return Err(laravel::abort(404));
        };
        if ask == Ask::Application {
            let application = laravel::resolve::<Application>().await?;
            laravel::abort_unless(application.may_open(member, &context).await?, 404)?;
        }
        admit(&conversation, member, now()?).await?;
        conversation.into_conversation()
    })
    .await
}

/// Lets `member` join `conversation`, locked, as a member having read what came before, and tells of it; nothing for a
/// member already.
async fn admit(conversation: &ConversationRow, member: Member, now: Timestamp) -> laravel::Result<()> {
    let known: Option<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation.id))
        .filter(member.is_in_columns("member"))
        .first()
        .await?;
    if known.as_ref().is_some_and(|row| row.left_at.is_none()) {
        return Ok(());
    }
    still_open(conversation)?;
    match known {
        Some(row) => rejoin(&[row.id], conversation.last_message_id, now).await?,
        None => {
            join(
                conversation.id,
                &[(member, Role::Member)],
                conversation.last_message_id,
                now,
            )
            .await?;
        }
    }
    touch(conversation.id).await?;
    members_changed(
        conversation.id,
        conversation.kind,
        vec![member],
        Vec::new(),
        Some(member),
        How::Changed,
    )
    .await
}

/// Adds `members` to the conversation, as `by`, one of its owners. A member who left joins again; one who is a member
/// already stays as they are. Whoever joins has read what came before.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `by` isn't a member of it.
/// - [`Refused`](crate::Refused) (`403`) when `by` isn't an owner.
/// - A validation error (`422`) under `members` for a direct conversation, or for more than
///   [`MAX_MEMBERS_AT_ONCE`] members.
/// - The database's error.
pub async fn add_members(
    conversation: ConversationId,
    by: Member,
    members: impl IntoIterator<Item = Member>,
) -> laravel::Result<()> {
    put_in(conversation, by, members, ActingAs::Member).await
}

/// Adds `members` to the conversation, as [`add_members`] does, as `moderator`, who needn't own it.
///
/// The application lets only who may moderate do it, such as the host of a meeting whose conversation it is. A
/// moderator is a member of the conversation.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `moderator` isn't a member of it.
/// - A validation error (`422`) under `members` for a direct conversation, or for more than
///   [`MAX_MEMBERS_AT_ONCE`] members.
/// - The database's error.
pub async fn add_members_as_moderator(
    conversation: ConversationId,
    moderator: Member,
    members: impl IntoIterator<Item = Member>,
) -> laravel::Result<()> {
    put_in(conversation, moderator, members, ActingAs::Moderator).await
}

async fn put_in(
    conversation: ConversationId,
    by: Member,
    members: impl IntoIterator<Item = Member>,
    acting: ActingAs,
) -> laravel::Result<()> {
    let members = others(by, &members.into_iter().collect::<Vec<_>>())?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let by_row = membership(conversation.id, by).await?;
        match acting {
            ActingAs::Member => may_add_to(conversation.kind, &by_row)?,
            ActingAs::Moderator if conversation.kind == ConversationKind::Direct => {
                return Err(invalid("members", DIRECT_MEMBERS_FIXED));
            }
            ActingAs::Moderator => {}
        }
        still_open(&conversation)?;
        if members.is_empty() {
            return Ok(());
        }

        let known: Vec<MemberRow> = db::table("chat_members")
            .filter(col("conversation_id").eq(conversation.id))
            .filter(any_of(&members, "member"))
            .get()
            .await?;
        let returning: Vec<i64> = known
            .iter()
            .filter(|row| row.left_at.is_some())
            .map(|row| row.id)
            .collect();
        let new: Vec<(Member, Role)> = members
            .iter()
            .filter(|member| !known.iter().any(|row| row.member() == **member))
            .map(|member| (*member, Role::Member))
            .collect();
        let now = now()?;
        rejoin(&returning, conversation.last_message_id, now).await?;
        join(conversation.id, &new, conversation.last_message_id, now).await?;

        let added: Vec<Member> = known
            .iter()
            .filter(|row| row.left_at.is_some())
            .map(MemberRow::member)
            .chain(new.iter().map(|(member, _)| *member))
            .collect();
        if added.is_empty() {
            return Ok(());
        }
        touch(conversation.id).await?;
        let how = match acting {
            ActingAs::Member => How::Changed,
            ActingAs::Moderator => How::Moderated,
        };
        members_changed(conversation.id, conversation.kind, added, Vec::new(), Some(by), how).await
    })
    .await
}

/// Takes `member` out of the conversation, as `by`: an owner, or `member` themselves, who leaves.
///
/// Their messages stay; their draft, their settings and their bookmarks of its messages go. When the last owner
/// leaves, the member who joined first owns the conversation. When the last member leaves a group or a channel without
/// a context, nobody can bring anyone back into it: it goes whole, which the application hears of by
/// [`ConversationAbandoned`](crate::ConversationAbandoned).
///
/// # Errors
///
/// - `404` when the conversation isn't there, or `by` or `member` isn't a member of it.
/// - [`Refused`](crate::Refused) (`403`) when `by` is someone else than `member` and isn't an owner.
/// - A validation error (`422`) under `members` for a direct conversation.
/// - The database's error.
pub async fn remove_member(conversation: ConversationId, by: Member, member: Member) -> laravel::Result<()> {
    take_out(conversation, by, member, ActingAs::Member).await
}

/// Takes `member` out of the conversation, as [`remove_member`] does, as `moderator`, who needn't own it: the
/// application lets only who may moderate do it. A moderator is a member of the conversation.
///
/// # Errors
///
/// - `404` when the conversation isn't there, or `moderator` or `member` isn't a member of it.
/// - A validation error (`422`) under `members` for a direct conversation.
/// - The database's error.
pub async fn remove_member_as_moderator(
    conversation: ConversationId,
    moderator: Member,
    member: Member,
) -> laravel::Result<()> {
    take_out(conversation, moderator, member, ActingAs::Moderator).await
}

/// Who adds members to a conversation or takes one out: a member, who must own it unless they leave, or a moderator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActingAs {
    Member,
    Moderator,
}

async fn take_out(conversation: ConversationId, by: Member, member: Member, acting: ActingAs) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let by_row = membership(conversation.id, by).await?;
        if conversation.kind == ConversationKind::Direct {
            return Err(invalid("members", DIRECT_MEMBERS_FIXED));
        }
        if acting == ActingAs::Member && by != member && by_row.role != Role::Owner {
            return Err(refused(ONLY_OWNERS));
        }
        let leaving = membership(conversation.id, member).await?;
        let left_how = match acting {
            ActingAs::Moderator => LeftHow::ByModerator,
            ActingAs::Member if by == member => LeftHow::Themselves,
            ActingAs::Member => LeftHow::ByOwner,
        };
        leave(conversation.id, &leaving, left_how).await?;
        touch(conversation.id).await?;
        let how = match acting {
            ActingAs::Member => How::Changed,
            ActingAs::Moderator => How::Moderated,
        };
        members_changed(
            conversation.id,
            conversation.kind,
            Vec::new(),
            vec![member],
            Some(by),
            how,
        )
        .await?;
        erase_if_abandoned(&conversation).await.map(|_| ())
    })
    .await
}

/// Takes the member of `leaving` out of the conversation, locked: their messages stay; their draft, their settings and
/// their bookmarks of its messages go, and when they owned it, the member who joined first owns it.
pub(crate) async fn leave(conversation: ConversationId, leaving: &MemberRow, how: LeftHow) -> laravel::Result<()> {
    db::table("chat_members")
        .filter(col("id").eq(leaving.id))
        .update(values! {
            role: Role::Member,
            unread_count: 0,
            unread_replies: 0,
            unread_mentions: 0,
            is_pinned: false,
            draft: None::<String>,
            left_at: now()?,
            left_how: how,
        })
        .await?;
    let messages_here = db::table("chat_messages")
        .select(["id"])
        .filter(col("conversation_id").eq(conversation));
    db::table("chat_bookmarks")
        .filter(leaving.member().is_in_columns("member"))
        .filter(col("message_id").is_in(messages_here))
        .delete()
        .await?;
    if leaving.role == Role::Owner {
        hand_over(conversation).await?;
    }
    Ok(())
}

/// Makes the member who joined first the owner, when no owner is left.
pub(crate) async fn hand_over(conversation: ConversationId) -> laravel::Result<()> {
    let members = db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null());
    if members.clone().filter(col("role").eq(Role::Owner)).exists().await? {
        return Ok(());
    }
    let first: Option<i64> = members.order_by("joined_at").order_by("id").value("id").await?;
    if let Some(first) = first {
        db::table("chat_members")
            .filter(col("id").eq(first))
            .update(values! { role: Role::Owner })
            .await?;
    }
    Ok(())
}

/// The members of a new conversation besides `owner`, each once.
fn others(owner: Member, members: &[Member]) -> laravel::Result<Vec<Member>> {
    let mut others: Vec<Member> = members.iter().copied().filter(|member| *member != owner).collect();
    others.sort_unstable();
    others.dedup();
    if others.len() > MAX_MEMBERS_AT_ONCE {
        return Err(invalid("members", TOO_MANY_MEMBERS));
    }
    Ok(others)
}

/// The row of a new conversation.
fn conversation_row(kind: ConversationKind, context: Option<&Context>, now: Timestamp) -> Values {
    values! {
        kind: kind,
        context_kind: context.map(Context::kind),
        context_id: context.map(Context::id),
        last_activity_at: now,
        created_at: now,
        updated_at: now,
    }
}

/// Lets `owner` and `members` join the new conversation `id`, and tells of it.
async fn opened(
    id: ConversationId,
    owner: Member,
    members: &[Member],
    now: Timestamp,
) -> laravel::Result<Conversation> {
    let joining: Vec<(Member, Role)> = std::iter::once((owner, Role::Owner))
        .chain(members.iter().map(|member| (*member, Role::Member)))
        .collect();
    join(id, &joining, None, now).await?;
    let conversation: ConversationRow = db::table("chat_conversations").filter(col("id").eq(id)).sole().await?;
    members_changed(
        id,
        conversation.kind,
        joining.iter().map(|(member, _)| *member).collect(),
        Vec::new(),
        Some(owner),
        How::Opened,
    )
    .await?;
    conversation.into_conversation()
}

/// Lets the members of the rows `ids`, who left, join again as members, having read up to `read_up_to`.
pub(crate) async fn rejoin(ids: &[i64], read_up_to: Option<MessageId>, now: Timestamp) -> laravel::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    db::table("chat_members")
        .filter(col("id").is_in(ids))
        .update(values! {
            role: Role::Member,
            last_read_message_id: read_up_to,
            unread_count: 0,
            unread_replies: 0,
            unread_mentions: 0,
            joined_at: now,
            left_at: None::<Timestamp>,
            left_how: None::<LeftHow>,
        })
        .await?;
    Ok(())
}

/// Lets `members` join the conversation, having read up to `read_up_to`.
pub(crate) async fn join(
    conversation: ConversationId,
    members: &[(Member, Role)],
    read_up_to: Option<MessageId>,
    now: Timestamp,
) -> laravel::Result<()> {
    if members.is_empty() {
        return Ok(());
    }
    let rows: Vec<Values> = members
        .iter()
        .map(|(member, role)| {
            values! {
                conversation_id: conversation,
                member_kind: member.kind(),
                member_id: member.id(),
                role: *role,
                last_read_message_id: read_up_to,
                joined_at: now,
            }
        })
        .collect();
    db::table("chat_members").insert(rows).await?;
    Ok(())
}

/// Marks a change of the conversation's own row or its members.
pub(crate) async fn touch(conversation: ConversationId) -> laravel::Result<()> {
    db::table("chat_conversations")
        .filter(col("id").eq(conversation))
        .update(values! { updated_at: now()? })
        .await?;
    Ok(())
}

/// Makes the message `id`, sent `now`, the conversation's newest.
pub(crate) async fn now_newest(conversation: ConversationId, id: MessageId, now: Timestamp) -> laravel::Result<()> {
    db::table("chat_conversations")
        .filter(col("id").eq(conversation))
        .update(values! { last_message_id: id, last_activity_at: now, updated_at: now })
        .await?;
    Ok(())
}

/// A conversation as one of its members sees it: with their place in it and who else belongs to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatPresent"))]
pub struct Present {
    /// The conversation.
    pub conversation: Conversation,
    /// The viewer's place in it.
    pub membership: Membership,
    /// Its active members, the viewer among them, in the order they joined.
    pub members: Vec<Member>,
}

/// The conversation `id` as `viewer` sees it, in two queries.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `viewer` isn't a member of it.
/// - The database's error.
pub async fn conversation(id: ConversationId, viewer: Member) -> laravel::Result<Present> {
    let conversation: ConversationRow = db::table("chat_conversations")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    let rows: Vec<MemberRow> = db::table("chat_members")
        .filter(col("conversation_id").eq(id))
        .filter(col("left_at").is_null())
        .order_by(col("joined_at").asc())
        .order_by(col("id").asc())
        .get()
        .await?;
    let members = rows.iter().map(MemberRow::member).collect();
    let membership = rows
        .into_iter()
        .find(|row| row.member() == viewer)
        .or_abort(404)?
        .into_membership();
    Ok(Present {
        conversation: conversation.into_conversation()?,
        membership,
        members,
    })
}

/// The context the conversation `id` belongs to, when it is the channel of one.
///
/// # Errors
///
/// - `404` when the conversation isn't there.
/// - The database's error.
pub async fn context_of(id: ConversationId) -> laravel::Result<Option<Context>> {
    let conversation: ConversationRow = db::table("chat_conversations")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    Ok(conversation.into_conversation()?.context)
}

/// How a member left a conversation, kept with their membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
pub(crate) enum LeftHow {
    /// They left themselves.
    #[serde(rename = "self")]
    Themselves,
    /// An owner took them out.
    #[serde(rename = "owner")]
    ByOwner,
    /// A moderator took them out.
    #[serde(rename = "moderator")]
    ByModerator,
    /// The channel followed its context, which they no longer take part in: the only ones it brings back.
    #[serde(rename = "sync")]
    BySync,
    /// Their account is gone: [`forget_member`](crate::forget_member) took them out, and nothing brings them back.
    #[serde(rename = "forgotten")]
    Forgotten,
}

/// How the members of a conversation changed, as [`MembersChanged`] tells it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// The conversation was opened.
    Opened,
    /// Members joined or were added, left or were taken out by an owner, or the channel followed its context.
    Changed,
    /// A moderator took a member out.
    Moderated,
}

/// Tells of members who joined or left: the members after the change hear of it, and so do who left, so that their
/// list lets the conversation go; all of them only as far as they may hear at all.
pub(crate) async fn members_changed(
    conversation: ConversationId,
    kind: ConversationKind,
    added: Vec<Member>,
    removed: Vec<Member>,
    by: Option<Member>,
    how: How,
) -> laravel::Result<()> {
    let recipients = hearing(
        members_now(conversation)
            .await?
            .into_iter()
            .chain(removed.iter().copied())
            .collect(),
    )
    .await?;
    #[cfg(feature = "webhooks")]
    crate::webhooks::members_changed(conversation, &added, &removed).await?;
    MembersChanged {
        conversation_id: conversation,
        kind,
        added,
        removed,
        by,
        opened: how == How::Opened,
        by_moderator: how == How::Moderated,
        recipients,
    }
    .dispatch()
    .await
}

/// Whether `by` may add members to the conversation `id`, asked before anything else about the change: `404` when they
/// aren't a member, `422` for a direct conversation, `403` when they aren't an owner.
pub(crate) async fn may_add_members(id: ConversationId, by: Member) -> laravel::Result<()> {
    let by_row = membership(id, by).await?;
    let kind: ConversationKind = db::table("chat_conversations")
        .filter(col("id").eq(id))
        .value("kind")
        .await?
        .or_abort(404)?;
    may_add_to(kind, &by_row)
}

fn may_add_to(kind: ConversationKind, by: &MemberRow) -> laravel::Result<()> {
    if kind == ConversationKind::Direct {
        return Err(invalid("members", DIRECT_MEMBERS_FIXED));
    }
    if by.role != Role::Owner {
        return Err(refused(ONLY_OWNERS));
    }
    Ok(())
}
