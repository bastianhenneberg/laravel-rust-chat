//! The chat's page of the `ui` feature: what it shows the reader, in how many statements, and `laravel chat:ui`.
//! Guests and accounts without the ability are the routes' tests.

use std::fs;
use std::path::{Path, PathBuf};

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Availability, ChatAbility, ChatAccount, Context, NewChannel, Status, Title, assert_ui_current, beat, open_channel,
    open_direct, set_status,
};
use serde_json::{Value, json};

use crate::common::{queries, recording, said};
use crate::presence::in_seconds;
use crate::routes::group_with;
use crate::web::{self, User};

// A channel of a context is named after it in the list, as the application describes it when the page is read; one
// with a title of its own keeps that, and the page still says what it belongs to.
#[laravel::test(app = web::create_app)]
async fn the_page_names_the_channel_of_a_context_after_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let untitled = open_channel(ada.member(), NewChannel::of(project(1))).await?;
    let titled = open_channel(
        ada.member(),
        NewChannel::of(project(2)).with_title(Title::parse("Launch crew")?),
    )
    .await?;
    let direct = open_direct(ada.member(), grace.member()).await?;

    // The newest first: the direct conversation, then the titled channel, then the other.
    app.get("/chat")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("conversations", 3)
        .equals("conversations.0.conversation.id", direct.id.get())
        .equals("conversations.0.context_link", Value::Null)
        .equals("conversations.1.conversation.id", titled.id.get())
        .equals("conversations.1.conversation.title", "Launch crew")
        .equals(
            "conversations.1.context_link",
            json!({ "title": "Project 2", "href": "/projects/2" }),
        )
        .equals("conversations.2.conversation.id", untitled.id.get())
        .equals(
            "conversations.2.context_link",
            json!({ "title": "Project 1", "href": "/projects/1" }),
        )
        .etc();
    Ok(())
}

fn project(id: i64) -> Context {
    Context::new("project", id).unwrap()
}

/// The types the page reads its props from, as `wayfinder:generate` writes them into an application: checked in at
/// `resources/js/wayfinder`, so the pages are type-checked here. `CHAT_BLESS=1` writes them anew.
#[laravel::test(app = web::create_app)]
async fn the_types_of_the_page_are_current(app: Application) -> laravel::Result<()> {
    let command = if std::env::var_os("CHAT_BLESS").is_some() {
        "wayfinder:generate"
    } else {
        "wayfinder:generate --check"
    };

    app.command(command).await.assert_successful();
    Ok(())
}

fn person(user: &User) -> Value {
    json!({ "kind": "person", "id": user.id })
}

