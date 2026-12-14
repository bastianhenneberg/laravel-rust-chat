//! Reacting to messages.

use laravel::testing::prelude::*;
use laravel_rust_chat::{Emoji, MAX_REACTIONS, Page, TOO_MANY_REACTIONS, delete, messages, react, unreact};

use crate::common::{self, ADA, ALAN, GRACE, assert_invalid, count, group_of, said};

fn emoji(text: &str) -> Emoji {
    Emoji::parse(text).unwrap()
}

#[laravel::test(app = common::create_app)]
async fn reactions_are_grouped_by_emoji(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Shipped").await?;

    react(sent.id, ADA, emoji("🎉")).await?;
    react(sent.id, GRACE, emoji("🎉")).await?;
    react(sent.id, GRACE, emoji("👍🏽")).await?;
    react(sent.id, GRACE, emoji("👍🏽")).await?;

    let read = messages(group.id, ADA, Page::Latest).await?.messages.remove(0);
    let grouped: Vec<(String, usize)> = read
        .reactions
        .iter()
        .map(|reactions| (reactions.emoji.to_string(), reactions.members.len()))
        .collect();
    assert_eq!(grouped, [("🎉".to_owned(), 2), ("👍🏽".to_owned(), 1)]);
    assert_eq!(count("chat_reactions").await?, 3);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_reaction_is_taken_back(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Shipped").await?;
    react(sent.id, GRACE, emoji("🎉")).await?;

    unreact(sent.id, GRACE, emoji("🎉")).await?;
    unreact(sent.id, GRACE, emoji("🎉")).await?;

    assert_eq!(count("chat_reactions").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_member_reacts_with_a_limited_number_of_emoji(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Shipped").await?;
    let flags = [
        "🇩🇪", "🇫🇷", "🇮🇹", "🇪🇸", "🇳🇱", "🇧🇪", "🇦🇹", "🇨🇭", "🇵🇱", "🇨🇿", "🇩🇰", "🇸🇪", "🇳🇴", "🇫🇮", "🇮🇪", "🇵🇹", "🇬🇷", "🇭🇺",
        "🇷🇴", "🇧🇬", "🇭🇷",
    ];
    for flag in &flags[..usize::try_from(MAX_REACTIONS).unwrap()] {
        react(sent.id, GRACE, emoji(flag)).await?;
    }

    let refused = react(sent.id, GRACE, emoji(flags[20])).await.unwrap_err();

    assert_invalid(&refused, "emoji", TOO_MANY_REACTIONS);
    assert_eq!(count("chat_reactions").await?, MAX_REACTIONS);
    react(sent.id, ADA, emoji(flags[20])).await?;
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_members_react_to_messages_that_are_there(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Shipped").await?;
    let gone = said(group.id, ADA, "Oops").await?;
    delete(gone.id, ADA).await?;

    let outsider = react(sent.id, ALAN, emoji("🎉")).await.unwrap_err();
    let deleted = react(gone.id, GRACE, emoji("🎉")).await.unwrap_err();

    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    assert_eq!(deleted.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_reactions").await?, 0);
    Ok(())
}
