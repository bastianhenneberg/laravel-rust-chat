//! The chat's events as signed webhooks: signed as Standard Webhooks asks, tried again when the endpoint didn't take
//! them, never sent into the server's own network, and with nothing the member may no longer read.

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use laravel::db::{self, col, values};
use laravel::http::client::{self, Request};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatAccount, ClientRef, Endpoint, EndpointId, Member, NewMessage, SignedWebhooks, WebhookDelivery, WebhookSecret,
    WebhookSubscribers, add_members, delete, open_direct, remove_member, send,
};
use serde_json::{Value, json};

use crate::common::body;
use crate::web::{ASSISTANT, User, chat, configure_chat};

/// The secret of the endpoints of these tests: Standard Webhooks' own example.
const SECRET: &str = "whsec_C2FVsBQIhrscChlQIMV+b5sSYspob7oD";

/// The service of the assistant.
const HOOK: &str = "https://hooks.example.com/assistant";

/// The endpoints in the table `webhook_endpoints`, each for one member.
struct Endpoints;

impl WebhookSubscribers for Endpoints {
    async fn subscriptions(&self, members: &[Member]) -> laravel::Result<Vec<(Member, EndpointId)>> {
        let named: Vec<String> = members.iter().map(ToString::to_string).collect();
        let rows: Vec<(i64, String)> = db::table("webhook_endpoints")
            .filter(col("member").is_in(&named))
            .filter(col("gone").eq(false))
            .order_by(col("id").asc())
            .select(["id", "member"])
            .get()
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, member)| Some((member.parse().ok()?, EndpointId::new(id.to_string()))))
            .collect())
    }

    async fn endpoint(&self, id: &EndpointId) -> laravel::Result<Option<Endpoint>> {
        let row: Option<(String, String)> = db::table("webhook_endpoints")
            .filter(col("id").eq(id.as_str().parse::<i64>().unwrap_or_default()))
            .select(["url", "secret"])
            .first()
            .await?;
        Ok(row.map(|(url, secret)| Endpoint::new(url, WebhookSecret::parse(&secret).unwrap())))
    }

    async fn gone(&self, id: &EndpointId) -> laravel::Result<()> {
        db::table("webhook_endpoints")
            .filter(col("id").eq(id.as_str().parse::<i64>().unwrap_or_default()))
            .update(values! { gone: true })
            .await?;
        Ok(())
    }
}

fn create_app() -> Application {
    configure_chat(chat().webhooks(SignedWebhooks::new(Endpoints)))
        .refresh_database()
        .create()
}

/// The application that sends into private networks too, and waits a second for an answer.
fn create_app_for_private_networks() -> Application {
    let webhooks = SignedWebhooks::new(Endpoints)
        .allow_private_networks()
        .timeout(Duration::from_secs(1));
    configure_chat(chat().webhooks(webhooks)).refresh_database().create()
}

/// Gives `member` an endpoint at `url`.
async fn subscribe(member: Member, url: &str) -> laravel::Result<()> {
    db::table("webhook_endpoints")
        .insert(values! { member: member.to_string(), url: url, secret: SECRET })
        .await?;
    Ok(())
}

/// The webhooks queued while `send` ran, for a test that runs them itself.
async fn queued<F: Future<Output = laravel::Result<()>>>(
    send: impl FnOnce() -> F,
) -> laravel::Result<Vec<WebhookDelivery>> {
    let queue = queue::fake().only::<WebhookDelivery>();
    send().await?;
    Ok(queue
        .pushed::<WebhookDelivery>()
        .iter()
        .map(|pushed| pushed.job().clone())
        .collect())
}

/// The assistant hears of a new message in its direct conversation with Ada: the webhooks of the message, queued and
/// not sent yet.
async fn a_message_for_the_assistant() -> laravel::Result<Vec<WebhookDelivery>> {
    let ada = User::admin("Ada").await?;
    let queued = queued(|| async {
        let direct = open_direct(ada.member(), ASSISTANT).await?;
        send(
            direct.id,
            ada.member(),
            NewMessage::text(body("Are the invoices paid?")),
        )
        .await?;
        Ok(())
    })
    .await?;
    Ok(queued
        .into_iter()
        .filter(|delivery| !delivery.id().starts_with("msg_chat_added"))
        .collect())
}

/// Whether a webhook tells of a message, rather than of a member.
fn is_about_a_message(request: &Request) -> bool {
    let kind = payload(request)["type"].clone();
    kind == json!("chat.message.created") || kind == json!("chat.mention")
}

/// The body of a webhook as JSON.
fn payload(request: &Request) -> Value {
    request.json().unwrap()
}

