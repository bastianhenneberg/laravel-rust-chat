//! A member whose account is gone: their messages become tombstones of a deleted account, threads stay readable, and
//! nothing else of theirs is left.

use std::sync::Mutex;

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event::{self, Event};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Availability, Context, ConversationAbandoned, ConversationKind, Draft, Emoji, FileName, ForgetMember, Forgotten,
    MemberForgotten, MessagesForgotten, NewAttachment, NewChannel, NewMessage, Notify, Page, Preferences, Role, Shelf,
    Status, beat, bookmark, conversations_of, edit, forget_member, join_channel, membership_of, messages, open_channel,
    open_direct, pin, react, save_draft, send, set_preferences, set_status, thread,
};

use crate::common::{self, ADA, ALAN, GRACE, body, count, group_of, said, unread};

/// What Grace's own session sent each time her messages became tombstones: the status it was refused with.
static SENT_MEANWHILE: Mutex<Vec<Option<u16>>> = Mutex::new(Vec::new());

/// The chat, sending a message as Grace whenever her messages became tombstones: after her place, before the next
/// conversation.
fn create_app_sending_as_grace_while_she_is_forgotten() -> Application {
    common::configure()
        .with_events(|events, _config| {
            events.listen(async |event: Event<MessagesForgotten>| {
                let sent = send(event.conversation_id, GRACE, NewMessage::text(body("Still here"))).await;
                SENT_MEANWHILE
                    .lock()
                    .unwrap()
                    .push(sent.err().map(|error| error.status().as_u16()));
            });
        })
        .create()
}

/// The rows in `table` of Grace, through the columns `{prefix}_kind` and `{prefix}_id`.
async fn rows_of_grace(table: &str, prefix: &str) -> laravel::Result<u64> {
    db::table(table)
        .filter(col(format!("{prefix}_kind")).eq("person"))
        .filter(col(format!("{prefix}_id")).eq(GRACE.id()))
        .count()
        .await
}

#[laravel::test(app = common::create_app)]
async fn their_messages_become_tombstones_and_threads_stay_readable(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    let question = said(group.id, GRACE, "Who has the keys?").await?;
    let answer = send(group.id, ADA, NewMessage::text(body("I do")).in_thread_of(question.id))
        .await?
        .message;
    let reply = send(
        group.id,
        GRACE,
        NewMessage::text(body("Thanks")).in_thread_of(question.id),
    )
    .await?
    .message;

    let forgotten = forget_member(GRACE).await?;

    assert_eq!((forgotten.messages, forgotten.conversations), (2, 1));
    let page = messages(group.id, ADA, Page::Latest).await?;
    let root = &page.messages[0];
    assert_eq!((root.id, root.author, root.body.is_none()), (question.id, None, true));
    assert!(root.deleted_at.is_some());
    assert_eq!(root.thread_reply_count, 1, "only the reply that wasn't Grace's counts");
    let replies = thread(question.id, ADA, Page::Latest).await?.replies.messages;
    assert_eq!(
        replies.iter().map(|reply| reply.id).collect::<Vec<_>>(),
        [answer.id, reply.id]
    );
    assert_eq!(
        replies[0].body.as_ref().map(|body| body.as_str().to_owned()),
        Some("I do".to_owned())
    );
    assert_eq!((replies[1].author, replies[1].body.is_none()), (None, true));
    assert_eq!(rows_of_grace("chat_messages", "author").await?, 0);
    Ok(())
}

