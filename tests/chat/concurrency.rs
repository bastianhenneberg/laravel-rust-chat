//! Two changes of one conversation at the same time: they wait for each other, and neither loses what the other
//! wrote. Only a database of its own shows it, so the tests are ignored in the suite and run on a database of their
//! own on PostgreSQL, MySQL, MariaDB and SQLite, by CI and by `scripts/concurrency.sh`. They empty the database
//! `DATABASE_URL` names instead of working on a copy, and so run only when `CHAT_CONCURRENCY` names it, too.

use std::time::{Duration, Instant};

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event;
use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    CallId, CallRecord, ClientRef, Context, ConversationAbandoned, ConversationId, Emoji, Member, MembersChanged,
    NewChannel, NewMessage, append, archive_context, bookmark, delete, edit, forget_member, join_channel, mark_read,
    membership_of, open_channel, open_direct, pin, post_call, react, remove_member, send,
};

use crate::common::{self, ADA, GRACE, ROBOT, body, count, group_of, rows_of, said, unread};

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

    for round in 0..ROUNDS {
        let call = CallRecord::missed(
            CallId::new(round),
            Member::Person(200 + round),
            Member::Person(300 + round),
            laravel::now().timestamp(),
        );
        let (first, second) = tokio::join!(post_call(call), post_call(call));
        let (first, second) = (first?, second?);
        assert_eq!(first.message.id, second.message.id, "round {round}");
        assert!(first.is_new != second.is_new, "round {round}");
    }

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

/// Archiving the channel of a context that is gone waits for an opening of it that holds the openings' lock: the
/// channel opened meanwhile is archived with it instead of staying open for a record that is gone.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn archiving_a_context_waits_for_an_opening_of_its_channel(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let _broadcasts = broadcast::fake();
    let context = Context::new("project", 1)?;

    let opening = task::spawn({
        let context = context.clone();
        async move {
            Box::pin(db::transaction(async move |_| {
                let channel = open_channel(ADA, NewChannel::of(context)).await?;
                tokio::time::sleep(Duration::from_millis(800)).await;
                Ok(channel)
            }))
            .await
        }
    });
    a_moment().await;
    let archiving = task::spawn(async move { archive_context(&context).await });
    let channel = opening.await??;
    let archived = archiving.await??.expect("the channel opened meanwhile");

    assert_eq!(archived.id, channel.id);
    assert!(archived.is_archived());
    Ok(())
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

