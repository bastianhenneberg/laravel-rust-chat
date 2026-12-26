//! The chat's tools for MCP clients, on laravel-rust-mcp-access: what the routes do, for the same members.
//!
//! The tools call the functions the routes call. An AI agent of the application uses them with its own token, as
//! itself.
//!
//! Each tool asks the application whether the holder may use the chat and do what the tool does, as every
//! route does, and answers "you may not do that" to anyone who may not, before it reads its arguments. A tool that
//! names a conversation then answers "not found" to anyone who isn't a member of it, and only then reads the rest of
//! its arguments. A message or a file is named with its conversation: `conversation` and `message`.
//!
//! A tool that changes something runs in the transaction the MCP server opens around it. It locks the conversation it
//! names before it reads anything else, the application's answers included, so that two changes of one conversation
//! wait for each other as they do on the routes.

use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{self, col};
use laravel::lang;
use laravel::prelude::*;
use laravel_rust_mcp_access::{Called, Effect, McpHolder, McpRequest, Tool, arguments, refuse_unknown_arguments};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::http::attachments::SIGNED_FOR_MINUTES;
use crate::http::conversations::{self, ReadInput};
use crate::http::messages::{self as routes, OlderQuery, Outgoing, PageQuery, reaction_of};
use crate::http::signed::{address_for, export_address_for, upload_address};
use crate::http::{parsed, status};
use crate::locking::{Opening, direct_key, lock_ahead, lock_on_sqlite, locked_for_opening, membership};
use crate::messages::{
    TOOL_ATTACHMENT_GET, TOOL_ATTACHMENT_UPLOAD_URL, TOOL_BOOKMARK, TOOL_BOOKMARKS_LIST, TOOL_CHANNEL_JOIN,
    TOOL_CHANNEL_OPEN, TOOL_CONVERSATION_ARCHIVE, TOOL_CONVERSATION_DELETE, TOOL_CONVERSATION_GET,
    TOOL_CONVERSATION_UNARCHIVE, TOOL_CONVERSATIONS_LIST, TOOL_DIRECT_OPEN, TOOL_DRAFT_SAVE, TOOL_EXPORT,
    TOOL_GROUP_CREATE, TOOL_MEMBER_REMOVE, TOOL_MEMBERS_ADD, TOOL_MESSAGE_APPEND, TOOL_MESSAGE_DELETE,
    TOOL_MESSAGE_EDIT, TOOL_MESSAGE_SEND, TOOL_MESSAGES_LIST, TOOL_PEOPLE, TOOL_PIN, TOOL_PINS_LIST,
    TOOL_PREFERENCES_SET, TOOL_REACT, TOOL_READ_MARK, TOOL_SEARCH, TOOL_STATUS_CLEAR, TOOL_STATUS_SET, TOOL_THREAD_GET,
    TOOL_TYPING, TOOL_UNBOOKMARK, TOOL_UNPIN, TOOL_UNREACT, TOOL_UNREAD,
};
use crate::refused::refused;
use crate::rows::MessageRow;
use crate::{
    AttachmentId, ChatAbility, ChatAccount, ChatUser, Context, ConversationId, Member, MessageId, ONLY_THE_AUTHOR, Role,
};

/// A holder of MCP tokens who may be someone the chat asks: the application's account behind a token, a person or an
/// AI agent.
///
/// ```ignore
/// use laravel_rust_chat::mcp::ChatHolder;
///
/// impl ChatHolder for User {
///     type User = User;
///
///     fn chat_account(&self) -> Option<impl ChatAccount + '_> {
///         Some(self)
///     }
/// }
/// ```
///
/// The tools ask [`ChatAccount::may`] of this account, not of the token. An application whose tokens let someone do
/// less than in the browser, such as one where a super admin holds their super powers only through a token that opens
/// an area for them, answers there as the token of the current request lets them act: with
/// `laravel_rust_api_tokens::current_token()`, which is the token of the MCP call.
///
/// An agent at one of the application's MCP entrances (`McpEntrance`) calls without a token: `current_token()` is
/// `None` for it, as in the browser. Where its entrance's `caller` builds the holder, leave out whatever the person
/// holds only in the browser, such as a super admin's powers.
///
/// An AI agent is an account of its own, such as a service account, whose [`ChatAccount::member`] is
/// [`Member::Agent`]: it writes as itself, with the rights the application gives it. The signed addresses the tools
/// hand it find it again through [`ChatUser::account`].
pub trait ChatHolder: McpHolder {
    /// The type of `routes::<User>`, whose signed routes open the addresses of files the tools hand out.
    type User: ChatUser;

