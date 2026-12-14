//! What a member started to write in a conversation.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::{MAX_BODY_CHARS, ParseError};

/// A message a member started to write and hasn't sent, kept for them on every device.
///
/// It is any text a message may become, checked only for its length and control characters: a draft may not be
/// valid yet. Its debug output shows only its first character, `Draft("H…")`.
///
/// ```
/// use laravel_rust_chat::Draft;
///
/// assert_eq!(Draft::parse("See [the")?.as_str(), "See [the");
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatDraft", type = "string"))]
pub struct Draft(String);

impl Draft {
    /// Reads `text` as a draft.
    ///
    /// # Errors
    ///
    /// [`ParseError::Draft`] for more than [`MAX_BODY_CHARS`] characters, or a control character other than a line
    /// break or a tab.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.chars().count() > MAX_BODY_CHARS || text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(ParseError::Draft);
        }
        Ok(Self(text))
    }

    /// The draft.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.chars().next() {
            Some(first) => write!(f, "Draft(\"{first}…\")"),
            None => f.write_str("Draft(\"\")"),
        }
    }
}

impl Serialize for Draft {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_shows_only_the_first_character() {
        assert_eq!(format!("{:?}", Draft::parse("Secret plan").unwrap()), "Draft(\"S…\")");
    }

    #[test]
    fn refuses_what_no_message_could_become() {
        assert_eq!(Draft::parse(&"a".repeat(MAX_BODY_CHARS + 1)), Err(ParseError::Draft));
        assert_eq!(Draft::parse("bell\u{7}"), Err(ParseError::Draft));
        assert_eq!(Draft::parse("a\r\nb").map(|draft| draft.0), Ok("a\nb".to_owned()));
    }
}
