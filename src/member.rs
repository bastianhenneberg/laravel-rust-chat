//! Who takes part in a conversation: a person or an AI agent of the application.

use std::fmt;
use std::str::FromStr;

use laravel::Enum;
use laravel::db::{Condition, col};
use serde::{Deserialize, Serialize};

use crate::ParseError;

/// A person or an AI agent, each by the key the application gives it.
///
/// An agent is a member like a person: it is mentioned, reacts and has unread messages. A `match` on a member makes
/// every place that handles one think of both. In JSON it is `{"kind": "person", "id": 12}`; in a message's text a
/// mention of it is `<@p:12>`, and its [`Display`](fmt::Display) is the `p:12` inside.
///
/// ```
/// use laravel_rust_chat::Member;
///
/// let ada: Member = "p:12".parse()?;
///
/// assert_eq!(ada, Member::Person(12));
/// assert_eq!(Member::Agent(3).to_string(), "a:3");
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatMember"))]
pub enum Member {
    /// A person: an account of the application, by its key.
    Person(#[cfg_attr(feature = "typescript", ts(type = "number"))] i64),
    /// An AI agent of the application, by its key.
    Agent(#[cfg_attr(feature = "typescript", ts(type = "number"))] i64),
}

impl Member {
    /// The application's key of the person or agent.
    #[must_use]
    pub const fn id(self) -> i64 {
        match self {
            Self::Person(id) | Self::Agent(id) => id,
        }
    }

    pub(crate) const fn kind(self) -> MemberKind {
        match self {
            Self::Person(_) => MemberKind::Person,
            Self::Agent(_) => MemberKind::Agent,
        }
    }

    pub(crate) const fn from_columns(kind: MemberKind, id: i64) -> Self {
        match kind {
            MemberKind::Person => Self::Person(id),
            MemberKind::Agent => Self::Agent(id),
        }
    }

    /// The condition that the columns `{prefix}_kind` and `{prefix}_id` hold this member.
    pub(crate) fn is_in_columns(self, prefix: &str) -> Condition {
        col(format!("{prefix}_kind")).eq(self.kind()) & col(format!("{prefix}_id")).eq(self.id())
    }
}

/// The condition that the columns `{prefix}_kind` and `{prefix}_id` hold one of `members`; none for no members.
pub(crate) fn any_of(members: &[Member], prefix: &str) -> Condition {
    let ids_of = |kind: MemberKind| -> Vec<i64> {
        members
            .iter()
            .filter(|member| member.kind() == kind)
            .map(|member| member.id())
            .collect()
    };
    let (kind_column, id_column) = (format!("{prefix}_kind"), format!("{prefix}_id"));
    [MemberKind::Person, MemberKind::Agent]
        .into_iter()
        .filter_map(|kind| {
            let ids = ids_of(kind);
            (!ids.is_empty()).then(|| col(kind_column.as_str()).eq(kind) & col(id_column.as_str()).is_in(ids))
        })
        .reduce(|either, or| either | or)
        .unwrap_or_else(|| col(id_column.as_str()).is_in(Vec::<i64>::new()))
}

/// How a member's kind is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MemberKind {
    Person,
    Agent,
}

impl FromStr for Member {
    type Err = ParseError;

    /// Reads `p:12` or `a:3`, the form a mention writes.
    fn from_str(text: &str) -> Result<Self, ParseError> {
        let (kind, id) = text.split_once(':').ok_or(ParseError::Member)?;
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) || (id.len() > 1 && id.starts_with('0')) {
            return Err(ParseError::Member);
        }
        let id = id.parse().map_err(|_too_big| ParseError::Member)?;
        match kind {
            "p" => Ok(Self::Person(id)),
            "a" => Ok(Self::Agent(id)),
            _ => Err(ParseError::Member),
        }
    }
}

impl fmt::Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person(id) => write!(f, "p:{id}"),
            Self::Agent(id) => write!(f, "a:{id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        for member in [Member::Person(12), Member::Agent(3), Member::Person(i64::MAX)] {
            assert_eq!(member.to_string().parse(), Ok(member));
        }
    }

    #[test]
    fn refuses_anything_else() {
        for text in [
            "",
            "p",
            "p:",
            "x:1",
            "P:1",
            "p:-1",
            "p:+1",
            "p:01",
            "p:1 ",
            " p:1",
            "p:1:2",
            "p:99999999999999999999",
        ] {
            assert_eq!(text.parse::<Member>(), Err(ParseError::Member), "{text:?}");
        }
    }

    #[test]
    fn json_names_the_kind() {
        assert_eq!(
            serde_json::to_value(Member::Agent(3)).unwrap(),
            serde_json::json!({ "kind": "agent", "id": 3 })
        );
        assert_eq!(
            serde_json::from_str::<Member>(r#"{"kind":"person","id":12}"#).unwrap(),
            Member::Person(12)
        );
    }

    #[test]
    fn people_sort_before_agents() {
        assert!(Member::Person(9) < Member::Agent(1));
        assert!(Member::Person(1) < Member::Person(2));
    }
}