    /// The account behind the token, a person or an agent, which the chat asks what it may do; none for a holder the
    /// chat doesn't know, whom the tools answer "you may not do that".
    fn chat_account(&self) -> Option<impl ChatAccount + '_>;
}

/// The chat's tools in `area` of the application, one for each route:
///
/// | Tool | Ability besides `Use` | Does |
/// |---|---|---|
/// | `chat_conversations_list` | | lists the holder's conversations |
/// | `chat_conversation_get` | | shows a conversation with its members |
/// | `chat_messages_list` | | lists a page of a conversation's messages |
/// | `chat_thread_get` | | shows a message with a page of its thread |
/// | `chat_pins_list` | | lists a conversation's pinned messages |
/// | `chat_bookmarks_list` | | lists the holder's bookmarks |
/// | `chat_search` | | finds messages by their words |
/// | `chat_unread` | | counts what the holder hasn't read |
/// | `chat_people` | | finds people and agents to mention or add |
/// | `chat_attachment_get` | | shows a file with a five-minute address |
/// | `chat_attachment_upload_url` | | gives a five-minute address to send a message with files |
/// | `chat_direct_open` | | opens a direct conversation |
/// | `chat_group_create` | `CreateGroups` | creates a group |
/// | `chat_channel_open` | `CreateChannels` | opens a channel |
/// | `chat_channel_join` | | joins the channel of a context |
/// | `chat_members_add` | | adds members, as an owner |
/// | `chat_member_remove` | | leaves, or takes a member out |
/// | `chat_preferences_set` | | changes the holder's settings for a conversation |
/// | `chat_draft_save` | | keeps a draft |
/// | `chat_read_mark` | | marks a conversation read |
/// | `chat_typing` | | tells the others the holder is writing |
/// | `chat_message_send` | | sends a message |
/// | `chat_message_append` | | continues the holder's message while writing it, such as a streamed answer |
/// | `chat_message_edit` | | changes the holder's message |
/// | `chat_message_delete` | | deletes a message |
/// | `chat_react`, `chat_unreact` | | reacts to a message, or takes it back |
/// | `chat_pin`, `chat_unpin` | | pins a message, or unpins it |
/// | `chat_bookmark`, `chat_unbookmark` | | bookmarks a message, or takes it out |
/// | `chat_status_set` | | sets the holder's status |
/// | `chat_status_clear` | | takes the holder's status away |
/// | `chat_conversation_archive` | | archives a group or a channel for everyone, as an owner or a moderator |
/// | `chat_conversation_unarchive` | | brings it back, as an owner or a moderator |
/// | `chat_conversation_delete` | `Moderate` | deletes a group or a channel for everyone |
/// | `chat_export` | `Export` | exports the holder's own data, with a five-minute address of the ZIP archive |
///
/// Their descriptions come in the holder's language, the one [`McpHolder::speaking`] sets.
///
/// ```ignore
/// let tools = laravel_rust_chat::mcp::tools::<User>(Area::Chat);
/// ```
#[must_use]
pub fn tools<H: ChatHolder>(area: H::Area) -> Vec<Arc<dyn Tool<H>>> {
    Action::ALL
        .into_iter()
        .map(|action| {
            Arc::new(ChatTool::<H> {
                action,
                area,
                holder: PhantomData,
            }) as Arc<dyn Tool<H>>
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    ConversationsList,
    ConversationGet,
    MessagesList,
    ThreadGet,
    PinsList,
    BookmarksList,
    Search,
    Unread,
    People,
    AttachmentGet,
    AttachmentUploadUrl,
    DirectOpen,
    GroupCreate,
    ChannelOpen,
    ChannelJoin,
    MembersAdd,
    MemberRemove,
    PreferencesSet,
    DraftSave,
    ReadMark,
    Typing,
    MessageSend,
    MessageAppend,
    MessageEdit,
    MessageDelete,
    React,
    Unreact,
    Pin,
    Unpin,
    Bookmark,
    Unbookmark,
    StatusSet,
    StatusClear,
    ConversationArchive,
    ConversationUnarchive,
    ConversationDelete,
    Export,
}

/// What a tool names first: the conversation, or a message or a file of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    Nothing,
    Conversation,
    Message,
    Attachment,
}

impl Action {
    const ALL: [Self; 37] = [
        Self::ConversationsList,
        Self::ConversationGet,
        Self::MessagesList,
        Self::ThreadGet,
        Self::PinsList,
        Self::BookmarksList,
        Self::Search,
        Self::Unread,
        Self::People,
        Self::AttachmentGet,
        Self::AttachmentUploadUrl,
        Self::DirectOpen,
        Self::GroupCreate,
        Self::ChannelOpen,
        Self::ChannelJoin,
        Self::MembersAdd,
        Self::MemberRemove,
        Self::PreferencesSet,
        Self::DraftSave,
        Self::ReadMark,
        Self::Typing,
        Self::MessageSend,
        Self::MessageAppend,
        Self::MessageEdit,
        Self::MessageDelete,
        Self::React,
        Self::Unreact,
        Self::Pin,
        Self::Unpin,
        Self::Bookmark,
        Self::Unbookmark,
        Self::StatusSet,
        Self::StatusClear,
        Self::ConversationArchive,
        Self::ConversationUnarchive,
        Self::ConversationDelete,
        Self::Export,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::ConversationsList => "chat_conversations_list",
            Self::ConversationGet => "chat_conversation_get",
            Self::MessagesList => "chat_messages_list",
            Self::ThreadGet => "chat_thread_get",
            Self::PinsList => "chat_pins_list",
            Self::BookmarksList => "chat_bookmarks_list",
            Self::Search => "chat_search",
            Self::Unread => "chat_unread",
            Self::People => "chat_people",
            Self::AttachmentGet => "chat_attachment_get",
            Self::AttachmentUploadUrl => "chat_attachment_upload_url",
            Self::DirectOpen => "chat_direct_open",
            Self::GroupCreate => "chat_group_create",
            Self::ChannelOpen => "chat_channel_open",
            Self::ChannelJoin => "chat_channel_join",
            Self::MembersAdd => "chat_members_add",
            Self::MemberRemove => "chat_member_remove",
            Self::PreferencesSet => "chat_preferences_set",
            Self::DraftSave => "chat_draft_save",
            Self::ReadMark => "chat_read_mark",
            Self::Typing => "chat_typing",
            Self::MessageSend => "chat_message_send",
            Self::MessageAppend => "chat_message_append",
            Self::MessageEdit => "chat_message_edit",
            Self::MessageDelete => "chat_message_delete",
            Self::React => "chat_react",
            Self::Unreact => "chat_unreact",
            Self::Pin => "chat_pin",
            Self::Unpin => "chat_unpin",
            Self::Bookmark => "chat_bookmark",
            Self::Unbookmark => "chat_unbookmark",
            Self::StatusSet => "chat_status_set",
            Self::StatusClear => "chat_status_clear",
            Self::ConversationArchive => "chat_conversation_archive",
            Self::ConversationUnarchive => "chat_conversation_unarchive",
            Self::ConversationDelete => "chat_conversation_delete",
            Self::Export => "chat_export",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::ConversationsList => TOOL_CONVERSATIONS_LIST,
            Self::ConversationGet => TOOL_CONVERSATION_GET,
            Self::MessagesList => TOOL_MESSAGES_LIST,
            Self::ThreadGet => TOOL_THREAD_GET,
            Self::PinsList => TOOL_PINS_LIST,
            Self::BookmarksList => TOOL_BOOKMARKS_LIST,
            Self::Search => TOOL_SEARCH,
            Self::Unread => TOOL_UNREAD,
            Self::People => TOOL_PEOPLE,
            Self::AttachmentGet => TOOL_ATTACHMENT_GET,
            Self::AttachmentUploadUrl => TOOL_ATTACHMENT_UPLOAD_URL,
            Self::DirectOpen => TOOL_DIRECT_OPEN,
            Self::GroupCreate => TOOL_GROUP_CREATE,
            Self::ChannelOpen => TOOL_CHANNEL_OPEN,
            Self::ChannelJoin => TOOL_CHANNEL_JOIN,
            Self::MembersAdd => TOOL_MEMBERS_ADD,
            Self::MemberRemove => TOOL_MEMBER_REMOVE,
            Self::PreferencesSet => TOOL_PREFERENCES_SET,
            Self::DraftSave => TOOL_DRAFT_SAVE,
            Self::ReadMark => TOOL_READ_MARK,
            Self::Typing => TOOL_TYPING,
            Self::MessageSend => TOOL_MESSAGE_SEND,
            Self::MessageAppend => TOOL_MESSAGE_APPEND,
            Self::MessageEdit => TOOL_MESSAGE_EDIT,
            Self::MessageDelete => TOOL_MESSAGE_DELETE,
            Self::React => TOOL_REACT,
            Self::Unreact => TOOL_UNREACT,
            Self::Pin => TOOL_PIN,
            Self::Unpin => TOOL_UNPIN,
            Self::Bookmark => TOOL_BOOKMARK,
            Self::Unbookmark => TOOL_UNBOOKMARK,
            Self::StatusSet => TOOL_STATUS_SET,
            Self::StatusClear => TOOL_STATUS_CLEAR,
            Self::ConversationArchive => TOOL_CONVERSATION_ARCHIVE,
            Self::ConversationUnarchive => TOOL_CONVERSATION_UNARCHIVE,
            Self::ConversationDelete => TOOL_CONVERSATION_DELETE,
            Self::Export => TOOL_EXPORT,
        }
    }

    /// What the holder may do besides using the chat, as the matching route asks.
    const fn ability(self) -> ChatAbility {
        match self {
            Self::GroupCreate => ChatAbility::CreateGroups,
            Self::ChannelOpen => ChatAbility::CreateChannels,
            Self::ConversationDelete => ChatAbility::Moderate,
            Self::Export => ChatAbility::Export,
            _ => ChatAbility::Use,
        }
    }

    /// An upload address writes nothing itself, but lets its holder send: a token that only reads doesn't get one.
    const fn effect(self) -> Effect {
        match self {
            Self::ConversationsList
            | Self::ConversationGet
            | Self::MessagesList
            | Self::ThreadGet
            | Self::PinsList
            | Self::BookmarksList
            | Self::Search
            | Self::Unread
            | Self::People
            | Self::AttachmentGet
            | Self::Export => Effect::Reads,
            Self::AttachmentUploadUrl
            | Self::DirectOpen
            | Self::GroupCreate
            | Self::ChannelOpen
            | Self::MessageSend => Effect::Creates,
            Self::ChannelJoin
            | Self::MembersAdd
            | Self::PreferencesSet
            | Self::DraftSave
            | Self::ReadMark
            | Self::Typing
            | Self::MessageAppend
            | Self::MessageEdit
            | Self::React
            | Self::Pin
            | Self::Bookmark
            | Self::StatusSet
            | Self::ConversationArchive
            | Self::ConversationUnarchive => Effect::Updates,
            Self::MemberRemove
            | Self::MessageDelete
            | Self::Unreact
            | Self::Unpin
            | Self::Unbookmark
            | Self::StatusClear
            | Self::ConversationDelete => Effect::Deletes,
        }
    }

    const fn names(self) -> Names {
        match self {
            Self::ConversationsList
            | Self::BookmarksList
            | Self::Search
            | Self::Unread
            | Self::People
            | Self::DirectOpen
            | Self::GroupCreate
            | Self::ChannelOpen
            | Self::StatusSet
            | Self::StatusClear
            | Self::Export => Names::Nothing,
            Self::ConversationGet
            | Self::MessagesList
            | Self::PinsList
            | Self::AttachmentUploadUrl
            | Self::ChannelJoin
            | Self::MembersAdd
            | Self::MemberRemove
            | Self::PreferencesSet
            | Self::DraftSave
            | Self::ReadMark
            | Self::Typing
            | Self::MessageSend
            | Self::ConversationArchive
            | Self::ConversationUnarchive
            | Self::ConversationDelete => Names::Conversation,
            Self::AttachmentGet => Names::Attachment,
            Self::ThreadGet
            | Self::MessageAppend
            | Self::MessageEdit
            | Self::MessageDelete
            | Self::React
            | Self::Unreact
            | Self::Pin
            | Self::Unpin
            | Self::Bookmark
            | Self::Unbookmark => Names::Message,
        }
    }

    /// The arguments it takes, and which of them it needs.
    const fn fields(self) -> (&'static [&'static str], &'static [&'static str]) {
        const CONVERSATION: &[&str] = &["conversation"];
        const MESSAGE: &[&str] = &["conversation", "message"];
        match self {
            Self::ConversationsList => (&["archive", "after", "after_activity"], &[]),
            Self::ConversationGet
            | Self::PinsList
            | Self::ChannelJoin
            | Self::Typing
            | Self::AttachmentUploadUrl
            | Self::ConversationArchive
            | Self::ConversationUnarchive
            | Self::ConversationDelete => (CONVERSATION, CONVERSATION),
            Self::MessagesList => (&["conversation", "before", "after"], CONVERSATION),
            Self::ThreadGet => (&["conversation", "message", "before", "after"], MESSAGE),
            Self::BookmarksList => (&["before"], &[]),
            Self::Search => (
                &["q", "conversation", "author", "from", "until", "attachments", "before"],
                &["q"],
            ),
            Self::Unread | Self::StatusClear | Self::Export => (&[], &[]),
            Self::StatusSet => (&["availability", "note", "until"], &["availability"]),
            Self::People => (&["q"], &["q"]),
            Self::AttachmentGet => (&["conversation", "attachment"], &["conversation", "attachment"]),
            Self::DirectOpen => (&["member"], &["member"]),
            Self::GroupCreate => (&["title", "members"], &[]),
            Self::ChannelOpen => (&["title", "members", "context_kind", "context_id"], &[]),
            Self::MembersAdd => (&["conversation", "members"], &["conversation", "members"]),
            Self::MemberRemove => (&["conversation", "member"], &["conversation", "member"]),
            Self::PreferencesSet => (
                &["conversation", "notify", "muted_until", "is_pinned", "is_archived"],
                CONVERSATION,
            ),
            Self::DraftSave => (&["conversation", "draft"], CONVERSATION),
            Self::ReadMark => (&["conversation", "up_to"], &["conversation", "up_to"]),
            Self::MessageSend => (
                &["conversation", "body", "thread_root", "client_ref"],
                &["conversation", "body"],
            ),
            Self::MessageAppend => (
                &["conversation", "message", "text"],
                &["conversation", "message", "text"],
            ),
            Self::MessageEdit => (
                &["conversation", "message", "body"],
                &["conversation", "message", "body"],
            ),
            Self::React | Self::Unreact => (
                &["conversation", "message", "emoji"],
                &["conversation", "message", "emoji"],
            ),
            Self::MessageDelete | Self::Pin | Self::Unpin | Self::Bookmark | Self::Unbookmark => (MESSAGE, MESSAGE),
        }
    }

    /// The JSON Schema of its arguments.
    fn schema(self) -> Map<String, Value> {
        let (fields, required) = self.fields();
        let properties: Map<String, Value> = fields
            .iter()
            .map(|field| ((*field).to_owned(), self.property(field)))
            .collect();
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(properties));
        schema.insert("required".to_owned(), json!(required));
        schema.insert("additionalProperties".to_owned(), json!(false));
        schema
    }

    /// The JSON Schema of the argument `field`.
    fn property(self, field: &str) -> Value {
        let key = |of: &str| json!({ "type": "integer", "minimum": 1, "description": format!("the {of}'s key") });
        let member = json!({
            "type": "string",
            "pattern": "^[pa]:[0-9]+$",
            "description": "p:12 for a person, a:3 for an agent",
        });
        let moment = json!({ "type": "string", "format": "date-time" });
        let text = |max: usize| json!({ "type": "string", "maxLength": max });
        match field {
            "conversation" if self == Self::Search => {
                json!({ "type": "integer", "description": "only in this conversation" })
            }
            "conversation" => key("conversation"),
            "message" => key("message"),
            "attachment" => key("file"),
            "after" if self == Self::ConversationsList => {
                json!({ "type": "integer", "description": "the last conversation of the page before" })
            }
            "before" => json!({ "type": "integer", "description": "the page before this message" }),
            "after" => json!({ "type": "integer", "description": "the page after this message" }),
            "archive" => json!({ "type": "boolean", "default": false }),
            "q" => text(crate::MAX_SEARCH_CHARS),
            "author" => json!({ "type": "string", "description": "only by this member, such as p:12" }),
            "after_activity" | "from" | "until" => moment,
            "attachments" => json!({ "type": "boolean", "description": "only messages with files" }),
            "member" => member,
            "members" => json!({ "type": "array", "items": member, "maxItems": crate::MAX_MEMBERS_AT_ONCE }),
            "title" => text(120),
            "context_kind" => json!({ "type": "string", "description": "such as project" }),
            "context_id" => json!({ "type": "integer" }),
            "notify" => json!({ "type": "string", "enum": ["all", "mentions", "none"] }),
            "muted_until" => json!({ "type": ["string", "null"], "format": "date-time" }),
            "is_pinned" | "is_archived" => json!({ "type": "boolean" }),
            "draft" => json!({ "type": ["string", "null"], "maxLength": crate::MAX_BODY_CHARS }),
            "up_to" => json!({ "type": "integer", "description": "the last message read" }),
            "body" => text(crate::MAX_BODY_CHARS),
            "thread_root" => json!({ "type": "integer", "description": "the message it replies to" }),
            "client_ref" => json!({ "type": "string", "maxLength": 64, "description": "your own key for it" }),
            "text" => json!({ "type": "string", "description": "the text to add, starting with what separates it" }),
            "emoji" => json!({ "type": "string", "description": "one emoji" }),
            "availability" => json!({ "type": "string", "enum": ["available", "busy", "away", "do_not_disturb"] }),
            "note" => text(crate::MAX_STATUS_NOTE_CHARS),
            _ => json!({}),
        }
    }

    /// Locks what it changes first, then asks for the rights, then for the membership, then reads the arguments, then
    /// does what the route does.
    async fn run<H: ChatHolder>(self, holder: &H, input: Value) -> laravel::Result<Value> {
        let account = holder.chat_account().or_abort(403)?;
        let user = &account;
        if self.effect() != Effect::Reads {
            if let Some(opening) = self.opening(user.member(), &input) {
                locked_for_opening(&opening).await?;
            } else if let Some(conversation) = conversation_named(&input) {
                lock_ahead(conversation).await?;
            } else {
                lock_on_sqlite(ConversationId::new(0)).await?;
            }
        }
        let may = user.may(ChatAbility::Use).await?
            && (self.ability() == ChatAbility::Use || user.may(self.ability()).await?);
        laravel::abort_unless(may, 403)?;
        let member = user.member();
        if self.names() == Names::Nothing {
            return self.alone::<H::User>(user, input).await;
        }
        let ConversationKey { conversation } = key(&input).await?;
        // Joining is for who isn't a member yet: the application decides, in the change.
        if self == Self::ChannelJoin {
            return answer(&conversations::joined(conversation, member).await?);
        }
        let own = membership(conversation, member).await?;
        match self.names() {
            Names::Message => {
                let MessageKey { message } = key(&input).await?;
                let author = author_in(conversation, message).await?;
                let changes_text = matches!(self, Self::MessageAppend | Self::MessageEdit);
                if changes_text && author != Some(member) {
                    return Err(refused(ONLY_THE_AUTHOR));
                }
                self.on_message(user, message, input).await
            }
            Names::Attachment => {
                let AttachmentKey { attachment } = key(&input).await?;
                attachment_in(conversation, attachment).await?;
                answer(&Download::of::<H::User>(attachment, user).await?)
            }
            Names::Conversation | Names::Nothing => {
                self.in_conversation::<H::User>(user, conversation, own.role, input)
                    .await
            }
        }
    }

    /// The direct conversation or the context's channel the tool opens, as its arguments name it, read without
    /// checking them: arguments that name none are refused later.
    fn opening(self, member: Member, input: &Value) -> Option<Opening> {
        match self {
            Self::DirectOpen => {
                let other = input.get("member")?.as_str()?.parse::<Member>().ok()?;
                (other != member).then(|| Opening::Direct(direct_key(member, other)))
            }
            Self::ChannelOpen => {
                let kind = input.get("context_kind")?.as_str()?;
                let id = input.get("context_id")?.as_i64()?;
                Context::new(kind, id).ok().map(Opening::Context)
            }
            _ => None,
        }
    }

    /// What a tool that names no conversation does.
    async fn alone<U: ChatUser>(self, user: &impl ChatAccount, input: Value) -> laravel::Result<Value> {
        let member = user.member();
        match self {
            Self::ConversationsList => answer(&Listing {
                conversations: conversations::listed(member, arguments(input).await?).await?,
            }),
            Self::BookmarksList => {
                let OlderQuery { before } = arguments(input).await?;
                answer(&crate::bookmarks_of(member, before).await?)
            }
            Self::Search => answer(&routes::found(member, arguments(input).await?).await?),
            Self::Unread => answer(&crate::unread_of(member).await?),
            Self::People => answer(&People {
                people: routes::people_found(member, &arguments(input).await?).await?,
            }),
            Self::DirectOpen => answer(&conversations::opened_direct(member, arguments(input).await?).await?),
            Self::GroupCreate => answer(&conversations::created_group(member, arguments(input).await?).await?),
            Self::ChannelOpen => answer(&conversations::opened_channel(member, &arguments(input).await?).await?),
            Self::StatusSet => answer(&status::set(member, arguments(input).await?).await?),
            Self::StatusClear => crate::clear_status(member).await.map(nothing),
            // An export is heard as one, so it only runs for a call that gets it.
            Self::Export => {
                refuse_unknown_arguments()?;
                answer(&Exported {
                    export: crate::export(member).await?,
                    download_url: export_address_for::<U>(user)?,
                    expires_in_seconds: SIGNED_FOR_MINUTES * 60,
                })
            }
            _ => unreachable!("{} names a conversation", self.name()),
        }
    }

    /// What a tool does in the conversation it names, for a member of it with `role`.
    async fn in_conversation<U: ChatUser>(
        self,
        user: &impl ChatAccount,
        conversation: ConversationId,
        role: Role,
        input: Value,
    ) -> laravel::Result<Value> {
        let member = user.member();
        match self {
            Self::ConversationGet => answer(&conversations::shown(conversation, member).await?),
            Self::MessagesList => {
                let asked: PageQuery = arguments(input).await?;
                answer(&crate::messages(conversation, member, asked.page()).await?)
            }
            Self::PinsList => answer(&Pinned {
                messages: crate::pins_of(conversation, member).await?,
            }),
            Self::AttachmentUploadUrl => answer(&Upload {
                url: upload_address::<U>(conversation, user).await?,
                expires_in_seconds: SIGNED_FOR_MINUTES * 60,
            }),
            Self::MembersAdd => {
                crate::conversations::may_add_members(conversation, member).await?;
                conversations::added(conversation, member, arguments(input).await?)
                    .await
                    .map(nothing)
            }
            Self::MemberRemove => {
                let MemberKey { member: removed } = arguments(input).await?;
                let removed = parsed("member", removed.parse::<Member>())?;
                conversations::removed(conversation, user, role, removed)
                    .await
                    .map(nothing)
            }
            Self::PreferencesSet => {
                answer(&conversations::preferred(conversation, member, arguments(input).await?).await?)
            }
            Self::DraftSave => conversations::drafted(conversation, member, arguments(input).await?)
                .await
                .map(nothing),
            Self::ReadMark => {
                let ReadInput { up_to } = arguments(input).await?;
                answer(&crate::mark_read(conversation, member, up_to).await?)
            }
            Self::Typing => conversations::typed(conversation, member).await.map(nothing),
            Self::ConversationArchive => answer(&conversations::archived(conversation, user, role).await?),
            Self::ConversationUnarchive => answer(&conversations::unarchived(conversation, user, role).await?),
            Self::ConversationDelete => crate::delete_conversation(conversation, member).await.map(nothing),
            Self::MessageSend => {
                let asked: TextMessage = arguments(input).await?;
                let sent = routes::sent(conversation, user, asked.into()).await?;
                answer(&Sending {
                    message: sent.message,
                    is_new: sent.is_new,
                })
            }
            _ => unreachable!("{} doesn't name a conversation alone", self.name()),
        }
    }

    /// What a tool does with the message `message` it names.
    async fn on_message(self, user: &impl ChatAccount, message: MessageId, input: Value) -> laravel::Result<Value> {
        let member = user.member();
        match self {
            Self::ThreadGet => {
                let asked: PageQuery = arguments(input).await?;
                answer(&crate::thread(message, member, asked.page()).await?)
            }
            Self::MessageAppend => {
                let Appended { text } = arguments(input).await?;
                answer(&crate::append(message, member, &text).await?)
            }
            Self::MessageEdit => answer(&routes::edited(message, user, arguments(input).await?).await?),
            Self::MessageDelete => routes::deleted(message, user).await.map(nothing),
            Self::React => crate::react(message, member, emoji(message, member, input).await?)
                .await
                .map(nothing),
            Self::Unreact => crate::unreact(message, member, emoji(message, member, input).await?)
                .await
                .map(nothing),
            Self::Pin => crate::pin(message, member).await.map(nothing),
            Self::Unpin => crate::unpin(message, member).await.map(nothing),
            Self::Bookmark => crate::bookmark(message, member).await.map(nothing),
            Self::Unbookmark => crate::unbookmark(message, member).await.map(nothing),
            _ => unreachable!("{} doesn't name a message", self.name()),
        }
    }
}