#[test]
fn a_signature_is_the_one_standard_webhooks_gives() {
    let secret = WebhookSecret::parse(SECRET).unwrap();
    let body = br#"{"email":"test@example.com","username":"test_user"}"#;

    let signature = secret.sign("msg_27UH4WbU6Z5A5EzD8u03UvzRbpk", 1_649_367_553, body);

    assert_eq!(signature, "v1,tZ1I4/hDygAJgO5TYxiSd6Sd0kDW6hPenDe+bTa3Kkw=");
    let without_prefix = WebhookSecret::parse(SECRET.trim_start_matches("whsec_")).unwrap();
    assert_eq!(
        without_prefix.sign("msg_27UH4WbU6Z5A5EzD8u03UvzRbpk", 1_649_367_553, body),
        signature
    );
    assert_ne!(
        secret.sign("msg_27UH4WbU6Z5A5EzD8u03UvzRbpk", 1_649_367_554, body),
        signature
    );
    assert_ne!(
        secret.sign("msg_27UH4WbU6Z5A5EzD8u03UvzRbpl", 1_649_367_553, body),
        signature
    );
}

#[test]
fn a_secret_is_base64_of_24_to_64_bytes_and_never_shown() {
    for refused in [
        "whsec_",
        "whsec_not base64!",
        "whsec_c2hvcnQ=",
        &format!("whsec_{}", "A".repeat(100)),
    ] {
        assert!(WebhookSecret::parse(refused).is_err(), "{refused}");
    }
    let secret = WebhookSecret::parse(SECRET).unwrap();
    assert_eq!(format!("{secret:?}"), "WebhookSecret(..)");
}

#[laravel::test(app = create_app)]
async fn a_new_message_is_sent_signed_to_the_endpoints_of_who_hears_of_it(app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    app.freeze_second();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    subscribe(ASSISTANT, HOOK).await?;
    subscribe(ada.member(), "https://hooks.example.com/ada").await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        laravel_rust_chat::NewGroup::new().with_members([grace.member(), ASSISTANT]),
    )
    .await?;

    let sent = send(group.id, ada.member(), NewMessage::text(body("Hi <@a:1>")))
        .await?
        .message;
    send(group.id, grace.member(), NewMessage::text(body("Hello"))).await?;

    let to_the_assistant: Vec<Request> = http
        .sent()
        .into_iter()
        .filter(|request| request.url() == HOOK && is_about_a_message(request))
        .collect();
    assert_eq!(to_the_assistant.len(), 2, "two messages, both for the assistant");
    let first = &to_the_assistant[0];
    let id = first.header("webhook-id").unwrap();
    let timestamp = first.header("webhook-timestamp").unwrap();
    assert_eq!(id, format!("msg_chat_{}_a1", sent.id));
    assert_eq!(timestamp, laravel::now().timestamp().as_second().to_string());
    let signature = WebhookSecret::parse(SECRET)
        .unwrap()
        .sign(id, timestamp.parse().unwrap(), first.body());
    assert_eq!(first.header("webhook-signature"), Some(signature.as_str()));
    assert_eq!(first.header("content-type"), Some("application/json"));
    let mention = payload(first);
    assert_eq!(mention["type"], json!("chat.mention"));
    assert_eq!(mention["data"]["mentioned"], json!(true));
    assert_eq!(mention["data"]["member"], json!({ "kind": "agent", "id": 1 }));
    assert_eq!(mention["data"]["message"]["body"], json!("Hi <@a:1>"));
    assert_eq!(payload(&to_the_assistant[1])["type"], json!("chat.message.created"));
    let to_ada = http
        .sent()
        .into_iter()
        .filter(|request| request.url().ends_with("/ada") && is_about_a_message(request))
        .count();
    assert_eq!(to_ada, 1, "Grace's message, not her own");
    Ok(())
}

