//! What the application answers for the chat: who may do what, who the members are, what a context is, and where a
//! new message is announced besides the chat's own channels.

use std::collections::HashMap;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::auth::Authenticatable;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::messages::MEMBER_UNREACHABLE;
use crate::refused::invalid;
use crate::rows::MemberRow;
use crate::{Context, ConversationId, Member, Message, MessageId, Notify};

/// What someone may do in the chat; the application answers it in [`ChatAccount::may`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatAbility"))]
#[non_exhaustive]
pub enum ChatAbility {
    /// Use the chat at all: read and write in their conversations, open direct conversations.
    Use,
    /// Create groups.
    CreateGroups,
    /// Open channels.
    CreateChannels,
    /// Mention everyone of a conversation at once with `<@all>`.
    MentionEveryone,
    /// Delete others' messages and take members out, in the conversations they are a member of.
    Moderate,
    /// Send voice messages.
    UseVoice,
    /// Export their own messages, files and settings, for their right of access and to data portability.
    Export,
}

/// Whoever acts in the chat: a person signed in, or an AI agent through MCP, as a member of conversations, who may do
/// what the application says.
pub trait ChatAccount: Send + Sync {
    /// Who acts, as a member of conversations.
    fn member(&self) -> Member;

    /// Whether the account may do `ability`.
    ///
    /// It runs under the lock all openings share when the MCP tools `chat_direct_open` and `chat_channel_open` call it:
    /// keep it fast.
    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send;
}

impl<A: ChatAccount + ?Sized> ChatAccount for &A {
    fn member(&self) -> Member {
        (**self).member()
    }

    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        (**self).may(ability)
    }
}

/// The application's account, as the chat's routes see it: a person who signs in, and through it, the accounts a
/// signed address may name, people and agents alike.
///
/// ```ignore
/// impl ChatAccount for User {
///     fn member(&self) -> Member {
///         Member::Person(self.id)
///     }
///
///     async fn may(&self, ability: ChatAbility) -> laravel::Result<bool> {
///         self.has_permission(match ability { ChatAbility::Use => "chat.use", /* … */ }).await
///     }
/// }
///
/// impl ChatUser for User {
///     type Account = User;
///
///     async fn account(member: Member) -> laravel::Result<Option<User>> {
///         match member {
///             Member::Person(id) => User::query().find(id).await,
///             _ => Ok(None),
///         }
///     }
/// }
/// ```
pub trait ChatUser: ChatAccount + Authenticatable<Id = i64> {
    /// Who may act at a signed address and through the MCP tools: the user itself, or, in an application with AI
    /// agents, a type that is either.
    type Account: ChatAccount;

    /// The account `member` names, when it is there. The chat asks for it where no session names the account: at a
    /// signed address, which asks the account again what it may do when it is used.
    fn account(member: Member) -> impl Future<Output = laravel::Result<Option<Self::Account>>> + Send;
}

/// How the application shows a member: their name and, if they have one, the address of their picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatProfile"))]
pub struct Profile {
    /// The name shown for them.
    pub name: String,
    /// The address of their picture.
    pub avatar_url: Option<String>,
}

impl Profile {
    /// A member called `name`, without a picture.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            avatar_url: None,
        }
    }

    /// The profile with the picture at `url`.
    #[must_use]
    pub fn with_avatar(mut self, url: impl Into<String>) -> Self {
        self.avatar_url = Some(url.into());
        self
    }
}

