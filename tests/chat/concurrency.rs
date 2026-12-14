//! Two changes of one conversation at the same time: they wait for each other, and neither loses what the other
//! wrote. Only a database of its own shows it, so the tests are ignored in the suite and run on a database of their
//! own on PostgreSQL, MySQL, MariaDB and SQLite, by CI and by `scripts/concurrency.sh`. They empty the database
//! `DATABASE_URL` names instead of working on a copy, and so run only when `CHAT_CONCURRENCY` names it, too.

use std::time::{Duration, Instant};

use laravel::db::{self, Driver, col, values};
use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ClientRef, Context, ConversationId, Emoji, Member, NewChannel, NewMessage, bookmark, delete, edit, join_channel,
    mark_read, membership_of, open_channel, open_direct, pin, react, remove_member, send,
};

use crate::common::{self, ADA, GRACE, body, count, group_of, rows_of, said, unread};

const ROUNDS: i64 = 20;

#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn two_changes_at_the_same_time_wait_for_each_other(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();

    for round in 0..ROUNDS {
        let (one, other) = (Member::Person(100 + round), Member::Agent(100 + round));
        let (first, second) = tokio::join!(open_direct(one, other), open_direct(other, one));
        assert_eq!(first?.id, second?.id, "round {round}");

        let context = Context::new("project", round)?;
        let (first, second) = tokio::join!(
            open_channel(ADA, NewChannel::of(context.clone()).with_members([GRACE])),
            open_channel(GRACE, NewChannel::of(context).with_members([ADA]))
        );
        assert_eq!(first?.id, second?.id, "round {round}");
    }
    assert_eq!(count("chat_conversations").await?, u64::try_from(ROUNDS * 2).unwrap());
    assert_eq!(count("chat_members").await?, u64::try_from(ROUNDS * 4).unwrap());

    let group = group_of(&[GRACE]).await?;
    for round in 0..ROUNDS {
        let key = ClientRef::parse(&format!("round-{round}"))?;
        let message = NewMessage::text(body("Once")).with_client_ref(key);
        let (first, second) = tokio::join!(send(group.id, ADA, message.clone()), send(group.id, ADA, message));
        let (first, second) = (first?, second?);
        assert_eq!(first.message.id, second.message.id, "round {round}");
        assert!(first.is_new != second.is_new, "round {round}");
    }
    assert_eq!(unread(group.id, GRACE).await?, (u32::try_from(ROUNDS).unwrap(), 0));

    for round in 0..ROUNDS {
        let (from_ada, from_grace) = tokio::join!(
            send(group.id, ADA, NewMessage::text(body(&format!("<@p:2> {round}")))),
            send(group.id, GRACE, NewMessage::text(body(&format!("<@p:1> {round}"))))
        );
        from_ada?;
        let latest = from_grace?.message;
        let (read, sent) = tokio::join!(
            mark_read(group.id, ADA, latest.id),
            send(group.id, GRACE, NewMessage::text(body("<@p:1> more")))
        );
        read?;
        sent?;
        let ada = membership_of(group.id, ADA).await?;
        assert!(
            ada.unread_count <= 1 && ada.unread_mentions == ada.unread_count,
            "round {round}: {ada:?}"
        );
        let last = laravel_rust_chat::messages(group.id, ADA, laravel_rust_chat::Page::Latest).await?;
        mark_read(group.id, ADA, last.messages[last.messages.len() - 1].id).await?;
        assert_eq!(unread(group.id, ADA).await?, (0, 0), "round {round}");
    }
    Ok(())
}

const SENDERS: u32 = 20;

/// How much senders in one channel hold each other up, since each send locks the conversation: [`SENDERS`] members
/// send one after the other, then all at the same time, and the test prints the times.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn two_changes_at_the_same_time_measured_with_twenty_senders(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let senders: Vec<Member> = (1..=SENDERS).map(|id| Member::Person(i64::from(id) + 1)).collect();
    let channel = open_channel(
        ADA,
        NewChannel::of(Context::new("project", 1)?).with_members(senders.clone()),
    )
    .await?;

    let started = Instant::now();
    for sender in &senders {
        send(channel.id, *sender, NewMessage::text(body("One after the other"))).await?;
    }
    let one_after_the_other = started.elapsed();

    all_at_once(channel.id, &senders).await?;
    let started = Instant::now();
    let mut waits = all_at_once(channel.id, &senders).await?;
    let at_the_same_time = started.elapsed();

    waits.sort();

    print(&format!(
        "{SENDERS} sends one after the other: {:.1} ms in all, {:.1} ms each",
        millis(one_after_the_other),
        millis(one_after_the_other) / f64::from(SENDERS)
    ));
    print(&format!(
        "{SENDERS} sends at the same time: {:.1} ms in all; a send took {:.1} ms at the median, {:.1} ms at most",
        millis(at_the_same_time),
        millis(waits[waits.len() / 2]),
        millis(waits[waits.len() - 1])
    ));
    assert_eq!(unread(channel.id, ADA).await?, (SENDERS * 3, 0));
    Ok(())
}

