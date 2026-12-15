//! The channel of a context follows the context: who joins a project's team joins its channel, and who leaves the
//! team leaves it, when the application syncs it.

use std::collections::HashMap;

use laravel::broadcast;
use laravel::db::{self, Driver, col, values};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatContext, ChatServiceProvider, Context, ContextLink, ConversationId, Member, MembersChanged, NewChannel,
    SyncChannel, channel_of, conversation, join_channel, open_channel, remove_member, sync_channel,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, recording};

/// Who is on a project's team takes part in its channel. Grace may also open any project's channel, as one who
/// manages every project does.
struct Teams;

impl ChatContext for Teams {
    fn describe(
        &self,
        _contexts: &[Context],
    ) -> impl Future<Output = laravel::Result<HashMap<Context, ContextLink>>> + Send {
        std::future::ready(Ok(HashMap::new()))
    }

    async fn members(&self, context: &Context) -> laravel::Result<Vec<Member>> {
        let people: Vec<i64> = db::table("team_members")
            .filter(col("project_id").eq(context.id()))
            .order_by("person_id")
            .pluck("person_id")
            .await?;
        Ok(people.into_iter().map(Member::Person).collect())
    }

    async fn may_open(&self, member: Member, context: &Context) -> laravel::Result<bool> {
        Ok(member == GRACE || self.members(context).await?.contains(&member))
    }
}

fn with_teams() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(crate::web::migrations())
        .with_providers(|providers| {
            providers.add(ChatServiceProvider::new().contexts(Teams));
        })
        .refresh_database()
}

fn create_app() -> Application {
    with_teams().create()
}

fn project() -> Context {
    Context::new("project", 7).unwrap()
}

async fn on_team(member: Member) -> laravel::Result<()> {
    let Member::Person(id) = member else {
        unreachable!("only people are on a team")
    };
    db::table("team_members")
        .insert(values! { project_id: 7, person_id: id })
        .await?;
    Ok(())
}

async fn off_team(member: Member) -> laravel::Result<()> {
    let Member::Person(id) = member else {
        unreachable!("only people are on a team")
    };
    db::table("team_members")
        .filter(col("person_id").eq(id))
        .delete()
        .await?;
    Ok(())
}

async fn members(channel: ConversationId) -> laravel::Result<Vec<Member>> {
    let mut members = conversation(channel, ADA).await?.members;
    members.sort_unstable();
    Ok(members)
}

#[laravel::test(app = create_app)]
async fn who_joins_the_team_joins_its_channel_and_who_leaves_it_leaves(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ROBOT])).await?;
    let broadcasts = broadcast::fake();

    on_team(ALAN).await?;
    let synced = sync_channel(&project()).await?;

    let synced = synced.expect("the channel");
    assert_eq!(
        (synced.conversation_id, synced.added, synced.removed),
        (channel.id, vec![ALAN], Vec::new())
    );
    assert_eq!(members(channel.id).await?, [ADA, ALAN, ROBOT]);
    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.payload["added"] == serde_json::json!([{ "kind": "person", "id": 3 }])
            && event.payload["by"].is_null()
            && event.payload["opened"] == false
            && event.payload["by_moderator"] == false
    });

    off_team(ALAN).await?;
    sync_channel(&project()).await?;

    // The agent stays: the application adds and removes agents itself.
    assert_eq!(members(channel.id).await?, [ADA, ROBOT]);
    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.payload["removed"] == serde_json::json!([{ "kind": "person", "id": 3 }])
            && event.channels.contains(&"private-chat.members.person.3".to_owned())
    });
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_may_still_open_the_channel_stays_in_it(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    join_channel(channel.id, GRACE).await?;
    let broadcasts = broadcast::fake();

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.removed), Some(Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA, GRACE]);
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_left_the_channel_isnt_brought_back(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;
    remove_member(channel.id, ALAN, ALAN).await?;

    sync_channel(&project()).await?;

    assert_eq!(members(channel.id).await?, [ADA]);
    // ...but joins again when they want to, while the team lets them.
    join_channel(channel.id, ALAN).await?;
    assert_eq!(members(channel.id).await?, [ADA, ALAN]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_context_without_a_channel_is_left_alone(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;

    assert_eq!(sync_channel(&project()).await?, None);
    assert_eq!(channel_of(&project()).await?, None);
    assert_eq!(common::count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn without_contexts_a_channel_keeps_its_members(_app: Application) -> laravel::Result<()> {
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([GRACE])).await?;

    assert_eq!(sync_channel(&project()).await?, None);
    assert_eq!(members(channel.id).await?, [ADA, GRACE]);
    Ok(())
}

// Whether a context has a channel tells nothing more: who may not open it neither joins it nor reads it.
#[laravel::test(app = create_app)]
async fn the_channel_of_a_context_is_found_and_still_closed_to_others(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;

    assert_eq!(channel_of(&project()).await?, Some(channel.id));
    assert_eq!(channel_of(&Context::new("project", 8)?).await?, None);
    assert_eq!(
        conversation(channel.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn the_job_syncs_the_channel(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    on_team(ALAN).await?;

    SyncChannel::of(project()).dispatch().await?;

    assert_eq!(members(channel.id).await?, [ADA, ALAN]);
    Ok(())
}

#[test]
fn the_job_keeps_its_context_as_it_was_written() {
    let job = serde_json::to_value(SyncChannel::of(project())).unwrap();
    let mut tampered = job.clone();
    tampered["context"]["kind"] = serde_json::json!("Project!");

    serde_json::from_value::<SyncChannel>(job).unwrap();
    serde_json::from_value::<SyncChannel>(tampered).unwrap_err();
}

// Syncing takes the lock all openings share before it reads or writes anything, so that it never meets an opening of
// the same channel halfway.
#[laravel::test(app = create_app)]
async fn syncing_locks_the_openings_first(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    open_channel(ADA, NewChannel::of(project())).await?;
    on_team(ALAN).await?;

    let statements = recording();
    sync_channel(&project()).await?;

    let statements = statements.lock().unwrap();
    let begin = statements
        .iter()
        .position(|(_, sql)| {
            sql.starts_with("begin") || sql.starts_with("start transaction") || sql.starts_with("savepoint")
        })
        .unwrap_or_else(|| panic!("no transaction: {statements:#?}"));
    let mut next = begin + 1;
    if statements[next].0 == Driver::Sqlite {
        assert!(statements[next].1.starts_with("update"), "{statements:#?}");
        next += 1;
    }
    let (_, first) = &statements[next];
    assert!(
        first.starts_with("select") && first.contains("chat_locks"),
        "{statements:#?}"
    );
    assert!(
        first.contains("for update") || statements[next].0 == Driver::Sqlite,
        "{first}"
    );
    Ok(())
}
