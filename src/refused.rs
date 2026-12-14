//! How a change answers when it isn't allowed or its input doesn't pass.

use std::fmt;

use laravel::errors::Status;
use laravel::validation::InvalidInput;

/// A change that someone may not make, such as editing another member's message: it answers `403 Forbidden` with
/// its message, one of [`MESSAGES`](crate::MESSAGES).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Status)]
#[status(403)]
#[non_exhaustive]
pub struct Refused {
    /// Why, as one of [`MESSAGES`](crate::MESSAGES).
    pub message: &'static str,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for Refused {}

/// The refusal with `message`.
pub(crate) fn refused(message: &'static str) -> laravel::Error {
    Refused { message }.into()
}

/// The validation error (`422`) with `message` under `field`.
pub(crate) fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
