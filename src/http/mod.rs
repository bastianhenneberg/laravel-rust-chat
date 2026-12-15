//! The chat's routes, answered as JSON, and the authorization of its channels.
//!
//! Each route first asks the application whether the user may use the chat and do what it does ([`ChatUser::may`]),
//! then whether they are a member of the conversation the path names, and only then reads its input: who may not, or
//! isn't a member, learns nothing from the answer to input they send.

pub(crate) mod attachments;
pub(crate) mod channels;
pub(crate) mod conversations;
pub(crate) mod export;
pub(crate) mod messages;
#[cfg(feature = "ui")]
pub(crate) mod pages;
pub(crate) mod presence;
pub(crate) mod shown;
#[cfg(feature = "mcp")]
pub(crate) mod signed;
pub(crate) mod status;

use std::marker::PhantomData;

use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use serde::Serialize;

use crate::application::Application;
use crate::locking::{conversation_of, membership};
use crate::refused::invalid;
use crate::{ChatAbility, ChatUser, ConversationId, Member, MessageId, ParseError, Profile};

/// The largest JSON body a route reads: a message at its longest is about a quarter of it.
pub(crate) const BODY_LIMIT: usize = 256 * 1024;

/// The largest multipart body of a message with files, against abuse: the routes check each file's size and their
/// number themselves, after reading them, so that a browser hears why.
pub(crate) const UPLOAD_LIMIT: usize = 256 * 1024 * 1024;

/// Lets through only someone who may do `ability`, before a route reads its input: `403` for everyone else. Behind
/// the framework's `Authenticate`, which turns a guest away.
pub(crate) struct Allows<U> {
    ability: ChatAbility,
    user: PhantomData<fn() -> U>,
}

impl<U> Allows<U> {
    pub(crate) const fn to(ability: ChatAbility) -> Self {
        Self {
            ability,
            user: PhantomData,
        }
    }
}

impl<U: ChatUser> Middleware for Allows<U> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let user = request.user::<U>().await?.or_abort(401)?;
        laravel::abort_unless(user.may(self.ability).await?, 403)?;
        Ok(next.run(request).await)
    }
}

/// Who acts through a route, a tool or a signed address, and what the application lets them do.
pub(crate) trait Actor: Sync {
    /// Who acts, as a member of conversations.
    fn member(&self) -> Member;

    /// Whether they may do `ability`.
    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send;
}

impl<U: ChatUser> Actor for U {
    fn member(&self) -> Member {
        ChatUser::member(self)
    }

    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        ChatUser::may(self, ability)
    }
}

/// `404` unless `member` is a member of `conversation`.
pub(crate) async fn member_of(conversation: ConversationId, member: Member) -> laravel::Result<()> {
    membership(conversation, member).await.map(drop)
}

/// The conversation of the message `id`, when `member` is a member of it; `404` otherwise.
pub(crate) async fn conversation_seen_by(id: MessageId, member: Member) -> laravel::Result<ConversationId> {
    let conversation = conversation_of(id).await?;
    member_of(conversation, member).await?;
    Ok(conversation)
}

/// `value`, or a validation error (`422`) under `field` with the message of why it isn't one.
pub(crate) fn parsed<T>(field: &str, value: Result<T, ParseError>) -> laravel::Result<T> {
    value.map_err(|error| invalid(field, error.message()))
}

/// A member with how the application shows them.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatProfiled"))]
pub(crate) struct Profiled {
    member: Member,
    #[serde(flatten)]
    #[cfg_attr(feature = "typescript", ts(flatten))]
    profile: Profile,
}

impl Profiled {
    pub(crate) const fn new(member: Member, profile: Profile) -> Self {
        Self { member, profile }
    }
}

/// What the application gave the chat.
pub(crate) async fn application() -> laravel::Result<Inject<Application>> {
    laravel::resolve::<Application>().await
}
