//! Every route under `/chat`: for guests, for accounts without the ability, for accounts that aren't members, with
//! input that doesn't pass. The ability and the membership are checked before the input is read.

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel_rust_chat::{ChatAbility, ChatAccount, ConversationId, MessageId, NewGroup, create_group};
use serde_json::{Value, json};

use crate::common::said;
use crate::web::{self, User, send};

/// A route: its method, its path, the ability it needs besides using the chat, whether only members of the
/// conversation may call it, and a body that doesn't pass.
struct Route {
    method: &'static str,
    path: String,
    ability: ChatAbility,
    members_only: bool,
    invalid: Option<Value>,
}

fn route(method: &'static str, path: String, members_only: bool, invalid: Option<Value>) -> Route {
    Route {
        method,
        path,
        ability: ChatAbility::Use,
        members_only,
        invalid,
    }
}

/// Every route, for the conversation `c` and its message `m`.
fn every_route(c: ConversationId, m: MessageId) -> Vec<Route> {
    vec![
        route("GET", "/chat/conversations".into(), false, None),
        route("POST", "/chat/directs".into(), false, Some(json!({ "member": "x:1" }))),
        Route {
            ability: ChatAbility::CreateGroups,
            ..route(
                "POST",
                "/chat/groups".into(),
                false,
                Some(json!({ "members": ["x:1"] })),
            )
        },
        Route {
            ability: ChatAbility::CreateChannels,
            ..route("POST", "/chat/channels".into(), false, Some(json!({})))
        },
        route("GET", format!("/chat/conversations/{c}"), true, None),
        Route {
            ability: ChatAbility::Moderate,
            ..route("DELETE", format!("/chat/conversations/{c}"), true, None)
        },
        route("PUT", format!("/chat/conversations/{c}/archive"), true, None),
        route("DELETE", format!("/chat/conversations/{c}/archive"), true, None),
        Route {
            ability: ChatAbility::Export,
            ..route("GET", "/chat/export".into(), false, None)
        },
        route("POST", format!("/chat/conversations/{c}/join"), true, None),
        route(
            "PUT",
            format!("/chat/conversations/{c}/preferences"),
            true,
            Some(json!({ "notify": "loud" })),
        ),
        route(
            "PUT",
            format!("/chat/conversations/{c}/draft"),
            true,
            Some(json!({ "draft": "\u{7}" })),
        ),
        route(
            "POST",
            format!("/chat/conversations/{c}/members"),
            true,
            Some(json!({ "members": ["x:1"] })),
        ),
        route("DELETE", format!("/chat/conversations/{c}/members/p:999"), true, None),
        route(
            "PUT",
            format!("/chat/conversations/{c}/read"),
            true,
            Some(json!({ "up_to": "first" })),
        ),
        route("POST", format!("/chat/conversations/{c}/typing"), true, None),
        route("GET", format!("/chat/conversations/{c}/pins"), true, None),
        route("GET", format!("/chat/conversations/{c}/messages"), true, None),
        route(
            "POST",
            format!("/chat/conversations/{c}/messages"),
            true,
            Some(json!({})),
        ),
        route("GET", format!("/chat/messages/{m}/thread"), true, None),
        route("PUT", format!("/chat/messages/{m}"), true, Some(json!({ "body": "" }))),
        route("DELETE", format!("/chat/messages/{m}"), true, None),
        route("PUT", format!("/chat/messages/{m}/reactions/x"), true, None),
        route("DELETE", format!("/chat/messages/{m}/reactions/x"), true, None),
        route("PUT", format!("/chat/messages/{m}/pin"), true, None),
        route("DELETE", format!("/chat/messages/{m}/pin"), true, None),
        route("PUT", format!("/chat/messages/{m}/bookmark"), true, None),
        route("DELETE", format!("/chat/messages/{m}/bookmark"), true, None),
        route("GET", "/chat/bookmarks".into(), false, None),
        route("GET", "/chat/search?q=".into(), false, None),
        route("GET", "/chat/unread".into(), false, None),
        route("GET", "/chat/people?q=".into(), false, None),
        route(
            "PUT",
            "/chat/status".into(),
            false,
            Some(json!({ "availability": "asleep" })),
        ),
        route("DELETE", "/chat/status".into(), false, None),
        route("PUT", "/chat/presence".into(), false, None),
        route("DELETE", "/chat/presence".into(), false, None),
        // No attachment is sent here: that a member's file stays hidden from others, `files.rs` shows.
        route("GET", "/chat/attachments/1".into(), false, None),
        route("GET", "/chat/attachments/1/file/1".into(), false, None),
    ]
}

/// A group of `owner` with `members`, and a first message of the owner.
pub async fn group_with(owner: &User, members: &[&User]) -> laravel::Result<(ConversationId, MessageId)> {
    let group = create_group(
        owner.member(),
        NewGroup::new().with_members(members.iter().map(ChatAccount::member)),
    )
    .await?;
    let first = said(group.id, owner.member(), "Hello").await?;
    Ok((group.id, first.id))
}

