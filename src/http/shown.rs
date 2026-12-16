//! Messages as a browser gets them: each with its text as a tree of blocks and inlines as well, which a page renders
//! element by element, so the text is read once, here, and never as HTML. A tool gets the messages without the tree,
//! which would only repeat the text.

use std::collections::HashMap;

use serde::Serialize;

use super::{Profiled, application};
use crate::{Document, Member, Message, Messages, Thread};

/// A message with its text as a tree.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatShownMessage"))]
pub(crate) struct ShownMessage {
    #[serde(flatten)]
    #[cfg_attr(feature = "typescript", ts(flatten))]
    message: Message,
    /// The text as blocks and inlines; nothing for a message without text.
    document: Option<Document>,
}

impl From<Message> for ShownMessage {
    fn from(message: Message) -> Self {
        Self {
            document: message.body.as_ref().map(crate::Body::document),
            message,
        }
    }
}

/// A page of messages, oldest first, each with its text as a tree.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatShownMessages"))]
pub(crate) struct ShownMessages {
    messages: Vec<ShownMessage>,
    /// Whether there are more in the direction the page was read in.
    has_more: bool,
}

impl From<Messages> for ShownMessages {
    fn from(page: Messages) -> Self {
        Self {
            messages: page.messages.into_iter().map(ShownMessage::from).collect(),
            has_more: page.has_more,
        }
    }
}

/// A thread: the message it replies to, and a page of its replies.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatShownThread"))]
pub(crate) struct ShownThread {
    root: ShownMessage,
    replies: ShownMessages,
}

impl From<Thread> for ShownThread {
    fn from(thread: Thread) -> Self {
        Self {
            root: thread.root.into(),
            replies: thread.replies.into(),
        }
    }
}

/// Messages from across the reader's conversations, such as their bookmarks or what a search found, with how the
/// application shows their authors: the reader may not share another conversation with them.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatFound"))]
pub(crate) struct Found {
    #[serde(flatten)]
    #[cfg_attr(feature = "typescript", ts(flatten))]
    page: ShownMessages,
    /// The authors, each once.
    authors: Vec<Profiled>,
}

impl Found {
    /// `page` with its authors' profiles, which the application gives in one call.
    pub(crate) async fn of(page: Messages) -> laravel::Result<Self> {
        let mut authors: Vec<Member> = page.messages.iter().filter_map(|message| message.author).collect();
        authors.sort_unstable();
        authors.dedup();
        let authors = profiled(&authors).await?;
        Ok(Self {
            page: page.into(),
            authors,
        })
    }
}

/// `members` with how the application shows them, in their order; one the application doesn't know is left out.
///
/// # Errors
///
/// The application's error.
pub async fn profiled(members: &[Member]) -> laravel::Result<Vec<Profiled>> {
    if members.is_empty() {
        return Ok(Vec::new());
    }
    let mut profiles: HashMap<Member, crate::Profile> = application().await?.profiles(members).await?;
    Ok(members
        .iter()
        .filter_map(|member| Some(Profiled::new(*member, profiles.remove(member)?)))
        .collect())
}

/// The answers the page reads as JSON that no prop of the page carries, so `wayfinder:generate` doesn't write them:
/// `resources/js/vendor/chat/answers.ts` declares them by hand, and this test keeps it to what the routes send.
/// `CHAT_BLESS=1` writes it anew from these types, for `npx vp check --fix` to format.
#[cfg(all(test, feature = "typescript"))]
mod tests {
    use ts_rs::{Config, TS};

    use super::{Found, ShownThread};

    const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/js/vendor/chat/answers.ts");
    const IMPORTS: &str =
        "import { type ChatProfiled, type ChatShownMessage, type ChatShownMessages } from '@/wayfinder/pages';";

    fn declared() -> String {
        let config = Config::new();
        format!(
            "{IMPORTS}\n\n// What the routes answer as JSON, beside the page's props.\n\nexport {}\n\nexport {}\n",
            ShownThread::decl(&config),
            Found::decl(&config)
        )
    }

    /// The file as the formatter leaves it is compared without its whitespace and with one separator.
    fn shape(typescript: &str) -> String {
        typescript
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .replace(';', ",")
            .replace(",}", "}")
    }

    #[test]
    fn the_answers_page_declares_are_what_the_routes_send() {
        if std::env::var_os("CHAT_BLESS").is_some() {
            std::fs::write(FILE, declared()).expect("the answers are written");
        }
        let file = std::fs::read_to_string(FILE).expect("the answers are declared");
        assert_eq!(shape(&file), shape(&declared()), "{}", declared());
    }
}
