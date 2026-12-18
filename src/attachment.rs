//! Files sent with a message: kept private, and handed out only to the members of its conversation.

use std::fmt;

use laravel::Newtype;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::body::Redacted;
use crate::locking::{conversation_of, membership};
use crate::rows::AttachmentRow;
use crate::{Member, MessageId, ParseError};

/// The key of an attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct AttachmentId(i64);

impl AttachmentId {
    /// The attachment `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for AttachmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A file sent with a message, as a member sees it. Where the file lies stays inside the package: a member gets it only
/// through a short-lived signed address.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatAttachment"))]
pub struct Attachment {
    /// The attachment.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: AttachmentId,
    /// The message it was sent with.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub message_id: MessageId,
    /// The file's name as it was sent.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub name: FileName,
    /// The type read from the file's first bytes, such as `image/png`; `application/octet-stream` when they name none.
    pub media_type: String,
    /// The file's size in bytes.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub size: u64,
    /// What a voice message says, once it was transcribed.
    pub transcript: Option<String>,
    /// How long a voice message plays, in milliseconds, as the page that recorded it measured.
    pub duration_ms: Option<u32>,
    /// When it was sent.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub created_at: Timestamp,
    #[serde(skip)]
    pub(crate) disk: String,
    #[serde(skip)]
    pub(crate) path: String,
}

/// Shows only the first character of the transcript, as [`Body`](crate::Body) does of a message's text.
impl fmt::Debug for Attachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attachment")
            .field("id", &self.id)
            .field("message_id", &self.message_id)
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("size", &self.size)
            .field("transcript", &self.transcript.as_deref().map(Redacted))
            .field("created_at", &self.created_at)
            .finish_non_exhaustive()
    }
}

impl Attachment {
    /// Whether a browser may show the file within a page: a picture or a recording, neither of which can run code.
    /// Every other file, SVG and HTML included, is handed out to be saved.
    #[must_use]
    pub fn is_shown_inline(&self) -> bool {
        PICTURE_MEDIA_TYPES.contains(&self.media_type.as_str()) || self.is_recording()
    }

    /// Whether it is a recording, as a voice message is.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        is_recording(&self.media_type)
    }
}

/// Whether a file of the type `media_type` is a recording a browser plays.
pub(crate) fn is_recording(media_type: &str) -> bool {
    RECORDING_MEDIA_TYPES.contains(&media_type)
}

/// The pictures a browser shows within a page.
const PICTURE_MEDIA_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The recordings a browser plays, by the type their content shows. A browser records into a container that is
/// read as video: Chrome into `WebM`, Safari into `MP4`; Firefox records into Ogg, read as `audio/opus`.
const RECORDING_MEDIA_TYPES: [&str; 8] = [
    "video/webm",
    "video/mp4",
    "audio/m4a",
    "audio/aac",
    "audio/ogg",
    "audio/opus",
    "audio/mpeg",
    "audio/x-wav",
];

/// How large and how many the files sent with one message may be: give them to
/// [`ChatServiceProvider::uploads`](crate::ChatServiceProvider::uploads).
///
/// The route reads a form of at most 256 MiB and answers a larger one with `413`: `max_files` times `max_file_bytes`
/// beyond that lets a message hold more files only when they are smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uploads {
    /// The largest file, in bytes: 25 MB unless the application says.
    pub max_file_bytes: u64,
    /// The most files of one message: 10 unless the application says.
    pub max_files: usize,
    /// The disk the files are kept on, which must not be public: `local` unless the application says. The chat
    /// deletes only the files its messages hold, so the disk may hold the application's files too.
    pub disk: &'static str,
}

impl Default for Uploads {
    fn default() -> Self {
        Self {
            max_file_bytes: 25 * 1024 * 1024,
            max_files: 10,
            disk: "local",
        }
    }
}

/// A file stored on a disk, to be sent with a message: see [`NewMessage::with_attachments`](crate::NewMessage).
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct NewAttachment {
    pub(crate) disk: String,
    pub(crate) path: String,
    pub(crate) name: FileName,
    pub(crate) media_type: String,
    pub(crate) size: u64,
    pub(crate) duration_ms: Option<u32>,
}