/// The people and agents of the application, as the chat shows and finds them. Give it to the chat with
/// [`ChatServiceProvider::directory`](crate::ChatServiceProvider::directory); without one, members are shown by their
/// keys and nobody is found.
pub trait ChatDirectory: Send + Sync + 'static {
    /// The profiles of `members`, all in one go; a member without one is left out.
    fn profiles(&self, members: &[Member]) -> impl Future<Output = laravel::Result<HashMap<Member, Profile>>> + Send;

    /// Up to `limit` people and agents whose names match `text`, who `viewer` may write to: for choosing whom to
    /// mention or to add.
    fn search(
        &self,
        viewer: Member,
        text: &str,
        limit: usize,
    ) -> impl Future<Output = laravel::Result<Vec<(Member, Profile)>>> + Send;

    /// Which of `members` `by` may bring into a conversation, all in one go: people who are there and not barred, and
    /// agents `by` may use. Whoever it leaves out the route refuses, before anything is written.
    ///
    /// It runs under the lock all openings share when the MCP tools `chat_direct_open` and `chat_channel_open` call it:
    /// keep it fast.
    fn reachable(&self, by: Member, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send;

    /// Which of `members` still hear of what happens in their conversations, all in one go: an account that was
    /// switched off, or that lost the right to use the chat, is left out. The chat asks it once for each change it
    /// broadcasts, and leaves out who it leaves out.
    ///
    /// Reverb asks who may listen on a member's channel only when a page subscribes to it. A page that was open when
    /// its account was switched off stays connected until it is closed or loses its connection, but with this, it
    /// hears nothing more: no message, no name, no status. Who is left out gets no announcement of a new message
    /// either, neither through [`ChatEvents`] nor as a webhook. Without it, everyone a change is for hears of it.
    ///
    /// It runs in the transaction of every change of a conversation: keep it to one read.
    fn who_may_hear(&self, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        std::future::ready(Ok(members.to_vec()))
    }
}

/// How the application shows a context: its title and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatContextLink"))]
pub struct ContextLink {
    /// The context's title, such as the project's name.
    pub title: String,
    /// The address of the context's page.
    pub href: String,
}

impl ContextLink {
    /// The context called `title`, at `href`.
    pub fn new(title: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            href: href.into(),
        }
    }
}

/// The records of the application channels belong to. Give it to the chat with
/// [`ChatServiceProvider::contexts`](crate::ChatServiceProvider::contexts); without one, nobody opens or joins the
/// channel of a context through the routes.
pub trait ChatContext: Send + Sync + 'static {
    /// How `contexts` are shown, all in one go; one that is no longer there is left out. The page's list asks it once
    /// for the channels it shows, and names an untitled one after its context's title.
    fn describe(
        &self,
        contexts: &[Context],
    ) -> impl Future<Output = laravel::Result<HashMap<Context, ContextLink>>> + Send;

    /// Who takes part in `context`: they become members of its channel when it is opened, and when
    /// [`sync_channel`](crate::sync_channel) runs. Name only who [`may_open`](Self::may_open) lets open it: the
    /// chat doesn't ask again. Agents in it join only when the channel is opened. Leave out deleted accounts: a channel
    /// keeps out who [`forget_member`](crate::forget_member) forgot, but one opened later would take them in.
    ///
    /// It runs under the lock all openings share when the channel is opened, through `POST /channels` or the MCP tool
    /// `chat_channel_open`, and when [`sync_channel`](crate::sync_channel) calls it: keep it fast.
    fn members(&self, context: &Context) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send;

    /// Whether `member` may open or join the channel of `context`. Someone an owner or a moderator removed from the
    /// channel joins it again while this says yes: who takes part in the context decides.
    ///
    /// It runs under a lock when the channel is opened, through `POST /channels` or the MCP tool `chat_channel_open`,
    /// when someone joins through the routes, and, unless [`who_may_open`](Self::who_may_open) answers for all of
    /// them at once, for every person [`members`](Self::members) doesn't name when
    /// [`sync_channel`](crate::sync_channel) runs: keep it fast.
    fn may_open(&self, member: Member, context: &Context) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Who of `members` may open or join the channel of `context`, as [`may_open`](Self::may_open) says of each.
    ///
    /// [`sync_channel`](crate::sync_channel) asks it once for every person [`members`](Self::members) doesn't name:
    /// the members still in the channel, and those it took out before, who come back when it says yes. Without it,
    /// the chat asks `may_open` of each; give it when the application can answer for all of them with one read.
    /// Only the answer for `members` counts: a member it names who wasn't asked about is ignored.
    fn who_may_open(
        &self,
        members: &[Member],
        context: &Context,
    ) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        async move {
            let mut allowed = Vec::new();
            for member in members {
                if self.may_open(*member, context).await? {
                    allowed.push(*member);
                }
            }
            Ok(allowed)
        }
    }
}

