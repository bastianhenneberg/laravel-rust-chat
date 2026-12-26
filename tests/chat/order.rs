//! Every change locks its conversation first: before it reads anything else or writes, so that two changes of one
//! conversation wait for each other instead of deadlocking.

use laravel::db::{self, Driver, col, values};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    CallId, CallRecord, Context, Emoji, NewChannel, NewMessage, Preferences, add_members, add_members_as_moderator,
    append, archive, archive_as_moderator, bookmark, delete, delete_as_moderator, delete_conversation, edit,
    forget_member, join_channel, mark_read, open_channel, open_direct, pin, post_call, prune, react, remove_member,
    remove_member_as_moderator, save_draft, send, set_preferences, unarchive, unarchive_as_moderator, unbookmark,
    unpin, unreact,
};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, recording, said};

/// The statements of one change, checked for the order the package keeps: in its transaction, the conversation's row
/// is locked before anything else is read or written. SQLite, which has no row locks and ignores `for update`, takes
/// the database's lock with a write that changes nothing first. A change of a message reads which conversation the
/// message is in before its transaction: a read in it before the lock would read what was true before the change it
/// waits for.
fn assert_conversation_locked_first(statements: &[(Driver, String)]) {
    let begin = statements
        .iter()
        .position(|(_, sql)| {
            sql.starts_with("begin") || sql.starts_with("start transaction") || sql.starts_with("savepoint")
        })
        .unwrap_or_else(|| panic!("no transaction: {statements:#?}"));
    let is_conversations = |sql: &str| sql.contains("\"chat_conversations\"") || sql.contains("`chat_conversations`");
    let mut next = begin + 1;
    let (driver, sql) = &statements[next];
    if *driver == Driver::Sqlite {
        assert!(sql.starts_with("update") && is_conversations(sql), "{statements:#?}");
        next += 1;
        assert!(statements[next].1.starts_with("select") && is_conversations(&statements[next].1));
    } else {
        assert!(sql.starts_with("select") && is_conversations(sql), "{statements:#?}");
        assert!(sql.contains("for update"), "{sql}");
    }
    let commit = statements
        .iter()
        .rposition(|(_, sql)| sql.starts_with("commit") || sql.starts_with("release savepoint"))
        .unwrap_or_else(|| panic!("no commit: {statements:#?}"));
    let writes = statements[next + 1..commit]
        .iter()
        .filter(|(_, sql)| sql.starts_with("update") || sql.starts_with("delete") || sql.starts_with("insert"));
    assert!(writes.count() > 0, "{statements:#?}");
}

/// Each transaction of a change that takes one per conversation, checked as [`assert_conversation_locked_first`] checks
/// one; a transaction that touches no conversation, such as the one that takes away a forgotten member's status, has
/// nothing to lock.
fn assert_each_conversation_locked_first(statements: &[(Driver, String)]) {
    let mut rest = statements;
    let mut transactions = 0;
    while let Some(begin) = rest.iter().position(|(_, sql)| {
        sql.starts_with("begin") || sql.starts_with("start transaction") || sql.starts_with("savepoint")
    }) {
        let end = rest[begin..]
            .iter()
            .position(|(_, sql)| sql.starts_with("commit") || sql.starts_with("release savepoint"))
            .map_or(rest.len(), |at| begin + at + 1);
        let transaction = &rest[begin..end];
        let touches_a_conversation = transaction.iter().any(|(_, sql)| {
            ["chat_conversations", "chat_members", "chat_messages"]
                .iter()
                .any(|table| sql.contains(&format!("\"{table}\"")) || sql.contains(&format!("`{table}`")))
        });
        if touches_a_conversation {
            assert_conversation_locked_first(transaction);
            transactions += 1;
        }
        rest = &rest[end..];
    }
    assert!(transactions > 1, "{statements:#?}");
}

macro_rules! locks_first {
    ($statements:ident, $change:expr) => {{
        let $statements = recording();
        $change.await?;
        assert_conversation_locked_first(&$statements.lock().unwrap());
    }};
}

