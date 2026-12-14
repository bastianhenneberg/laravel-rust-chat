//! The title of a group or a channel.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ParseError;

/// The title of a group or a channel: one line of at most 120 characters, without whitespace around it.
///
/// ```
/// use laravel_rust_chat::Title;
///
/// assert_eq!(Title::parse("  Launch  ")?.as_str(), "Launch");
/// assert!(Title::parse("").is_err());
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Title(String);

const MAX_CHARS: usize = 120;

impl Title {
    /// Reads `text` as a title.
    ///
    /// # Errors
    ///
    /// [`ParseError::Title`] for text that is empty, longer than 120 characters or has a control character.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_CHARS || text.chars().any(char::is_control) {
            return Err(ParseError::Title);
        }
        Ok(Self(text.to_owned()))
    }

    /// The title.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Title {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Title {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_one_line_of_up_to_120_characters() {
        assert_eq!(
            Title::parse(&"ä".repeat(120)).map(|title| title.0.chars().count()),
            Ok(120)
        );
        for text in ["", "   ", &"a".repeat(121), "two\nlines", "tab\there"] {
            assert_eq!(Title::parse(text), Err(ParseError::Title), "{text:?}");
        }
    }
}