/// Two joins of one person and a removal leave one membership, and she is in exactly when the last change that told
/// of her let her in: whoever comes later reads what came before, in whichever order the database let them in.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn joins_and_a_removal_waiting_in_turn_keep_one_membership(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let channel = open_channel(ADA, NewChannel::of(Context::new("project", 1)?)).await?;
    let broadcasts = broadcast::fake();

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
    if let Err(refused) = removal.await? {
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    }

    let graces = db::table("chat_members")
        .filter(col("conversation_id").eq(channel.id))
        .filter(col("member_kind").eq("person"))
        .filter(col("member_id").eq(GRACE.id()))
        .count()
        .await?;
    assert_eq!(graces, 1);
    let grace = serde_json::json!({ "kind": "person", "id": GRACE.id() });
    let told: Vec<bool> = broadcasts
        .broadcasted::<MembersChanged>()
        .iter()
        .filter_map(|event| {
            let has = |list: &str| {
                event.payload[list]
                    .as_array()
                    .is_some_and(|members| members.contains(&grace))
            };
            if has("added") {
                Some(true)
            } else if has("removed") {
                Some(false)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(told.first(), Some(&true), "{told:?}");
    let is_in = membership_of(channel.id, GRACE).await.is_ok();
    assert_eq!(told.last(), Some(&is_in), "{told:?}");
    Ok(())
}

/// The last member leaving while the one before them is forgotten: whichever comes second finds nobody left and
/// deletes the conversation, once, and neither fails.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn leaving_last_while_the_one_before_is_forgotten_deletes_once(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let events = event::fake().only::<ConversationAbandoned>();

    for forgotten_first in [true, false] {
        let group = group_of(&[GRACE]).await?;
        said(group.id, GRACE, "Bye").await?;

        let held = task::spawn(holding(group.id));
        a_moment().await;
        let (first, second) = if forgotten_first {
            let forgetting = task::spawn(async { forget_member(GRACE).await.map(|_| ()) });
            a_moment().await;
            (forgetting, task::spawn(remove_member(group.id, ADA, ADA)))
        } else {
            let leaving = task::spawn(remove_member(group.id, ADA, ADA));
            a_moment().await;
            (leaving, task::spawn(async { forget_member(GRACE).await.map(|_| ()) }))
        };
        held.await??;
        first.await??;
        second.await??;

        assert_eq!(
            count("chat_conversations").await?,
            0,
            "forgotten first: {forgotten_first}"
        );
        assert_eq!(count("chat_messages").await?, 0, "forgotten first: {forgotten_first}");
    }
    events.assert_dispatched_times::<ConversationAbandoned>(2);
    Ok(())
}

/// Parts of a message appended at the same time each wait for the one before: every part is kept, once.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn parts_appended_at_the_same_time_are_all_kept(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Parts:").await?;

    let parts: Vec<_> = (0..ROUNDS)
        .map(|round| task::spawn(async move { append(answer.id, ROBOT, &format!(" [{round}]")).await }))
        .collect();
    for part in parts {
        part.await??;
    }

    let text: String = db::table("chat_messages")
        .filter(col("id").eq(answer.id))
        .value("body")
        .await?
        .unwrap();
    for round in 0..ROUNDS {
        assert_eq!(text.matches(&format!(" [{round}]")).count(), 1, "{text}");
    }
    assert_eq!(unread(direct.id, ADA).await?, (1, 0));
    Ok(())
}

/// A part that waited for the deletion of its message finds it deleted and leaves no text on the tombstone.
#[laravel::test(app = common::create_app_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn a_part_waiting_for_a_deletion_finds_the_message_deleted(app: Application) -> laravel::Result<()> {
    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Soon gone").await?;

    let held = task::spawn(holding(direct.id));
    a_moment().await;
    let deletion = task::spawn(delete(answer.id, ROBOT));
    a_moment().await;
    let part = task::spawn(append(answer.id, ROBOT, " and more"));
    held.await??;
    deletion.await??;
    // SQLite hands its lock to whichever waiter tries first: the part may come before the deletion.
    if let Err(refused) = part.await? {
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    }

    let text: Option<String> = db::table("chat_messages")
        .filter(col("id").eq(answer.id))
        .value("body")
        .await?
        .flatten();
    assert_eq!(text, None);
    Ok(())
}

/// An agent's client that sends again before the first answer came, as one does after a timeout: one message, which
/// both calls answer with.
#[cfg(feature = "mcp")]
#[laravel::test(app = crate::web::mcp::mcp_on_the_database)]
#[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
async fn an_mcp_message_sent_twice_at_the_same_time_is_sent_once(app: Application) -> laravel::Result<()> {
    use laravel_rust_chat::ChatAccount;
    use serde_json::json;

    use crate::web::User;
    use crate::web::mcp::{done, token};

    common::given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let assistant = User::using("Assistant").await?;
    let direct = open_direct(ada.member(), assistant.member()).await?;
    let token = token(&assistant).await?;

    for round in 0..ROUNDS {
        let arguments = json!({ "conversation": direct.id, "body": "Done.", "client_ref": format!("answer-{round}") });
        let (first, second) = tokio::join!(
            done(&app, &token, "chat_message_send", arguments.clone()),
            done(&app, &token, "chat_message_send", arguments)
        );
        assert_eq!(first["message"]["id"], second["message"]["id"], "round {round}");
        assert_ne!(first["is_new"], second["is_new"], "round {round}");
        if round % 20 == 19 {
            app.travel(61.seconds());
        }
    }
    assert_eq!(count("chat_messages").await?, u64::try_from(ROUNDS).unwrap());
    assert_eq!(
        unread(direct.id, ada.member()).await?,
        (u32::try_from(ROUNDS).unwrap(), 0)
    );
    Ok(())
}