/// The answer of a tool that changes something and has nothing more to say.
fn nothing((): ()) -> Value {
    json!({})
}

/// The emoji of a reaction the arguments name.
async fn emoji(message: MessageId, member: Member, input: Value) -> laravel::Result<crate::Emoji> {
    let EmojiKey { emoji } = arguments(input).await?;
    reaction_of(message, member, &emoji).await
}

struct ChatTool<H: McpHolder> {
    action: Action,
    area: H::Area,
    holder: PhantomData<fn() -> H>,
}

impl<H: ChatHolder> Tool<H> for ChatTool<H> {
    fn name(&self) -> &'static str {
        self.action.name()
    }

    fn area(&self) -> H::Area {
        self.area
    }

    fn effect(&self) -> Effect {
        self.action.effect()
    }

    fn description(&self, _: &H) -> String {
        lang::get!(self.action.description())
    }

    fn input_schema(&self) -> Map<String, Value> {
        self.action.schema()
    }

    fn call<'a>(&'a self, user: &'a H, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(self.action.run(user, arguments))
    }
}

/// The conversation the arguments name, when they name one by a key, for the lock a change takes first.
fn conversation_named(input: &Value) -> Option<ConversationId> {
    input
        .get("conversation")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .map(ConversationId::new)
}

/// The key the arguments hold, read alone: a validation error for one that is missing or no key.
async fn key<K: for<'de> Deserialize<'de> + laravel::validation::Validate + Sync>(input: &Value) -> laravel::Result<K> {
    arguments(input.clone()).await
}