/// A message to announce, and to whom: each member of its conversation besides its author whose settings let it
/// through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Delivery {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// The message.
    pub message_id: MessageId,
    /// Who hears of it, and whether it mentions them.
    pub recipients: Vec<Recipient>,
}

/// A member who hears of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Recipient {
    /// The member.
    pub member: Member,
    /// Whether the message mentions them.
    pub mentioned: bool,
}

/// Where the application announces a new message besides the chat's channels, such as a push to a phone.
///
/// Give it to the chat with [`ChatServiceProvider::events`](crate::ChatServiceProvider::events). It runs in a queued
/// job once the message is committed, which tries three times.
pub trait ChatEvents: Send + Sync + 'static {
    /// Announces `delivery`.
    fn deliver(&self, delivery: Delivery) -> impl Future<Output = laravel::Result<()>> + Send;
}

/// A future of one of the application's answers, boxed so that the container can hold any implementation.
type Answer<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

trait AnyDirectory: Send + Sync {
    fn profiles<'a>(&'a self, members: &'a [Member]) -> Answer<'a, HashMap<Member, Profile>>;
    fn search<'a>(&'a self, viewer: Member, text: &'a str, limit: usize) -> Answer<'a, Vec<(Member, Profile)>>;
    fn reachable<'a>(&'a self, by: Member, members: &'a [Member]) -> Answer<'a, Vec<Member>>;
    fn who_may_hear<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<Member>>;
}

impl<T: ChatDirectory> AnyDirectory for T {
    fn profiles<'a>(&'a self, members: &'a [Member]) -> Answer<'a, HashMap<Member, Profile>> {
        Box::pin(ChatDirectory::profiles(self, members))
    }

    fn search<'a>(&'a self, viewer: Member, text: &'a str, limit: usize) -> Answer<'a, Vec<(Member, Profile)>> {
        Box::pin(ChatDirectory::search(self, viewer, text, limit))
    }

    fn reachable<'a>(&'a self, by: Member, members: &'a [Member]) -> Answer<'a, Vec<Member>> {
        Box::pin(ChatDirectory::reachable(self, by, members))
    }

    fn who_may_hear<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<Member>> {
        Box::pin(ChatDirectory::who_may_hear(self, members))
    }
}

trait AnyContext: Send + Sync {
    fn describe<'a>(&'a self, contexts: &'a [Context]) -> Answer<'a, HashMap<Context, ContextLink>>;
    fn members<'a>(&'a self, context: &'a Context) -> Answer<'a, Vec<Member>>;
    fn may_open<'a>(&'a self, member: Member, context: &'a Context) -> Answer<'a, bool>;

    fn who_may_open<'a>(&'a self, members: &'a [Member], context: &'a Context) -> Answer<'a, Vec<Member>>;
}

impl<T: ChatContext> AnyContext for T {
    fn describe<'a>(&'a self, contexts: &'a [Context]) -> Answer<'a, HashMap<Context, ContextLink>> {
        Box::pin(ChatContext::describe(self, contexts))
    }

    fn members<'a>(&'a self, context: &'a Context) -> Answer<'a, Vec<Member>> {
        Box::pin(ChatContext::members(self, context))
    }

    fn may_open<'a>(&'a self, member: Member, context: &'a Context) -> Answer<'a, bool> {
        Box::pin(ChatContext::may_open(self, member, context))
    }

    fn who_may_open<'a>(&'a self, members: &'a [Member], context: &'a Context) -> Answer<'a, Vec<Member>> {
        Box::pin(ChatContext::who_may_open(self, members, context))
    }
}

trait AnyEvents: Send + Sync {
    fn deliver(&self, delivery: Delivery) -> Answer<'_, ()>;
}

impl<T: ChatEvents> AnyEvents for T {
    fn deliver(&self, delivery: Delivery) -> Answer<'_, ()> {
        Box::pin(ChatEvents::deliver(self, delivery))
    }
}

