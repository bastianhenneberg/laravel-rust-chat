//! Who is online: said by the page's beat, written at most once a minute, seen only by who shares a conversation with
//! the member, gone when the time runs out or the page is closed, and told to them on their own channels. The tests
//! name the minute and the two minutes the README promises, not the constants.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use laravel_rust_chat::{ChatAccount, PresenceChanged, beat, leave, online_of, open_direct, remove_member};
use serde_json::json;

use crate::common::count;
use crate::routes::group_with;
use crate::web::{self, User, send};

async fn seen_at(user: &User) -> laravel::Result<Vec<Timestamp>> {
    db::table("chat_presence")
        .filter(col("member_id").eq(user.id))
        .pluck("seen_at")
        .await
}

pub fn in_seconds(seconds: i64) -> laravel::Result<Timestamp> {
    Ok(laravel::now()
        .timestamp()
        .checked_add(SignedDuration::from_secs(seconds))?)
}

#[laravel::test(app = web::create_app)]
async fn a_beat_is_written_and_told_once_a_minute(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    User::using("Stranger").await?;
    open_direct(ada.member(), grace.member()).await?;
    let first = laravel::now().timestamp();

    send(&app, "PUT", "/chat/presence", Some(&ada), None)
        .await
        .assert_no_content();
    app.travel(59.seconds());
    send(&app, "PUT", "/chat/presence", Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(seen_at(&ada).await?, [first]);
    let both = [
        format!("private-chat.members.person.{}", ada.id),
        format!("private-chat.members.person.{}", grace.id),
    ];
    let until = in_seconds(61)?;
    broadcasts
        .assert_broadcasted_times::<PresenceChanged>(1)
        .assert_broadcasted_where::<PresenceChanged>(|event| {
            event.channels == both
                && event.payload == json!({ "member": { "kind": "person", "id": ada.id }, "until": until, "at": first })
        });

    app.travel(1.seconds());
    send(&app, "PUT", "/chat/presence", Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(seen_at(&ada).await?, [laravel::now().timestamp()]);
    broadcasts.assert_broadcasted_times::<PresenceChanged>(2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_shares_no_conversation_learns_nothing_of_the_beat(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let stranger = User::using("Stranger").await?;

    beat(ada.member()).await?;

    let own = [format!("private-chat.members.person.{}", ada.id)];
    broadcasts.assert_broadcasted_where::<PresenceChanged>(|event| event.channels == own);
    assert!(online_of(stranger.member(), &[ada.member()]).await?.is_empty());
    assert_eq!(
        online_of(ada.member(), &[ada.member(), stranger.member()])
            .await?
            .into_keys()
            .collect::<Vec<_>>(),
        [ada.member()]
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_shares_a_conversation_sees_until_when_one_is_online(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    open_direct(ada.member(), grace.member()).await?;
    beat(grace.member()).await?;

    assert_eq!(
        online_of(ada.member(), &[grace.member()]).await?,
        [(grace.member(), in_seconds(120)?)].into()
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn one_is_online_until_the_time_runs_out(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    beat(ada.member()).await?;

    app.travel(119.seconds());
    assert_eq!(online_of(ada.member(), &[ada.member()]).await?.len(), 1);
    app.travel(1.seconds());
    assert!(online_of(ada.member(), &[ada.member()]).await?.is_empty());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_left_the_only_shared_conversation_sees_and_is_seen_no_more(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    beat(ada.member()).await?;
    beat(grace.member()).await?;

    remove_member(group, grace.member(), grace.member()).await?;

    assert!(online_of(grace.member(), &[ada.member()]).await?.is_empty());
    assert!(online_of(ada.member(), &[grace.member()]).await?.is_empty());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_closed_page_is_offline_at_once(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    open_direct(ada.member(), grace.member()).await?;

    send(&app, "DELETE", "/chat/presence", Some(&ada), None)
        .await
        .assert_no_content();
    broadcasts.assert_not_broadcasted::<PresenceChanged>();

    beat(ada.member()).await?;
    beat(grace.member()).await?;
    let left = laravel::now().timestamp();
    send(&app, "DELETE", "/chat/presence", Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(count("chat_presence").await?, 2);
    assert!(online_of(grace.member(), &[ada.member()]).await?.is_empty());
    assert_eq!(online_of(ada.member(), &[grace.member()]).await?.len(), 1);
    let both = [
        format!("private-chat.members.person.{}", ada.id),
        format!("private-chat.members.person.{}", grace.id),
    ];
    broadcasts.assert_broadcasted_where::<PresenceChanged>(|event| {
        event.channels == both
            && event.payload == json!({ "member": { "kind": "person", "id": ada.id }, "until": null, "at": left })
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_page_that_comes_and_goes_is_told_at_most_three_times_a_minute(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    app.freeze_second();
    let ada = User::using("Ada").await?;
    beat(ada.member()).await?;

    leave(ada.member()).await?;
    beat(ada.member()).await?;
    assert_eq!(online_of(ada.member(), &[ada.member()]).await?.len(), 1);
    app.travel(59.seconds());
    leave(ada.member()).await?;
    beat(ada.member()).await?;

    broadcasts.assert_broadcasted_times::<PresenceChanged>(3);
    assert_eq!(online_of(ada.member(), &[ada.member()]).await?.len(), 1);
    app.travel(1.seconds());
    leave(ada.member()).await?;
    broadcasts.assert_broadcasted_times::<PresenceChanged>(4);
    assert!(online_of(ada.member(), &[ada.member()]).await?.is_empty());
    app.travel(60.seconds());
    leave(ada.member()).await?;
    broadcasts.assert_broadcasted_times::<PresenceChanged>(4);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_page_that_beats_too_often_is_slowed_down(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;

    for _ in 0..10 {
        send(&app, "PUT", "/chat/presence", Some(&ada), None)
            .await
            .assert_no_content();
    }
    send(&app, "DELETE", "/chat/presence", Some(&ada), None)
        .await
        .assert_status(429);
    Ok(())
}
