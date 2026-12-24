use std::fmt;

use crate::messages::{
    BODY_CONTROL_CHARACTER, BODY_EMPTY, BODY_TOO_LONG, CLIENT_REF_INVALID, CONTEXT_KIND_INVALID, DRAFT_TOO_LONG,
    EMOJI_INVALID, FILE_NAME_INVALID, LINK_SCHEME, MEMBER_INVALID, NESTED_TOO_DEEPLY, STATUS_NOTE_INVALID,
    TEXT_TURNED_AROUND, TITLE_INVALID, TOO_MANY_MENTIONS,
};

/// Why a text isn't one of the package's values. It displays as its message in English, the key of its translation.
///
/// ```
/// use laravel_rust_chat::{Body, ParseError};
///
/// let error = Body::parse("  ").unwrap_err();
///
/// assert_eq!(error, ParseError::BodyEmpty);
/// assert_eq!(error.to_string(), "Write a message.");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParseError {
    /// Not a [`Member`](crate::Member), `p:12` or `a:3`.
    Member,
    /// A [`Body`](crate::Body) that shows nothing: only whitespace or invisible characters.
    BodyEmpty,
    /// A [`Body`](crate::Body) longer than [`MAX_BODY_CHARS`](crate::MAX_BODY_CHARS).
    BodyTooLong,
    /// A [`Body`](crate::Body) with a control character other than a line break or a tab.
    BodyControlCharacter,
    /// A [`Body`](crate::Body) or a [`Title`](crate::Title) with a bidi embedding, override or isolate, which turns the
    /// text after it around.
    TurnedAround,
    /// A link in a [`Body`](crate::Body) that isn't a web or a mail address.
    LinkScheme,
    /// A [`Body`](crate::Body) that mentions more than [`MAX_MENTIONS`](crate::MAX_MENTIONS) members.
    TooManyMentions,
    /// A [`Body`](crate::Body) nested deeper than [`MAX_NESTING`](crate::MAX_NESTING).
    NestedTooDeeply,
    /// Not an [`Emoji`](crate::Emoji).
    Emoji,
    /// Not a [`Title`](crate::Title).
    Title,
    /// Not a [`Draft`](crate::Draft).
    Draft,
    /// Not the kind of a [`Context`](crate::Context).
    ContextKind,
    /// Not a [`ClientRef`](crate::ClientRef).
    ClientRef,
    /// Not a [`FileName`](crate::FileName).
    FileName,
    /// Not a [`StatusNote`](crate::StatusNote).
    StatusNote,
}

impl ParseError {
    /// The error's message: an English sentence, the key of its translation, which the package's answers give in the
    /// current language.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Member => MEMBER_INVALID,
            Self::BodyEmpty => BODY_EMPTY,
            Self::BodyTooLong => BODY_TOO_LONG,
            Self::BodyControlCharacter => BODY_CONTROL_CHARACTER,
            Self::TurnedAround => TEXT_TURNED_AROUND,
            Self::LinkScheme => LINK_SCHEME,
            Self::TooManyMentions => TOO_MANY_MENTIONS,
            Self::NestedTooDeeply => NESTED_TOO_DEEPLY,
            Self::Emoji => EMOJI_INVALID,
            Self::Title => TITLE_INVALID,
            Self::Draft => DRAFT_TOO_LONG,
            Self::ContextKind => CONTEXT_KIND_INVALID,
            Self::ClientRef => CLIENT_REF_INVALID,
            Self::FileName => FILE_NAME_INVALID,
            Self::StatusNote => STATUS_NOTE_INVALID,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ParseError {}