/// What the application gave the chat, as the container holds it.
#[derive(Clone, Default)]
pub(crate) struct Application {
    directory: Option<Arc<dyn AnyDirectory>>,
    contexts: Option<Arc<dyn AnyContext>>,
    events: Option<Arc<dyn AnyEvents>>,
    #[cfg(feature = "webhooks")]
    webhooks: Option<crate::SignedWebhooks>,
}

impl fmt::Debug for Application {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Application")
            .field("directory", &self.directory.is_some())
            .field("contexts", &self.contexts.is_some())
            .field("events", &self.events.is_some())
            .field("webhooks", &self.sends_webhooks())
            .finish()
    }
}

impl Application {
    pub(crate) fn with_directory(&mut self, directory: impl ChatDirectory) {
        self.directory = Some(Arc::new(directory));
    }

    pub(crate) fn with_contexts(&mut self, contexts: impl ChatContext) {
        self.contexts = Some(Arc::new(contexts));
    }

    pub(crate) fn with_events(&mut self, events: impl ChatEvents) {
        self.events = Some(Arc::new(events));
    }

    #[cfg(feature = "webhooks")]
    pub(crate) fn with_webhooks(&mut self, webhooks: crate::SignedWebhooks) {
        self.webhooks = Some(webhooks);
    }

    /// The webhooks the chat sends, when it sends any.
    #[cfg(feature = "webhooks")]
    pub(crate) const fn webhooks(&self) -> Option<&crate::SignedWebhooks> {
        self.webhooks.as_ref()
    }

    /// Whether the chat sends its events as webhooks.
    #[cfg(feature = "webhooks")]
    pub(crate) const fn sends_webhooks(&self) -> bool {
        self.webhooks.is_some()
    }

    /// Whether the chat sends its events as webhooks: never without the feature `webhooks`.
    #[cfg(not(feature = "webhooks"))]
    #[expect(
        clippy::unused_self,
        reason = "the same question as with the feature, which the answer needs"
    )]
    pub(crate) const fn sends_webhooks(&self) -> bool {
        false
    }

    /// The profiles of `members`; none without a directory.
    pub(crate) async fn profiles(&self, members: &[Member]) -> laravel::Result<HashMap<Member, Profile>> {
        match &self.directory {
            Some(directory) if !members.is_empty() => directory.profiles(members).await,
            _ => Ok(HashMap::new()),
        }
    }

    /// Which of `members` hear of a change, in their order; all of them without a directory.
    pub(crate) async fn who_may_hear(&self, mut members: Vec<Member>) -> laravel::Result<Vec<Member>> {
        if let Some(directory) = &self.directory
            && !members.is_empty()
        {
            let hearing = directory.who_may_hear(&members).await?;
            members.retain(|member| hearing.contains(member));
        }
        Ok(members)
    }

    /// The people and agents found for `text`; none without a directory.
    pub(crate) async fn find(
        &self,
        viewer: Member,
        text: &str,
        limit: usize,
    ) -> laravel::Result<Vec<(Member, Profile)>> {
        match &self.directory {
            Some(directory) => directory.search(viewer, text, limit).await,
            None => Ok(Vec::new()),
        }
    }

    /// Refuses with a validation error under `field` when `by` may not bring one of `members` into a conversation, as
    /// the directory answers in one call; without a directory, nobody else is brought in.
    pub(crate) async fn check_reachable(&self, field: &str, by: Member, members: &[Member]) -> laravel::Result<()> {
        let others: Vec<Member> = members.iter().copied().filter(|member| *member != by).collect();
        if others.is_empty() {
            return Ok(());
        }
        let reachable = match &self.directory {
            Some(directory) => directory.reachable(by, &others).await?,
            None => Vec::new(),
        };
        if others.iter().all(|member| reachable.contains(member)) {
            Ok(())
        } else {
            Err(invalid(field, MEMBER_UNREACHABLE))
        }
    }

    /// How `contexts` are shown; nothing without contexts.
    pub(crate) async fn describe(&self, contexts: &[Context]) -> laravel::Result<HashMap<Context, ContextLink>> {
        match &self.contexts {
            Some(described) if !contexts.is_empty() => described.describe(contexts).await,
            _ => Ok(HashMap::new()),
        }
    }

    /// Who takes part in `context`; nobody without contexts.
    pub(crate) async fn members_of(&self, context: &Context) -> laravel::Result<Vec<Member>> {
        match &self.contexts {
            Some(contexts) => contexts.members(context).await,
            None => Ok(Vec::new()),
        }
    }

    /// Who of `members` may open or join the channel of `context`; nobody without contexts.
    pub(crate) async fn who_may_open(&self, members: &[Member], context: &Context) -> laravel::Result<Vec<Member>> {
        match &self.contexts {
            Some(contexts) if !members.is_empty() => contexts.who_may_open(members, context).await,
            _ => Ok(Vec::new()),
        }
    }

    /// Whether the application gave the chat its contexts.
    pub(crate) const fn knows_contexts(&self) -> bool {
        self.contexts.is_some()
    }

    /// Whether `member` may open or join the channel of `context`; never without contexts.
    pub(crate) async fn may_open(&self, member: Member, context: &Context) -> laravel::Result<bool> {
        match &self.contexts {
            Some(contexts) => contexts.may_open(member, context).await,
            None => Ok(false),
        }
    }

    /// Whether the application announces messages itself.
    pub(crate) const fn announces(&self) -> bool {
        self.events.is_some()
    }

    /// Announces `delivery`, when the application announces messages.
    pub(crate) async fn deliver(&self, delivery: Delivery) -> laravel::Result<()> {
        match &self.events {
            Some(events) => events.deliver(delivery).await,
            None => Ok(()),
        }
    }
}

