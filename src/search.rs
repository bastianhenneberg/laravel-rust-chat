//! Finding messages by their words, among the conversations someone is a member of.

use laravel::db::{self, Condition, Driver, col};
use laravel::time::Timestamp;

use crate::history::newest_first;
use crate::messages::SEARCH_INVALID;
use crate::refused::invalid;
use crate::{ConversationId, Member, MessageId, Messages};

/// The most characters a search reads.
pub const MAX_SEARCH_CHARS: usize = 200;

/// What to search for: words, and where to look for them.
///
/// On PostgreSQL the words are found in German, with their forms: `Rechnungen` finds `Rechnung`, and `"…"`, `or` and
/// `-` work as in a search engine. MySQL and MariaDB find whole words; SQLite finds each word as part of a word.
///
/// ```
/// use laravel_rust_chat::{ConversationId, Member, Search};
///
/// let search = Search::words("rechnung")?
///     .in_conversation(ConversationId::new(4))
///     .by(Member::Person(2))
///     .with_files();
/// # Ok::<(), laravel::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Search {
    words: String,
    conversation: Option<ConversationId>,
    author: Option<Member>,
    sent_after: Option<Timestamp>,
    sent_before: Option<Timestamp>,
    with_files: bool,
    before: Option<MessageId>,
}

/// `text` without the spaces around it, when it is something to search for: a word, at most [`MAX_SEARCH_CHARS`]
/// long, without control characters or text that turns around; a validation error under `q` otherwise.
pub(crate) fn searched(text: &str) -> laravel::Result<&str> {
    let text = text.trim();
    let is_search = crate::visible::shows_anything(text)
        && text.chars().count() <= MAX_SEARCH_CHARS
        && !text.chars().any(char::is_control)
        && !crate::visible::reorders(text);
    if !is_search {
        return Err(invalid("q", SEARCH_INVALID));
    }
    Ok(text)
}

impl Search {
    /// A search for `words`.
    ///
    /// # Errors
    ///
    /// A validation error (`422`) under `q` for text without a word, longer than [`MAX_SEARCH_CHARS`], with a
    /// control character, or with text that turns around.
    ///
    /// # Panics
    ///
    /// Outside a running application, which looks up the validation error's text in the current language.
    pub fn words(words: &str) -> laravel::Result<Self> {
        Ok(Self {
            words: searched(words)?.to_lowercase(),
            conversation: None,
            author: None,
            sent_after: None,
            sent_before: None,
            with_files: false,
            before: None,
        })
    }

    /// Only in the conversation `conversation`.
    pub const fn in_conversation(mut self, conversation: ConversationId) -> Self {
        self.conversation = Some(conversation);
        self
    }

    /// Only messages `author` wrote.
    pub const fn by(mut self, author: Member) -> Self {
        self.author = Some(author);
        self
    }

    /// Only messages sent at or after `moment`.
    pub const fn sent_after(mut self, moment: Timestamp) -> Self {
        self.sent_after = Some(moment);
        self
    }

    /// Only messages sent before `moment`.
    pub const fn sent_before(mut self, moment: Timestamp) -> Self {
        self.sent_before = Some(moment);
        self
    }

    /// Only messages with files.
    pub const fn with_files(mut self) -> Self {
        self.with_files = true;
        self
    }

    /// The next page: the messages older than `last`, the last one found.
    pub const fn before(mut self, last: MessageId) -> Self {
        self.before = Some(last);
        self
    }

    /// The condition that a message has the words, as the database can find them.
    fn finds(&self, driver: Driver) -> Condition {
        let column = "chat_messages.search_text";
        match driver {
            Driver::Postgres => db::search([column], self.words.as_str())
                .language("german")
                .websearch()
                .into(),
            Driver::MySql | Driver::MariaDb => db::search([column], self.words.as_str()).into(),
            Driver::Sqlite => self
                .words
                .split_whitespace()
                .map(|word| col(column).contains(word))
                .reduce(|all, next| all & next)
                .unwrap_or_else(|| col(column).is_not_null()),
        }
    }
}

/// The messages `search` finds that `viewer` may read: in the conversations they are a member of now, not deleted,
/// the newest first, [`PER_PAGE`](crate::PER_PAGE) of them, with their reactions and files, in three queries.
///
/// # Errors
///
/// The database's error.
pub async fn search(viewer: Member, search: Search) -> laravel::Result<Messages> {
    let driver = db::default_connection()?.driver();
    let mut query = db::table("chat_messages")
        .join(
            "chat_members",
            col("chat_members.conversation_id").eq(col("chat_messages.conversation_id")),
        )
        .filter(viewer.is_in_columns("chat_members.member"))
        .filter(col("chat_members.left_at").is_null())
        .filter(col("chat_messages.deleted_at").is_null())
        .filter(search.finds(driver));
    if let Some(conversation) = search.conversation {
        query = query.filter(col("chat_messages.conversation_id").eq(conversation));
    }
    if let Some(author) = search.author {
        query = query.filter(author.is_in_columns("chat_messages.author"));
    }
    if let Some(moment) = search.sent_after {
        query = query.filter(col("chat_messages.created_at").ge(moment));
    }
    if let Some(moment) = search.sent_before {
        query = query.filter(col("chat_messages.created_at").lt(moment));
    }
    if search.with_files {
        let with_files = db::table("chat_attachments").select(["message_id"]);
        query = query.filter(col("chat_messages.id").is_in(with_files));
    }
    if let Some(last) = search.before {
        query = query.filter(col("chat_messages.id").lt(last));
    }
    newest_first(query, viewer).await
}
