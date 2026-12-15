//! What a channel belongs to in the application.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ParseError;

/// A record of the application a channel belongs to, such as a project or a customer: its kind and its key.
///
/// The package knows nothing of projects or customers; it keeps one channel per context, and the application says
/// what the context is.
///
/// ```
/// use laravel_rust_chat::Context;
///
/// let project = Context::new("project", 12)?;
///
/// assert_eq!((project.kind(), project.id()), ("project", 12));
/// assert!(Context::new("Project!", 12).is_err());
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "ChatContext", type = "{ kind: string, id: number }")
)]
pub struct Context {
    kind: String,
    id: i64,
}

const MAX_KIND_CHARS: usize = 32;

/// A context as it was written, such as into a queued job, checked again when it is read.
#[derive(Deserialize)]
struct Written {
    kind: String,
    id: i64,
}

impl<'de> Deserialize<'de> for Context {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = Written::deserialize(deserializer)?;
        Self::new(&written.kind, written.id).map_err(serde::de::Error::custom)
    }
}

impl Context {
    /// The record `id` of the kind `kind`, a name of up to 32 lowercase letters, digits and underscores.
    ///
    /// # Errors
    ///
    /// [`ParseError::ContextKind`] for another kind of name.
    pub fn new(kind: &str, id: i64) -> Result<Self, ParseError> {
        let is_name = !kind.is_empty()
            && kind.len() <= MAX_KIND_CHARS
            && kind
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !is_name {
            return Err(ParseError::ContextKind);
        }
        Ok(Self {
            kind: kind.to_owned(),
            id,
        })
    }

    /// The kind of record, such as `project`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The record's key.
    #[must_use]
    pub const fn id(&self) -> i64 {
        self.id
    }
}

impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind, self.id)
    }
}