/// Queues the announcement of `message` to the `others` of its conversation who are `hearing` and whose settings let
/// it through at `now`, when the application announces messages or the chat sends webhooks: every message, or only one
/// that mentions them, and nothing while muted. Who may no longer use the chat gets neither a push nor a webhook.
pub(crate) async fn announce(
    message: &Message,
    others: &[MemberRow],
    hearing: &[Member],
    mentioned: &[&MemberRow],
    now: Timestamp,
) -> laravel::Result<()> {
    let application = laravel::resolve::<Application>().await?;
    if !application.announces() && !application.sends_webhooks() {
        return Ok(());
    }
    let recipients: Vec<Recipient> = others
        .iter()
        .filter(|row| hearing.contains(&row.member()) && !row.is_muted_at(now))
        .filter_map(|row| {
            let is_mentioned = mentioned.iter().any(|mentioned| mentioned.id == row.id);
            let hears = match row.notify() {
                Notify::Everything => true,
                Notify::Mentions => is_mentioned,
                Notify::Nothing => false,
            };
            hears.then_some(Recipient {
                member: row.member(),
                mentioned: is_mentioned,
            })
        })
        .collect();
    if recipients.is_empty() {
        return Ok(());
    }
    #[cfg(feature = "webhooks")]
    crate::webhooks::message_sent(
        message.conversation_id,
        message.id,
        recipients
            .iter()
            .map(|recipient| (recipient.member, recipient.mentioned))
            .collect(),
    )
    .await?;
    if !application.announces() {
        return Ok(());
    }
    AnnounceMessage {
        delivery: Delivery {
            conversation_id: message.conversation_id,
            message_id: message.id,
            recipients,
        },
    }
    .dispatch()
    .await?;
    Ok(())
}

/// Hands a new message to the application's [`ChatEvents`].
#[derive(Debug, Serialize, Deserialize, Queueable)]
struct AnnounceMessage {
    delivery: Delivery,
}

#[job(name = "chat.announce", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl AnnounceMessage {
    async fn handle(self, application: Inject<Application>) -> laravel::Result<()> {
        application.deliver(self.delivery).await
    }
}

#[cfg(test)]
mod tests {
    use laravel::prelude::*;

    use super::Application;
    use crate::Member;

    #[tokio::test]
    async fn without_a_directory_nobody_else_is_brought_in() {
        let application = Application::default();
        let ada = Member::Person(1);

        application.check_reachable("members", ada, &[ada]).await.unwrap();
        let refused = application
            .check_reachable("members", ada, &[Member::Person(2)])
            .await
            .unwrap_err();

        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
