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
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

mod body;
mod columns;
mod context;
mod conversation;
mod conversations;
mod draft;
mod emoji;
mod error;
mod events;
mod history;
mod locking;
mod member;
mod message;
mod messages;
mod pins;
mod preferences;
mod provider;
mod reactions;
mod reading;
mod refused;
mod rows;
mod sending;
mod title;
mod visible;

pub use body::{Block, Body, Document, Inline, MAX_BODY_CHARS, MAX_MENTIONS, MAX_NESTING};
pub use context::Context;
pub use conversation::{Conversation, ConversationId, ConversationKind, Membership, Notify, Role};
pub use conversations::{
    MAX_MEMBERS_AT_ONCE, NewChannel, NewGroup, add_members, create_group, open_channel, open_direct, remove_member,
};
pub use draft::Draft;
pub use emoji::Emoji;
pub use error::ParseError;
pub use events::{
    Change, MembersChanged, MessageDeleted, MessageEdited, MessageSent, PinChanged, ReactionChanged, ReadUpTo,
};
pub use history::{
    Listed, Messages, PER_PAGE, Page, Shelf, Thread, bookmarks_of, conversations_of, messages, pins_of, thread,
};
pub use member::Member;
pub use message::{ClientRef, Message, MessageId, MessageKind, NewMessage, Reactions};
pub use messages::*;
pub use pins::{MAX_BOOKMARKS, MAX_PINS, bookmark, pin, unbookmark, unpin};
pub use preferences::{Preferences, membership_of, save_draft, set_preferences};
pub use provider::ChatServiceProvider;
pub use reactions::{MAX_REACTIONS, react, unreact};
pub use reading::mark_read;
pub use refused::Refused;
pub use sending::{Sent, delete, edit, send};
pub use title::Title;
