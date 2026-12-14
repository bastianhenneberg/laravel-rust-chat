//! Unread messages and mentions, kept in step by sending, reading and deleting.

use laravel::testing::prelude::*;
use laravel_rust_chat::{NewMessage, delete, edit, mark_read, open_direct, send};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, recording, said, unread, unread_replies};

#[laravel::test(app = common::create_app)]
async fn a_message_is_unread_for_everyone_but_its_author(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;

    said(group.id, ADA, "One").await?;
    said(group.id, ADA, "Two").await?;
    said(group.id, GRACE, "Three").await?;

    assert_eq!(unread(group.id, ADA).await?, (1, 0));
    assert_eq!(unread(group.id, GRACE).await?, (2, 0));
    assert_eq!(unread(group.id, ALAN).await?, (3, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_mention_is_unread_for_who_it_mentions(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;

    said(group.id, ADA, "<@p:2> look, and <@p:1> too").await?;
    said(group.id, GRACE, "<@p:3>").await?;

    assert_eq!(unread(group.id, ADA).await?, (1, 0));
    assert_eq!(unread(group.id, GRACE).await?, (1, 1));
    assert_eq!(unread(group.id, ALAN).await?, (2, 1));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reading_up_to_a_message_counts_what_came_after(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let first = said(group.id, ADA, "One <@p:2>").await?;
    said(group.id, GRACE, "Mine").await?;
    said(group.id, ADA, "Two <@p:2>").await?;
    let gone = said(group.id, ADA, "Three").await?;
    delete(gone.id, ADA).await?;

    let read = mark_read(group.id, GRACE, first.id).await?;

    assert_eq!((read.unread_count, read.unread_mentions), (1, 1));
    assert_eq!(read.last_read_message_id, Some(first.id));
    assert_eq!(unread(group.id, GRACE).await?, (1, 1));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reading_takes_a_fixed_number_of_statements(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let first = said(group.id, ADA, "One").await?;
    said(group.id, ADA, "Two").await?;
    let statements = recording();

    mark_read(group.id, GRACE, first.id).await?;

    let queries = crate::common::queries(&statements);
    // The lock, the membership, the message, the three counts and the change: the answer is the membership as the
    // change left it, not read again. SQLite takes its lock with a write first.
    let lock_on_sqlite = usize::from(statements.lock().unwrap()[0].0 == laravel::db::Driver::Sqlite);
    assert_eq!(queries.len(), 7 + lock_on_sqlite, "{queries:#?}");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reading_never_goes_back(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let first = said(direct.id, ADA, "One").await?;
    let second = said(direct.id, ADA, "Two").await?;
    mark_read(direct.id, GRACE, second.id).await?;

    let read = mark_read(direct.id, GRACE, first.id).await?;

    assert_eq!(read.last_read_message_id, Some(second.id));
    assert_eq!(unread(direct.id, GRACE).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_a_message_of_the_conversation_is_read(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let elsewhere = open_direct(ADA, ALAN).await?;
    said(direct.id, ADA, "One").await?;
    let other = said(elsewhere.id, ADA, "Elsewhere").await?;

    let refused = mark_read(direct.id, GRACE, other.id).await.unwrap_err();
    let outsider = mark_read(elsewhere.id, GRACE, other.id).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    assert_eq!(unread(direct.id, GRACE).await?, (1, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn deleting_a_message_takes_it_from_who_hadnt_read_it(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    let sent = said(group.id, ADA, "Hi <@p:2> <@p:3>").await?;
    mark_read(group.id, GRACE, sent.id).await?;

    delete(sent.id, ADA).await?;

    assert_eq!(unread(group.id, GRACE).await?, (0, 0));
    assert_eq!(unread(group.id, ALAN).await?, (0, 0));
    assert_eq!(unread(group.id, ADA).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_reply_counts_apart_from_the_messages(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let question = said(group.id, ADA, "Ship?").await?;
    mark_read(group.id, GRACE, question.id).await?;

    let reply = send(
        group.id,
        ADA,
        NewMessage::text(body("<@p:2> yes?")).in_thread_of(question.id),
    )
    .await?
    .message;
    assert_eq!(unread(group.id, GRACE).await?, (0, 1));
    assert_eq!(unread_replies(group.id, GRACE).await?, 1);

    delete(reply.id, ADA).await?;
    assert_eq!(unread(group.id, GRACE).await?, (0, 0));
    assert_eq!(unread_replies(group.id, GRACE).await?, 0);
    let root = laravel_rust_chat::thread(question.id, GRACE, laravel_rust_chat::Page::Latest)
        .await?
        .root;
    assert_eq!(root.thread_reply_count, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reading_counts_the_replies_apart(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let question = said(group.id, ADA, "Ship?").await?;
    send(group.id, ADA, NewMessage::text(body("Today")).in_thread_of(question.id)).await?;
    let later = said(group.id, ADA, "<@p:2> and this").await?;
    send(
        group.id,
        ADA,
        NewMessage::text(body("<@p:2> or tomorrow")).in_thread_of(question.id),
    )
    .await?;

    let read = mark_read(group.id, GRACE, question.id).await?;

    assert_eq!(
        (read.unread_count, read.unread_replies, read.unread_mentions),
        (1, 2, 2)
    );
    mark_read(group.id, GRACE, later.id).await?;
    assert_eq!(unread(group.id, GRACE).await?, (0, 1));
    assert_eq!(unread_replies(group.id, GRACE).await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_changed_mention_moves_with_the_text(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    let sent = said(group.id, ADA, "Hi <@p:2>").await?;
    mark_read(group.id, ALAN, sent.id).await?;

    edit(sent.id, ADA, body("Hi <@p:3>")).await?;

    assert_eq!(unread(group.id, GRACE).await?, (1, 0));
    // Alan read the message before it mentioned him: no mention is left unread.
    assert_eq!(unread(group.id, ALAN).await?, (0, 0));
    assert_eq!(crate::common::count("chat_mentions").await?, 1);
    Ok(())
}