#[laravel::test(app = common::create_app)]
async fn every_change_locks_the_conversation_before_it_reads_or_writes(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Hello").await?;
    let thumbs = Emoji::parse("👍")?;

    locks_first!(
        s,
        send(
            group.id,
            GRACE,
            NewMessage::text(body("Hi <@p:1>")).in_thread_of(sent.id)
        )
    );
    locks_first!(s, append(sent.id, ADA, ", Grace"));
    locks_first!(s, edit(sent.id, ADA, body("Hello <@p:2>")));
    locks_first!(s, react(sent.id, GRACE, thumbs.clone()));
    locks_first!(s, unreact(sent.id, GRACE, thumbs));
    locks_first!(s, pin(sent.id, GRACE));
    locks_first!(s, unpin(sent.id, GRACE));
    locks_first!(s, bookmark(sent.id, GRACE));
    locks_first!(s, unbookmark(sent.id, GRACE));
    locks_first!(s, mark_read(group.id, GRACE, sent.id));
    locks_first!(s, set_preferences(group.id, GRACE, Preferences::new().pinned()));
    locks_first!(s, save_draft(group.id, GRACE, None));
    locks_first!(s, add_members(group.id, ADA, [ALAN]));
    locks_first!(s, remove_member(group.id, ADA, ALAN));
    locks_first!(s, add_members(group.id, ADA, [ALAN]));
    locks_first!(s, remove_member_as_moderator(group.id, GRACE, ALAN));
    locks_first!(s, add_members_as_moderator(group.id, GRACE, [ALAN]));
    let channel = open_channel(ADA, NewChannel::of(Context::new("project", 1)?)).await?;
    locks_first!(s, join_channel(channel.id, ALAN));
    let other = said(group.id, ADA, "Moderate me").await?;
    locks_first!(s, delete_as_moderator(other.id, GRACE));
    locks_first!(s, delete(sent.id, ADA));
    locks_first!(s, archive(group.id, ADA));
    locks_first!(s, unarchive(group.id, ADA));
    locks_first!(s, archive_as_moderator(channel.id, ALAN));
    locks_first!(s, unarchive_as_moderator(channel.id, ALAN));
    locks_first!(s, forget_member(ALAN));
    locks_first!(s, delete_conversation(group.id, GRACE));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn pruning_and_forgetting_lock_each_conversation_before_they_read_or_write(
    app: Application,
) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Hello").await?;
    let other = group_of(&[GRACE]).await?;
    said(other.id, GRACE, "Hello again").await?;

    let statements = recording();
    forget_member(GRACE).await?;
    assert_each_conversation_locked_first(&statements.lock().unwrap());

    said(group.id, ADA, "Still here").await?;
    said(other.id, ADA, "Me too").await?;
    app.travel(25.months());
    let statements = recording();
    prune().await?;
    assert_each_conversation_locked_first(&statements.lock().unwrap());
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn deleting_a_conversation_nobody_is_left_in_locks_it_first(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Hello").await?;
    remove_member(group.id, GRACE, GRACE).await?;
    locks_first!(s, remove_member(group.id, ADA, ADA));

    let direct = open_direct(GRACE, ALAN).await?;
    let other = open_direct(GRACE, ADA).await?;
    said(direct.id, ALAN, "Hello").await?;
    said(other.id, ADA, "Hello").await?;
    forget_member(ALAN).await?;
    forget_member(ADA).await?;
    let statements = recording();
    forget_member(GRACE).await?;
    assert_each_conversation_locked_first(&statements.lock().unwrap());
    assert_eq!(common::count("chat_conversations").await?, 0);

    for one in [ALAN, ADA] {
        let direct = open_direct(GRACE, one).await?;
        db::table("chat_members")
            .filter(col("conversation_id").eq(direct.id))
            .update(values! { left_at: laravel::now(), left_how: "forgotten" })
            .await?;
    }
    let statements = recording();
    prune().await?;
    assert_each_conversation_locked_first(&statements.lock().unwrap());
    assert_eq!(common::count("chat_conversations").await?, 0);
    Ok(())
}

// A call may open its conversation, so it takes its turn on the row all openings share before anything else is read.
#[laravel::test(app = common::create_app)]
async fn a_call_waits_for_other_openings_before_it_reads_or_writes(_app: Application) -> laravel::Result<()> {
    let statements = recording();
    post_call(CallRecord::missed(
        CallId::new(7),
        ADA,
        GRACE,
        laravel::now().timestamp(),
    ))
    .await?;

    let queries = crate::common::queries(&statements);
    let on_sqlite = usize::from(statements.lock().unwrap()[0].0 == Driver::Sqlite);
    assert!(queries[on_sqlite].contains("chat_locks"), "{queries:#?}");
    assert!(queries[on_sqlite + 1].contains("chat_conversations"), "{queries:#?}");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn sending_takes_a_fixed_number_of_statements(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    said(group.id, ADA, "Warm up").await?;
    let statements = recording();

    said(group.id, ADA, "Hello <@p:2>").await?;

    let queries = crate::common::queries(&statements);
    // Lock, the members, the message, its mention, the unread messages, the unread mention, the conversation; SQLite
    // takes its lock with a write first.
    let lock_on_sqlite = usize::from(statements.lock().unwrap()[0].0 == Driver::Sqlite);
    assert_eq!(queries.len(), 7 + lock_on_sqlite, "{queries:#?}");
    Ok(())
}
