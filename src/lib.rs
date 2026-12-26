//! Conversations for Laravel for Rust applications: direct messages, groups and channels for people and AI agents,
//! with threads, mentions, reactions, pins, bookmarks, drafts and unread counts.
//!
//! Early release: the API may still change before 1.0. Versions follow semver, so a change that breaks your code
//! comes with a new minor version (0.x) and a note in CHANGELOG.md. Report vulnerabilities privately as described in
//! [SECURITY.md].
//!
//! [SECURITY.md]: https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md
//!
//! Every change goes through one function, which a page's handler, an MCP tool and a console command all call: it
//! runs in one transaction, locks the conversation, reads what its checks need, checks, writes and tells the
//! application by an [event](MessageSent), which is broadcast once the transaction commits.
//!
//! ```no_run
//! use laravel_rust_chat::{Body, Member, NewMessage, Page};
//!
//! # async fn example() -> laravel::Result<()> {
//! let (ada, grace) = (Member::Person(1), Member::Person(2));
//!
//! let conversation = laravel_rust_chat::open_direct(ada, grace).await?;
//! let body = Body::parse("Hello <@p:2>, **welcome**!")?;
//! laravel_rust_chat::send(conversation.id, ada, NewMessage::text(body)).await?;
//!
//! let page = laravel_rust_chat::messages(conversation.id, grace, Page::Latest).await?;
//! laravel_rust_chat::mark_read(conversation.id, grace, page.messages[0].id).await?;
//! # Ok(())
//! # }
//! ```
//!
//! A member is a person or an AI agent of the application, by its key ([`Member`]); the package knows nothing else of
//! them. A message's text is a [`Body`]: `CommonMark` without HTML, read as a tree a page renders as elements.
//!
//! A refusal and a validation error answer in the current language, German from the package's `lang/de.json`, and an
//! application's own `lang/<locale>.json` wins. Their text comes through `lang::get!`, and like it, a function that may
//! answer with one panics outside a running application: call it in a request, a console command, a job or a test of
//! the application.
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

mod application;
mod archiving;
mod attachment;
mod body;
mod calls;
mod columns;
mod context;
mod conversation;
mod conversations;
mod draft;
mod emoji;
mod erasing;
mod error;
mod events;
mod export;
mod forgetting;
mod history;
mod http;
mod locking;
#[cfg(feature = "mcp")]
pub mod mcp;
mod member;
mod message;
mod messages;
mod pins;
mod preferences;
mod presence;
mod provider;
mod reactions;
mod reading;
mod refused;
mod retention;
mod rows;
mod search;
mod sending;
mod status;
mod syncing;
mod title;
mod transcription;
#[cfg(feature = "ui")]
mod ui;
mod visible;
#[cfg(feature = "webhooks")]
mod webhooks;

