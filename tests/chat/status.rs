//! A member's status: set and taken away through its route, seen only by who shares a conversation with them, gone
//! when it ends, and told to them on their own channels.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Availability, ChatAccount, Status, StatusChanged, StatusNote, open_direct, remove_member, set_status, statuses_for,
};
use serde_json::json;

use crate::common::count;
use crate::routes::group_with;
use crate::web::{self, User, send};

#[laravel::test(app = web::create_app)]
async fn a_status_is_set_in_place_of_the_one_before_and_taken_away(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;

    send(
        &app,
        "PUT",
        "/chat/status",
        Some(&ada),
        Some(json!({ "availability": "busy" })),
    )
    .await
    .assert_ok();
    send(
        &app,
        "PUT",
        "/chat/status",
        Some(&ada),
        Some(json!({ "availability": "away", "note": "  On holiday  ", "until": "2999-01-04T08:00:00Z" })),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "availability": "away", "note": "On holiday", "until": "2999-01-04T08:00:00Z" }));
    send(
        &app,
        "PUT",
        "/chat/status",
        Some(&ada),
        Some(json!({ "availability": "away", "note": "   " })),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "availability": "away", "note": null, "until": null }));
    send(
        &app,
        "PUT",
        "/chat/status",
        Some(&ada),
        Some(json!({ "availability": "away", "note": "On holiday", "until": "2999-01-04T08:00:00Z" })),
    )
    .await
    .assert_ok();

    let rows: Vec<(String, Option<String>)> = db::table("chat_statuses")
        .filter(col("member_id").eq(ada.id))
        .select(["availability", "note"])
        .get()
        .await?;
    assert_eq!(rows, [("away".to_owned(), Some("On holiday".to_owned()))]);

    send(&app, "DELETE", "/chat/status", Some(&ada), None)
        .await
        .assert_no_content();
    assert_eq!(count("chat_statuses").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn taking_a_status_away_leaves_the_others_theirs(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    set_status(ada.member(), Status::new(Availability::Busy)).await?;
    set_status(grace.member(), Status::new(Availability::Away)).await?;

    send(&app, "DELETE", "/chat/status", Some(&ada), None)
        .await
        .assert_no_content();

    let left: Vec<i64> = db::table("chat_statuses").pluck("member_id").await?;
    assert_eq!(left, [grace.id]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_status_must_end_after_now_not_at_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    app.freeze_second();

    let refused = set_status(
        ada.member(),
        Status::new(Availability::Away).until(laravel::now().timestamp()),
    )
    .await
    .unwrap_err();

    assert_eq!(refused.status(), 422);
    assert_eq!(count("chat_statuses").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_status_that_doesnt_pass_is_refused_with_its_field_and_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    set_status(ada.member(), Status::new(Availability::Busy)).await?;

    for (body, field) in [
        (json!({}), "availability"),
        (json!({ "availability": "asleep" }), "availability"),
        (json!({ "availability": "away", "note": "back \u{202e}yadnom" }), "note"),
        (json!({ "availability": "away", "note": "line\u{7}" }), "note"),
        (json!({ "availability": "away", "note": "x".repeat(81) }), "note"),
        (
            json!({ "availability": "away", "until": "2001-01-01T00:00:00Z" }),
            "until",
        ),
    ] {
        send(&app, "PUT", "/chat/status", Some(&ada), Some(body))
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }

    let availability: Option<String> = db::table("chat_statuses").value("availability").await?;
    assert_eq!(availability.as_deref(), Some("busy"));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_who_shares_a_conversation_sees_a_status(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let stranger = User::using("Stranger").await?;
    open_direct(ada.member(), grace.member()).await?;
    let busy = Status::new(Availability::Busy).with_note(StatusNote::parse("In a workshop")?);
    set_status(ada.member(), busy.clone()).await?;

    let seen_by_grace = statuses_for(grace.member(), &[ada.member()]).await?;
    let seen_by_stranger = statuses_for(stranger.member(), &[ada.member()]).await?;
    let seen_by_ada = statuses_for(ada.member(), &[ada.member()]).await?;

    assert_eq!(seen_by_grace.get(&ada.member()), Some(&busy));
    assert!(seen_by_stranger.is_empty(), "{seen_by_stranger:?}");
    assert_eq!(seen_by_ada.get(&ada.member()), Some(&busy));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_left_the_only_conversation_they_shared_sees_the_status_no_more(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    set_status(ada.member(), Status::new(Availability::Busy)).await?;
    assert_eq!(statuses_for(grace.member(), &[ada.member()]).await?.len(), 1);

    remove_member(group, grace.member(), grace.member()).await?;

    assert!(statuses_for(grace.member(), &[ada.member()]).await?.is_empty());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_status_of_who_left_the_only_shared_conversation_is_seen_no_more(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let (group, _) = group_with(&ada, &[&grace]).await?;
    set_status(grace.member(), Status::new(Availability::Busy)).await?;
    assert_eq!(statuses_for(ada.member(), &[grace.member()]).await?.len(), 1);

    remove_member(group, grace.member(), grace.member()).await?;

    assert!(statuses_for(ada.member(), &[grace.member()]).await?.is_empty());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_status_that_ended_is_gone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let in_an_hour = laravel::now().timestamp() + 1.hours();
    set_status(ada.member(), Status::new(Availability::Away).until(in_an_hour)).await?;

    app.travel(61.minutes());

    assert!(statuses_for(ada.member(), &[ada.member()]).await?.is_empty());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_change_goes_to_the_member_and_to_who_shares_a_conversation_with_them(
    _app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    User::using("Stranger").await?;
    open_direct(ada.member(), grace.member()).await?;

    set_status(ada.member(), Status::new(Availability::DoNotDisturb)).await?;
    laravel_rust_chat::clear_status(ada.member()).await?;

    let both = [
        format!("private-chat.members.person.{}", ada.id),
        format!("private-chat.members.person.{}", grace.id),
    ];
    broadcasts.assert_broadcasted_where::<StatusChanged>(|event| {
        event.channels == both && event.payload["status"]["availability"] == "do_not_disturb"
    });
    broadcasts
        .assert_broadcasted_where::<StatusChanged>(|event| event.channels == both && event.payload["status"].is_null());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_shares_no_conversation_still_hears_their_own_change(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;

    set_status(ada.member(), Status::new(Availability::Away)).await?;

    let own = [format!("private-chat.members.person.{}", ada.id)];
    broadcasts.assert_broadcasted_where::<StatusChanged>(|event| event.channels == own);
    Ok(())
}