/// Opening the channel of a context or a direct conversation at the same time, over MCP and over the routes, with an
/// application that reads its rights from the database as a real one does: no opening fails, and there is one
/// conversation with each member once.
#[cfg(feature = "mcp")]
mod opening {
    use laravel::broadcast;
    use laravel::db::{self, col};
    use laravel::testing::prelude::*;
    use laravel_rust_chat::{ChatAccount, Context, NewChannel, NewMessage, open_channel, open_direct, send};
    use serde_json::{Value, json};

    use super::ROUNDS;
    use crate::common::{self, body, count};
    use crate::web::mcp::{done, token};
    use crate::web::{OPEN_PROJECT, User};

    /// The arguments that open the channel of the project everyone takes part in.
    fn the_project() -> Value {
        json!({ "context_kind": "project", "context_id": OPEN_PROJECT })
    }

    /// The conversation a route opened.
    async fn opened(app: &Application, path: &str, user: &User, arguments: Value) -> Value {
        let response = crate::web::send(app, "POST", path, Some(user), Some(arguments)).await;
        response.assert_successful();
        response.json()["id"].take()
    }

    /// How many times `user` is a member of the conversation `id`.
    async fn places(id: &Value, user: &User) -> laravel::Result<u64> {
        db::table("chat_members")
            .filter(col("conversation_id").eq(id.as_i64().unwrap_or_default()))
            .filter(col("member_kind").eq("person"))
            .filter(col("member_id").eq(user.id))
            .count()
            .await
    }

    #[laravel::test(app = crate::web::mcp::mcp_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_channel_that_is_there_is_joined_twice_at_the_same_time(app: Application) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let _broadcasts = broadcast::fake();
        let ada = User::admin("Ada").await?;
        let channel = open_channel(ada.member(), NewChannel::of(Context::new("project", OPEN_PROJECT)?)).await?;