// The key an author gave a message is theirs: a webhook tells the message to someone else, without it.
#[laravel::test(app = create_app)]
async fn a_webhook_carries_no_key_of_the_author(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    let ada = User::admin("Ada").await?;
    subscribe(ASSISTANT, HOOK).await?;
    let direct = open_direct(ada.member(), ASSISTANT).await?;

    send(
        direct.id,
        ada.member(),
        NewMessage::text(body("Are the invoices paid?")).with_client_ref(ClientRef::parse("web:1")?),
    )
    .await?;

    let told: Vec<Value> = http
        .sent()
        .iter()
        .filter(|request| request.url() == HOOK && is_about_a_message(request))
        .map(payload)
        .collect();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["data"]["message"]["body"], json!("Are the invoices paid?"));
    assert_eq!(told[0]["data"]["message"]["client_ref"], Value::Null);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn being_added_and_taken_out_is_sent_to_the_member_alone(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    let ada = User::admin("Ada").await?;
    subscribe(ASSISTANT, HOOK).await?;
    let group = laravel_rust_chat::create_group(ada.member(), laravel_rust_chat::NewGroup::new()).await?;

    add_members(group.id, ada.member(), [ASSISTANT]).await?;
    remove_member(group.id, ada.member(), ASSISTANT).await?;

    let kinds: Vec<Value> = http
        .sent()
        .iter()
        .map(|request| payload(request)["type"].clone())
        .collect();
    assert_eq!(kinds, [json!("chat.member.added"), json!("chat.member.removed")]);
    let removed = payload(&http.sent()[1]);
    assert_eq!(
        removed["data"],
        json!({ "conversation_id": group.id, "member": { "kind": "agent", "id": 1 } })
    );
    assert_ne!(http.sent()[0].header("webhook-id"), http.sent()[1].header("webhook-id"));
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_endpoint_that_isnt_reached_or_is_busy_is_tried_again_later(app: Application) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    subscribe(ASSISTANT, HOOK).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);

    let unavailable = client::fake().with("hooks.example.com/*", client::response().status(503));
    app.job(delivery.clone()).await.assert_released_after(10.seconds());
    app.job(delivery.clone())
        .attempt(3)
        .await
        .assert_released_after(5.minutes());
    app.job(delivery.clone()).attempt(8).await.assert_failed();
    drop(unavailable);

    let limited = client::fake().with(
        "hooks.example.com/*",
        client::response().status(429).header("retry-after", "30"),
    );
    app.job(delivery.clone()).await.assert_released_after(30.seconds());
    drop(limited);

    let _unreachable = client::fake().with("hooks.example.com/*", client::failed_connection());
    app.job(delivery.clone())
        .attempt(2)
        .await
        .assert_released_after(1.minutes());
    Ok(())
}

#[laravel::test(app = create_app_for_private_networks)]
async fn an_endpoint_that_doesnt_answer_in_time_is_tried_again_later(app: Application) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let silent = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((connection, _)) = listener.accept().await {
            open.push(connection);
        }
    });
    subscribe(ASSISTANT, &format!("http://{address}/hook")).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);

    let started = std::time::Instant::now();
    app.job(delivery).await.assert_released_after(10.seconds());

    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    silent.abort();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_endpoint_that_refuses_is_given_up_on_and_one_that_is_gone_is_told(app: Application) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    subscribe(ASSISTANT, HOOK).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);

    let refusing = client::fake().with("hooks.example.com/*", client::response().status(400));
    app.job(delivery.clone()).await.assert_failed();
    assert_eq!(refusing.sent().len(), 1);
    drop(refusing);

    let _gone = client::fake().with("hooks.example.com/*", client::response().status(410));
    app.job(delivery.clone()).await.assert_succeeded();
    let gone: bool = db::table("webhook_endpoints").value("gone").await?.unwrap();
    assert!(gone);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn nothing_is_sent_into_the_servers_own_network(app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    for url in [
        "https://127.0.0.1/hook",
        "https://2130706433/hook",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.8/hook",
        "https://192.168.1.1/hook",
        "https://[::1]/hook",
        "https://[::ffff:127.0.0.1]/hook",
        "https://[fd00::1]/hook",
        "http://hooks.example.com/hook",
        "https://user:secret@hooks.example.com/hook",
    ] {
        subscribe(ASSISTANT, url).await?;
    }
    let deliveries = a_message_for_the_assistant().await?;

    assert_eq!(deliveries.len(), 10);
    for delivery in deliveries {
        app.job(delivery).await.assert_failed();
    }
    http.assert_nothing_sent();
    Ok(())
}

/// A name is checked when it is resolved, on every connection, so that a name that pointed elsewhere a moment ago
/// can't bring a webhook into the server's own network: `localhost` here, as a rebound name would.
#[laravel::test(app = create_app)]
async fn a_name_that_resolves_into_the_servers_own_network_is_never_connected_to(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    subscribe(ASSISTANT, &format!("https://localhost:{port}/hook")).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);

    app.job(delivery).await.assert_released();

    assert!(
        listener
            .accept()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock),
        "a connection reached the server's own network"
    );
    Ok(())
}

/// A listener on the server's own network that answers every connection with `answer`, and how many it took.
fn listening(answer: String) -> laravel::Result<(u16, Arc<AtomicUsize>)> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::SeqCst);
            let _timeout = stream.set_read_timeout(Some(Duration::from_millis(300)));
            let mut request = [0_u8; 8192];
            let _read = stream.read(&mut request);
            let _answered = stream.write_all(answer.as_bytes());
        }
    });
    Ok((port, connections))
}

