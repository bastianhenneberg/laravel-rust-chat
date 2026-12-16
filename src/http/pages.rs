//! The chat's page for a browser: the member's conversations beside the one they opened, with its newest messages.
//! What the page does from there, such as sending or opening a thread, it asks the routes for as JSON.

use std::collections::HashMap;

use laravel::db::{self, FromRow, col};
use laravel::inertia::Page;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use super::Profiled;
use super::conversations::{Shown, shown};
use super::shown::{ShownMessage, ShownMessages, profiled};
use crate::application::ContextLink;
use crate::context::Context;
use crate::member::MemberKind;
use crate::{
    ChatAbility, ChatAccount, ChatUser, Conversation, ConversationId, ConversationKind, Listed, Member, Membership,
    Shelf, Status,
};

/// `GET /`: the user's conversations, none of them opened.
pub(crate) async fn index<U: ChatUser>(user: Authenticated<U>) -> laravel::Result<Page> {
    page(&*user, None).await
}

/// `GET /conversations/{conversation}`: the page with the conversation opened; as JSON, the conversation with its
/// members' profiles and its context, as without the feature `ui`.
pub(crate) async fn show<U: ChatUser>(
    user: Authenticated<U>,
    Params(id): Params<ConversationId>,
    request: Request,
) -> laravel::Result<Response> {
    if request.wants_json() {
        return Ok(Json(shown(id, user.member()).await?).into_response());
    }
    Ok(page(&*user, Some(id)).await?.into_response())
}

/// The page with the conversation `opened`, when there is one, which `user` is a member of.
pub(crate) async fn page<U: ChatUser>(user: &U, opened: Option<ConversationId>) -> laravel::Result<Page> {
    let me = user.member();
    let conversations = crate::conversations_of(me, Shelf::inbox()).await?;
    let counterparts = counterparts(me, &conversations).await?;
    let contexts: Vec<Context> = conversations
        .iter()
        .filter_map(|listed| listed.conversation.context.clone())
        .collect();
    let mut context_links = super::application().await?.describe(&contexts).await?;
    let opened = match opened {
        Some(id) => {
            let shown = shown(id, me).await?;
            Some(Opened {
                shown,
                messages: crate::history::messages_of_member(id, me, crate::Page::Latest)
                    .await?
                    .into(),
            })
        }
        None => None,
    };

    let mut people: Vec<Member> = std::iter::once(me)
        .chain(counterparts.values().copied())
        .chain(conversations.iter().filter_map(|row| row.last_message.as_ref()?.author))
        .collect();
    people.sort_unstable();
    people.dedup();
    let mut shown_people = people.clone();
    if let Some(opened) = &opened {
        shown_people.extend_from_slice(opened.shown.members());
    }
    let statuses = crate::statuses_for(me, &shown_people)
        .await?
        .into_iter()
        .map(|(member, status)| Statused { member, status })
        .collect();
    let online = crate::online_of(me, &shown_people)
        .await?
        .into_iter()
        .map(|(member, until)| Online { member, until })
        .collect();

    let page = IndexPage {
        me: Me {
            member: me,
            abilities: abilities_of(user).await?,
        },
        conversations: conversations
            .into_iter()
            .map(|listed| Row {
                counterpart: counterparts.get(&listed.conversation.id).copied(),
                context_link: listed
                    .conversation
                    .context
                    .as_ref()
                    .and_then(|context| context_links.remove(context)),
                conversation: listed.conversation,
                membership: listed.membership,
                last_message: listed.last_message.map(ShownMessage::from),
            })
            .collect(),
        people: profiled(&people).await?,
        statuses,
        online,
        opened,
        base: route!(index::<U>)?,
    };
    Ok(page.render())
}

/// The conversation `id` for a page of the application's own, such as the room of a meeting.
///
/// It holds who reads and what they may do, the conversation with its newest messages, and where the chat's routes
/// are; the page shows it with `ConversationPanel` from `vendor/chat/embedded`. `U` is the type whose routes the
/// application mounted, `reader` any account, such as one [`ChatUser::account`] found.
///
/// # Errors
///
/// `404` when `reader` isn't a member of the conversation, or it isn't there.
pub async fn embedded<U: ChatUser>(reader: &impl ChatAccount, id: ConversationId) -> laravel::Result<Embedded> {
    let me = reader.member();
    Ok(Embedded {
        me: Me {
            member: me,
            abilities: abilities_of(reader).await?,
        },
        opened: Opened {
            shown: shown(id, me).await?,
            messages: crate::history::messages_of_member(id, me, crate::Page::Latest)
                .await?
                .into(),
        },
        base: route!(index::<U>)?,
    })
}