        for round in 0..ROUNDS {
            let agent = User::admin(&format!("Agent {round}")).await?;
            let person = User::admin(&format!("Person {round}")).await?;
            let (one, two) = (token(&agent).await?, token(&agent).await?);
            let (first, second, third, fourth) = tokio::join!(
                done(&app, &one, "chat_channel_open", the_project()),
                done(&app, &two, "chat_channel_open", the_project()),
                opened(&app, "/chat/channels", &person, the_project()),
                opened(&app, "/chat/channels", &person, the_project()),
            );
            for id in [&first["id"], &second["id"], &third, &fourth] {
                assert_eq!(*id, json!(channel.id), "round {round}");
            }
            assert_eq!(places(&third, &agent).await?, 1, "round {round}");
            assert_eq!(places(&third, &person).await?, 1, "round {round}");
        }
        assert_eq!(count("chat_conversations").await?, 1);
        Ok(())
    }

    #[laravel::test(app = crate::web::mcp::mcp_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_new_channel_is_opened_by_two_at_the_same_time(app: Application) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let _broadcasts = broadcast::fake();

        for round in 0..ROUNDS {
            for over_mcp in [true, false] {
                db::table("chat_members").delete().await?;
                db::table("chat_conversations").delete().await?;
                let ada = User::admin(&format!("Ada {round} {over_mcp}")).await?;
                let grace = User::admin(&format!("Grace {round} {over_mcp}")).await?;
                let (first, second) = if over_mcp {
                    let (ada_token, grace_token) = (token(&ada).await?, token(&grace).await?);
                    let (mut first, mut second) = tokio::join!(
                        done(&app, &ada_token, "chat_channel_open", the_project()),
                        done(&app, &grace_token, "chat_channel_open", the_project()),
                    );
                    (first["id"].take(), second["id"].take())
                } else {
                    tokio::join!(
                        opened(&app, "/chat/channels", &ada, the_project()),
                        opened(&app, "/chat/channels", &grace, the_project()),
                    )
                };
                assert_eq!(first, second, "round {round}, over MCP: {over_mcp}");
                assert_eq!(count("chat_conversations").await?, 1);
                assert_eq!(places(&first, &ada).await? + places(&first, &grace).await?, 2);
            }
        }
        Ok(())
    }

    #[laravel::test(app = crate::web::mcp::mcp_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_new_direct_conversation_is_opened_by_both_at_the_same_time(app: Application) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let _broadcasts = broadcast::fake();

        for round in 0..ROUNDS {
            let ada = User::admin(&format!("Ada {round}")).await?;
            let grace = User::admin(&format!("Grace {round}")).await?;
            let (ada_token, grace_token) = (token(&ada).await?, token(&grace).await?);
            let (mut over_mcp, mut back) = tokio::join!(
                done(
                    &app,
                    &ada_token,
                    "chat_direct_open",
                    json!({ "member": grace.member().to_string() })
                ),
                done(
                    &app,
                    &grace_token,
                    "chat_direct_open",
                    json!({ "member": ada.member().to_string() })
                ),
            );
            assert_eq!(over_mcp["id"], back["id"], "round {round}");
            let first = over_mcp["id"].take();
            assert_eq!(places(&first, &ada).await? + places(&first, &grace).await?, 2);
            back.take();

            let linus = User::admin(&format!("Linus {round}")).await?;
            let ken = User::admin(&format!("Ken {round}")).await?;
            let (one, other) = tokio::join!(
                opened(
                    &app,
                    "/chat/directs",
                    &linus,
                    json!({ "member": ken.member().to_string() })
                ),
                opened(
                    &app,
                    "/chat/directs",
                    &ken,
                    json!({ "member": linus.member().to_string() })
                ),
            );
            assert_eq!(one, other, "round {round}");
        }
        assert_eq!(
            count("chat_conversations").await?,
            u64::try_from(ROUNDS * 2).unwrap_or_default()
        );
        Ok(())
    }

    /// While a message is sent in it, which changes the conversation's row.
    #[laravel::test(app = crate::web::mcp::mcp_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_direct_conversation_that_is_there_is_opened_while_a_message_is_sent(
        app: Application,
    ) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let _broadcasts = broadcast::fake();
        let ada = User::admin("Ada").await?;
        let grace = User::admin("Grace").await?;
        let direct = open_direct(ada.member(), grace.member()).await?;
        let (ada_token, grace_token) = (token(&ada).await?, token(&grace).await?);

        for round in 0..ROUNDS {
            let (mut over_mcp, mut back, over_the_route, sent) = tokio::join!(
                done(
                    &app,
                    &ada_token,
                    "chat_direct_open",
                    json!({ "member": grace.member().to_string() })
                ),
                done(
                    &app,
                    &grace_token,
                    "chat_direct_open",
                    json!({ "member": ada.member().to_string() })
                ),
                opened(
                    &app,
                    "/chat/directs",
                    &ada,
                    json!({ "member": grace.member().to_string() })
                ),
                send(direct.id, grace.member(), NewMessage::text(body("Hello"))),
            );
            sent?;
            for id in [over_mcp["id"].take(), back["id"].take(), over_the_route] {
                assert_eq!(id, json!(direct.id), "round {round}");
            }
            if round % 20 == 19 {
                app.travel(61.seconds());
            }
        }
        assert_eq!(count("chat_conversations").await?, 1);
        assert_eq!(count("chat_messages").await?, u64::try_from(ROUNDS).unwrap_or_default());
        Ok(())
    }
}

