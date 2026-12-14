//! The addresses the chat's MCP tools hand out to a client without a session: a file to download, and a message with
//! files to send. Each is signed for one member and lasts five minutes; the signature alone opens it, and its member
//! must still be a member of the conversation.

use laravel::prelude::*;
use laravel::url;

use super::Actor;
use super::attachments::{SIGNED_FOR_MINUTES, handed_out};
use super::member_of;
use super::messages::{NewMessageInput, answered, sent};
use crate::{AttachmentId, ChatAbility, ConversationId, Member};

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

/// What the signed address of an upload lets its member do besides sending text and files, as the application
/// answered when it was issued.
#[laravel::query]
pub(crate) struct Granted {
    /// Whether they may send a voice message.
    #[default]
    voice: bool,
    /// Whether they may mention everyone.
    #[default]
    everyone: bool,
}

/// The member a signed upload address names, with what it lets them do.
struct Uploader {
    member: Member,
    granted: Granted,
}

impl Actor for Uploader {
    fn member(&self) -> Member {
        self.member
    }

    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(match ability {
            ChatAbility::UseVoice => self.granted.voice,
            ChatAbility::MentionEveryone => self.granted.everyone,
            _ => false,
        }))
    }
}

/// The address at which `actor`, a member of the conversation `id` who may use the chat, sends one message with files
/// in the next five minutes, as a form like the page's, without a session.
pub(crate) async fn upload_address(id: ConversationId, actor: &impl Actor) -> laravel::Result<String> {
    let granted = |may: bool| if may { "1" } else { "0" }.to_owned();
    url::temporary_signed_route(
        store_upload,
        SIGNED_FOR_MINUTES.minutes(),
        [
            ("conversation", id.get().to_string()),
            ("member", actor.member().to_string()),
            ("voice", granted(actor.may(ChatAbility::UseVoice).await?)),
            ("everyone", granted(actor.may(ChatAbility::MentionEveryone).await?)),
        ],
    )
}

/// `POST /uploads/{conversation}/{member}`, signed: sends a message with files as the member the address names, while
/// they are still a member; `201` with it, or `200` with the message sent before under the same `client_ref`.
pub(crate) async fn store_upload(
    Params((id, member)): Params<(ConversationId, String)>,
    Query(granted): Query<Granted>,
    request: Request,
) -> laravel::Result<Response> {
    let member = member.parse::<Member>().ok().or_abort(404)?;
    member_of(id, member).await?;
    let input: NewMessageInput = request.validate().await?;
    let sent = sent(id, &Uploader { member, granted }, input.into()).await?;
    Ok(answered(sent))
}