/// Each of `senders` sends at the same time, in a task of its own; how long each send took.
async fn all_at_once(channel: ConversationId, senders: &[Member]) -> laravel::Result<Vec<Duration>> {
    let handles: Vec<_> = senders
        .iter()
        .map(|sender| {
            let sender = *sender;
            task::spawn(async move {
                let started = Instant::now();
                send(channel, sender, NewMessage::text(body("At the same time"))).await?;
                Ok::<_, laravel::Error>(started.elapsed())
            })
        })
        .collect();
    let mut waits = Vec::new();
    for handle in handles {
        waits.push(handle.await??);
    }
    Ok(waits)
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[expect(clippy::print_stderr, reason = "the measurement is read in the test's output")]
fn print(line: &str) {
    eprintln!("{line}");
}

/// Holds the conversation's row for a while in a transaction of its own, as a change of it does, so that the changes
/// started meanwhile wait for it, in the order they were started.
async fn holding(conversation: ConversationId) -> laravel::Result<()> {
    db::transaction(async move |_| {
        db::table("chat_conversations")
            .filter(col("id").eq(conversation))
            .update(values! { id: col("id") })
            .await?;
        tokio::time::sleep(Duration::from_millis(800)).await;
        Ok(())
    })
    .await
}

async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(150)).await;
}

/// A change of a message that waited for the lock while the message was deleted reads it deleted: nothing is left on
/// the tombstone. A read before the lock would have fixed what MySQL's transaction sees to the time before the
/// deletion.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn a_change_waiting_for_a_deletion_finds_the_message_deleted(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Soon gone").await?;

    let held = task::spawn(holding(group.id));
    a_moment().await;
    let deletion = task::spawn(delete(sent.id, ADA));
    a_moment().await;
    let reaction = task::spawn(async move { react(sent.id, GRACE, Emoji::parse("👍")?).await });
    let pinning = task::spawn(pin(sent.id, GRACE));
    let bookmarking = task::spawn(bookmark(sent.id, GRACE));
    held.await??;
    deletion.await??;

    // SQLite hands its lock to whichever waiter tries first, so a change may come before the deletion; the others
    // wait in the order they started.
    for outcome in [reaction.await?, pinning.await?, bookmarking.await?] {
        if let Err(refused) = outcome {
            assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        }
    }
    for table in ["chat_reactions", "chat_pins", "chat_bookmarks"] {
        assert_eq!(rows_of(table, &sent).await?, 0, "{table}");
    }
    Ok(())
}

/// Two edits that wait in turn each count the mentions the other left: whichever comes second, the unread mention
/// is there exactly when the text mentions her.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn two_edits_waiting_in_turn_keep_the_mentions_in_step(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Hi").await?;

    let held = task::spawn(holding(group.id));
    a_moment().await;
    let first = task::spawn(edit(sent.id, ADA, body("Hi <@p:2>")));
    a_moment().await;
    let second = task::spawn(edit(sent.id, ADA, body("Hi there")));
    held.await??;
    first.await??;
    second.await??;

    let mentioned = rows_of("chat_mentions", &sent).await?;
    assert_eq!(unread(group.id, GRACE).await?, (1, u32::try_from(mentioned)?));
    Ok(())
}

/// A deletion that waited for an edit takes away the mention the edit added.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn a_deletion_waiting_for_an_edit_takes_its_mention_away(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Hi").await?;

    let held = task::spawn(holding(group.id));
    a_moment().await;
    let editing = task::spawn(edit(sent.id, ADA, body("Hi <@p:2>")));
    a_moment().await;
    let deletion = task::spawn(delete(sent.id, ADA));
    held.await??;
    // SQLite hands its lock to whichever waiter tries first: the edit may come after the deletion and find the
    // message deleted.
    if let Err(refused) = editing.await? {
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    }
    deletion.await??;

    assert_eq!(unread(group.id, GRACE).await?, (0, 0));
    Ok(())
}

/// Two joins of one person that wait in turn leave one membership, and a removal that waited for a join finds her
/// in: whoever comes second reads what the first wrote.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn joins_and_a_removal_waiting_in_turn_keep_one_membership(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let channel = open_channel(ADA, NewChannel::of(Context::new("project", 1)?)).await?;

    let held = task::spawn(holding(channel.id));
    a_moment().await;
    let first = task::spawn(join_channel(channel.id, GRACE));
    a_moment().await;
    let second = task::spawn(join_channel(channel.id, GRACE));
    a_moment().await;
    let removal = task::spawn(remove_member(channel.id, ADA, GRACE));
    held.await??;
    first.await??;
    second.await??;
    let removed = removal.await?;

    let graces = db::table("chat_members")
        .filter(col("conversation_id").eq(channel.id))
        .filter(col("member_kind").eq("person"))
        .filter(col("member_id").eq(GRACE.id()))
        .count()
        .await?;
    assert_eq!(graces, 1);
    // SQLite hands its lock to whichever waiter tries first: the removal may come before both joins, or between them,
    // and then the second join brings Grace back. The other databases queue the waiters in turn.
    let in_turn = db::default_connection()?.driver() != Driver::Sqlite;
    match removed {
        Ok(()) if in_turn => assert_eq!(
            membership_of(channel.id, GRACE).await.unwrap_err().status(),
            StatusCode::NOT_FOUND
        ),
        Ok(()) => {}
        Err(refused) => assert_eq!(refused.status(), StatusCode::NOT_FOUND),
    }
    Ok(())
}
