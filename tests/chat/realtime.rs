//! What reaches the browsers and the application while a conversation goes on: the broadcasts once a change is
//! committed, each on the own channel of a member it is for, who may listen to which channel, and the announcement of
//! a new message.

use laravel::broadcast;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatUser, MembersChanged, MessageDeleted, MessageEdited, MessageSent, Notify, PinChanged, Preferences,
    ReactionChanged, Typing, set_preferences,
};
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

/// The own channels of `users`, sorted, as a broadcast names them.
fn channels_of(users: &[&User]) -> Vec<String> {
    let mut channels: Vec<String> = users
        .iter()
        .map(|user| format!("private-chat.members.person.{}", user.id))
        .collect();
    channels.sort();
    channels
}

/// The channels a broadcast went to, sorted.
fn sorted(channels: &[String]) -> Vec<String> {
    let mut channels = channels.to_vec();
    channels.sort();
    channels
}

#[laravel::test(app = web::create_app)]
async fn a_message_goes_to_each_members_own_channel(app: Application) -> laravel::Result<()> {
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
    let members = channels_of(&[&ada, &grace, &alan]);
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        sorted(&event.channels) == members
            && event.payload["message"]["body"] == "Ship it"
            && event.payload.get("recipients").is_none()
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_left_hears_nothing_of_what_happens_after(app: Application) -> laravel::Result<()> {
    let setting_up = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let (c, first) = group_with(&ada, &[&grace, &alan]).await?;
    drop(setting_up);
    let broadcasts = broadcast::fake();

    send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{c}/members/{}", grace.member()),
        Some(&ada),
        None,
    )
    .await
    .assert_no_content();
    let removal = channels_of(&[&ada, &alan, &grace]);
    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| sorted(&event.channels) == removal);

    let messages = format!("/chat/conversations/{c}/messages");
    let later = send(
        &app,
        "POST",
        &messages,
        Some(&ada),
        Some(json!({ "body": "Without her" })),
    )
    .await;
    let later = format!("/chat/messages/{}", later.json()["id"]);
    send(
        &app,
        "PUT",
        &later,
        Some(&ada),
        Some(json!({ "body": "Still without her" })),
    )
    .await;
    send(&app, "PUT", &format!("{later}/reactions/👍"), Some(&alan), None).await;
    send(&app, "PUT", &format!("{later}/pin"), Some(&alan), None).await;
    send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/typing"),
        Some(&alan),
        None,
    )
    .await;
    send(&app, "DELETE", &format!("/chat/messages/{first}"), Some(&ada), None).await;

    let hers = format!("private-chat.members.person.{}", grace.id);
    let sent_and_heard_by_her = |events: Vec<broadcast::Broadcasted>| {
        let heard = events.iter().filter(|event| event.channels.contains(&hers)).count();
        (events.len(), heard)
    };
    for (name, events) in [
        ("MembersChanged", broadcasts.broadcasted::<MembersChanged>()),
        ("MessageSent", broadcasts.broadcasted::<MessageSent>()),
        ("MessageEdited", broadcasts.broadcasted::<MessageEdited>()),
        ("ReactionChanged", broadcasts.broadcasted::<ReactionChanged>()),
        ("PinChanged", broadcasts.broadcasted::<PinChanged>()),
        ("Typing", broadcasts.broadcasted::<Typing>()),
        ("MessageDeleted", broadcasts.broadcasted::<MessageDeleted>()),
    ] {
        let expected = if name == "MembersChanged" { (1, 1) } else { (1, 0) };
        assert_eq!(sent_and_heard_by_her(events), expected, "{name}");
    }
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
async fn a_conversation_has_no_channel_to_listen_to(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;

    for channel in [
        format!("private-chat.conversations.{c}"),
        format!("presence-chat.conversations.{c}"),
    ] {
        listen(&app, Some(&grace), &channel).await.assert_forbidden();
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_persons_channel_is_theirs_alone_and_presence_shows_only_who(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let barred = User::may_do("Barred", &[]).await?;

    listen(&app, Some(&barred), "presence-chat.presence")
        .await
        .assert_forbidden();
    listen(
        &app,
        Some(&barred),
        &format!("private-chat.members.person.{}", barred.id),
    )
    .await
    .assert_forbidden();
    listen(&app, Some(&ada), &format!("private-chat.members.person.{}", ada.id))
        .await
        .assert_ok();
    listen(&app, Some(&grace), &format!("private-chat.members.person.{}", ada.id))
        .await
        .assert_forbidden();
    listen(&app, Some(&ada), &format!("private-chat.members.person.0{}", ada.id))
        .await
        .assert_forbidden();
    let present = listen(&app, Some(&ada), "presence-chat.presence").await;
    present.assert_ok();
    let data: serde_json::Value = serde_json::from_str(present.json()["channel_data"].as_str().unwrap())?;
    assert_eq!(data["user_info"], json!({ "kind": "person", "id": ada.id }));
    Ok(())
}
