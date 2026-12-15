//! An application with the chat, and the members and conversations the tests write.

use std::sync::{Arc, Mutex};

use laravel::db::{self, Driver, col};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_chat::{
    Body, ChatServiceProvider, Conversation, ConversationId, Member, Membership, Message, NewGroup, NewMessage,
    membership_of, send,
};

pub const ADA: Member = Member::Person(1);
pub const GRACE: Member = Member::Person(2);
pub const ALAN: Member = Member::Person(3);
pub const ROBOT: Member = Member::Agent(1);

pub fn configure() -> ApplicationBuilder {
    on_the_database().refresh_database()
}

/// The application of [`configure`] on the database as it is, without a transaction around each test: for two
/// changes at the same time, which only meet on a database of their own.
pub fn on_the_database() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(ChatServiceProvider::new());
        })
}

pub fn create_app() -> Application {
    configure().create()
}

pub fn body(text: &str) -> Body {
    Body::parse(text).unwrap()
}

/// A group of Ada, its owner, with `members`.
pub async fn group_of(members: &[Member]) -> laravel::Result<Conversation> {
    laravel_rust_chat::create_group(ADA, NewGroup::new().with_members(members.iter().copied())).await
}

/// Sends `text` as `author`.
pub async fn said(conversation: ConversationId, author: Member, text: &str) -> laravel::Result<Message> {
    Ok(send(conversation, author, NewMessage::text(body(text))).await?.message)
}

/// `member`'s unread messages and mentions in the conversation.
pub async fn unread(conversation: ConversationId, member: Member) -> laravel::Result<(u32, u32)> {
    let membership: Membership = membership_of(conversation, member).await?;
    Ok((membership.unread_count, membership.unread_mentions))
}

/// `member`'s unread replies in threads of the conversation.
pub async fn unread_replies(conversation: ConversationId, member: Member) -> laravel::Result<u32> {
    Ok(membership_of(conversation, member).await?.unread_replies)
}

/// How many rows the table has.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// How many rows of the table point at the message.
pub async fn rows_of(table: &str, message: &Message) -> laravel::Result<u64> {
    db::table(table).filter(col("message_id").eq(message.id)).count().await
}

/// The statements run from now on, with the driver they ran on, in lowercase.
pub fn recording() -> Arc<Mutex<Vec<(Driver, String)>>> {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&statements);
    db::listen(move |query| {
        if let Ok(mut seen) = seen.lock() {
            seen.push((query.driver, query.sql.to_lowercase()));
        }
    });
    statements
}

/// The statements that read or write, without those of the transaction itself and without the application's own
/// reads of what an account may do (`ChatAccount::may`), which a measurement of the chat leaves out.
pub fn queries(statements: &Arc<Mutex<Vec<(Driver, String)>>>) -> Vec<String> {
    statements
        .lock()
        .unwrap()
        .iter()
        .map(|(_, sql)| sql.clone())
        .filter(|sql| {
            ["select", "insert", "update", "delete"]
                .iter()
                .any(|verb| sql.starts_with(verb))
        })
        .filter(|sql| !sql.starts_with("select `abilities`") && !sql.starts_with("select \"abilities\""))
        .collect()
}

/// The validation errors of a refused change, by field.
pub fn field_errors(error: &laravel::Error) -> Vec<(String, Vec<String>)> {
    let Some(invalid) = error.downcast_ref::<InvalidInput>() else {
        panic!("not a validation error: {error:?}");
    };
    assert_eq!(error.status(), StatusCode::UNPROCESSABLE_ENTITY);
    invalid
        .errors()
        .iter()
        .map(|(field, messages)| (field.clone(), messages.clone()))
        .collect()
}

/// The validation error under `field` with `message`, alone.
pub fn assert_invalid(error: &laravel::Error, field: &str, message: &str) {
    assert_eq!(field_errors(error), [(field.to_owned(), vec![message.to_owned()])]);
}

pub fn create_app_on_the_database() -> Application {
    on_the_database().create()
}

/// Stops a test that empties the database `DATABASE_URL` names unless `CHAT_CONCURRENCY` names the same one: a
/// database handed over for it, never one that only happens to be configured.
pub fn given_a_database_of_its_own() {
    let given = std::env::var("CHAT_CONCURRENCY").ok();
    assert!(
        given.is_some() && given == std::env::var("DATABASE_URL").ok(),
        "empties the database of DATABASE_URL: runs only when CHAT_CONCURRENCY names the same database, as \
         scripts/concurrency.sh and CI do"
    );
}

/// Whether the database's full-text search sees rows the test's transaction hasn't committed: MySQL and MariaDB index
/// them only at the commit, so their search is checked on a database of its own (`measuring.rs`).
pub fn searches_uncommitted() -> bool {
    let driver = db::default_connection().map(|connection| connection.driver());
    matches!(driver, Ok(Driver::Postgres | Driver::Sqlite))
}