/// The author of the message `id`, which is one of `conversation`'s: `404` otherwise, as for a message that isn't
/// there.
async fn author_in(conversation: ConversationId, id: MessageId) -> laravel::Result<Option<Member>> {
    let message: Option<MessageRow> = db::table("chat_messages")
        .filter(col("id").eq(id))
        .filter(col("conversation_id").eq(conversation))
        .first()
        .await?;
    Ok(message.or_abort(404)?.author())
}

/// `404` unless the file `id` belongs to a message of `conversation`, as for a file that isn't there.
async fn attachment_in(conversation: ConversationId, id: AttachmentId) -> laravel::Result<()> {
    let is_there = db::table("chat_attachments")
        .join(
            "chat_messages",
            col("chat_messages.id").eq(col("chat_attachments.message_id")),
        )
        .filter(col("chat_attachments.id").eq(id))
        .filter(col("chat_messages.conversation_id").eq(conversation))
        .exists()
        .await?;
    is_there.then_some(()).or_abort(404)
}

/// The JSON of `value`, which a client gets as text and as structured content.
fn answer(value: &impl Serialize) -> laravel::Result<Value> {
    Ok(serde_json::to_value(value)?)
}

/// The conversation a tool names.
#[laravel::input]
struct ConversationKey {
    #[validate(required)]
    conversation: ConversationId,
}

