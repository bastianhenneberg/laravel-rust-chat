//! What reaches the browsers and the application while a conversation goes on: the broadcasts once a change is
//! committed, who may listen to which channel, and the announcement of a new message.

use laravel::broadcast;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::{ChatUser, ConversationActive, MessageSent, Notify, Preferences, set_preferences};
use serde_json::json;

use crate::common::said;
use crate::routes::group_with;
use crate::web::{self, User, announced, send};

/// The answer to `user`'s request to listen to `channel`.
async fn listen(app: &Application, user: Option<&User>, channel: &str) -> TestResponse {
    let request = app
        .post("/broadcasting/auth")
        .header("accept", "application/json")
        .form([("socket_id", "1234.5678"), ("channel_name", channel)]);
    match user {
        Some(user) => request.acting_as(user).await,
        None => request.await,
    }
}

#[laravel::test(app = web::create_app)]
async fn a_message_is_broadcast_to_its_conversation_and_announced_to_each_others_channel(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let (c, _) = group_with(&ada, &[&grace, &alan]).await?;

    let sent = send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/messages"),
        Some(&ada),
        Some(json!({ "body": "Ship it" })),
    )
    .await;

    sent.assert_created();
    let conversation = format!("private-chat.conversations.{c}");
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.channels == [conversation.as_str()] && event.payload["message"]["body"] == "Ship it"
    });
    let others = [grace.id, alan.id].map(|id| format!("private-chat.members.person.{id}"));
    broadcasts.assert_broadcasted_where::<ConversationActive>(|event| {
        event.channels == others && event.payload == json!({ "conversation_id": c, "message_id": sent.json()["id"] })
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn nothing_is_broadcast_or_announced_of_a_change_that_is_rolled_back(_app: Application) -> laravel::Result<()> {
    let setting_up = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    drop(setting_up);
    let broadcasts = broadcast::fake();

    let rolled_back = db::transaction(async |_| {
        said(c, ada.member(), "Never mind").await?;
        Err::<(), _>(laravel::abort(409))
    })
    .await;

    assert_eq!(rolled_back.unwrap_err().status(), StatusCode::CONFLICT);
    broadcasts.assert_nothing_broadcasted();
    assert_eq!(crate::common::count("announcements").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_new_message_is_announced_to_who_the_settings_let_hear_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let [loud, mentions_only, silent, muted] = [
        User::using("Loud").await?,
        User::using("Mentions").await?,
        User::using("Silent").await?,
        User::using("Muted").await?,
    ];
    let (c, _) = group_with(&ada, &[&loud, &mentions_only, &silent, &muted]).await?;
    set_preferences(c, mentions_only.member(), Preferences::new().notify(Notify::Mentions)).await?;
    set_preferences(c, silent.member(), Preferences::new().notify(Notify::Nothing)).await?;
    let tomorrow: laravel::time::Timestamp = "2999-01-01T00:00:00Z".parse()?;
    set_preferences(c, muted.member(), Preferences::new().muted_until(tomorrow)).await?;

    let plain = said(c, ada.member(), "Morning").await?;
    let mention = said(c, ada.member(), &format!("Look, <@{}>", mentions_only.member())).await?;

    let member = |user: &User| user.member().to_string();
    assert_eq!(announced(plain.id).await?, [(member(&loud), false)]);
    assert_eq!(
        announced(mention.id).await?,
        [(member(&loud), false), (member(&mentions_only), true)]
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_a_member_who_may_use_the_chat_listens_to_a_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let outsider = User::admin("Outsider").await?;
    let barred = User::may_do("Barred", &[]).await?;
    let (c, _) = group_with(&ada, &[&grace, &barred]).await?;
    let conversation = format!("private-chat.conversations.{c}");

    let allowed = listen(&app, Some(&grace), &conversation).await;
    allowed.assert_ok();
    assert!(allowed.json()["auth"].is_string());
    for refused in [Some(&outsider), Some(&barred), None] {
        listen(&app, refused, &conversation).await.assert_forbidden();
    }
    send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{c}/members/{}", grace.member()),
        Some(&grace),
        None,
    )
    .await
    .assert_no_content();
    listen(&app, Some(&grace), &conversation).await.assert_forbidden();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_persons_channel_is_theirs_alone_and_presence_shows_only_who(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    listen(&app, Some(&ada), &format!("private-chat.members.person.{}", ada.id))
        .await
        .assert_ok();
    listen(&app, Some(&grace), &format!("private-chat.members.person.{}", ada.id))
        .await
        .assert_forbidden();
    let present = listen(&app, Some(&ada), "presence-chat.presence").await;
    present.assert_ok();
    let data: serde_json::Value = serde_json::from_str(present.json()["channel_data"].as_str().unwrap())?;
    assert_eq!(data["user_info"], json!({ "kind": "person", "id": ada.id }));
    Ok(())
}