/// Where a page finds people and agents, `?q=` their name, whom the reader may write to: up to twenty, as
/// [`Profiled`] in JSON. A page of the application's own, such as one that invites to a meeting, asks it.
///
/// # Errors
///
/// When the chat's routes aren't mounted.
pub fn people_url<U: ChatUser>() -> laravel::Result<String> {
    Ok(route!(super::messages::people::<U>)?)
}

/// A conversation as a page of the application shows it beside its own content, from [`embedded`].
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatEmbedded")]
pub struct Embedded {
    /// Who reads, and what they may do.
    me: Me,
    /// The conversation, with its newest messages.
    opened: Opened,
    /// Where the chat's routes are, which the panel's requests start with.
    base: String,
}

impl std::fmt::Debug for Embedded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Embedded")
            .field("member", &self.me.member)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// What `user` may do besides using the chat, as the page offers it.
async fn abilities_of(user: &impl ChatAccount) -> laravel::Result<Vec<ChatAbility>> {
    use ChatAbility::{CreateChannels, CreateGroups, Export, MentionEveryone, Moderate, UseVoice};

    let mut abilities = Vec::new();
    for ability in [
        CreateGroups,
        CreateChannels,
        MentionEveryone,
        Moderate,
        UseVoice,
        Export,
    ] {
        if user.may(ability).await? {
            abilities.push(ability);
        }
    }
    Ok(abilities)
}

/// The other member of each direct conversation among `conversations`, in one query.
async fn counterparts(me: Member, conversations: &[Listed]) -> laravel::Result<HashMap<ConversationId, Member>> {
    let directs: Vec<ConversationId> = conversations
        .iter()
        .filter(|row| row.conversation.kind == ConversationKind::Direct)
        .map(|row| row.conversation.id)
        .collect();
    if directs.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<Counterpart> = db::table("chat_members")
        .filter(col("conversation_id").is_in(&directs))
        .filter(!me.is_in_columns("member"))
        .select(["conversation_id", "member_kind", "member_id"])
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.conversation_id,
                Member::from_columns(row.member_kind, row.member_id),
            )
        })
        .collect())
}

#[derive(Debug, FromRow)]
struct Counterpart {
    conversation_id: ConversationId,
    member_kind: MemberKind,
    member_id: i64,
}

/// The chat: the member's conversations, and the one they opened.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/chat/Index")]
struct IndexPage {
    /// Who reads, and what they may do.
    me: Me,
    /// Their conversations, the most recently active first.
    conversations: Vec<Row>,
    /// How the application shows the members the page names: the reader, the other member of each direct
    /// conversation and the authors of the newest messages.
    people: Vec<Profiled>,
    /// The statuses of the people the page shows who share a conversation with the reader, the reader's own included.
    statuses: Vec<Statused>,
    /// Who among the people the page shows is online, by the same rule as their statuses.
    online: Vec<Online>,
    /// The conversation opened, with its newest messages.
    opened: Option<Opened>,
    /// Where the chat's routes are, which the page's requests start with.
    base: String,
}

/// Who reads the page, and what the application lets them do besides using the chat.
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatMe")]
struct Me {
    member: Member,
    /// What they may do besides reading and writing in their conversations.
    abilities: Vec<ChatAbility>,
}

/// A conversation in the list, with the other member of a direct one, after whom it is named, and its newest message
/// as a tree, so the list shows its text without the marks it was written with.
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatRow")]
struct Row {
    /// The conversation.
    conversation: Conversation,
    /// The member's place in it, with their unread counts.
    membership: Membership,
    /// Its newest message, without reactions or files.
    last_message: Option<ShownMessage>,
    /// The other member of a direct conversation.
    counterpart: Option<Member>,
    /// How the application shows the context of a channel that belongs to one, read when the page is.
    context_link: Option<ContextLink>,
}

/// A member's status.
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatStatused")]
struct Statused {
    member: Member,
    #[serde(flatten)]
    #[ts(flatten)]
    status: Status,
}

/// A member who is online, and until when unless their page says so again.
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatOnline")]
struct Online {
    member: Member,
    #[ts(type = "string")]
    until: Timestamp,
}

/// The conversation opened: as [`Shown`], with its newest messages.
#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "ChatOpened")]
struct Opened {
    #[serde(flatten)]
    #[ts(flatten)]
    shown: Shown,
    messages: ShownMessages,
}
