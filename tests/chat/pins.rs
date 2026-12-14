//! Pins for everyone in the conversation, bookmarks for oneself.

use laravel::testing::prelude::*;
use laravel_rust_chat::{
    MAX_PINS, TOO_MANY_PINS, add_members, bookmark, bookmarks_of, open_direct, pin, pins_of, remove_member, unbookmark,
    unpin,
};

use crate::common::{self, ADA, ALAN, GRACE, assert_invalid, count, group_of, rows_of, said};

#[laravel::test(app = common::create_app)]
async fn a_pinned_message_is_found_by_every_member(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let first = said(group.id, ADA, "Rules").await?;
    let second = said(group.id, ADA, "Plan").await?;

    pin(first.id, GRACE).await?;
    pin(second.id, ADA).await?;
    pin(second.id, ADA).await?;

    let pinned: Vec<_> = pins_of(group.id, GRACE)
        .await?
        .into_iter()
        .map(|message| message.id)
        .collect();
    assert_eq!(pinned, [second.id, first.id]);
    assert_eq!(
        pins_of(group.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );

    unpin(first.id, ADA).await?;
    assert_eq!(count("chat_pins").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_conversation_keeps_a_limited_number_of_pins(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    for index in 0..MAX_PINS {
        let sent = said(direct.id, ADA, &format!("Note {index}")).await?;
        pin(sent.id, ADA).await?;
    }
    let one_more = said(direct.id, ADA, "One more").await?;

    let refused = pin(one_more.id, GRACE).await.unwrap_err();

    assert_invalid(&refused, "message", TOO_MANY_PINS);
    assert_eq!(count("chat_pins").await?, MAX_PINS);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_bookmark_is_its_members_alone(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let first = said(group.id, ADA, "Read later").await?;
    let second = said(group.id, ADA, "This too").await?;

    bookmark(first.id, GRACE).await?;
    bookmark(second.id, GRACE).await?;
    bookmark(second.id, GRACE).await?;

    let marked: Vec<_> = bookmarks_of(GRACE, None)
        .await?
        .messages
        .into_iter()
        .map(|message| message.id)
        .collect();
    assert_eq!(marked, [second.id, first.id]);
    assert_eq!(bookmarks_of(ADA, None).await?.messages, []);
    let older: Vec<_> = bookmarks_of(GRACE, Some(second.id))
        .await?
        .messages
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(older, [first.id]);

    unbookmark(first.id, GRACE).await?;
    assert_eq!(count("chat_bookmarks").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_bookmark_goes_once_its_member_leaves(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let elsewhere = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Read later").await?;
    let kept = said(elsewhere.id, ADA, "Keep this").await?;
    bookmark(sent.id, GRACE).await?;
    bookmark(sent.id, ADA).await?;
    bookmark(kept.id, GRACE).await?;

    remove_member(group.id, GRACE, GRACE).await?;
    add_members(group.id, ADA, [GRACE]).await?;

    assert_eq!(bookmarks_of(GRACE, None).await?.messages, [kept]);
    assert_eq!(rows_of("chat_bookmarks", &sent).await?, 1);
    Ok(())
}