#[laravel::test(app = web::create_app)]
async fn the_page_lists_the_conversations_and_shows_who_they_are_with(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::may_do("Ada", &[ChatAbility::Use, ChatAbility::CreateGroups]).await?;
    let grace = User::using("Grace").await?;
    let direct = open_direct(ada.member(), grace.member()).await?;
    said(direct.id, grace.member(), "**Hello** Ada").await?;
    set_status(grace.member(), Status::new(Availability::Busy)).await?;

    app.get("/chat")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/chat/Index")
        .equals("me", json!({ "member": person(&ada), "abilities": ["create_groups"] }))
        .equals("base", "http://localhost/chat")
        .has_count("conversations", 1)
        .first("conversations", |row| {
            row.equals("counterpart", person(&grace))
                .equals("conversation.id", direct.id.get())
                .equals("last_message.body", "**Hello** Ada")
                .equals("membership.unread_count", 1)
                .etc()
        })
        .has_count("people", 2)
        .contains(
            "people",
            json!({ "member": person(&grace), "name": format!("Person {}", grace.id),
                    "avatar_url": format!("/avatars/{}.png", grace.id) }),
        )
        .equals(
            "statuses",
            json!([{ "member": person(&grace), "availability": "busy", "note": null, "until": null }]),
        )
        .equals("opened", Value::Null);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_counterpart_is_the_other_one_whoever_opened_the_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    open_direct(grace.member(), ada.member()).await?;

    for (me, other) in [(&ada, &grace), (&grace, &ada)] {
        app.get("/chat")
            .acting_as(me)
            .await
            .assert_inertia()
            .first("conversations", |row| row.equals("counterpart", person(other)).etc());
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_opened_group_comes_with_the_status_of_each_member(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    set_status(grace.member(), Status::new(Availability::Busy)).await?;

    app.get(format!("/chat/conversations/{group}"))
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals(
            "statuses",
            json!([{ "member": person(&grace), "availability": "busy", "note": null, "until": null }]),
        );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_page_says_who_is_online_among_who_shares_a_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let stranger = User::using("Stranger").await?;
    let direct = open_direct(ada.member(), grace.member()).await?;
    said(direct.id, grace.member(), "Hello").await?;
    beat(grace.member()).await?;

    app.get(format!("/chat/conversations/{}", direct.id))
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals(
            "online",
            json!([{ "member": person(&grace), "until": in_seconds(120)? }]),
        );
    app.get("/chat")
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .equals("online", json!([]));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_opened_conversation_comes_with_its_newest_messages_as_a_document(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    said(group, grace.member(), "Ship *it*").await?;

    app.get(format!("/chat/conversations/{group}"))
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/chat/Index")
        .equals("opened.conversation.id", group.get())
        .has_count("opened.messages.messages", 2)
        .equals("opened.messages.has_more", false)
        .equals("opened.messages.messages.1.body", "Ship *it*")
        .equals(
            "opened.messages.messages.1.document.blocks.0.content.1",
            json!({ "type": "emphasis", "content": [{ "type": "text", "text": "it" }] }),
        );

    app.get(format!("/chat/conversations/{group}"))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_json_path("conversation.id", group.get());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_isnt_a_member_gets_no_page_of_the_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let outsider = User::using("Outsider").await?;
    let (group, _) = group_with(&ada, &[]).await?;

    app.get(format!("/chat/conversations/{group}"))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_page_takes_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let mut last = None;
    for name in ["Grace", "Alan", "Edsger", "Barbara"] {
        let other = User::using(name).await?;
        let direct = open_direct(ada.member(), other.member()).await?;
        said(direct.id, other.member(), "Hi").await?;
        set_status(other.member(), Status::new(Availability::Away)).await?;
        beat(other.member()).await?;
        last = Some(direct.id);
    }
    group_with(&ada, &[]).await?;
    open_channel(ada.member(), NewChannel::of(project(1))).await?;
    open_channel(ada.member(), NewChannel::of(project(2))).await?;
    let opened = last.unwrap();

    let statements = recording();
    app.get("/chat").acting_as(&ada).await.assert_ok();
    let index = queries(&statements);
    statements.lock().unwrap().clear();
    app.get(format!("/chat/conversations/{opened}"))
        .acting_as(&ada)
        .await
        .assert_ok();
    let show = queries(&statements);

    // The list takes six: the conversations with their last messages (three), the other member of each direct one,
    // the statuses and who is online; the application describes the contexts of the channels at once. An opened
    // conversation adds five: the conversation, its members, which show the reader's membership, and its newest
    // messages with their reactions and files.
    assert_eq!(index.len(), 6, "{index:#?}");
    assert_eq!(show.len(), 11, "{show:#?}");
    Ok(())
}

// A page of the application's own, such as a meeting's room, shows a conversation with what the chat's page has of it,
// in five statements; who isn't a member gets 404 as from the chat's page.
#[laravel::test(app = web::create_app)]
async fn a_conversation_comes_embedded_for_a_page_of_the_application(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::may_do("Ada", &[ChatAbility::Use, ChatAbility::Moderate]).await?;
    let grace = User::using("Grace").await?;
    let outsider = User::using("Outsider").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    said(group, grace.member(), "Ship *it*").await?;

    let statements = recording();
    let embedded = serde_json::to_value(laravel_rust_chat::embedded::<User>(&ada, group).await?)?;
    let taken = queries(&statements);

    assert_eq!(
        embedded["me"],
        json!({ "member": person(&ada), "abilities": ["moderate"] })
    );
    assert_eq!(embedded["base"], "http://localhost/chat");
    assert_eq!(embedded["opened"]["conversation"]["id"], group.get());
    assert_eq!(embedded["opened"]["messages"]["messages"][1]["body"], "Ship *it*");
    assert_eq!(embedded["opened"]["members"].as_array().map(Vec::len), Some(2));
    assert_eq!(taken.len(), 5, "{taken:#?}");

    let refused = laravel_rust_chat::embedded::<User>(&outsider, group).await.unwrap_err();
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    Ok(())
}

// A page of the application's own finds people through the chat's route, and shows members as the chat does.
#[laravel::test(app = web::create_app)]
async fn a_page_of_the_application_finds_and_names_people_as_the_chat(_app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    let url = laravel_rust_chat::people_url::<User>()?;
    let named = serde_json::to_value(laravel_rust_chat::profiled(&[grace.member(), ada.member()]).await?)?;

    assert_eq!(url, "http://localhost/chat/people");
    assert_eq!(named[0]["member"], person(&grace));
    assert_eq!(named[0]["name"], format!("Person {}", grace.id));
    assert_eq!(named[1]["name"], format!("Person {}", ada.id));
    Ok(())
}

/// The shadcn/ui components the page uses, as an application that has them keeps them.
const SHADCN: [&str; 12] = [
    "avatar",
    "badge",
    "button",
    "checkbox",
    "dialog",
    "dropdown-menu",
    "empty",
    "field",
    "input",
    "select",
    "sheet",
    "textarea",
];

fn base_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn in_folder(name: &str) -> Application {
    let _ = fs::remove_dir_all(base_path(name));
    web::configure()
        .with_envs([("APP_BASE_PATH", base_path(name).to_string_lossy().into_owned())])
        .create()
}

fn with_shadcn() -> Application {
    in_folder("chat-ui")
}

fn without_shadcn() -> Application {
    in_folder("chat-ui-without-shadcn")
}

fn shadcn_components(js: &Path, names: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(js.join("components/ui"))?;
    for name in names {
        fs::write(js.join(format!("components/ui/{name}.tsx")), "export {};")?;
    }
    Ok(())
}

#[laravel::test(app = with_shadcn)]
async fn the_command_writes_the_pages_into_the_application(app: Application) -> laravel::Result<()> {
    let js = base_path("chat-ui").join("resources/js");
    shadcn_components(&js, &SHADCN)?;

    app.command("chat:ui").await.assert_successful();

    let page = fs::read_to_string(js.join("pages/vendor/chat/Index.tsx"))?;
    assert!(page.starts_with("// Generated by laravel-rust-chat "), "{page}");
    assert_ui_current(&js);
    Ok(())
}

#[laravel::test(app = without_shadcn)]
async fn the_command_names_the_missing_shadcn_components_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let js = base_path("chat-ui-without-shadcn").join("resources/js");
    fs::create_dir_all(&js)?;

    app.command("chat:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("npx shadcn@latest add");

    assert!(!js.join("pages/vendor/chat").exists());
    Ok(())
}