#[laravel::test(app = create_app_for_private_networks)]
async fn a_redirect_is_never_followed(app: Application) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (inner, inner_connections) = listening(ok.to_owned())?;
    let (outer, outer_connections) = listening(format!(
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{inner}/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    ))?;
    subscribe(ASSISTANT, &format!("http://127.0.0.1:{outer}/hook")).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);

    app.job(delivery).await.assert_failed();

    assert_eq!(outer_connections.load(Ordering::SeqCst), 1);
    assert_eq!(inner_connections.load(Ordering::SeqCst), 0, "the redirect was followed");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn what_the_member_may_no_longer_read_isnt_sent(app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    let ada = User::admin("Ada").await?;
    subscribe(ASSISTANT, HOOK).await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        laravel_rust_chat::NewGroup::new().with_members([ASSISTANT]),
    )
    .await?;
    let deleted = queued(|| async {
        let sent = send(group.id, ada.member(), NewMessage::text(body("Oops"))).await?;
        delete(sent.message.id, ada.member()).await
    })
    .await?;
    // Sent while the assistant is still a member: only the deletion keeps it back.
    assert_eq!(deleted.len(), 1);
    app.job(deleted[0].clone()).await.assert_succeeded();
    http.assert_not_sent(is_about_a_message);

    let after_leaving = queued(|| async {
        send(group.id, ada.member(), NewMessage::text(body("Secret plans"))).await?;
        remove_member(group.id, ada.member(), ASSISTANT).await
    })
    .await?;

    assert_eq!(after_leaving.len(), 2, "the message and the removal");
    for delivery in after_leaving {
        if delivery.id().starts_with("msg_chat_removed") {
            continue;
        }
        app.job(delivery).await.assert_succeeded();
    }
    http.assert_not_sent(is_about_a_message);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_addition_isnt_told_to_who_left_before_it_was_sent(app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    let ada = User::admin("Ada").await?;
    subscribe(ASSISTANT, HOOK).await?;
    let group = laravel_rust_chat::create_group(ada.member(), laravel_rust_chat::NewGroup::new()).await?;

    let added = queued(|| async {
        add_members(group.id, ada.member(), [ASSISTANT]).await?;
        remove_member(group.id, ada.member(), ASSISTANT).await
    })
    .await?;

    assert_eq!(added.len(), 2, "the addition and the removal");
    for delivery in added {
        app.job(delivery).await.assert_succeeded();
    }
    let kinds: Vec<Value> = http
        .sent()
        .iter()
        .map(|request| payload(request)["type"].clone())
        .collect();
    assert_eq!(kinds, [json!("chat.member.removed")]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn being_added_again_is_told_again_under_a_new_webhook_id(app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    let ada = User::admin("Ada").await?;
    subscribe(ASSISTANT, HOOK).await?;
    let group = laravel_rust_chat::create_group(ada.member(), laravel_rust_chat::NewGroup::new()).await?;

    add_members(group.id, ada.member(), [ASSISTANT]).await?;
    remove_member(group.id, ada.member(), ASSISTANT).await?;
    app.travel(1.seconds());
    add_members(group.id, ada.member(), [ASSISTANT]).await?;

    let added: Vec<String> = http
        .sent()
        .iter()
        .filter(|request| payload(request)["type"] == json!("chat.member.added"))
        .filter_map(|request| request.header("webhook-id").map(str::to_owned))
        .collect();
    assert_eq!(added.len(), 2);
    assert_ne!(added[0], added[1]);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_queued_webhook_names_its_endpoint_and_never_holds_its_secret(_app: Application) -> laravel::Result<()> {
    let _broadcasts = laravel::broadcast::fake();
    subscribe(ASSISTANT, HOOK).await?;

    let deliveries = a_message_for_the_assistant().await?;

    assert_eq!(deliveries.len(), 1);
    let kept = serde_json::to_string(&deliveries[0])?;
    assert!(!kept.contains(SECRET.trim_start_matches("whsec_")), "{kept}");
    assert!(!kept.contains(HOOK), "{kept}");
    assert_eq!(deliveries[0].member(), ASSISTANT);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_webhook_takes_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let _broadcasts = laravel::broadcast::fake();
    subscribe(ASSISTANT, HOOK).await?;
    let delivery = a_message_for_the_assistant().await?.remove(0);
    let statements = crate::common::recording();

    app.job(delivery).await.assert_succeeded();

    let queries = crate::common::queries(&statements);
    // The endpoint from the application, the membership, the message with its reactions and files.
    assert_eq!(queries.len(), 1 + 4, "{queries:#?}");
    Ok(())
}
