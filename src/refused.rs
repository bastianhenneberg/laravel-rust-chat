//! How a change answers when it isn't allowed or its input doesn't pass.

use std::fmt;

use laravel::errors::Status;
use laravel::lang;
use laravel::validation::InvalidInput;

/// A change that someone may not make, such as editing another member's message: it answers `403 Forbidden` with
/// its message in the current language.
#[derive(Clone, Debug, PartialEq, Eq, Status)]
#[status(403)]
#[non_exhaustive]
pub struct Refused {
    /// Why, as the English text of one of the package's messages, the key of its translation.
    pub message: &'static str,
    translated: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.translated)
    }
}

impl std::error::Error for Refused {}

/// The refusal with `message`, in the current language.
pub(crate) fn refused(message: &'static str) -> laravel::Error {
    Refused {
        message,
        translated: lang::get!(message),
    }
    .into()
}

/// The validation error (`422`) with `message` under `field`, in the current language.
pub(crate) fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, lang::get!(message));
    errors.into()
}