#[laravel::test(app = web::create_app)]
async fn a_guest_is_turned_away_everywhere(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let (c, m) = group_with(&ada, &[]).await?;

    for route in every_route(c, m) {
        send(&app, route.method, &route.path, None, route.invalid)
            .await
            .assert_status(401);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_account_that_may_not_use_the_chat_is_refused_everywhere(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let nobody = User::may_do("Nobody", &[]).await?;
    let (c, m) = group_with(&ada, &[&nobody]).await?;

    for route in every_route(c, m) {
        send(&app, route.method, &route.path, Some(&nobody), route.invalid)
            .await
            .assert_status(403);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_route_with_an_ability_of_its_own_takes_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let grace = User::using("Grace").await?;

    for route in every_route(ConversationId::new(1), MessageId::new(1)) {
        if route.ability != ChatAbility::Use {
            send(&app, route.method, &route.path, Some(&grace), route.invalid)
                .await
                .assert_status(403);
        }
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_isnt_a_member_hears_not_found_before_their_input_is_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let outsider = User::admin("Outsider").await?;
    let (c, m) = group_with(&ada, &[]).await?;

    for route in every_route(c, m).into_iter().filter(|route| route.members_only) {
        let answer = send(&app, route.method, &route.path, Some(&outsider), route.invalid).await;
        assert_eq!(
            answer.status(),
            StatusCode::NOT_FOUND,
            "{} {}",
            route.method,
            route.path
        );
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn input_that_doesnt_pass_is_refused_with_its_field(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let (c, m) = group_with(&ada, &[]).await?;

    let invalid = [
        ("POST", "/chat/directs".to_owned(), json!({ "member": "x:1" }), "member"),
        (
            "POST",
            "/chat/groups".to_owned(),
            json!({ "members": ["x:1"] }),
            "members",
        ),
        ("POST", "/chat/channels".to_owned(), json!({}), "title"),
        (
            "POST",
            "/chat/channels".to_owned(),
            json!({ "context_kind": "Project!", "context_id": 1 }),
            "context_kind",
        ),
        (
            "PUT",
            format!("/chat/conversations/{c}/preferences"),
            json!({ "notify": "loud" }),
            "notify",
        ),
        (
            "PUT",
            format!("/chat/conversations/{c}/draft"),
            json!({ "draft": "\u{7}" }),
            "draft",
        ),
        (
            "POST",
            format!("/chat/conversations/{c}/members"),
            json!({ "members": ["x:1"] }),
            "members",
        ),
        (
            "PUT",
            format!("/chat/conversations/{c}/read"),
            json!({ "up_to": "first" }),
            "up_to",
        ),
        ("POST", format!("/chat/conversations/{c}/messages"), json!({}), "files"),
        (
            "POST",
            format!("/chat/conversations/{c}/messages"),
            json!({ "body": "Hi \u{202e}there" }),
            "body",
        ),
        ("PUT", format!("/chat/messages/{m}"), json!({ "body": "" }), "body"),
    ];
    for (method, path, body, field) in invalid {
        send(&app, method, &path, Some(&ada), Some(body))
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    for (method, path, field) in [
        ("PUT", format!("/chat/messages/{m}/reactions/x"), "emoji"),
        ("GET", "/chat/search?q=".to_owned(), "q"),
        ("GET", "/chat/people?q=".to_owned(), "q"),
    ] {
        send(&app, method, &path, Some(&ada), None)
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_member_catches_up_after_a_message_and_nobody_else_does(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let outsider = User::admin("Outsider").await?;
    let (c, first) = group_with(&ada, &[]).await?;
    let missed = said(c, ada.member(), "Missed").await?;
    let path = format!("/chat/conversations/{c}/messages?after={first}");

    send(&app, "GET", &path, None, None).await.assert_status(401);
    send(&app, "GET", &path, Some(&outsider), None).await.assert_not_found();
    send(&app, "GET", &path, Some(&ada), None)
        .await
        .assert_ok()
        .assert_json_path("messages.0.id", missed.id)
        .assert_json_missing_path("messages.1")
        .assert_json_path("has_more", false);
    Ok(())
}

/// The query string is lenient, as for every list a link can point to: a page anchor that is no message is left out.
#[laravel::test(app = web::create_app)]
async fn an_anchor_that_is_no_message_reads_the_newest_page(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let (c, first) = group_with(&ada, &[]).await?;
    let newest = said(c, ada.member(), "Newest").await?;

    for anchor in ["after", "before"] {
        let path = format!("/chat/conversations/{c}/messages?{anchor}=first");
        send(&app, "GET", &path, Some(&ada), None)
            .await
            .assert_ok()
            .assert_json_path("messages.0.id", first)
            .assert_json_path("messages.1.id", newest.id)
            .assert_json_path("has_more", false);
    }
    Ok(())
}