/// Erasing what is due or what a forgotten member wrote, while someone writes in the same conversation.
mod erasing {
    use laravel::db::{self, col};
    use laravel::testing::prelude::*;
    use laravel_rust_chat::{MessageId, NewMessage, forget_member, prune, send};

    use super::ROUNDS;
    use crate::common::{self, ADA, GRACE, body, group_of, said};

    /// The replies the root `id` counts, and the replies it has that aren't deleted, tombstones included.
    async fn replies_of(id: MessageId) -> laravel::Result<(i64, u64)> {
        let counted: Option<i64> = db::table("chat_messages")
            .filter(col("id").eq(id))
            .value("thread_reply_count")
            .await?;
        let there = db::table("chat_messages")
            .filter(col("thread_root_id").eq(id))
            .filter(col("deleted_at").is_null())
            .count()
            .await?;
        Ok((counted.unwrap_or_default(), there))
    }

    /// A message sent while its conversation's due threads are deleted is kept, or refused with the conversation gone:
    /// a reply keeps the thread it answers, and a sent message is never lost.
    #[laravel::test(app = common::create_app_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_message_sent_while_threads_are_pruned_is_kept_or_refused(app: Application) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let start = laravel::now();

        for round in 0..ROUNDS {
            app.travel_to(start.plus((round * 26).months()));
            let group = group_of(&[GRACE]).await?;
            let old = said(group.id, GRACE, "Long ago").await?;
            app.travel_to(start.plus((round * 26 + 25).months()));
            let message = if round % 2 == 0 {
                NewMessage::text(body("A reply")).in_thread_of(old.id)
            } else {
                NewMessage::text(body("Something new"))
            };

            let (pruned, sent) = tokio::join!(prune(), send(group.id, ADA, message));
            pruned?;

            match sent {
                Ok(sent) => {
                    let kept = db::table("chat_messages")
                        .filter(col("id").eq(sent.message.id))
                        .exists()
                        .await?;
                    assert!(kept, "round {round}: a sent message was lost");
                    if round % 2 == 0 {
                        assert_eq!(replies_of(old.id).await?, (1, 1), "round {round}");
                    }
                }
                Err(error) => {
                    let gone = !db::table("chat_messages").filter(col("id").eq(old.id)).exists().await?;
                    assert!(gone, "round {round}: refused although the thread is there: {error:?}");
                }
            }
        }
        Ok(())
    }

    /// A reply sent while another reply's author is forgotten counts in the thread, and the forgotten reply, a
    /// tombstone now, doesn't.
    #[laravel::test(app = common::create_app_on_the_database)]
    #[ignore = "needs a database of its own, named in CHAT_CONCURRENCY"]
    async fn a_reply_sent_while_its_author_is_forgotten_counts_in_the_thread(app: Application) -> laravel::Result<()> {
        common::given_a_database_of_its_own();
        app.command("migrate:fresh --force").await.assert_successful();
        let group = group_of(&[GRACE]).await?;

        for round in 0..ROUNDS {
            let root = said(group.id, ADA, &format!("Question {round}")).await?;
            let earlier = send(
                group.id,
                GRACE,
                NewMessage::text(body("Grace answers")).in_thread_of(root.id),
            )
            .await?;
            let (forgotten, reply) = tokio::join!(
                forget_member(GRACE),
                send(group.id, ADA, NewMessage::text(body("Thanks")).in_thread_of(root.id))
            );
            forgotten?;
            reply?;

            assert_eq!(replies_of(root.id).await?, (1, 1), "round {round}");
            let tombstone: (Option<String>, Option<i64>) = db::table("chat_messages")
                .filter(col("id").eq(earlier.message.id))
                .select(["body", "author_id"])
                .first()
                .await?
                .unwrap_or_default();
            assert_eq!(tombstone, (None, None), "round {round}");
            laravel_rust_chat::add_members(group.id, ADA, [GRACE]).await?;
        }
        Ok(())
    }
}
