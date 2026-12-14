//! Opening direct conversations, groups and channels.

use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Context, ConversationKind, DIRECT_WITH_ONESELF, MAX_MEMBERS_AT_ONCE, Member, NewChannel, NewGroup, Role,
    TOO_MANY_MEMBERS, Title, create_group, membership_of, open_channel, open_direct,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, assert_invalid, count};

#[laravel::test(app = common::create_app)]
async fn a_pair_has_one_direct_conversation_whoever_opens_it(_app: Application) -> laravel::Result<()> {
    let opened = open_direct(ADA, GRACE).await?;
    let again = open_direct(GRACE, ADA).await?;

    assert_eq!(again.id, opened.id);
    assert_eq!(opened.kind, ConversationKind::Direct);
    assert_eq!(
        (opened.title, opened.context, opened.last_message_id),
        (None, None, None)
    );
    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(count("chat_members").await?, 2);
    for member in [ADA, GRACE] {
        assert_eq!(membership_of(opened.id, member).await?.role, Role::Member);
    }
    let key: String = db::table("chat_conversations").value("direct_key").await?.unwrap();
    assert_eq!(key, "p:1/p:2");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_person_and_an_agent_have_a_direct_conversation_of_their_own(_app: Application) -> laravel::Result<()> {
    let with_person = open_direct(ADA, Member::Person(9)).await?;
    let with_agent = open_direct(Member::Agent(9), ADA).await?;

    assert_ne!(with_person.id, with_agent.id);
    assert_eq!(
        membership_of(with_agent.id, Member::Agent(9)).await?.member,
        Member::Agent(9)
    );
    assert_eq!(
        membership_of(with_agent.id, Member::Person(9))
            .await
            .unwrap_err()
            .status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nobody_opens_a_direct_conversation_with_themselves(_app: Application) -> laravel::Result<()> {
    let refused = open_direct(ROBOT, ROBOT).await.unwrap_err();

    assert_invalid(&refused, "member", DIRECT_WITH_ONESELF);
    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_group_is_owned_by_who_opens_it(_app: Application) -> laravel::Result<()> {
    let launch = Title::parse("Launch")?;
    let group = create_group(
        ADA,
        NewGroup::new()
            .titled(launch.clone())
            .with_members([GRACE, ROBOT, GRACE, ADA]),
    )
    .await?;

    assert_eq!((group.kind, group.title), (ConversationKind::Group, Some(launch)));
    assert_eq!(membership_of(group.id, ADA).await?.role, Role::Owner);
    assert_eq!(membership_of(group.id, GRACE).await?.role, Role::Member);
    assert_eq!(membership_of(group.id, ROBOT).await?.role, Role::Member);
    assert_eq!(count("chat_members").await?, 3);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_group_takes_a_limited_number_of_members_at_once(_app: Application) -> laravel::Result<()> {
    let too_many = (1..=i64::try_from(MAX_MEMBERS_AT_ONCE).unwrap() + 1).map(|id| Member::Person(id + 10));

    let refused = create_group(ADA, NewGroup::new().with_members(too_many))
        .await
        .unwrap_err();

    assert_invalid(&refused, "members", TOO_MANY_MEMBERS);
    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_context_has_one_channel(_app: Application) -> laravel::Result<()> {
    let project = Context::new("project", 12)?;

    let opened = open_channel(ADA, NewChannel::of(project.clone()).with_members([GRACE])).await?;
    let again = open_channel(GRACE, NewChannel::of(project.clone()).with_members([ALAN])).await?;
    let other = open_channel(ADA, NewChannel::of(Context::new("customer", 12)?)).await?;

    assert_eq!(again.id, opened.id);
    assert_ne!(other.id, opened.id);
    assert_eq!(
        (opened.kind, opened.context),
        (ConversationKind::Channel, Some(project))
    );
    assert_eq!(membership_of(opened.id, ADA).await?.role, Role::Owner);
    assert_eq!(membership_of(opened.id, GRACE).await?.role, Role::Member);
    assert_eq!(
        membership_of(opened.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn who_isnt_a_member_learns_nothing_of_a_contexts_channel(_app: Application) -> laravel::Result<()> {
    let project = Context::new("project", 12)?;
    open_channel(
        ADA,
        NewChannel::of(project.clone())
            .with_title(Title::parse("Merger plans")?)
            .with_members([GRACE]),
    )
    .await?;

    let refused = open_channel(ALAN, NewChannel::of(project)).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(count("chat_members").await?, 2);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_channel_of_its_own_is_a_new_one_each_time(_app: Application) -> laravel::Result<()> {
    let general = Title::parse("General")?;

    let first = open_channel(ADA, NewChannel::titled(general.clone())).await?;
    let second = open_channel(ADA, NewChannel::titled(general.clone())).await?;
    let titled = open_channel(ADA, NewChannel::of(Context::new("project", 1)?).with_title(general))
        .await
        .map(|channel| channel.title);

    assert_ne!(first.id, second.id);
    assert_eq!(titled?.map(|title| title.to_string()), Some("General".to_owned()));
    let untitled = db::table("chat_conversations")
        .filter(col("title").is_null())
        .count()
        .await?;
    assert_eq!(untitled, 0);
    Ok(())
}
