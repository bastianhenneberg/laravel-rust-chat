//! The channel of a context follows the context: who joins a project's team joins its channel, and who leaves the
//! team leaves it, when the application syncs it.

use std::collections::HashMap;

use laravel::broadcast;
use laravel::db::{self, Driver, col, values};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{
    CHANNEL_STAYS_ARCHIVED, ChatAccount, ChatContext, ChatServiceProvider, Context, ContextLink, ConversationId,
    Member, MembersChanged, NewChannel, OpenedChannels, Refused, SyncChannel, archive_context, channel_of, channels_of,
    conversation, join_channel, membership_of, open_channel, opened_channels, opened_channels_after, remove_member,
    remove_member_as_moderator, sync_channel, unarchive, unarchive_as_moderator, unarchive_context,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, recording, said};
use crate::web::{self, User, send};

/// Robert, who joins the team when Alan leaves it.
const ROBERT: Member = Member::Person(9);
/// Linus and Kate work in the office, which may open every project's channel without being on its team, as one who
/// sees every customer may open a customer's.
const LINUS: Member = Member::Person(11);
const KATE: Member = Member::Person(12);
/// The office is the team of a project no channel belongs to.
const OFFICE: i64 = 0;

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
        Ok(member == GRACE || in_office(member).await? || self.members(context).await?.contains(&member))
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