#[laravel::test(app = create_app_sending_as_grace_while_she_is_forgotten)]
async fn what_they_send_while_they_are_forgotten_is_refused(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Before").await?;

    forget_member(GRACE).await?;

    assert_eq!(*SENT_MEANWHILE.lock().unwrap(), [Some(404)]);
    assert_eq!(rows_of_grace("chat_messages", "author").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nothing_else_of_theirs_is_left(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    storage::disk("local")?.put("chat/grace.txt", b"grace".to_vec()).await?;
    let group = group_of(&[GRACE]).await?;
    let ada_says = said(group.id, ADA, "Hi <@p:2>").await?;
    let file = NewAttachment::stored(
        "local",
        "chat/grace.txt",
        FileName::parse("grace.txt")?,
        "text/plain",
        5,
    );
    send(
        group.id,
        GRACE,
        NewMessage::text(body("Mine")).with_attachments(vec![file]),
    )
    .await?;
    react(ada_says.id, GRACE, Emoji::parse("👍")?).await?;
    react(ada_says.id, ADA, Emoji::parse("🎉")?).await?;
    pin(ada_says.id, GRACE).await?;
    bookmark(ada_says.id, GRACE).await?;
    set_status(GRACE, Status::new(Availability::Busy)).await?;
    beat(GRACE).await?;
    let direct = open_direct(GRACE, ALAN).await?;
    said(direct.id, ALAN, "Lunch?").await?;
    save_draft(direct.id, GRACE, Some(Draft::parse("See you at noon")?)).await?;
    let until: laravel::time::Timestamp = "2027-01-04T08:00:00Z".parse()?;
    set_preferences(
        direct.id,
        GRACE,
        Preferences::new()
            .notify(Notify::Mentions)
            .muted_until(until)
            .pinned()
            .archived(),
    )
    .await?;

    forget_member(GRACE).await?;

    assert_eq!(rows_of_grace("chat_mentions", "member").await?, 0);
    assert_eq!(rows_of_grace("chat_reactions", "member").await?, 0);
    assert_eq!(rows_of_grace("chat_bookmarks", "member").await?, 0);
    assert_eq!(rows_of_grace("chat_pins", "pinned_by").await?, 0);
    let empty_places = db::table("chat_members")
        .filter(col("member_kind").eq("person"))
        .filter(col("member_id").eq(GRACE.id()))
        .filter(col("left_how").eq("forgotten"))
        .filter(col("draft").is_null())
        .filter(col("notify").eq("all"))
        .filter(col("muted_until").is_null())
        .filter(col("is_pinned").eq(false))
        .filter(col("archived_at").is_null())
        .count()
        .await?;
    assert_eq!(
        (empty_places, rows_of_grace("chat_members", "member").await?),
        (2, 2),
        "an empty place in each, that nothing brings back"
    );
    assert_eq!(rows_of_grace("chat_statuses", "member").await?, 0);
    assert_eq!(rows_of_grace("chat_presence", "member").await?, 0);
    assert_eq!(count("chat_attachments").await?, 0);
    disk.assert_missing("chat/grace.txt").await;
    assert_eq!(count("chat_reactions").await?, 1, "Ada's reaction stays");
    assert_eq!(
        messages(direct.id, ALAN, Page::Latest).await?.messages.len(),
        1,
        "Alan keeps his side of the direct conversation"
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn what_others_kept_of_their_messages_goes_with_them(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let hers = said(group.id, GRACE, "Remember this").await?;
    pin(hers.id, ADA).await?;
    bookmark(hers.id, ADA).await?;
    react(hers.id, ADA, Emoji::parse("👍")?).await?;

    forget_member(GRACE).await?;

    assert_eq!(count("chat_pins").await?, 0, "no pinned tombstone");
    assert_eq!(count("chat_bookmarks").await?, 0);
    assert_eq!(count("chat_reactions").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_mention_of_them_shows_a_deleted_account_and_its_message_can_still_be_edited(
    _app: Application,
) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let message = said(group.id, ADA, "<@p:2> the keys are on the tabel").await?;

    forget_member(GRACE).await?;
    let edited = edit(message.id, ADA, body("<@p:2> the keys are on the table")).await?;

    assert_eq!(edited.forgotten, [GRACE]);
    assert_eq!(
        messages(group.id, ADA, Page::Latest).await?.messages[0].forgotten,
        [GRACE]
    );
    let listed = conversations_of(ADA, Shelf::inbox()).await?;
    assert_eq!(
        listed[0].last_message.as_ref().map(|last| last.forgotten.clone()),
        Some(vec![GRACE])
    );
    assert_eq!(count("chat_mentions").await?, 0, "no new row of hers");
    let new_mention = edit(message.id, ADA, body("<@p:3> has them")).await.unwrap_err();
    assert_eq!(new_mention.status(), StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_mention_of_its_own_author_stays_theirs(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "<@p:1> remind me to thank <@p:2>").await?;

    forget_member(GRACE).await?;

    assert_eq!(
        messages(group.id, ADA, Page::Latest).await?.messages[0].forgotten,
        [GRACE]
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_owner_hands_over_and_the_others_unread_counts_shrink(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let group =
        laravel_rust_chat::create_group(GRACE, laravel_rust_chat::NewGroup::new().with_members([ADA, ALAN])).await?;
    said(group.id, GRACE, "One for <@p:1>").await?;
    said(group.id, ALAN, "Two").await?;
    assert_eq!(unread(group.id, ADA).await?, (2, 1));

    forget_member(GRACE).await?;

    assert_eq!(unread(group.id, ADA).await?, (1, 0));
    assert_eq!(membership_of(group.id, ADA).await?.role, Role::Owner);
    broadcasts.assert_broadcasted_where::<MessagesForgotten>(|event| {
        event.channels == ["private-chat.members.person.1", "private-chat.members.person.3"]
            && event.payload["message_ids"].as_array().map(Vec::len) == Some(1)
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn forgetting_again_changes_nothing_and_the_application_hears_each_run(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<MemberForgotten>();
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Bye").await?;

    forget_member(GRACE).await?;
    let again = forget_member(GRACE).await?;

    assert_eq!(again, Forgotten::default());
    events.assert_dispatched_times::<MemberForgotten>(2);
    events.assert_dispatched_where::<MemberForgotten>(|forgotten| forgotten.member == GRACE && forgotten.messages == 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn running_again_finishes_what_a_failed_run_left(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Left behind").await?;
    // A run that failed after taking her out, before her messages became tombstones.
    db::table("chat_members")
        .filter(col("member_kind").eq("person"))
        .filter(col("member_id").eq(GRACE.id()))
        .update(values! { left_at: laravel::now(), left_how: "forgotten" })
        .await?;

    let forgotten = forget_member(GRACE).await?;

    assert_eq!((forgotten.messages, forgotten.conversations), (1, 0));
    assert_eq!(rows_of_grace("chat_messages", "author").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_job_forgets_and_many_messages_go_in_batches(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    for n in 0..1_100 {
        said(group.id, GRACE, &format!("Message {n}")).await?;
    }

    ForgetMember::new(GRACE).dispatch().await?;

    assert_eq!(rows_of_grace("chat_messages", "author").await?, 0);
    assert_eq!(
        db::table("chat_messages")
            .filter(col("deleted_at").is_not_null())
            .count()
            .await?,
        1_100
    );
    assert_eq!(unread(group.id, ADA).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_conversation_goes_whole_when_the_last_one_in_it_is_forgotten(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ConversationAbandoned>();
    let disk = storage::fake("local")?;
    storage::disk("local")?.put("chat/alan.txt", b"alan".to_vec()).await?;
    let direct = open_direct(GRACE, ALAN).await?;
    said(direct.id, GRACE, "Lunch?").await?;
    let file = NewAttachment::stored("local", "chat/alan.txt", FileName::parse("alan.txt")?, "text/plain", 4);
    send(
        direct.id,
        ALAN,
        NewMessage::text(body("The menu")).with_attachments(vec![file]),
    )
    .await?;

    forget_member(GRACE).await?;
    assert_eq!(
        messages(direct.id, ALAN, Page::Latest).await?.messages.len(),
        2,
        "Alan is still in it, with her message as a tombstone"
    );
    events.assert_not_dispatched::<ConversationAbandoned>();

    let alan = forget_member(ALAN).await?;

    assert_eq!(
        (alan.conversations, alan.messages),
        (1, 0),
        "his messages went with the conversation"
    );
    for table in [
        "chat_conversations",
        "chat_members",
        "chat_messages",
        "chat_attachments",
    ] {
        assert_eq!(count(table).await?, 0, "{table}");
    }
    disk.assert_missing("chat/alan.txt").await;
    events.assert_dispatched_times::<ConversationAbandoned>(1);
    events.assert_dispatched_where::<ConversationAbandoned>(|abandoned| {
        (
            abandoned.conversation_id,
            abandoned.kind,
            abandoned.messages,
            abandoned.files,
        ) == (direct.id, ConversationKind::Direct, 2, 1)
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_channel_of_a_context_stays_when_the_last_one_in_it_is_forgotten(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ConversationAbandoned>();
    let channel = open_channel(GRACE, NewChannel::of(Context::new("project", 1)?)).await?;
    said(channel.id, GRACE, "Kick-off").await?;

    forget_member(GRACE).await?;

    assert_eq!(
        count("chat_conversations").await?,
        1,
        "the application may bring members back into it"
    );
    assert_eq!(count("chat_messages").await?, 1);
    events.assert_not_dispatched::<ConversationAbandoned>();
    assert_eq!(join_channel(channel.id, ALAN).await?.id, channel.id);
    Ok(())
}
