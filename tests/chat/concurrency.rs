//! Two changes of one conversation at the same time: they wait for each other, and neither loses what the other
//! wrote. Only a database of its own shows it, so the test is ignored in the suite and run by `scripts/concurrency.sh`
//! on PostgreSQL, MySQL, MariaDB and SQLite. It empties the database `DATABASE_URL` names instead of working on a
//! copy, and so refuses to run without `CHAT_CONCURRENCY`, which only the script sets.

use std::time::{Duration, Instant};

use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ClientRef, Context, ConversationId, Member, NewChannel, NewMessage, mark_read, membership_of, open_channel,
    open_direct, send,
};

use crate::common::{self, ADA, GRACE, body, count, group_of, unread};

const ROUNDS: i64 = 20;

#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own: scripts/concurrency.sh"]
async fn two_changes_at_the_same_time_wait_for_each_other(app: Application) -> laravel::Result<()> {
    assert!(
        std::env::var_os("CHAT_CONCURRENCY").is_some(),
        "runs only from scripts/concurrency.sh: it empties the database of DATABASE_URL"
    );
    app.command("migrate:fresh --force").await.assert_successful();

    for round in 0..ROUNDS {
        let (one, other) = (Member::Person(100 + round), Member::Agent(100 + round));
        let (first, second) = tokio::join!(open_direct(one, other), open_direct(other, one));
        assert_eq!(first?.id, second?.id, "round {round}");

        let context = Context::new("project", round)?;
        let (first, second) = tokio::join!(
            open_channel(ADA, NewChannel::of(context.clone())),
            open_channel(GRACE, NewChannel::of(context))
        );
        assert_eq!(first?.id, second?.id, "round {round}");
    }
    assert_eq!(count("chat_conversations").await?, u64::try_from(ROUNDS * 2).unwrap());
    assert_eq!(count("chat_members").await?, u64::try_from(ROUNDS * 3).unwrap());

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
#[ignore = "needs a database of its own: scripts/concurrency.sh"]
async fn two_changes_at_the_same_time_measured_with_twenty_senders(app: Application) -> laravel::Result<()> {
    assert!(
        std::env::var_os("CHAT_CONCURRENCY").is_some(),
        "runs only from scripts/concurrency.sh: it empties the database of DATABASE_URL"
    );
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