pub use application::{
    ChatAbility, ChatAccount, ChatContext, ChatDirectory, ChatEvents, ChatUser, ContextLink, Delivery, Profile,
    Recipient,
};
pub use archiving::{
    archive, archive_as_moderator, archive_context, delete_conversation, unarchive, unarchive_as_moderator,
    unarchive_context,
};
pub use attachment::{Attachment, AttachmentId, FileName, NewAttachment, Uploads, attachment};
pub use body::{Block, Body, Document, Inline, MAX_BODY_CHARS, MAX_MENTIONS, MAX_NESTING};
pub use calls::{Call, CallId, CallOutcome, CallRecord, post_call};
pub use context::Context;
pub use conversation::{Conversation, ConversationId, ConversationKind, Membership, Notify, Role};
pub use conversations::{
    MAX_MEMBERS_AT_ONCE, NewChannel, NewGroup, Present, add_members, add_members_as_moderator, context_of,
    conversation, create_group, join_channel, open_channel, open_direct, remove_member, remove_member_as_moderator,
};
pub use draft::Draft;
pub use emoji::Emoji;
pub use error::ParseError;
pub use events::{
    BROADCAST_TEXT_BYTES, Change, ChatExported, ChatPruned, ConversationAbandoned, ConversationArchived,
    ConversationDeleted, ConversationUnarchived, MemberForgotten, MembersChanged, MessageAppended, MessageDeleted,
    MessageEdited, MessageSent, MessageTranscribed, MessagesForgotten, PinChanged, PresenceChanged, ReactionChanged,
    ReadUpTo, StatusChanged, Typing,
};
pub use export::{
    CallDirection, Export, ExportedBookmark, ExportedCall, ExportedConversation, ExportedFile, ExportedMention,
    ExportedMessage, ExportedReaction, export,
};
pub use forgetting::{ForgetMember, Forgotten, forget_member};
pub use history::{
    Listed, Messages, PER_PAGE, Page, Shelf, Thread, bookmarks_of, conversations_of, messages, pins_of, thread,
};
pub use http::Profiled;
#[cfg(feature = "ui")]
pub use http::pages::{Embedded, embedded, people_url};
pub use http::shown::profiled;
pub use member::Member;
pub use message::{ClientRef, Message, MessageId, MessageKind, NewMessage, Reactions};
pub use messages::*;
pub use pins::{MAX_BOOKMARKS, MAX_PINS, bookmark, pin, unbookmark, unpin};
pub use preferences::{Preferences, membership_of, save_draft, set_preferences};
pub use presence::{BEAT_SECONDS, ONLINE_SECONDS, beat, leave, online_of};
pub use provider::ChatServiceProvider;
pub use reactions::{MAX_REACTIONS, react, unreact};
pub use reading::{Unread, mark_read, unread_of};
pub use refused::Refused;
pub use retention::{Pruned, Retention, prune};
pub use search::{MAX_SEARCH_CHARS, Search, search};
pub use sending::{APPEND_WINDOW_SECONDS, Sent, append, delete, delete_as_moderator, edit, send};
pub use status::{Availability, MAX_STATUS_NOTE_CHARS, Status, StatusNote, clear_status, set_status, statuses_for};
pub use syncing::{
    OpenedChannels, SyncChannel, Synced, channel_of, channels_of, opened_channels, opened_channels_after, sync_channel,
};
pub use title::Title;
pub use transcription::{Recording, Transcriber};
#[cfg(feature = "ui")]
pub use ui::assert_ui_current;
#[cfg(feature = "webhooks")]
pub use webhooks::{
    Endpoint, EndpointId, InvalidSecret, SignedWebhooks, WebhookDelivery, WebhookSecret, WebhookSubscribers,
};

use laravel::auth::Authenticate;
use laravel::broadcast::Channels;
use laravel::http::middleware::{LimitBody, LimitUploads, Throttle, ValidateSignature};
use laravel::prelude::*;

/// How often a member may say they are typing.
const TYPING_PER_MINUTE: u32 = 30;

/// How often a member's pages may say they are there or gone; a page beats about twice a minute while it is seen.
const PRESENCE_PER_MINUTE: u32 = 10;