/// The teams, with the chat's routes and who signs in to them.
fn create_app_with_routes() -> Application {
    web::configure_chat(ChatServiceProvider::new().contexts(Teams))
        .refresh_database()
        .create()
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

async fn in_office(member: Member) -> laravel::Result<bool> {
    db::table("team_members")
        .filter(col("project_id").eq(OFFICE))
        .filter(col("person_id").eq(member.id()))
        .exists()
        .await
}

async fn to_office(member: Member) -> laravel::Result<()> {
    db::table("team_members")
        .insert(values! { project_id: OFFICE, person_id: member.id() })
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
async fn a_forgotten_member_never_comes_back_while_the_team_still_names_them(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    sync_channel(&project()).await?;
    laravel_rust_chat::forget_member(ALAN).await?;
    let broadcasts = broadcast::fake();

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.added), Some(Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA]);
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_archived_channel_stays_as_it_is(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(GRACE).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    join_channel(channel.id, GRACE).await?;
    archive_context(&project()).await?;
    on_team(ALAN).await?;
    off_team(GRACE).await?;
    let broadcasts = broadcast::fake();

    let synced = sync_channel(&project()).await?;

    let synced = synced.expect("the channel");
    assert_eq!((synced.added, synced.removed), (Vec::new(), Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA, GRACE]);
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

/// Whether the channel of `id` is archived for everyone, as the database holds it.
async fn is_archived(id: ConversationId) -> laravel::Result<bool> {
    let archived_at: Option<Timestamp> = db::table("chat_conversations")
        .filter(col("id").eq(id))
        .value("archived_at")
        .await?
        .flatten();
    Ok(archived_at.is_some())
}

// A channel archived as its record was deleted, or with the rights to it, comes back for its owner or a moderator only
// while they may open its record: otherwise it would be written in again for a record nobody may open, and the
// retention of the archive would never run out. The application brings it back whenever it says so.
#[laravel::test(app = create_app)]
async fn an_owner_or_moderator_brings_a_channel_back_only_while_they_may_open_its_context(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    join_channel(channel.id, ALAN).await?;
    archive_context(&project()).await?;
    off_team(ADA).await?;
    off_team(ALAN).await?;

    for refused in [
        unarchive(channel.id, ADA).await.unwrap_err(),
        unarchive_as_moderator(channel.id, ALAN).await.unwrap_err(),
    ] {
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            refused.downcast_ref::<Refused>().map(|refused| refused.message),
            Some(CHANNEL_STAYS_ARCHIVED)
        );
    }
    assert!(is_archived(channel.id).await?);

    on_team(ALAN).await?;
    assert!(!unarchive_as_moderator(channel.id, ALAN).await?.is_archived());
    archive_context(&project()).await?;
    assert!(!unarchive_context(&project()).await?.expect("the channel").is_archived());
    assert!(!is_archived(channel.id).await?);
    Ok(())
}

// Archiving the channel of a context takes the lock all openings share before it reads anything: an opening that runs
// meanwhile ends first, and the channel it opened for a record that is gone is archived with it.
#[laravel::test(app = create_app)]
async fn archiving_a_context_locks_the_openings_first(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    on_team(ADA).await?;
    open_channel(ADA, NewChannel::of(project())).await?;

    let statements = recording();
    archive_context(&project()).await?;

    let statements = statements.lock().unwrap();
    // SQLite takes its write lock first, with an update that changes nothing; the first read is the openings' lock.
    let first = statements
        .iter()
        .position(|(_, sql)| {
            sql.starts_with("select") && (sql.contains("chat_conversations") || sql.contains("chat_locks"))
        })
        .unwrap_or_else(|| panic!("nothing read: {statements:#?}"));
    let (driver, sql) = &statements[first];
    assert!(
        sql.starts_with("select") && sql.contains("chat_locks"),
        "{statements:#?}"
    );
    assert!(sql.contains("for update") || *driver == Driver::Sqlite, "{sql}");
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

// Whether a context has a channel tells nothing more: who may not open it doesn't read it. That they don't join it
// either, `requests.rs` shows.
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

#[laravel::test(app = create_app)]
async fn who_was_taken_out_with_the_team_comes_back_with_it(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;
    off_team(ALAN).await?;
    sync_channel(&project()).await?;
    assert_eq!(members(channel.id).await?, [ADA]);
    let away = said(channel.id, ADA, "While Alan was away").await?;

    on_team(ALAN).await?;
    let synced = sync_channel(&project()).await?.expect("the channel");

    assert_eq!((synced.added, synced.removed), (vec![ALAN], Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA, ALAN]);
    // ...having read what came before, as anyone who joins.
    assert_eq!(
        membership_of(channel.id, ALAN).await?.last_read_message_id,
        Some(away.id)
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn whom_an_owner_or_a_moderator_took_out_stays_out(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    on_team(ROBERT).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN, ROBERT])).await?;
    remove_member(channel.id, ADA, ALAN).await?;
    remove_member_as_moderator(channel.id, ADA, ROBERT).await?;
    // Out of the team and back: the moderation still goes before the team.
    off_team(ROBERT).await?;
    sync_channel(&project()).await?;
    on_team(ROBERT).await?;

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.added), Some(Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_was_taken_out_learns_no_names_of_who_joins(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;
    let broadcasts = broadcast::fake();
    off_team(ALAN).await?;
    on_team(ROBERT).await?;

    sync_channel(&project()).await?;

    let heard: Vec<(serde_json::Value, serde_json::Value, Vec<String>)> = broadcasts
        .broadcasted::<MembersChanged>()
        .into_iter()
        .map(|event| {
            let mut channels = event.channels.clone();
            channels.sort();
            (
                event.payload["added"].clone(),
                event.payload["removed"].clone(),
                channels,
            )
        })
        .collect();
    let person = |id: i64| format!("private-chat.members.person.{id}");
    assert_eq!(
        heard,
        [
            (
                serde_json::json!([]),
                serde_json::json!([{ "kind": "person", "id": 3 }]),
                vec![person(1), person(3)]
            ),
            (
                serde_json::json!([{ "kind": "person", "id": 9 }]),
                serde_json::json!([]),
                vec![person(1), person(9)]
            ),
        ]
    );
    assert_eq!(members(channel.id).await?, [ADA, ROBERT]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_was_taken_out_isnt_taken_out_again(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;
    off_team(ALAN).await?;
    sync_channel(&project()).await?;
    let broadcasts = broadcast::fake();

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.removed), Some(Vec::new()));
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_is_twice_on_the_team_joins_once_having_read_what_came_before(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    let before = said(channel.id, ADA, "Before Alan").await?;
    let a_day_ago = crate::presence::in_seconds(-86_400)?;
    db::table("chat_conversations")
        .filter(col("id").eq(channel.id))
        .update(values! { updated_at: a_day_ago })
        .await?;
    on_team(ALAN).await?;
    on_team(ALAN).await?;

    let synced = sync_channel(&project()).await?.expect("the channel");

    assert_eq!(synced.added, [ALAN]);
    assert_eq!(members(channel.id).await?, [ADA, ALAN]);
    assert_eq!(
        membership_of(channel.id, ALAN).await?.last_read_message_id,
        Some(before.id)
    );
    let updated: Option<Timestamp> = db::table("chat_conversations")
        .filter(col("id").eq(channel.id))
        .value("updated_at")
        .await?;
    assert!(updated > Some(a_day_ago), "{updated:?}");
    Ok(())
}

/// Who is on the team, and the robot; may open nothing, so that asking it would take anyone out.
struct TeamAndRobot;

impl ChatContext for TeamAndRobot {
    fn describe(
        &self,
        _contexts: &[Context],
    ) -> impl Future<Output = laravel::Result<HashMap<Context, ContextLink>>> + Send {
        std::future::ready(Ok(HashMap::new()))
    }

    async fn members(&self, context: &Context) -> laravel::Result<Vec<Member>> {
        let mut members = Teams.members(context).await?;
        members.push(ROBOT);
        Ok(members)
    }

    fn may_open(&self, _member: Member, _context: &Context) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }
}

fn create_app_with_team_and_robot() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(crate::web::migrations())
        .with_providers(|providers| {
            providers.add(ChatServiceProvider::new().contexts(TeamAndRobot));
        })
        .refresh_database()
        .create()
}

// Who takes part in the context stays without the application being asked whether they may open it, and an agent it
// names stays out: the application adds agents itself.
#[laravel::test(app = create_app_with_team_and_robot)]
async fn who_is_on_the_team_stays_without_asking_and_no_agent_joins(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.removed), Some(Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA, ALAN]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_context_of_another_kind_with_the_same_id_has_no_channel(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    open_channel(ADA, NewChannel::of(project())).await?;

    assert_eq!(channel_of(&Context::new("task", 7)?).await?, None);
    assert_eq!(sync_channel(&Context::new("task", 7)?).await?, None);
    Ok(())
}

// Joining through the routes asks the application under the channel's lock: a sync after a change of the team either
// waits for the join, or came first, and the application then says no.
#[laravel::test(app = create_app_with_routes)]
async fn joining_asks_the_application_under_the_channels_lock(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    // Person 2, Grace, may open any project's channel without the team being asked.
    User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    on_team(ada.member()).await?;
    on_team(alan.member()).await?;
    let channel = open_channel(ada.member(), NewChannel::of(project())).await?;

    let statements = recording();
    send(
        &app,
        "POST",
        &format!("/chat/conversations/{}/join", channel.id),
        Some(&alan),
        None,
    )
    .await
    .assert_ok();

    let statements = statements.lock().unwrap();
    let locked = statements
        .iter()
        .position(|(driver, sql)| match driver {
            Driver::Sqlite => sql.starts_with("update") && sql.contains("chat_conversations"),
            _ => sql.contains("chat_conversations") && sql.contains("for update"),
        })
        .unwrap_or_else(|| panic!("no lock: {statements:#?}"));
    let asked = statements
        .iter()
        .position(|(_, sql)| sql.contains("team_members"))
        .unwrap_or_else(|| panic!("the application wasn't asked: {statements:#?}"));
    assert!(locked < asked, "{statements:#?}");
    Ok(())
}

// Who comes back by themselves is a member like any other: a later sync leaves them, and what they have unread, alone.
#[laravel::test(app = create_app)]
async fn who_came_back_by_themselves_isnt_brought_back_again(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let channel = open_channel(ADA, NewChannel::of(project()).with_members([ALAN])).await?;
    off_team(ALAN).await?;
    sync_channel(&project()).await?;
    join_channel(channel.id, ALAN).await?;
    on_team(ALAN).await?;
    said(channel.id, ADA, "Welcome back").await?;
    let broadcasts = broadcast::fake();

    let synced = sync_channel(&project()).await?;

    assert_eq!(synced.map(|synced| synced.added), Some(Vec::new()));
    assert_eq!(membership_of(channel.id, ALAN).await?.unread_count, 1);
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

// Opening a context's channel through the routes takes the lock all openings share before it asks the application
// whether the user may and who takes part: a sync after a change of the team waits for it.
#[laravel::test(app = create_app_with_routes)]
async fn opening_asks_the_application_under_the_openings_lock(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    on_team(ada.member()).await?;

    let statements = recording();
    send(
        &app,
        "POST",
        "/chat/channels",
        Some(&ada),
        Some(serde_json::json!({ "context_kind": "project", "context_id": 7 })),
    )
    .await
    .assert_created();

    let statements = statements.lock().unwrap();
    let locked = statements
        .iter()
        .position(|(_, sql)| sql.contains("chat_locks"))
        .unwrap_or_else(|| panic!("no lock: {statements:#?}"));
    let asked = statements
        .iter()
        .position(|(_, sql)| sql.contains("team_members"))
        .unwrap_or_else(|| panic!("the application wasn't asked: {statements:#?}"));
    assert!(locked < asked, "{statements:#?}");
    Ok(())
}

// The channels of a member are those they have a place in or had one, a group not among them, and the channels opened
// are all of them; each list is one query, so an application lets every channel a change may touch follow it.
#[laravel::test(app = create_app)]
async fn the_channels_of_a_member_and_all_channels_opened_are_one_query_each(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    on_team(ALAN).await?;
    let other = Context::new("project", 8).unwrap();
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    open_channel(GRACE, NewChannel::of(other.clone())).await?;
    common::group_of(&[ALAN, ROBERT]).await?;
    sync_channel(&project()).await?;
    off_team(ALAN).await?;
    sync_channel(&project()).await?;
    assert_eq!(members(channel.id).await?, [ADA]);

    let statements = recording();
    let alans = channels_of(ALAN).await?;
    let all = opened_channels().await?;
    let queries = common::queries(&statements);

    assert_eq!(alans, [project()], "Alan was taken out of it and may come back");
    assert_eq!(channels_of(ADA).await?, [project()]);
    assert_eq!(channels_of(GRACE).await?, std::slice::from_ref(&other));
    assert_eq!(
        channels_of(ROBERT).await?,
        Vec::<Context>::new(),
        "a group is no channel"
    );
    assert_eq!(all, [project(), other]);
    assert_eq!(queries.len(), 2, "{queries:#?}");
    Ok(())
}

// Many channels are read page by page, each in one query of the channels' keys and contexts, of one kind if asked.
#[laravel::test(app = create_app)]
async fn the_channels_opened_are_read_page_by_page(_app: Application) -> laravel::Result<()> {
    let projects: Vec<Context> = (1..=3).map(|id| Context::new("project", id).unwrap()).collect();
    let customer = Context::new("customer", 1)?;
    for context in [&projects[0], &customer, &projects[1], &projects[2]] {
        open_channel(GRACE, NewChannel::of(context.clone())).await?;
    }
    common::group_of(&[ALAN]).await?;

    let statements = recording();
    let first = opened_channels_after(None, None, 2).await?;
    let second = opened_channels_after(first.next, None, 2).await?;
    let queries = common::queries(&statements);
    let last = opened_channels_after(second.next, None, 2).await?;

    assert_eq!(page(&first), (vec![projects[0].clone(), customer.clone()], true));
    assert_eq!(page(&second), (vec![projects[1].clone(), projects[2].clone()], true));
    assert_eq!(page(&last), (Vec::new(), false));
    assert_eq!(queries.len(), 2, "{queries:#?}");
    assert!(queries.iter().all(|sql| !sql.contains('*')), "{queries:#?}");

    let first = opened_channels_after(None, Some("project"), 2).await?;
    let rest = opened_channels_after(first.next, Some("project"), 2).await?;
    assert_eq!(page(&first), (projects[..2].to_vec(), true));
    assert_eq!(page(&rest), (projects[2..].to_vec(), false));
    Ok(())
}

/// A page's contexts, and whether another page follows.
fn page(channels: &OpenedChannels) -> (Vec<Context>, bool) {
    (channels.contexts.clone(), channels.next.is_some())
}

// Who joined of their own accord and lost the right to is taken out, and comes back with it, having read what came
// while they were away; asked once for everyone, not one by one.
#[laravel::test(app = create_app)]
async fn who_joined_of_their_own_accord_comes_back_with_their_rights(_app: Application) -> laravel::Result<()> {
    on_team(ADA).await?;
    to_office(LINUS).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    join_channel(channel.id, LINUS).await?;
    off_team(LINUS).await?;

    let synced = sync_channel(&project()).await?.expect("the channel");
    assert_eq!((synced.added, synced.removed), (Vec::new(), vec![LINUS]));
    let away = said(channel.id, ADA, "While Linus was away").await?;
    // Still without the right, he stays out.
    let synced = sync_channel(&project()).await?.expect("the channel");
    assert_eq!((synced.added, synced.removed), (Vec::new(), Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA]);

    to_office(LINUS).await?;
    let synced = sync_channel(&project()).await?.expect("the channel");

    assert_eq!((synced.added, synced.removed), (vec![LINUS], Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA, LINUS]);
    assert_eq!(
        membership_of(channel.id, LINUS).await?.last_read_message_id,
        Some(away.id)
    );
    Ok(())
}

// Who may open the channel but left it themselves, was taken out by a moderator, or was forgotten, stays out.
#[laravel::test(app = create_app)]
async fn who_left_was_moderated_out_or_forgotten_stays_out_though_they_may_open_it(
    _app: Application,
) -> laravel::Result<()> {
    on_team(ADA).await?;
    to_office(LINUS).await?;
    to_office(KATE).await?;
    let channel = open_channel(ADA, NewChannel::of(project())).await?;
    for member in [LINUS, KATE, GRACE] {
        join_channel(channel.id, member).await?;
    }
    remove_member(channel.id, LINUS, LINUS).await?;
    remove_member_as_moderator(channel.id, ADA, KATE).await?;
    laravel_rust_chat::forget_member(GRACE).await?;

    let synced = sync_channel(&project()).await?.expect("the channel");

    assert_eq!((synced.added, synced.removed), (Vec::new(), Vec::new()));
    assert_eq!(members(channel.id).await?, [ADA]);
    Ok(())
}
