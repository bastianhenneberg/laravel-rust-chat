//! The addresses the chat's MCP tools hand out to a client without a session: a file to download, and a message with
//! files to send. Each is signed for one member and lasts five minutes; the signature alone opens it, and its member
//! must still be a member of the conversation. An upload address sends one message, as its account may when it is
//! used: posting to it again answers with the message it sent.

use laravel::prelude::*;
use laravel::url;

use super::Actor;
use super::attachments::{SIGNED_FOR_MINUTES, handed_out};
use super::member_of;
use super::messages::{NewMessageInput, Outgoing, answered, sent};
use crate::{AttachmentId, ChatAbility, ChatUser, ConversationId, Member};

/// The address of the attachment `id` for `member`, which the signature alone opens for five minutes.
pub(crate) fn address_for(id: AttachmentId, member: Member) -> laravel::Result<String> {
    url::temporary_signed_route(
        file_for_member,
        SIGNED_FOR_MINUTES.minutes(),
        [("attachment", id.get().to_string()), ("member", member.to_string())],
    )
}

/// `GET /files/{attachment}/{member}`, signed: the file, for the member it was signed for while they are still a
/// member, without a session.
pub(crate) async fn file_for_member(Params((id, member)): Params<(AttachmentId, String)>) -> laravel::Result<Response> {
    let member = member.parse::<Member>().ok().or_abort(404)?;
    handed_out(id, member).await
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
struct Uploader<U> {
    user: U,
    granted: Granted,
}

impl<U: ChatUser> Actor for Uploader<U> {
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
/// minutes, as a form like the page's, without a session.
pub(crate) async fn upload_address<U: ChatUser>(id: ConversationId, user: &U) -> laravel::Result<String> {
    let could = |may: bool| if may { "1" } else { "0" }.to_owned();
    url::temporary_signed_route(
        store_upload::<U>,
        SIGNED_FOR_MINUTES.minutes(),
        [
            ("conversation", id.get().to_string()),
            ("account", user.auth_id().to_string()),
            ("once", format!("upload:{}", laravel::str::uuid())),
            ("voice", could(user.may(ChatAbility::UseVoice).await?)),
            ("everyone", could(user.may(ChatAbility::MentionEveryone).await?)),
        ],
    )
}

/// `POST /uploads/{conversation}/{account}`, signed: sends a message with files as the account the address names, as
/// the page sends one: while it may use the chat and is a member of the conversation, asked when the address is used.
/// `201` with the message, or `200` with the message this address sent before.
pub(crate) async fn store_upload<U: ChatUser>(
    Params((id, account)): Params<(ConversationId, i64)>,
    Query(granted): Query<Granted>,
    request: Request,
) -> laravel::Result<Response> {
    let user = U::account(account).await?.or_abort(404)?;
    laravel::abort_unless(user.may(ChatAbility::Use).await?, 403)?;
    member_of(id, user.member()).await?;
    let input: NewMessageInput = request.validate().await?;
    let mut outgoing: Outgoing = input.into();
    outgoing.client_ref = Some(granted.once.clone());
    let sent = sent(id, &Uploader { user, granted }, outgoing).await?;
    Ok(answered(sent))
}