/// The chat's routes for the accounts `U`, answered as JSON, for an application to mount under a prefix of its choice:
///
/// ```ignore
/// routing.web(|route| route.prefix("/chat").group(laravel_rust_chat::routes::<User>));
/// ```
///
/// Each route is for signed-in accounts that [may use](ChatAbility::Use) the chat, and for members of the conversation
/// it names: everyone else hears `404`, as for a conversation that isn't there. With the feature `mcp`, two routes are
/// for clients without a session, and open only with the signed address the chat's MCP tools hand out for one account
/// and five minutes: `/files/{attachment}/{account}` hands out a file, `/uploads/{conversation}/{account}` sends a
/// message with files.
pub fn routes<U: ChatUser>(route: &mut Router) {
    use ChatAbility::{CreateChannels, CreateGroups, Export, Moderate, Use};
    use http::{Allows, attachments, conversations, export, messages, presence, status};

    route
        .middleware(Authenticate)
        .middleware(Allows::<U>::to(Use))
        .group(|route| {
            route.middleware(LimitBody::bytes(http::BODY_LIMIT)).group(|route| {
                #[cfg(feature = "ui")]
                route.get("", http::pages::index::<U>);
                route.get("/conversations", conversations::index::<U>);
                route.post("/directs", conversations::store_direct::<U>);
                route
                    .post("/groups", conversations::store_group::<U>)
                    .middleware(Allows::<U>::to(CreateGroups));
                route
                    .post("/channels", conversations::store_channel::<U>)
                    .middleware(Allows::<U>::to(CreateChannels));
                #[cfg(feature = "ui")]
                route.get("/conversations/{conversation}", http::pages::show::<U>);
                #[cfg(not(feature = "ui"))]
                route.get("/conversations/{conversation}", conversations::show::<U>);
                route
                    .delete("/conversations/{conversation}", conversations::destroy::<U>)
                    .middleware(Allows::<U>::to(Moderate));
                route.put(
                    "/conversations/{conversation}/archive",
                    conversations::store_archive::<U>,
                );
                route.delete(
                    "/conversations/{conversation}/archive",
                    conversations::destroy_archive::<U>,
                );
                route.post("/conversations/{conversation}/join", conversations::join::<U>);
                route.put(
                    "/conversations/{conversation}/preferences",
                    conversations::update_preferences::<U>,
                );
                route.put("/conversations/{conversation}/draft", conversations::update_draft::<U>);
                route.post(
                    "/conversations/{conversation}/members",
                    conversations::store_members::<U>,
                );
                route.delete(
                    "/conversations/{conversation}/members/{member}",
                    conversations::destroy_member::<U>,
                );
                route.put("/conversations/{conversation}/read", conversations::update_read::<U>);
                route
                    .post("/conversations/{conversation}/typing", conversations::store_typing::<U>)
                    .middleware(Throttle::per_minute(TYPING_PER_MINUTE).bucket("chat.typing"));
                route.get("/conversations/{conversation}/pins", conversations::pins::<U>);
                route.get("/conversations/{conversation}/messages", messages::index::<U>);
                route.get("/messages/{message}/thread", messages::thread::<U>);
                route.put("/messages/{message}", messages::update::<U>);
                route.delete("/messages/{message}", messages::destroy::<U>);
                route.put("/messages/{message}/reactions/{emoji}", messages::store_reaction::<U>);
                route.delete("/messages/{message}/reactions/{emoji}", messages::destroy_reaction::<U>);
                route.put("/messages/{message}/pin", messages::store_pin::<U>);
                route.delete("/messages/{message}/pin", messages::destroy_pin::<U>);
                route.put("/messages/{message}/bookmark", messages::store_bookmark::<U>);
                route.delete("/messages/{message}/bookmark", messages::destroy_bookmark::<U>);
                route.get("/bookmarks", messages::bookmarks::<U>);
                route.get("/search", messages::search::<U>);
                route.get("/unread", messages::unread::<U>);
                route
                    .get("/export", export::show::<U>)
                    .middleware(Allows::<U>::to(Export));
                route.get("/people", messages::people::<U>);
                route.put("/status", status::update::<U>);
                route.delete("/status", status::destroy::<U>);
                route
                    .put("/presence", presence::update::<U>)
                    .middleware(Throttle::per_minute(PRESENCE_PER_MINUTE).bucket("chat.presence"));
                route
                    .delete("/presence", presence::destroy::<U>)
                    .middleware(Throttle::per_minute(PRESENCE_PER_MINUTE).bucket("chat.presence"));
                route.get("/attachments/{attachment}", attachments::show::<U>);
                route
                    .get("/attachments/{attachment}/file/{viewer}", attachments::file::<U>)
                    .middleware(ValidateSignature);
            });
            route
                .post("/conversations/{conversation}/messages", messages::store::<U>)
                .middleware(LimitBody::bytes(http::BODY_LIMIT))
                .middleware(LimitUploads::bytes(http::UPLOAD_LIMIT));
        });
    #[cfg(feature = "mcp")]
    route
        .middleware(ValidateSignature)
        .without_middleware::<laravel::http::middleware::PreventRequestForgery>()
        .group(|route| {
            route.get("/files/{attachment}/{account}", http::signed::file_for_account::<U>);
            route.get("/exports/{account}", http::signed::export_for_account::<U>);
            route
                .post("/uploads/{conversation}/{account}", http::signed::store_upload::<U>)
                .middleware(LimitBody::bytes(http::BODY_LIMIT))
                .middleware(LimitUploads::bytes(http::UPLOAD_LIMIT));
        });
}

/// The chat's channels for the accounts `U`, for an application's `routes/channels.rs`:
///
/// ```ignore
/// pub fn routes(channel: &mut Channels) {
///     laravel_rust_chat::channels::<User>(channel);
/// }
/// ```
///
/// - `chat.members.person.{id}` (private): everything that happens in the person's conversations, and what concerns
///   them alone, such as how far they read.
///
/// It is for accounts that [may use](ChatAbility::Use) the chat. There is no channel of everyone online either: who
/// is online goes, as `PresenceChanged`, to who shares a conversation with them, as their status does. A conversation
/// has no channel of its own: Reverb checks who may listen only when a page subscribes, so a member who left would go
/// on hearing it. Each change goes to the members it reads after its lock instead, and who left isn't among them; nor
/// is whom [`ChatDirectory::who_may_hear`] leaves out, such as an account switched off while its page stays open. Who
/// has a conversation open isn't shown either, which would tell who read what.
pub fn channels<U: ChatUser>(channel: &mut Channels) {
    channel.private("chat.members.person.{person}", http::channels::person::<U>);
}
