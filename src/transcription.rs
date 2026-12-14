//! Writing down what a voice message says: a queued job hands the recording to the application's speech-to-text
//! service and keeps its words with the attachment, where a search finds them.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::storage;

use crate::events::MessageTranscribed;
use crate::locking::{ATTEMPTS, locked, recipients};
use crate::rows::{AttachmentRow, MessageRow, attachments_of};
use crate::sending::search_text;
use crate::{AttachmentId, ConversationId, Message, MessageId, Uploads};

/// The most characters of a transcript that are kept.
const MAX_TRANSCRIPT_CHARS: usize = 50_000;

/// A speech-to-text service, such as a Whisper server of the application's own, which the chat asks what a voice
/// message says. Give it to the chat with
/// [`ChatServiceProvider::transcribe_with`](crate::ChatServiceProvider::transcribe_with).
///
/// It runs in a queued job, which tries five times, waiting longer each time, before it gives up: an error leaves the
/// voice message without a transcript.
///
/// ```ignore
/// use laravel_rust_chat::{Recording, Transcriber};
///
/// struct Whisper;
///
/// impl Transcriber for Whisper {
///     async fn transcribe(&self, recording: Recording) -> laravel::Result<String> {
///         // Send recording.bytes to the service and answer with its text.
///     }
/// }
/// ```
pub trait Transcriber: Send + Sync + 'static {
    /// What `recording` says, as text.
    fn transcribe(&self, recording: Recording) -> impl Future<Output = laravel::Result<String>> + Send;
}

/// A voice message's sound file, handed to a [`Transcriber`].
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Recording {
    /// Its type, as its content shows it: `video/webm` from Chrome, `video/mp4` from Safari,
    /// `audio/opus` from Firefox.
    pub media_type: String,
    /// The file, at most as long as [`Uploads::max_file_bytes`] lets a file be.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recording")
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// The application's [`Transcriber`], if it gave one, as the container holds it.
#[derive(Clone, Default)]
pub(crate) struct Transcription(Option<Arc<dyn AnyTranscriber>>);

impl fmt::Debug for Transcription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Transcription(on)"
        } else {
            "Transcription(off)"
        })
    }
}

impl Transcription {
    pub(crate) fn by(transcriber: impl Transcriber) -> Self {
        Self(Some(Arc::new(transcriber)))
    }
}

/// What a [`Transcriber`] answers, boxed so that the container can hold any of them.
type Transcript<'a> = Pin<Box<dyn Future<Output = laravel::Result<String>> + Send + 'a>>;

/// [`Transcriber`] as a trait object.
trait AnyTranscriber: Send + Sync {
    fn transcribe(&self, recording: Recording) -> Transcript<'_>;
}

impl<T: Transcriber> AnyTranscriber for T {
    fn transcribe(&self, recording: Recording) -> Transcript<'_> {
        Box::pin(Transcriber::transcribe(self, recording))
    }
}

