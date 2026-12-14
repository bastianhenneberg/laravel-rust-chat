//! The emoji a member reacts with.

use std::fmt;

use icu_properties::CodePointSetData;
use icu_properties::props::{Emoji as EmojiCharacter, EmojiModifier, EmojiPresentation, RegionalIndicator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ParseError;

/// One emoji, as a reaction to a message: a character, a flag, a keycap, a skin tone or a sequence joined into one
/// picture, such as `👍`, `🇩🇪`, `👍🏽` or `👩‍💻`.
///
/// It is made only by [`parse`](Self::parse), which follows the grammar of a possible emoji in
/// [UTS #51](https://www.unicode.org/reports/tr51/#EBNF_and_Regex), with the properties of Unicode's character
/// database: a reaction can't be any other text.
///
/// ```
/// use laravel_rust_chat::Emoji;
///
/// assert_eq!(Emoji::parse("👩‍💻")?.as_str(), "👩‍💻");
/// assert!(Emoji::parse("ok").is_err());
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatEmoji", type = "string"))]
pub struct Emoji(String);

/// The most bytes an emoji takes; a subdivision's flag, the longest in use, takes 28.
const MAX_BYTES: usize = 32;

const ZERO_WIDTH_JOINER: char = '\u{200D}';
const EMOJI_PRESENTATION_SELECTOR: char = '\u{FE0F}';
const COMBINING_ENCLOSING_KEYCAP: char = '\u{20E3}';
const TAG_SPEC: std::ops::RangeInclusive<char> = '\u{E0020}'..='\u{E007E}';
const CANCEL_TAG: char = '\u{E007F}';

impl Emoji {
    /// Reads `text` as one emoji.
    ///
    /// # Errors
    ///
    /// [`ParseError::Emoji`] for anything but one emoji.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let is_one = !text.is_empty() && text.len() <= MAX_BYTES && text.split(ZERO_WIDTH_JOINER).all(is_element);
        if is_one {
            Ok(Self(text.to_owned()))
        } else {
            Err(ParseError::Emoji)
        }
    }

    /// The emoji.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `element` is one `zwj_element` of UTS #51: a flag of two regional indicators, or an emoji character with
/// a skin tone, a presentation selector (and a keycap), or a tag sequence, shown as an emoji rather than as text.
fn is_element(element: &str) -> bool {
    let emoji = CodePointSetData::new::<EmojiCharacter>();
    let presentation = CodePointSetData::new::<EmojiPresentation>();
    let modifier = CodePointSetData::new::<EmojiModifier>();
    let regional = CodePointSetData::new::<RegionalIndicator>();

    let chars: Vec<char> = element.chars().collect();
    match chars.as_slice() {
        [first, second] if regional.contains(*first) && regional.contains(*second) => true,
        [base, rest @ ..] if emoji.contains(*base) && !regional.contains(*base) => match rest {
            [] => presentation.contains(*base),
            [tone] if modifier.contains(*tone) => true,
            [EMOJI_PRESENTATION_SELECTOR] | [EMOJI_PRESENTATION_SELECTOR, COMBINING_ENCLOSING_KEYCAP] => true,
            [tags @ .., CANCEL_TAG] => !tags.is_empty() && tags.iter().all(|tag| TAG_SPEC.contains(tag)),
            _ => false,
        },
        _ => false,
    }
}

impl fmt::Display for Emoji {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Emoji {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Emoji {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_emoji_of_every_form() {
        for text in [
            "👍",
            "❤️",
            "☺️",
            "👍🏽",
            "🇩🇪",
            "1️⃣",
            "#️⃣",
            "👩‍💻",
            "👨‍👩‍👧‍👦",
            "🏳️‍🌈",
            "❤️‍🔥",
            "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
        ] {
            assert_eq!(Emoji::parse(text).map(|emoji| emoji.0), Ok(text.to_owned()), "{text:?}");
        }
    }

    #[test]
    fn refuses_text() {
        for text in [
            "",
            "ok",
            "a",
            "1",
            "#",
            "©",
            "👍 ",
            " 👍",
            "👍👍",
            "👍\u{200D}",
            "\u{200D}👍",
            "🇩",
            "🇩🇪🇩",
            "<b>",
            "👍\u{FE0E}",
            "🏴\u{E007F}",
            "x\u{FE0F}",
        ] {
            assert_eq!(Emoji::parse(text), Err(ParseError::Emoji), "{text:?}");
        }
    }

    #[test]
    fn refuses_what_the_column_cant_hold() {
        let long = ["👩"; 9].join("\u{200D}");
        assert!(long.len() > MAX_BYTES);
        assert_eq!(Emoji::parse(&long), Err(ParseError::Emoji));
    }
}
