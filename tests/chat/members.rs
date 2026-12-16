//! Who belongs to a conversation: owners add and remove members, and anyone leaves.

use laravel::event;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Context, ConversationAbandoned, ConversationKind, DIRECT_MEMBERS_FIXED, NewChannel, ONLY_OWNERS, Page, Refused,
    Role, Title, add_members, add_members_as_moderator, conversation, join_channel, membership_of, messages,
    open_channel, open_direct, remove_member,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, assert_invalid, count, group_of, said, unread};

#[laravel::test(app = common::create_app)]
async fn an_owner_adds_members_who_have_read_what_came_before(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let hello = said(group.id, GRACE, "Hello").await?;

    add_members(group.id, ADA, [ALAN, ROBOT, GRACE]).await?;

    let alan = membership_of(group.id, ALAN).await?;
    assert_eq!((alan.role, alan.last_read_message_id), (Role::Member, Some(hello.id)));
    assert_eq!(unread(group.id, ALAN).await?, (0, 0));
    assert_eq!(unread(group.id, ADA).await?, (1, 0));
    assert_eq!(count("chat_members").await?, 4);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_an_owner_adds_members(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;

    let refused = add_members(group.id, GRACE, [ALAN]).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        refused.downcast_ref::<Refused>().map(|refused| refused.message),
        Some(ONLY_OWNERS)
    );
    assert_eq!(count("chat_members").await?, 2);
    Ok(())
}

// A moderator, such as the host of a meeting whose conversation it is, adds members without owning it; a direct
// conversation keeps its two, and who isn't a member learns nothing.
#[laravel::test(app = common::create_app)]
async fn a_moderator_adds_members_without_owning_the_conversation(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let direct = open_direct(ADA, GRACE).await?;

    add_members_as_moderator(group.id, GRACE, [ALAN, ROBOT]).await?;
    let into_direct = add_members_as_moderator(direct.id, ADA, [ALAN]).await.unwrap_err();
    let stranger = add_members_as_moderator(direct.id, ALAN, [ROBOT]).await.unwrap_err();

    assert_eq!(membership_of(group.id, ALAN).await?.role, Role::Member);
    assert_eq!(membership_of(group.id, GRACE).await?.role, Role::Member);
    assert_invalid(&into_direct, "members", DIRECT_MEMBERS_FIXED);
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_members").await?, 6);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn who_isnt_a_member_learns_nothing_of_the_conversation(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;

    let refused = add_members(group.id, ALAN, [ROBOT]).await.unwrap_err();
    let missing = add_members(laravel_rust_chat::ConversationId::new(group.id.get() + 1), ADA, [ROBOT])
        .await
        .unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_members").await?, 2);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_direct_conversation_keeps_its_two_members(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    let added = add_members(direct.id, ADA, [ALAN]).await.unwrap_err();
    let left = remove_member(direct.id, ADA, ADA).await.unwrap_err();

    assert_invalid(&added, "members", DIRECT_MEMBERS_FIXED);
    assert_invalid(&left, "members", DIRECT_MEMBERS_FIXED);
    assert_eq!(count("chat_members").await?, 2);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_member_who_leaves_reads_nothing_more_and_their_messages_stay(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    said(group.id, GRACE, "Bye").await?;

    remove_member(group.id, GRACE, GRACE).await?;

    assert_eq!(
        messages(group.id, GRACE, Page::Latest).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(messages(group.id, ADA, Page::Latest).await?.messages.len(), 1);
    assert_eq!(count("chat_members").await?, 3);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_an_owner_removes_someone_else(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;

    let refused = remove_member(group.id, GRACE, ALAN).await.unwrap_err();
    remove_member(group.id, ADA, ALAN).await?;

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        membership_of(group.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn when_the_last_owner_leaves_the_first_member_takes_over(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;

    remove_member(group.id, ADA, ADA).await?;

    assert_eq!(membership_of(group.id, GRACE).await?.role, Role::Owner);
    assert_eq!(membership_of(group.id, ALAN).await?.role, Role::Member);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_member_who_left_joins_again_with_nothing_unread(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    remove_member(group.id, GRACE, GRACE).await?;
    let missed = said(group.id, ADA, "While you were away").await?;

    add_members(group.id, ADA, [GRACE]).await?;

    let grace = membership_of(group.id, GRACE).await?;
    assert_eq!(
        (grace.role, grace.last_read_message_id),
        (Role::Member, Some(missed.id))
    );
    assert_eq!((grace.unread_count, grace.unread_mentions), (0, 0));
    assert_eq!(count("chat_members").await?, 2);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn who_joins_again_is_listed_after_who_stayed(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    remove_member(group.id, GRACE, GRACE).await?;

    add_members(group.id, ADA, [GRACE]).await?;

    assert_eq!(conversation(group.id, ADA).await?.members, [ADA, ALAN, GRACE]);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_group_goes_whole_when_its_last_member_leaves(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ConversationAbandoned>();
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Bye").await?;
    said(group.id, ADA, "Bye, Grace").await?;
    let channel = open_channel(ADA, NewChannel::titled(Title::parse("Lunch")?)).await?;

    remove_member(group.id, GRACE, GRACE).await?;
    assert_eq!(messages(group.id, ADA, Page::Latest).await?.messages.len(), 2);
    events.assert_not_dispatched::<ConversationAbandoned>();
    remove_member(group.id, ADA, ADA).await?;
    remove_member(channel.id, ADA, ADA).await?;

    assert_eq!(
        count("chat_conversations").await?,
        0,
        "nobody could bring anyone back into them"
    );
    assert_eq!(count("chat_messages").await?, 0);
    events.assert_dispatched_where::<ConversationAbandoned>(|abandoned| {
        (
            abandoned.conversation_id,
            abandoned.kind,
            abandoned.messages,
            abandoned.files,
        ) == (group.id, ConversationKind::Group, 2, 0)
    });
    events.assert_dispatched_where::<ConversationAbandoned>(|abandoned| {
        (abandoned.conversation_id, abandoned.kind) == (channel.id, ConversationKind::Channel)
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_channel_of_a_context_stays_when_its_last_member_leaves(_app: Application) -> laravel::Result<()> {
    let channel = open_channel(ADA, NewChannel::of(Context::new("project", 1)?)).await?;
    said(channel.id, ADA, "Kick-off").await?;

    remove_member(channel.id, ADA, ADA).await?;

    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(join_channel(channel.id, GRACE).await?.id, channel.id);
    assert_eq!(messages(channel.id, GRACE, Page::Latest).await?.messages.len(), 1);
    Ok(())
}
