//! How long reading and sending take in a conversation with 10 000 messages, and the plan the database chooses for a
//! page. The test prints its measurements, on a database whose statistics are up to date, which a test's transaction
//! would hide: so it is ignored in the suite and run on a database of its own, by CI and by `scripts/concurrency.sh`.
//! It empties the database `DATABASE_URL` names, and so runs only when `CHAT_CONCURRENCY` names it, too.

use std::time::Instant;

use laravel::db::{self, Driver, Values, values};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ConversationId, MessageId, NewMessage, Page, Search, Shelf, conversations_of, forget_member, mark_read, messages,
    prune, search, send,
};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, said};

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
    let plan = match driver {
        Driver::Postgres => {
            db::query!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
             AND thread_root_id IS NULL AND id < {before} ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
        Driver::MariaDb => {
            db::query!(
                "ANALYZE FORMAT=JSON SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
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
        Driver::MySql => {
            db::query!(
                "EXPLAIN ANALYZE SELECT * FROM chat_messages WHERE conversation_id = {conversation} \
             AND thread_root_id IS NULL AND id < {before} ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
    };
    print(&format!("EXPLAIN {label}:"));
    let column = if driver == Driver::Sqlite { 3 } else { 0 };
    for row in plan {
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

#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn measuring_a_conversation_of_ten_thousand_messages(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE, ALAN]).await?;
    let elsewhere = group_of(&[GRACE]).await?;
    let small = group_of(&[GRACE]).await?;
    for index in 0..60 {
        said(small.id, GRACE, &format!("Small talk {index}")).await?;
    }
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
        Box::pin(send(group.id, ADA, NewMessage::text(body("Hi <@p:2>")))),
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
    let small_page = timed(
        "newest page of 60 messages among 20 000",
        messages(small.id, ADA, Page::Latest),
    )
    .await?;
    explain("page from the middle", group.id, middle).await?;
    explain("page of 60 messages among 20 000", small.id, MessageId::new(i64::MAX)).await?;

    assert_eq!(
        (latest.messages.len(), back.messages.len(), small_page.messages.len()),
        (50, 50, 50)
    );
    assert!(sent.is_new);
    Ok(())
}

/// The words the filled messages are written with, so that a search finds some of them and not all.
const WORDS: [&str; 8] = [
    "rechnung", "termin", "angebot", "projekt", "größe", "bücher", "montag", "kunde",
];

/// Fills the conversation with [`MESSAGES`] messages whose text a search finds, and `elsewhere` with as many.
async fn filled_with_words(conversation: ConversationId, elsewhere: ConversationId) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    for chunk in (0..MESSAGES * 2).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|index| {
                let index = usize::try_from(*index).unwrap();
                let text = format!(
                    "Nachricht {index} über {} und {}",
                    WORDS[index % 8],
                    WORDS[(index / 8) % 8]
                );
                values! {
                    conversation_id: if index % 2 == 0 { conversation } else { elsewhere },
                    author_kind: "person",
                    author_id: 1,
                    kind: "text",
                    body: text.clone(),
                    search_text: text.to_lowercase(),
                    created_at: now,
                }
            })
            .collect();
        db::table("chat_messages").insert(rows).await?;
    }
    Ok(())
}

async fn explain_search(words: &str) -> laravel::Result<()> {
    let driver = db::default_connection()?.driver();
    let plan = match driver {
        Driver::Postgres => {
            db::query!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM chat_messages WHERE to_tsvector('german', \
                 coalesce(search_text, '')) @@ websearch_to_tsquery('german', {words}) ORDER BY id DESC LIMIT 51"
            )
            .select()
            .await?
        }
        Driver::MySql | Driver::MariaDb => {
            db::query!(
                "EXPLAIN SELECT id FROM chat_messages WHERE MATCH (search_text) AGAINST ({words}) ORDER BY id DESC \
                 LIMIT 51"
            )
            .select()
            .await?
        }
        Driver::Sqlite => return Ok(()),
    };
    print("EXPLAIN search:");
    for row in plan {
        let line = match driver {
            Driver::Postgres => row.try_get::<String>(0)?,
            _ => format!(
                "key {:?}, type {:?}",
                row.try_get::<Option<String>>("key")?,
                row.try_get::<Option<String>>("type")?
            ),
        };
        print(&format!("  {line}"));
    }
    Ok(())
}

#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn measuring_a_search_among_twenty_thousand_messages(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE]).await?;
    let elsewhere = group_of(&[ALAN]).await?;
    filled_with_words(group.id, elsewhere.id).await?;
    match db::default_connection()?.driver() {
        Driver::Postgres | Driver::Sqlite => db::query!("ANALYZE chat_messages").statement().await?,
        _ => db::query!("ANALYZE TABLE chat_messages").statement().await?,
    };

    let page = timed("search for one word", search(GRACE, Search::words("rechnung")?)).await?;
    let next = timed(
        "next page of the search",
        search(
            GRACE,
            Search::words("rechnung")?.before(page.messages.last().unwrap().id),
        ),
    )
    .await?;
    let both = timed("search for two words", search(GRACE, Search::words("rechnung kunde")?)).await?;
    let rare = timed("search for a rare word", search(GRACE, Search::words("19998")?)).await?;
    explain_search("rechnung").await?;
    explain_search("19998").await?;

    assert_eq!((page.messages.len(), page.has_more), (50, true));
    assert!(next.messages.iter().all(|message| message.conversation_id == group.id));
    assert_ne!(both.messages.len(), 0);
    assert_eq!(rare.messages.len(), 1);
    assert!(
        search(ALAN, Search::words("rechnung")?)
            .await?
            .messages
            .iter()
            .all(|message| message.conversation_id == elsewhere.id)
    );
    Ok(())
}

/// How long forgetting a member who wrote a third of [`MESSAGES`] messages in two conversations takes, and pruning all
/// of them once they are due, with how many statements: both go a batch at a time, so the statements grow with the
/// batches, never with the messages.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn measuring_forgetting_and_pruning_ten_thousand_messages(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE]).await?;
    let elsewhere = group_of(&[GRACE]).await?;
    filled(group.id, elsewhere.id).await?;

    let statements = common::recording();
    let forgotten = Box::pin(timed("forgetting a member of 6667 messages", forget_member(GRACE))).await?;
    let forgetting = statements.lock().map_or(0, |recorded| recorded.len());
    print(&format!("forgetting: {forgetting} statements"));
    assert_eq!(forgotten.messages, 6667);
    // Seven batches of at most 500 messages in each conversation.
    assert!(forgetting <= 14 * 30, "{forgetting} statements");

    app.travel(25.months());
    let statements = common::recording();
    let pruned = Box::pin(timed("pruning 20000 messages in two conversations", prune())).await?;
    let pruning = statements.lock().map_or(0, |recorded| recorded.len());
    print(&format!("pruning: {pruning} statements"));
    assert_eq!((pruned.conversations, pruned.messages), (2, 20_000));
    // Forty batches of 500 threads, each of both conversations.
    assert!(pruning <= 40 * 2 * 20, "{pruning} statements");
    assert_eq!(db::table("chat_messages").count().await?, 0);
    Ok(())
}