/// Queues the transcription of the voice message `message`, when the application gave the chat a [`Transcriber`];
/// in a transaction, the job is queued once it commits.
pub(crate) async fn queue(message: &Message) -> laravel::Result<()> {
    let transcription = laravel::resolve::<Transcription>().await?;
    if transcription.0.is_none() {
        return Ok(());
    }
    for attachment in message
        .attachments
        .iter()
        .filter(|attachment| attachment.is_recording())
    {
        TranscribeRecording {
            attachment_id: attachment.id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Writes down what the recording of the attachment `attachment_id` says.
#[derive(Queueable)]
pub(crate) struct TranscribeRecording {
    attachment_id: AttachmentId,
}

#[job(name = "chat.transcribe", tries = 5, backoff = [30.seconds(), 2.minutes(), 10.minutes()], timeout = 10.minutes())]
impl TranscribeRecording {
    async fn handle(self, transcription: Inject<Transcription>, uploads: Inject<Uploads>) -> laravel::Result<()> {
        let Some(transcriber) = &transcription.0 else {
            return Ok(());
        };
        let Some(attachment) = db::table("chat_attachments")
            .filter(col("id").eq(self.attachment_id))
            .first::<AttachmentRow>()
            .await?
            .map(AttachmentRow::into_attachment)
        else {
            return Ok(());
        };
        let bytes = storage::disk(&attachment.disk)?
            .get_with_limit(&attachment.path, uploads.max_file_bytes)
            .await?;
        let words = transcriber
            .transcribe(Recording {
                media_type: attachment.media_type.clone(),
                bytes: bytes.to_vec(),
            })
            .await?;
        keep_transcript(attachment.message_id, self.attachment_id, &readable(&words)).await
    }
}

/// Keeps `transcript` with the attachment, and in what a search reads of its message; nothing when the message was
/// deleted in the meantime.
async fn keep_transcript(message: MessageId, attachment: AttachmentId, transcript: &str) -> laravel::Result<()> {
    let Some(conversation) = db::table("chat_messages")
        .filter(col("id").eq(message))
        .value::<ConversationId>("conversation_id")
        .await?
    else {
        return Ok(());
    };
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let conversation = locked(conversation).await?;
        let Some(row) = db::table("chat_messages")
            .filter(col("id").eq(message))
            .filter(col("deleted_at").is_null())
            .first::<MessageRow>()
            .await?
        else {
            return Ok(());
        };
        let updated = db::table("chat_attachments")
            .filter(col("id").eq(attachment))
            .update(values! { transcript: transcript })
            .await?;
        if updated == 0 {
            return Ok(());
        }
        let files = attachments_of(&[message]).await?;
        let words = search_text(
            row.body.as_ref(),
            files
                .iter()
                .flat_map(|file| std::iter::once(file.name.as_str()).chain(file.transcript.as_deref())),
        );
        db::table("chat_messages")
            .filter(col("id").eq(message))
            .update(values! { search_text: words })
            .await?;
        MessageTranscribed {
            conversation_id: conversation.id,
            message_id: message,
            attachment_id: attachment,
            transcript: transcript.to_owned(),
            recipients: recipients(conversation.id).await?,
        }
        .dispatch()
        .await
    })
    .await
}

/// `words` as a transcript keeps them: at most [`MAX_TRANSCRIPT_CHARS`] characters, without control characters other
/// than line breaks, and without bidi characters that would turn the text around.
fn readable(words: &str) -> String {
    words
        .trim()
        .chars()
        .filter(|c| (!c.is_control() || *c == '\n') && !crate::visible::reorders(c.encode_utf8(&mut [0; 4])))
        .take(MAX_TRANSCRIPT_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use laravel::db::{self, col};
    use laravel::foundation::ApplicationBuilder;
    use laravel::testing::prelude::*;
    use laravel::{broadcast, queue, storage};

    use super::{Recording, TranscribeRecording, Transcriber, readable};
    use crate::{
        Attachment, ChatServiceProvider, FileName, Member, Message, NewAttachment, NewMessage, delete, open_direct,
        send,
    };

    const ADA: Member = Member::Person(1);

    /// A speech-to-text service that is down.
    struct Down;

    impl Transcriber for Down {
        fn transcribe(&self, _recording: Recording) -> impl Future<Output = laravel::Result<String>> + Send {
            std::future::ready(Err(laravel::abort(503)))
        }
    }

    /// A speech-to-text service that hears the same words in every recording.
    struct Hearing;

    impl Transcriber for Hearing {
        fn transcribe(&self, _recording: Recording) -> impl Future<Output = laravel::Result<String>> + Send {
            std::future::ready(Ok("Gehört".to_owned()))
        }
    }

    fn with(provider: ChatServiceProvider) -> ApplicationBuilder {
        Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_providers(|providers| {
                providers.add(provider);
            })
            .refresh_database()
    }

    fn without_a_service() -> Application {
        with(ChatServiceProvider::new()).create()
    }

    fn with_a_service_that_is_down() -> Application {
        with(ChatServiceProvider::new().transcribe_with(Down)).create()
    }

    fn with_a_service() -> Application {
        with(ChatServiceProvider::new().transcribe_with(Hearing)).create()
    }

    /// A voice message of Ada's to Grace, its recording on the faked disk; its transcription held back in a fake
    /// queue.
    async fn a_voice_message() -> laravel::Result<Message> {
        storage::disk("local")?
            .put("chat/voice.webm", b"\x1a\x45\xdf\xa3".to_vec())
            .await?;
        let direct = open_direct(ADA, Member::Person(2)).await?;
        let recording = NewAttachment::stored(
            "local",
            "chat/voice.webm",
            FileName::parse("voice.webm")?,
            "video/webm",
            4,
        );
        Ok(send(direct.id, ADA, NewMessage::voice(recording)).await?.message)
    }

    async fn transcript(recording: &Attachment) -> laravel::Result<Option<String>> {
        db::table("chat_attachments")
            .filter(col("id").eq(recording.id))
            .value("transcript")
            .await
    }

    #[laravel::test(app = without_a_service)]
    async fn without_a_service_no_recording_waits_for_one(_app: Application) -> laravel::Result<()> {
        let _broadcasts = broadcast::fake();
        let _disk = storage::fake("local")?;
        let queue = queue::fake();

        a_voice_message().await?;

        queue.assert_not_pushed::<TranscribeRecording>();
        Ok(())
    }

    #[laravel::test(app = with_a_service_that_is_down)]
    async fn a_service_that_is_down_fails_the_job_so_that_the_queue_tries_again(
        _app: Application,
    ) -> laravel::Result<()> {
        let _broadcasts = broadcast::fake();
        let _disk = storage::fake("local")?;
        let queue = queue::fake();
        let message = a_voice_message().await?;
        queue.assert_pushed_times::<TranscribeRecording>(1);
        drop(queue);

        let tried = TranscribeRecording {
            attachment_id: message.attachments[0].id,
        }
        .dispatch()
        .await;

        assert_eq!(tried.unwrap_err().status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(transcript(&message.attachments[0]).await?, None);
        Ok(())
    }

    #[laravel::test(app = with_a_service)]
    async fn a_message_deleted_before_its_transcript_gets_none(_app: Application) -> laravel::Result<()> {
        let broadcasts = broadcast::fake();
        let _disk = storage::fake("local")?;
        let queue = queue::fake();
        let message = a_voice_message().await?;
        delete(message.id, ADA).await?;
        drop(queue);

        TranscribeRecording {
            attachment_id: message.attachments[0].id,
        }
        .dispatch()
        .await?;

        assert_eq!(db::table("chat_attachments").count().await?, 0);
        broadcasts.assert_not_broadcasted::<crate::MessageTranscribed>();
        Ok(())
    }

    #[test]
    fn a_transcript_keeps_only_what_reads_safely() {
        assert_eq!(readable("  Hallo\u{0}\u{202E} Welt\r\nzwei  "), "Hallo Welt\nzwei");
        assert_eq!(readable(&"a".repeat(60_000)).len(), 50_000);
    }
}
