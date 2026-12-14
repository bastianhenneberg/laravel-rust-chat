//! How long reading and sending take in a conversation with 10 000 messages, and the plans the database chooses for
//! them. The test only prints, so it is ignored in the suite; run it with
//! `cargo test --test chat measuring -- --ignored --nocapture`. It works on a copy of the database like every test.

use std::time::Instant;

use laravel::db::{self, Driver, Values, values};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ConversationId, MessageId, NewMessage, Page, Shelf, conversations_of, mark_read, messages, send,
};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of};

const MESSAGES: i64 = 10_000;

/// Fills the conversation with [`MESSAGES`] messages, and `elsewhere` with as many in between.
async fn filled(conversation: ConversationId, elsewhere: ConversationId) -> laravel::Result<MessageId> {
    let now = laravel::now().timestamp();
    for chunk in (0..MESSAGES * 2).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|index| {
                let author = if index % 3 == 0 { 2 } else { 1 };
                values! {
                    conversation_id: if index % 2 == 0 { conversation } else { elsewhere },
                    author_kind: "person",
                    author_id: author,
                    kind: "text",
                    body: format!("Message {index}"),
                    created_at: now,
                }
            })
            .collect();
        db::table("chat_messages").insert(rows).await?;
    }
    let last: i64 = db::table("chat_messages")
        .filter(laravel::db::col("conversation_id").eq(conversation))
        .max("id")
        .await?
        .unwrap();
    db::table("chat_conversations")
        .update(values! { last_message_id: last, last_activity_at: now })
        .await?;
    Ok(MessageId::new(last))
}

async fn explain(label: &str, conversation: ConversationId, before: MessageId) -> laravel::Result<()> {
    let driver = db::default_connection()?.driver();
    let conversation = conversation.get();
    let before = before.get();
    let rows = match driver {
        Driver::Postgres => {
            db::query!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
             AND thread_root_id IS NULL AND id < {before} ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
        Driver::Sqlite => {
            db::query!(
                "EXPLAIN QUERY PLAN SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
             AND thread_root_id IS NULL AND id < {before} ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
        _ => {
            db::query!(
                "EXPLAIN ANALYZE SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
             AND thread_root_id IS NULL AND id < {before} ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
    };
    print(&format!("EXPLAIN {label}:"));
    for row in rows {
        let column = if driver == Driver::Sqlite { 3 } else { 0 };
        print(&format!("  {}", row.try_get::<String>(column)?));
    }
    Ok(())
}

async fn timed<T>(label: &str, work: impl Future<Output = laravel::Result<T>>) -> laravel::Result<T> {
    let started = Instant::now();
    let done = work.await?;
    print(&format!("{label}: {:.2} ms", started.elapsed().as_secs_f64() * 1000.0));
    Ok(done)
}

#[expect(clippy::print_stderr, reason = "the measurement is read in the test's output")]
fn print(line: &str) {
    eprintln!("{line}");
}

#[laravel::test(app = common::create_app)]
#[ignore = "prints measurements: cargo test --test chat measuring -- --ignored --nocapture"]
async fn measuring_a_conversation_of_ten_thousand_messages(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    let elsewhere = group_of(&[GRACE]).await?;
    let last = filled(group.id, elsewhere.id).await?;
    let middle = MessageId::new(last.get() - MESSAGES);
    match db::default_connection()?.driver() {
        Driver::Postgres | Driver::Sqlite => db::query!("ANALYZE chat_messages").statement().await?,
        _ => db::query!("ANALYZE TABLE chat_messages").statement().await?,
    };

    let latest = timed("newest page", messages(group.id, ADA, Page::Latest)).await?;
    let back = timed("page from the middle", messages(group.id, ADA, Page::Before(middle))).await?;
    let sent = timed(
        "send with a mention",
        send(group.id, ADA, NewMessage::text(body("Hi <@p:2>"))),
    )
    .await?;
    let first: i64 = db::table("chat_messages")
        .filter(laravel::db::col("conversation_id").eq(group.id))
        .min("id")
        .await?
        .unwrap();
    Box::pin(timed(
        "mark read with 10 000 unread",
        mark_read(group.id, ALAN, MessageId::new(first)),
    ))
    .await?;
    timed("list of conversations", conversations_of(GRACE, Shelf::inbox())).await?;
    explain("page from the middle", group.id, middle).await?;

    assert_eq!((latest.messages.len(), back.messages.len()), (50, 50));
    assert!(sent.is_new);
    Ok(())
}