impl NewAttachment {
    /// The file at `path` on the disk `disk`, named `name`, of the type `media_type` read from its first bytes and
    /// `size` bytes long.
    ///
    /// From then on the file belongs to the chat: it is deleted with its message, by a member, a moderator or
    /// [`prune`](crate::prune). Hand over a copy of a file the application keeps for itself.
    pub fn stored(disk: &str, path: &str, name: FileName, media_type: &str, size: u64) -> Self {
        Self {
            disk: disk.to_owned(),
            path: path.to_owned(),
            name,
            media_type: media_type.to_owned(),
            size,
            duration_ms: None,
        }
    }

    /// The recording, which plays for `milliseconds`.
    pub const fn lasting(mut self, milliseconds: u32) -> Self {
        self.duration_ms = Some(milliseconds);
        self
    }
}

/// The name of a sent file, as a member sees it: up to 255 characters that show something, without a control
/// character, a bidi character that turns the text around, or a `/` or `\` of a path.
///
/// ```
/// use laravel_rust_chat::FileName;
///
/// assert_eq!(FileName::parse("Angebot März.pdf")?.as_str(), "Angebot März.pdf");
/// assert!(FileName::parse("invoice\u{202E}fdp.exe").is_err());
/// assert!(FileName::parse("../etc/passwd").is_err());
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct FileName(String);

const MAX_FILE_NAME_CHARS: usize = 255;

impl FileName {
    /// Reads `text` as a file's name, without whitespace around it.
    ///
    /// # Errors
    ///
    /// - [`ParseError::TurnedAround`] for a bidi embedding, override or isolate.
    /// - [`ParseError::FileName`] for a name that shows nothing, is longer than 255 characters, or has a control
    ///   character, `/` or `\`.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.trim();
        if crate::visible::reorders(text) {
            return Err(ParseError::TurnedAround);
        }
        let is_name = crate::visible::shows_anything(text)
            && text.chars().count() <= MAX_FILE_NAME_CHARS
            && !text.chars().any(|c| c.is_control() || c == '/' || c == '\\');
        if !is_name {
            return Err(ParseError::FileName);
        }
        Ok(Self(text.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Shows only the first character, as [`Body`](crate::Body) does: a file's name can be personal.
impl fmt::Debug for FileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let first: String = self.0.chars().take(1).collect();
        write!(f, "FileName(\"{first}…\")")
    }
}

impl fmt::Display for FileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for FileName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// The file `id` of a message, when `viewer` is a member of its conversation, in three queries.
///
/// # Errors
///
/// - `404` when the file isn't there, its message was deleted, or `viewer` isn't a member of its conversation.
/// - The database's error.
pub async fn attachment(id: AttachmentId, viewer: Member) -> laravel::Result<Attachment> {
    let row: AttachmentRow = db::table("chat_attachments")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    let attachment = row.into_attachment();
    let conversation = conversation_of(attachment.message_id).await?;
    membership(conversation, viewer).await?;
    Ok(attachment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_shows_something_and_points_nowhere() {
        for name in [
            "",
            "   ",
            "\u{200B}",
            "a\0b",
            "a\nb",
            "dir/file",
            "dir\\file",
            &"a".repeat(256),
        ] {
            assert_eq!(FileName::parse(name), Err(ParseError::FileName), "{name:?}");
        }
        assert_eq!(FileName::parse("a\u{2066}b"), Err(ParseError::TurnedAround));
        assert_eq!(
            FileName::parse(&"ä".repeat(255)).map(|name| name.0.chars().count()),
            Ok(255)
        );
    }

    #[test]
    fn a_transcript_shows_only_its_first_character_in_debug_output() -> laravel::Result<()> {
        let attachment = Attachment {
            id: AttachmentId::new(1),
            message_id: MessageId::new(2),
            name: FileName::parse("voice.webm")?,
            media_type: "video/webm".to_owned(),
            duration_ms: None,
            size: 3,
            transcript: Some("Die Rechnungen sind bezahlt".to_owned()),
            created_at: Timestamp::UNIX_EPOCH,
            disk: "local".to_owned(),
            path: "chat/x.webm".to_owned(),
        };

        let shown = format!("{attachment:?}");

        assert!(shown.contains("\"D…\"") && !shown.contains("bezahlt"), "{shown}");
        Ok(())
    }
}
