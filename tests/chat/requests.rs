//! What each route does for someone who may: its answer and what it leaves in the database.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatAccount, Context, ConversationId, MEMBER_UNREACHABLE, MENTION_EVERYONE_NOT_ALLOWED, MembersChanged,
    MessageDeleted, NewChannel, ONLY_THE_AUTHOR, Role, Typing, membership_of, open_channel,
};
use serde_json::json;

use crate::common::{count, queries, recording, said, searches_uncommitted, unread};
use crate::routes::group_with;
use crate::web::{self, ASSISTANT, OPEN_PROJECT, User, send};
use laravel_rust_chat::ChatServiceProvider;

/// How many active members the conversation has.
async fn members_of(conversation: i64) -> laravel::Result<u64> {
    db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(col("left_at").is_null())
        .count()
        .await
}

#[laravel::test(app = web::create_app)]
async fn conversations_are_opened_created_and_listed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;

    let direct = send(
        &app,
        "POST",
        "/chat/directs",
        Some(&ada),
        Some(json!({ "member": grace.member() .to_string() })),
    )
    .await;
    let group = send(
        &app,
        "POST",
        "/chat/groups",
        Some(&ada),
        Some(json!({ "title": "Launch", "members": [grace.member().to_string()] })),
    )
    .await;
    let channel = send(
        &app,
        "POST",
        "/chat/channels",
        Some(&ada),
        Some(json!({ "title": "Team" })),
    )
    .await;

    direct.assert_ok().assert_json_path("kind", json!("direct"));
    group.assert_created().assert_json_path("title", json!("Launch"));
    channel.assert_created().assert_json_path("kind", json!("channel"));
    assert_eq!(members_of(direct.json()["id"].as_i64().unwrap()).await?, 2);
    assert_eq!(members_of(group.json()["id"].as_i64().unwrap()).await?, 2);
    assert_eq!(members_of(channel.json()["id"].as_i64().unwrap()).await?, 1);
    let listed = send(&app, "GET", "/chat/conversations", Some(&ada), None).await;
    listed.assert_ok();
    assert_eq!(listed.json().as_array().map(Vec::len), Some(3));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_channel_of_a_context_is_opened_or_joined_as_the_application_says(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let project = json!({ "context_kind": "project", "context_id": OPEN_PROJECT });

    let opened = send(&app, "POST", "/chat/channels", Some(&ada), Some(project.clone())).await;
    let joined = send(&app, "POST", "/chat/channels", Some(&grace), Some(project)).await;
    let closed = send(
        &app,
        "POST",
        "/chat/channels",
        Some(&ada),
        Some(json!({ "context_kind": "project", "context_id": 2 })),
    )
    .await;

    opened.assert_created();
    joined.assert_created();
    // The page knows a refusal without a reason by the framework's word for it (`errorText` in `i18n.ts`).
    closed.assert_forbidden().assert_json_path("message", "Forbidden");
    let id = opened.json()["id"].as_i64().unwrap();
    assert_eq!(joined.json()["id"].as_i64(), Some(id));
    assert_eq!(members_of(id).await?, 2);
    let shown = send(&app, "GET", &format!("/chat/conversations/{id}"), Some(&grace), None).await;
    shown
        .assert_ok()
        .assert_json_path("context_link.title", json!(format!("Project {OPEN_PROJECT}")))
        .assert_json_path("profiles.1.name", json!(format!("Person {}", grace.id)))
        .assert_json_path("profiles.1.avatar_url", json!(format!("/avatars/{}.png", grace.id)));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn nobody_joins_an_archived_channel_by_opening_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let channel = open_channel(ada.member(), NewChannel::of(Context::new("project", OPEN_PROJECT)?)).await?;
    laravel_rust_chat::archive(channel.id, ada.member()).await?;

    let joined = send(
        &app,
        "POST",
        "/chat/channels",
        Some(&grace),
        Some(json!({ "context_kind": "project", "context_id": OPEN_PROJECT })),
    )
    .await;

    joined.assert_forbidden();
    assert_eq!(members_of(channel.id.get()).await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_member_of_a_context_joins_its_channel_and_nobody_joins_anything_else(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let open = open_channel(ada.member(), NewChannel::of(Context::new("project", OPEN_PROJECT)?)).await?;
    let closed = open_channel(ada.member(), NewChannel::of(Context::new("project", 2)?)).await?;
    let (group, _) = group_with(&ada, &[]).await?;

    let joined = send(
        &app,
        "POST",
        &format!("/chat/conversations/{}/join", open.id),
        Some(&grace),
        None,
    )
    .await;
    let again = send(
        &app,
        "POST",
        &format!("/chat/conversations/{}/join", open.id),
        Some(&grace),
        None,
    )
    .await;

    joined.assert_ok();
    again.assert_ok();
    assert_eq!(members_of(open.id.get()).await?, 2);
    for refused in [closed.id, group] {
        send(
            &app,
            "POST",
            &format!("/chat/conversations/{refused}/join"),
            Some(&grace),
            None,
        )
        .await
        .assert_not_found();
        assert_eq!(members_of(refused.get()).await?, 1);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_member_keeps_their_settings_draft_and_reading(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, m) = group_with(&ada, &[&grace]).await?;
    let path = |rest: &str| format!("/chat/conversations/{c}/{rest}");

    send(
        &app,
        "PUT",
        &path("preferences"),
        Some(&grace),
        Some(json!({ "notify": "mentions", "is_pinned": true })),
    )
    .await
    .assert_ok()
    .assert_json_path("notify", json!("mentions"))
    .assert_json_path("is_pinned", json!(true));
    send(
        &app,
        "PUT",
        &path("draft"),
        Some(&grace),
        Some(json!({ "draft": "Almost" })),
    )
    .await
    .assert_ok();
    send(&app, "PUT", &path("read"), Some(&grace), Some(json!({ "up_to": m })))
        .await
        .assert_ok()
        .assert_json_path("unread_count", json!(0));

    let row = db::table("chat_members")
        .filter(col("conversation_id").eq(c))
        .filter(col("member_id").eq(grace.id))
        .select(["notify", "is_pinned", "draft", "last_read_message_id"])
        .first::<(String, bool, Option<String>, Option<i64>)>()
        .await?;
    assert_eq!(
        row,
        Some(("mentions".into(), true, Some("Almost".into()), Some(m.get())))
    );
    send(&app, "PUT", &path("draft"), Some(&grace), Some(json!({ "draft": "" })))
        .await
        .assert_ok();
    let without_draft = db::table("chat_members")
        .filter(col("member_id").eq(grace.id))
        .filter(col("draft").is_null())
        .count()
        .await?;
    assert_eq!(without_draft, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn owners_and_moderators_change_the_members(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let moderator = User::admin("Mod").await?;
    let (c, _) = group_with(&ada, &[&grace, &moderator]).await?;
    let members = format!("/chat/conversations/{c}/members");

    send(
        &app,
        "POST",
        &members,
        Some(&ada),
        Some(json!({ "members": [alan.member().to_string()] })),
    )
    .await
    .assert_no_content();
    send(
        &app,
        "DELETE",
        &format!("{members}/{}", alan.member()),
        Some(&grace),
        None,
    )
    .await
    .assert_forbidden();
    send(
        &app,
        "DELETE",
        &format!("{members}/{}", alan.member()),
        Some(&moderator),
        None,
    )
    .await
    .assert_no_content();
    send(
        &app,
        "DELETE",
        &format!("{members}/{}", grace.member()),
        Some(&grace),
        None,
    )
    .await
    .assert_no_content();

    assert_eq!(members_of(c.get()).await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn typing_is_told_to_the_others_in_the_name_the_session_gives(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;

    send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/typing"),
        Some(&grace),
        Some(json!({ "member": "p:999" })),
    )
    .await
    .assert_no_content();

    let others = [format!("private-chat.members.person.{}", ada.id)];
    broadcasts.assert_broadcasted_where::<Typing>(|event| {
        event.channels == others && event.payload["member"] == json!(grace.member())
    });
    for _ in 1..30 {
        send(
            &app,
            "POST",
            &format!("/chat/conversations/{c}/typing"),
            Some(&grace),
            None,
        )
        .await;
    }
    send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/typing"),
        Some(&grace),
        None,
    )
    .await
    .assert_status(429);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn messages_are_sent_read_changed_and_deleted(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let moderator = User::admin("Mod").await?;
    let (c, first) = group_with(&ada, &[&grace, &moderator]).await?;
    let hello = format!("Hi <@{}>", ada.member());
    let messages = format!("/chat/conversations/{c}/messages");

    let sent = send(
        &app,
        "POST",
        &messages,
        Some(&grace),
        Some(json!({ "body": hello, "client_ref": "k-1" })),
    )
    .await;
    let again = send(
        &app,
        "POST",
        &messages,
        Some(&grace),
        Some(json!({ "body": hello, "client_ref": "k-1" })),
    )
    .await;
    let everyone = send(
        &app,
        "POST",
        &messages,
        Some(&grace),
        Some(json!({ "body": "Hi <@all>" })),
    )
    .await;
    let reply = send(
        &app,
        "POST",
        &messages,
        Some(&grace),
        Some(json!({ "body": "Me too", "thread_root": first })),
    )
    .await;

    sent.assert_created().assert_json_path("body", json!(hello));
    let id = sent.json()["id"].as_i64().unwrap();
    again.assert_ok().assert_json_path("id", json!(id));
    everyone
        .assert_forbidden()
        .assert_json_path("message", json!(MENTION_EVERYONE_NOT_ALLOWED));
    reply.assert_created();
    assert_eq!(count("chat_messages").await?, 3);
    let page = send(&app, "GET", &messages, Some(&ada), None).await;
    page.assert_ok();
    assert_eq!(page.json()["messages"].as_array().map(Vec::len), Some(2));
    let thread = send(&app, "GET", &format!("/chat/messages/{first}/thread"), Some(&ada), None).await;
    thread.assert_ok();
    assert_eq!(thread.json()["replies"]["messages"].as_array().map(Vec::len), Some(1));

    send(
        &app,
        "PUT",
        &format!("/chat/messages/{id}"),
        Some(&ada),
        Some(json!({ "body": "Mine now" })),
    )
    .await
    .assert_forbidden()
    .assert_json_path("message", json!(ONLY_THE_AUTHOR));
    send(
        &app,
        "PUT",
        &format!("/chat/messages/{id}"),
        Some(&grace),
        Some(json!({ "body": "Hi there" })),
    )
    .await
    .assert_ok()
    .assert_json_path("body", json!("Hi there"));
    send(&app, "DELETE", &format!("/chat/messages/{first}"), Some(&grace), None)
        .await
        .assert_forbidden();
    send(
        &app,
        "DELETE",
        &format!("/chat/messages/{first}"),
        Some(&moderator),
        None,
    )
    .await
    .assert_no_content();
    let deleted = db::table("chat_messages")
        .filter(col("id").eq(first))
        .filter(col("body").is_null())
        .filter(col("deleted_at").is_not_null())
        .count()
        .await?;
    assert_eq!(deleted, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn reactions_pins_and_bookmarks_come_and_go(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, m) = group_with(&ada, &[&grace]).await?;
    let thumbs = "%F0%9F%91%8D";

    for (method, path) in [
        ("PUT", format!("/chat/messages/{m}/reactions/{thumbs}")),
        ("PUT", format!("/chat/messages/{m}/pin")),
        ("PUT", format!("/chat/messages/{m}/bookmark")),
    ] {
        send(&app, method, &path, Some(&grace), None).await.assert_no_content();
    }
    assert_eq!(
        (
            count("chat_reactions").await?,
            count("chat_pins").await?,
            count("chat_bookmarks").await?
        ),
        (1, 1, 1)
    );
    let pins = send(&app, "GET", &format!("/chat/conversations/{c}/pins"), Some(&ada), None).await;
    let bookmarks = send(&app, "GET", "/chat/bookmarks", Some(&grace), None).await;
    pins.assert_ok();
    bookmarks.assert_ok();
    assert_eq!(pins.json().as_array().map(Vec::len), Some(1));
    assert_eq!(bookmarks.json()["messages"][0]["id"], json!(m));

    for (method, path) in [
        ("DELETE", format!("/chat/messages/{m}/reactions/{thumbs}")),
        ("DELETE", format!("/chat/messages/{m}/pin")),
        ("DELETE", format!("/chat/messages/{m}/bookmark")),
    ] {
        send(&app, method, &path, Some(&grace), None).await.assert_no_content();
    }
    assert_eq!(
        (
            count("chat_reactions").await?,
            count("chat_pins").await?,
            count("chat_bookmarks").await?
        ),
        (0, 0, 0)
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_bell_counts_what_the_settings_let_through(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (loud, _) = group_with(&ada, &[&grace]).await?;
    let (quiet, _) = group_with(&ada, &[&grace]).await?;
    send(
        &app,
        "PUT",
        &format!("/chat/conversations/{quiet}/preferences"),
        Some(&grace),
        Some(json!({ "notify": "none" })),
    )
    .await
    .assert_ok();
    said(loud, ada.member(), &format!("Look, <@{}>", grace.member())).await?;
    said(quiet, ada.member(), "Nobody hears this").await?;

    send(&app, "GET", "/chat/unread", Some(&grace), None)
        .await
        .assert_ok()
        .assert_json(json!({ "conversations": 1, "messages": 2, "mentions": 1 }));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn people_are_found_through_the_applications_directory(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;

    let found = send(&app, "GET", "/chat/people?q=person%202", Some(&ada), None).await;

    found
        .assert_ok()
        .assert_json(json!([{ "member": { "kind": "person", "id": 2 }, "name": "Person 2", "avatar_url": null }]));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_member_searches_their_conversations(app: Application) -> laravel::Result<()> {
    if !searches_uncommitted() {
        return Ok(());
    }
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    let (elsewhere, _) = group_with(&ada, &[]).await?;
    said(c, ada.member(), "Die Rechnung kommt morgen").await?;
    said(elsewhere, ada.member(), "Die Rechnung für Ada allein").await?;

    let found = send(&app, "GET", "/chat/search?q=rechnung", Some(&grace), None).await;
    let filtered = send(
        &app,
        "GET",
        &format!(
            "/chat/search?q=rechnung&conversation={}",
            ConversationId::new(c.get() + 100)
        ),
        Some(&grace),
        None,
    )
    .await;

    found.assert_ok();
    assert_eq!(found.json()["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(found.json()["messages"][0]["body"], json!("Die Rechnung kommt morgen"));
    filtered.assert_ok();
    assert_eq!(filtered.json()["messages"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_routes_keep_to_their_query_budget(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    // What the route reads and writes, the membership it checks first included; the session's account is known. SQLite
    // takes its lock for a change with a write first.
    let lock = usize::from(db::default_connection()?.driver() == laravel::db::Driver::Sqlite);
    let budget = [
        ("GET", "/chat/conversations".to_owned(), None, 3),
        ("GET", format!("/chat/conversations/{c}/messages"), None, 4),
        (
            "POST",
            format!("/chat/conversations/{c}/messages"),
            Some(json!({ "body": format!("Hi <@{}>", ada.member()) })),
            8 + lock,
        ),
    ];

    for (method, path, body, most) in budget {
        let statements = recording();
        send(&app, method, &path, Some(&grace), body).await.assert_successful();
        let queries: Vec<String> = queries(&statements)
            .into_iter()
            .filter(|sql| !sql.contains("announcements"))
            .collect();
        assert_eq!(queries.len(), most, "{method} {path}: {queries:#?}");
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn mentioning_everyone_counts_for_each_other_member(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let (c, _) = group_with(&ada, &[&grace, &alan]).await?;
    let mentions = async |user: &User| unread(c, user.member()).await.map(|(_, mentions)| mentions);

    let sent = send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/messages"),
        Some(&ada),
        Some(json!({ "body": "Hi <@all>" })),
    )
    .await;
    sent.assert_created();
    let message = format!("/chat/messages/{}", sent.json()["id"]);
    assert_eq!(
        (mentions(&grace).await?, mentions(&alan).await?, mentions(&ada).await?),
        (1, 1, 0)
    );
    assert_eq!(count("chat_mentions").await?, 2);

    send(&app, "PUT", &message, Some(&ada), Some(json!({ "body": "Hi" })))
        .await
        .assert_ok();
    assert_eq!((mentions(&grace).await?, mentions(&alan).await?), (0, 0));

    send(
        &app,
        "PUT",
        &message,
        Some(&ada),
        Some(json!({ "body": "Hi again, <@all>" })),
    )
    .await
    .assert_ok();
    assert_eq!((mentions(&grace).await?, mentions(&alan).await?), (1, 1));

    let own = said(c, grace.member(), "Mine").await?;
    send(
        &app,
        "PUT",
        &format!("/chat/messages/{}", own.id),
        Some(&grace),
        Some(json!({ "body": "Mine, <@all>" })),
    )
    .await
    .assert_forbidden()
    .assert_json_path("message", json!(MENTION_EVERYONE_NOT_ALLOWED));
    assert_eq!(mentions(&ada).await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_moderator_who_removes_the_owner_hands_the_group_on(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let moderator = User::admin("Mod").await?;
    let (c, _) = group_with(&ada, &[&grace, &moderator]).await?;

    send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{c}/members/{}", ada.member()),
        Some(&moderator),
        None,
    )
    .await
    .assert_no_content();

    assert_eq!(members_of(c.get()).await?, 2);
    assert_eq!(membership_of(c, grace.member()).await?.role, Role::Owner);
    let channels = [grace.id, moderator.id, ada.id].map(|id| format!("private-chat.members.person.{id}"));
    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.channels == channels
            && event.payload["removed"] == json!([{ "kind": "person", "id": ada.id }])
            && event.payload["by"] == json!({ "kind": "person", "id": moderator.id })
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_who_the_directory_lets_the_person_reach_is_brought_in(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let barred = User::may_do("Barred", &[]).await?;
    let (c, _) = group_with(&ada, &[]).await?;
    let unreachable = ["a:7".to_owned(), "p:424242".to_owned(), barred.member().to_string()];

    for member in &unreachable {
        let attempts = [
            ("/chat/directs".to_owned(), json!({ "member": member }), "member"),
            (
                "/chat/groups".to_owned(),
                json!({ "members": [grace.member().to_string(), member] }),
                "members",
            ),
            (
                "/chat/channels".to_owned(),
                json!({ "title": "Ops", "members": [grace.member().to_string(), member] }),
                "members",
            ),
            (
                format!("/chat/conversations/{c}/members"),
                json!({ "members": [grace.member().to_string(), member] }),
                "members",
            ),
        ];
        for (path, body, field) in attempts {
            send(&app, "POST", &path, Some(&ada), Some(body))
                .await
                .assert_invalid_messages(&[(field, MEMBER_UNREACHABLE)]);
        }
    }
    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(members_of(c.get()).await?, 1);

    let statements = recording();
    send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/members"),
        Some(&ada),
        Some(json!({ "members": [grace.member().to_string(), ASSISTANT.to_string()] })),
    )
    .await
    .assert_no_content();
    let asked = queries(&statements)
        .into_iter()
        .filter(|sql| sql.contains("from \"users\"") || sql.contains("from `users`"))
        .count();
    assert_eq!(asked, 1, "one question to the directory for any number of members");
    assert_eq!(members_of(c.get()).await?, 3);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_moderator_deletes_as_moderator_only_what_someone_else_wrote(app: Application) -> laravel::Result<()> {
    let setting_up = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let moderator = User::admin("Mod").await?;
    let (c, first) = group_with(&ada, &[&moderator]).await?;
    let own = send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/messages"),
        Some(&moderator),
        Some(json!({ "body": "Mine" })),
    )
    .await;
    let own = own.json()["id"].as_i64().unwrap();
    drop(setting_up);
    let broadcasts = broadcast::fake();

    for id in [first.get(), own] {
        send(&app, "DELETE", &format!("/chat/messages/{id}"), Some(&moderator), None)
            .await
            .assert_no_content();
    }

    broadcasts.assert_broadcasted_where::<MessageDeleted>(|event| {
        event.payload["message_id"] == json!(first) && event.payload["by_moderator"] == json!(true)
    });
    broadcasts.assert_broadcasted_where::<MessageDeleted>(|event| {
        event.payload["message_id"] == json!(own) && event.payload["by_moderator"] == json!(false)
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_may_not_add_members_hears_so_before_their_list_is_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    let lists = [json!(["a:7"]), json!(["no member"])];

    for members in &lists {
        send(
            &app,
            "POST",
            &format!("/chat/conversations/{c}/members"),
            Some(&grace),
            Some(json!({ "members": members })),
        )
        .await
        .assert_forbidden();
        send(
            &app,
            "POST",
            "/chat/channels",
            Some(&ada),
            Some(json!({ "context_kind": "project", "context_id": OPEN_PROJECT + 1, "members": members, "title": "" })),
        )
        .await
        .assert_forbidden();
    }
    assert_eq!(members_of(c.get()).await?, 2);
    assert_eq!(count("chat_conversations").await?, 1);
    Ok(())
}

fn without_a_directory() -> Application {
    web::configure_chat(ChatServiceProvider::new())
        .refresh_database()
        .create()
}

#[laravel::test(app = without_a_directory)]
async fn without_a_directory_nobody_else_is_brought_in(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;

    send(
        &app,
        "POST",
        "/chat/groups",
        Some(&ada),
        Some(json!({ "members": [ada.member().to_string()] })),
    )
    .await
    .assert_created();
    send(
        &app,
        "POST",
        "/chat/groups",
        Some(&ada),
        Some(json!({ "members": [grace.member().to_string()] })),
    )
    .await
    .assert_invalid_messages(&[("members", MEMBER_UNREACHABLE)]);
    assert_eq!(count("chat_conversations").await?, 1);
    Ok(())
}