/// The message a tool names.
#[laravel::input]
struct MessageKey {
    #[validate(required)]
    message: MessageId,
}

/// The file a tool names.
#[laravel::input]
struct AttachmentKey {
    #[validate(required)]
    attachment: AttachmentId,
}

/// The member to take out of a conversation, such as `p:12`.
#[laravel::input]
struct MemberKey {
    #[validate(required)]
    member: String,
}

/// The emoji of a reaction.
#[laravel::input]
struct EmojiKey {
    #[validate(required)]
    emoji: String,
}

/// Text to add to a message.
#[laravel::input]
struct Appended {
    #[validate(required)]
    text: String,
}

/// A message of text to send; files come through the address of `chat_attachment_upload_url`.
#[laravel::input]
struct TextMessage {
    #[validate(required)]
    body: String,
    thread_root: Option<MessageId>,
    client_ref: Option<String>,
}

impl From<TextMessage> for Outgoing {
    fn from(message: TextMessage) -> Self {
        Self {
            body: Some(message.body),
            thread_root: message.thread_root,
            client_ref: message.client_ref,
            ..Self::default()
        }
    }
}

#[derive(Serialize)]
struct Listing {
    conversations: Vec<crate::Listed>,
}

#[derive(Serialize)]
struct Pinned {
    messages: Vec<crate::Message>,
}

#[derive(Serialize)]
struct People {
    people: Vec<crate::http::Profiled>,
}

#[derive(Serialize)]
struct Sending {
    message: crate::Message,
    is_new: bool,
}

#[derive(Serialize)]
struct Download {
    attachment: crate::Attachment,
    url: String,
    expires_in_seconds: i64,
}

impl Download {
    /// The file `id` with the address that hands it out to `user` for the next five minutes, at the routes of `U`.
    async fn of<U: ChatUser>(id: AttachmentId, user: &impl ChatAccount) -> laravel::Result<Self> {
        Ok(Self {
            attachment: crate::attachment(id, user.member()).await?,
            url: address_for::<U>(id, user)?,
            expires_in_seconds: SIGNED_FOR_MINUTES * 60,
        })
    }
}

#[derive(Serialize)]
struct Exported {
    export: crate::Export,
    download_url: String,
    expires_in_seconds: i64,
}

#[derive(Serialize)]
struct Upload {
    url: String,
    expires_in_seconds: i64,
}
