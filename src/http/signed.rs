//! The addresses the chat's MCP tools hand out to a client without a session: a file to download, and a message with
//! files to send. Each is signed for one member, a person or an agent, and lasts five minutes; the signature alone
//! opens it, and when it is used, the account must still be allowed to use the chat and be a member of the
//! conversation. An upload address sends one message: posting to it again answers with the message it sent.
//!
//! The routes are those of `routes::<U>`, which find the member's account through [`ChatUser::account`], and an
//! address is signed for the routes of [`ChatHolder::User`]: when the two types differ, no address is found, and the
//! tool fails with an error that says so.
//!
//! [`ChatHolder::User`]: crate::mcp::ChatHolder::User

use laravel::http::Download;
use laravel::prelude::*;
use laravel::url;

use super::attachments::{SIGNED_FOR_MINUTES, handed_out};
use super::member_of;
use super::messages::{NewMessageInput, Outgoing, answered, sent};
use crate::{AttachmentId, ChatAbility, ChatAccount, ChatUser, ConversationId, Member};

/// The address of the attachment `id` for `account`, which the signature alone opens for five minutes, at the routes of
/// `U`.
pub(crate) fn address_for<U: ChatUser>(id: AttachmentId, account: &impl ChatAccount) -> laravel::Result<String> {
    url::temporary_signed_route(
        file_for_account::<U>,
        SIGNED_FOR_MINUTES.minutes(),
        [
            ("attachment", id.get().to_string()),
            ("account", account.member().to_string()),
        ],
    )
    .map_err(not_routed::<U>)
}

/// The address of `account`'s export, which the signature alone opens for five minutes, at the routes of `U`.
pub(crate) fn export_address_for<U: ChatUser>(account: &impl ChatAccount) -> laravel::Result<String> {
    url::temporary_signed_route(
        export_for_account::<U>,
        SIGNED_FOR_MINUTES.minutes(),
        [("account", account.member().to_string())],
    )
    .map_err(not_routed::<U>)
}

/// The account a signed address names, by its member's key, such as `p:12`: `404` when it is gone, or the key is none.
async fn signed_for<U: ChatUser>(key: &str) -> laravel::Result<U::Account> {
    let Ok(member) = key.parse::<Member>() else {
        return Err(laravel::abort(404));
    };
    U::account(member).await?.or_abort(404)
}

/// `GET /exports/{account}`, signed: the account's export as one ZIP archive, while it may use the chat and export,
/// asked when the address is used, without a session.
pub(crate) async fn export_for_account<U: ChatUser>(Params(account): Params<String>) -> laravel::Result<Download> {
    let user = signed_for::<U>(&account).await?;
    laravel::abort_unless(
        user.may(ChatAbility::Use).await? && user.may(ChatAbility::Export).await?,
        403,
    )?;
    Ok(super::export::downloaded(crate::export(user.member()).await?))
}

/// `error`, and when it is that the routes of `U` don't have the address, what to do about it: `routes::<U>` then
/// registers them for another account type. Any other error, such as a missing `APP_KEY`, stays as it is.
fn not_routed<U>(error: laravel::Error) -> laravel::Error {
    if !error.to_string().contains("no route's handler is") {
        return error;
    }
    let account = std::any::type_name::<U>();
    laravel::Error::msg(format!(
        "the chat's signed routes aren't those of `{account}`: register `laravel_rust_chat::routes::<{account}>`, the \
         type `ChatHolder::User` names ({error})"
    ))
}

/// `GET /files/{attachment}/{account}`, signed: the file, for the account it was signed for while it may use the chat
/// and is a member of the file's conversation, asked when the address is used, without a session.
pub(crate) async fn file_for_account<U: ChatUser>(
    Params((id, account)): Params<(AttachmentId, String)>,
) -> laravel::Result<Response> {
    let user = signed_for::<U>(&account).await?;
    laravel::abort_unless(user.may(ChatAbility::Use).await?, 403)?;
    handed_out(id, user.member()).await
}

/// What a signed upload address lets its account do besides sending text and files, as the application answered when
/// it was issued, and the key of the one message it sends.
#[laravel::query]
pub(crate) struct Granted {
    /// The `client_ref` of the message the address sends, so that posting to it again finds that message.
    once: String,
    /// Whether they could send a voice message.
    #[default]
    voice: bool,
    /// Whether they could mention everyone.
    #[default]
    everyone: bool,
}

/// The account a signed upload address names, which may do what it could when the address was issued and still may:
/// a token that let it do less than the browser does is gone at the address, and a right taken away since counts.
struct Uploader<A> {
    user: A,
    granted: Granted,
}

impl<A: ChatAccount> ChatAccount for Uploader<A> {
    fn member(&self) -> Member {
        self.user.member()
    }

    async fn may(&self, ability: ChatAbility) -> laravel::Result<bool> {
        let could = match ability {
            ChatAbility::UseVoice => self.granted.voice,
            ChatAbility::MentionEveryone => self.granted.everyone,
            _ => false,
        };
        Ok(could && self.user.may(ability).await?)
    }
}

/// The address at which `user`, a member of the conversation `id`, sends one message with files in the next five
/// minutes, as a form like the page's, without a session, at the routes of `U`.
pub(crate) async fn upload_address<U: ChatUser>(
    id: ConversationId,
    user: &impl ChatAccount,
) -> laravel::Result<String> {
    let could = |may: bool| if may { "1" } else { "0" }.to_owned();
    url::temporary_signed_route(
        store_upload::<U>,
        SIGNED_FOR_MINUTES.minutes(),
        [
            ("conversation", id.get().to_string()),
            ("account", user.member().to_string()),
            ("once", format!("upload:{}", laravel::str::uuid())),
            ("voice", could(user.may(ChatAbility::UseVoice).await?)),
            ("everyone", could(user.may(ChatAbility::MentionEveryone).await?)),
        ],
    )
    .map_err(not_routed::<U>)
}

/// `POST /uploads/{conversation}/{account}`, signed: sends a message with files as the account the address names, as
/// the page sends one: while it may use the chat and is a member of the conversation, asked when the address is used.
/// `201` with the message, or `200` with the message this address sent before.
pub(crate) async fn store_upload<U: ChatUser>(
    Params((id, account)): Params<(ConversationId, String)>,
    Query(granted): Query<Granted>,
    request: Request,
) -> laravel::Result<Response> {
    let user = signed_for::<U>(&account).await?;
    laravel::abort_unless(user.may(ChatAbility::Use).await?, 403)?;
    member_of(id, user.member()).await?;
    let input: NewMessageInput = request.validate().await?;
    let mut outgoing: Outgoing = input.into();
    outgoing.client_ref = Some(granted.once.clone());
    let sent = sent(id, &Uploader { user, granted }, outgoing).await?;
    Ok(answered(sent))
}
