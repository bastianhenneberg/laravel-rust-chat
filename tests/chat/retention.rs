//! Retention: threads go 24 months after their last message, archived conversations 12 months after they were
//! archived, the channel of a context stays while it isn't archived, and nothing that hung on a message is left.

use laravel::db::{self, col, values};
use laravel::event;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatPruned, ChatServiceProvider, Context, Emoji, FileName, NewChannel, NewMessage, Pruned, Retention, archive,
    archive_context, bookmark, open_channel, open_direct, pin, prune, react,
};

use crate::common::{self, ADA, ALAN, GRACE, body, count, group_of, said, unread};

fn create_app_keeping_threads_six_months() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(ChatServiceProvider::new().retention(Retention {
                months_after_last_message: 6,
                ..Retention::default()
            }));
        })
        .refresh_database()
        .create()
}

/// Every row that hangs on a message, all tables together.
async fn rows_hanging_on_messages() -> laravel::Result<u64> {
    let mut rows = 0;
    for table in [
        "chat_mentions",
        "chat_reactions",
        "chat_pins",
        "chat_bookmarks",
        "chat_attachments",
    ] {
        rows += count(table).await?;
    }
    Ok(rows)
}

#[laravel::test(app = common::create_app)]
async fn a_thread_stays_until_its_last_message_is_24_months_old_to_the_day(app: Application) -> laravel::Result<()> {
    let sent_at = laravel::now();
    let group = group_of(&[GRACE]).await?;
    let old = said(group.id, ADA, "Old news").await?;
    app.travel(1.month());
    said(group.id, GRACE, "Still here").await?;

    app.travel_to(sent_at.plus(24.months()).minus(1.day()));
    let kept = prune().await?;
    assert_eq!(kept, Pruned::default());
    assert_eq!(count("chat_messages").await?, 2);

    app.travel_to(sent_at.plus(24.months()).plus(1.day()));
    let pruned = prune().await?;

    assert_eq!((pruned.conversations, pruned.messages, pruned.files), (0, 1, 0));
    let left: Vec<i64> = db::table("chat_messages").pluck("id").await?;
    assert!(!left.contains(&old.id.get()) && left.len() == 1, "{left:?}");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_empty_group_stays_until_it_was_quiet_for_24_months(app: Application) -> laravel::Result<()> {
    let opened_at = laravel::now();
    group_of(&[GRACE]).await?;

    assert_eq!(prune().await?, Pruned::default(), "a group without messages yet stays");
    app.travel_to(opened_at.plus(24.months()).minus(1.day()));
    assert_eq!(prune().await?, Pruned::default());

    app.travel_to(opened_at.plus(24.months()).plus(1.day()));
    assert_eq!(prune().await?.conversations, 1);
    assert_eq!(count("chat_members").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_reply_keeps_its_whole_thread_and_goes_with_it(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let root = said(group.id, ADA, "Question").await?;
    app.travel(20.months());
    laravel_rust_chat::send(group.id, GRACE, NewMessage::text(body("Answer")).in_thread_of(root.id)).await?;

    app.travel(5.months());
    assert_eq!(prune().await?.messages, 0);
    assert_eq!(count("chat_messages").await?, 2);

    app.travel(20.months());
    let pruned = prune().await?;

    assert_eq!((pruned.conversations, pruned.messages), (1, 2));
    assert_eq!(count("chat_messages").await?, 0);
    assert_eq!(count("chat_conversations").await?, 0);
    assert_eq!(count("chat_members").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nothing_that_hung_on_a_pruned_message_is_left_not_even_its_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    storage::disk("local")?.put("chat/plan.txt", b"plan".to_vec()).await?;
    let group = group_of(&[GRACE]).await?;
    let file = laravel_rust_chat::NewAttachment::stored(
        "local",
        "chat/plan.txt",
        FileName::parse("plan.txt")?,
        "text/plain",
        4,
    );
    let sent = laravel_rust_chat::send(
        group.id,
        ADA,
        NewMessage::text(body("For <@p:2>")).with_attachments(vec![file]),
    )
    .await?
    .message;
    react(sent.id, GRACE, Emoji::parse("👍")?).await?;
    pin(sent.id, GRACE).await?;
    bookmark(sent.id, GRACE).await?;
    assert_eq!(rows_hanging_on_messages().await?, 5);

    app.travel(25.months());
    let pruned = prune().await?;

    assert_eq!((pruned.messages, pruned.files), (1, 1));
    assert_eq!(rows_hanging_on_messages().await?, 0);
    disk.assert_missing("chat/plan.txt").await;
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn pruning_deletes_only_the_files_of_pruned_messages_and_leaves_the_rest_of_the_disk(
    app: Application,
) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let foreign = [
        "plan.txt",
        "invoices/plan.txt",
        "chat/plan",
        "chat/plan.txt.bak",
        "chat/Plan.txt",
        "chat/old/plan.txt",
    ];
    for path in foreign.iter().chain(&["chat/plan.txt", "chat/agenda.txt"]) {
        storage::disk("local")?.put(path, b"kept".to_vec()).await?;
    }
    let attachment = |path: &str, name: &str| -> laravel::Result<_> {
        Ok(laravel_rust_chat::NewAttachment::stored(
            "local",
            path,
            FileName::parse(name)?,
            "text/plain",
            4,
        ))
    };
    let old = group_of(&[GRACE]).await?;
    laravel_rust_chat::send(
        old.id,
        ADA,
        NewMessage::text(body("Plan")).with_attachments(vec![attachment("chat/plan.txt", "plan.txt")?]),
    )
    .await?;
    app.travel(25.months());
    let recent = group_of(&[ALAN]).await?;
    laravel_rust_chat::send(
        recent.id,
        ADA,
        NewMessage::text(body("Agenda")).with_attachments(vec![attachment("chat/agenda.txt", "agenda.txt")?]),
    )
    .await?;

    let pruned = prune().await?;

    assert_eq!((pruned.messages, pruned.files), (1, 1));
    disk.assert_missing("chat/plan.txt").await;
    disk.assert_exists("chat/agenda.txt").await;
    for path in foreign {
        disk.assert_exists(path).await;
    }
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn what_was_unread_and_is_pruned_no_longer_counts(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Old, for <@p:2>").await?;
    app.travel(24.months());
    said(group.id, ADA, "New").await?;
    assert_eq!(unread(group.id, GRACE).await?, (2, 1));

    app.travel(1.month());
    prune().await?;

    assert_eq!(unread(group.id, GRACE).await?, (1, 0));
    let newest: Option<i64> = db::table("chat_conversations").value("last_message_id").await?;
    let left: Option<i64> = db::table("chat_messages").max("id").await?;
    assert_eq!(newest, left);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_channel_of_a_context_keeps_its_messages_until_archived_then_twelve_months(
    app: Application,
) -> laravel::Result<()> {
    let project = Context::new("project", 7)?;
    let channel = open_channel(ADA, NewChannel::of(project.clone())).await?;
    said(channel.id, ADA, "Kick-off").await?;
    let own = open_channel(ADA, NewChannel::titled(laravel_rust_chat::Title::parse("Random")?)).await?;
    said(own.id, ADA, "Coffee?").await?;

    app.travel(36.months());
    let pruned = prune().await?;
    assert_eq!(
        (pruned.conversations, pruned.messages),
        (1, 1),
        "the channel without a context went"
    );
    assert_eq!(count("chat_messages").await?, 1);

    archive_context(&project).await?;
    let archived_at = laravel::now();
    app.travel_to(archived_at.plus(12.months()).minus(1.day()));
    assert_eq!(prune().await?, Pruned::default());

    app.travel_to(archived_at.plus(12.months()).plus(1.day()));
    let pruned = prune().await?;

    assert_eq!((pruned.conversations, pruned.messages), (1, 1));
    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_archived_group_goes_twelve_months_after_it_was_archived_not_after_its_messages(
    app: Application,
) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    app.travel(20.months());
    said(group.id, GRACE, "Wrap-up").await?;
    archive(group.id, ADA).await?;

    app.travel(11.months());
    assert_eq!(
        prune().await?,
        Pruned::default(),
        "archived: the 24 months no longer count"
    );

    app.travel(2.months());
    assert_eq!(prune().await?.conversations, 1);
    assert_eq!(count("chat_members").await?, 0);
    Ok(())
}

#[laravel::test(app = create_app_keeping_threads_six_months)]
async fn the_application_chooses_the_retention(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Short-lived").await?;

    app.travel(7.months());

    assert_eq!(prune().await?.messages, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_application_hears_the_numbers_only_when_something_was_deleted(app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ChatPruned>();
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "One").await?;
    said(group.id, GRACE, "Two").await?;

    prune().await?;
    events.assert_not_dispatched::<ChatPruned>();

    app.travel(25.months());
    prune().await?;

    events.assert_dispatched_times::<ChatPruned>(1);
    events.assert_dispatched_where::<ChatPruned>(|pruned| {
        (pruned.conversations, pruned.messages, pruned.files) == (1, 2, 0)
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_command_prunes_and_says_how_much(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Gone soon").await?;
    app.travel(25.months());

    app.command("chat:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 1 conversations, 1 messages and 0 files.");

    assert_eq!(db::table("chat_messages").filter(col("id").gt(0)).count().await?, 0);
    Ok(())
}

// The scheduler runs a command deep in its own frames, which in a debug build take most of a test thread's 2 MiB:
// the pruning runs in a task of its own to get through.
#[laravel::test(app = common::create_app)]
async fn the_scheduler_prunes_at_three(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Gone soon").await?;
    let three_after_two_years: laravel::time::Timestamp = "2029-02-01T03:00:00Z".parse()?;
    app.travel_to(three_after_two_years);

    app.command("schedule:run").await.assert_successful();

    assert_eq!(count("chat_messages").await?, 0);
    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_conversation_left_without_members_before_goes_at_the_next_run(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ChatPruned>();
    let direct = open_direct(GRACE, ALAN).await?;
    said(direct.id, GRACE, "Lunch?").await?;
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Still here").await?;
    let channel = open_channel(ADA, NewChannel::of(Context::new("project", 1)?)).await?;
    // Everyone out, as forgetting or leaving left a conversation before it went at once.
    db::table("chat_members")
        .filter(col("conversation_id").is_in([direct.id, channel.id]))
        .update(values! { left_at: laravel::now(), left_how: "forgotten" })
        .await?;
    db::table("chat_members")
        .filter(col("conversation_id").eq(group.id))
        .filter(col("member_id").eq(GRACE.id()))
        .update(values! { left_at: laravel::now(), left_how: "self" })
        .await?;

    let pruned = prune().await?;

    assert_eq!((pruned.conversations, pruned.messages, pruned.files), (1, 1, 0));
    let left: Vec<i64> = db::table("chat_conversations").order_by("id").pluck("id").await?;
    assert_eq!(
        left,
        [group.id.get(), channel.id.get()],
        "Ada is still in the group, and the channel has a context"
    );
    events.assert_dispatched_where::<ChatPruned>(|pruned| (pruned.conversations, pruned.messages) == (1, 1));
    Ok(())
}
