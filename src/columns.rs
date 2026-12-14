//! How the value types are stored: as the text they stand for, read back through their own parsing, so a row that
//! someone changed by hand into something the type refuses fails to load instead of passing as valid.

use laravel::db::{Decode, Nullable, Row, Value};

use crate::{Body, ClientRef, Draft, Emoji, FileName, ParseError, Title};

/// The error for a stored value its type refuses. It doesn't name the value: it is personal data.
fn unreadable(column: &str, error: ParseError) -> laravel::Error {
    laravel::Error::msg(format!("a stored {column} no longer reads: {error}"))
}

macro_rules! stored_as_text {
    ($($type:ty => $column:literal),+ $(,)?) => {$(
        impl Decode for $type {
            fn decode(row: &Row, index: usize) -> laravel::Result<Self> {
                Self::parse(&String::decode(row, index)?).map_err(|error| unreadable($column, error))
            }
        }

        impl<'a> From<&'a $type> for Value<'a> {
            fn from(value: &'a $type) -> Self {
                Value::Text(Some(value.as_str().into()))
            }
        }

        impl Nullable for $type {
            fn null() -> Value<'static> {
                String::null()
            }
        }
    )+};
}

stored_as_text! {
    Body => "message",
    Title => "title",
    Emoji => "emoji",
    Draft => "draft",
    ClientRef => "client_ref",
    FileName => "file name",
}
