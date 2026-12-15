//! Files and voice messages: sent in a form with the message, checked before anything is kept, handed out only to
//! members through an address signed for them, and a voice message written down by the application's service.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatAccount, ConversationId, FILE_TOO_LARGE, MessageTranscribed, TEXT_TURNED_AROUND, TOO_MANY_FILES,
    VOICE_DURATION_INVALID, VOICE_HAS_NO_TEXT, VOICE_NEEDS_ONE_RECORDING, VOICE_NOT_ALLOWED,
};
use serde_json::json;

use crate::common::{count, searches_uncommitted};
use crate::routes::group_with;
use crate::web::{self, HEARD, User, send};

/// The first bytes of what Chrome records: `WebM`, enough for its type to be read from its content.
const WEBM: &[u8] =
    b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x84webm";

/// The first bytes of what Safari records: MP4 with the brand `iso5`.
const MP4: &[u8] = b"\x00\x00\x00\x1cftypiso5\x00\x00\x02\x00iso5iso6mp41\x00\x00\x00\x08free";

/// Sends `files` as `user`, with `fields`, as a browser's form does.
async fn upload(
    app: &Application,
    conversation: ConversationId,
    user: &User,
    files: Vec<Attachment>,
    fields: &[(&str, &str)],
) -> TestResponse {
    let mut request = app
        .post(format!("/chat/conversations/{conversation}/messages"))
        .header("accept", "application/json")
        .acting_as(user);
    for file in files {
        request = request.attach("files[]", file);
    }
    request.form(fields.to_vec()).await
}

#[laravel::test(app = web::create_app)]
async fn files_are_kept_privately_with_the_type_their_content_shows_not_their_name(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let (c, _) = group_with(&ada, &[]).await?;

    let sent = upload(
        &app,
        c,
        &ada,
        vec![
            Attachment::fake_image("plan.png", 4, 4),
            Attachment::from_data(b"<html><script>alert(1)</script></html>".to_vec(), "photo.png"),
        ],
        &[("body", "The plan")],
    )
    .await;

    sent.assert_created()
        .assert_json_path("attachments.0.name", json!("plan.png"))
        .assert_json_path("attachments.0.media_type", json!("image/png"))
        .assert_json_path("attachments.1.media_type", json!("text/html"));
    assert!(sent.json()["attachments"][0].get("path").is_none());
    let paths: Vec<String> = db::table("chat_attachments")
        .order_by(col("id").asc())
        .pluck("path")
        .await?;
    assert_eq!(paths.len(), 2);
    for path in &paths {
        assert!(
            path.starts_with("chat/") && !path.contains("plan") && !path.contains("photo"),
            "{path}"
        );
        assert!(disk.exists(path).await?);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn too_large_too_many_or_badly_named_files_are_refused_before_any_is_kept(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let (c, _) = group_with(&ada, &[]).await?;

    let too_large = upload(&app, c, &ada, vec![Attachment::fake("big.bin", 25 * 1024 + 1)], &[]).await;
    let too_many = upload(
        &app,
        c,
        &ada,
        (0..11).map(|n| Attachment::fake(format!("{n}.bin"), 1)).collect(),
        &[],
    )
    .await;
    let turned = upload(&app, c, &ada, vec![Attachment::fake("cod\u{202e}gnp.exe", 1)], &[]).await;

    too_large.assert_invalid_messages(&[("files", FILE_TOO_LARGE)]);
    too_many.assert_invalid_messages(&[("files", TOO_MANY_FILES)]);
    turned.assert_invalid_messages(&[("files", TEXT_TURNED_AROUND)]);
    assert_eq!(count("chat_messages").await?, 1);
    assert_eq!(count("chat_attachments").await?, 0);
    assert!(!disk.directory_exists("chat").await?);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_file_is_handed_out_to_a_member_through_an_address_signed_for_them(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let outsider = User::using("Outsider").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    let sent = upload(
        &app,
        c,
        &ada,
        vec![
            Attachment::fake_image("plan.png", 4, 4),
            Attachment::from_data(
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>".to_vec(),
                "x.svg",
            ),
        ],
        &[],
    )
    .await;
    let [image, svg] = [0, 1].map(|n| sent.json()["attachments"][n]["id"].as_i64().unwrap());

    let redirect = send(&app, "GET", &format!("/chat/attachments/{image}"), Some(&grace), None).await;
    redirect.assert_redirect();
    let address = redirect.header("location").unwrap().to_owned();
    assert!(
        address.contains("signature=") && address.contains(&format!("/file/{}", grace.id)),
        "{address}"
    );

    let file = app.get(&address).acting_as(&grace).await;
    file.assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header_contains("content-disposition", "inline")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "private, no-store")
        .assert_header_contains("content-security-policy", "sandbox");
    app.get(&address).acting_as(&ada).await.assert_forbidden();
    app.get(address.replace("signature=", "signature=0"))
        .acting_as(&grace)
        .await
        .assert_forbidden();
    send(
        &app,
        "GET",
        &format!("/chat/attachments/{image}"),
        Some(&outsider),
        None,
    )
    .await
    .assert_not_found();

    let svg_address = send(&app, "GET", &format!("/chat/attachments/{svg}"), Some(&grace), None).await;
    app.get(svg_address.header("location").unwrap())
        .acting_as(&grace)
        .await
        .assert_ok()
        .assert_header("content-type", "application/octet-stream")
        .assert_header_contains("content-disposition", "attachment");

    send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{c}/members/{}", grace.member()),
        Some(&grace),
        None,
    )
    .await
    .assert_no_content();
    app.get(&address).acting_as(&grace).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn deleting_a_message_deletes_its_files(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let (c, _) = group_with(&ada, &[]).await?;
    let sent = upload(&app, c, &ada, vec![Attachment::fake_image("plan.png", 4, 4)], &[]).await;
    let id = sent.json()["id"].as_i64().unwrap();
    let path: Option<String> = db::table("chat_attachments").value("path").await?;
    let path = path.unwrap();
    assert!(disk.exists(&path).await?);

    send(&app, "DELETE", &format!("/chat/messages/{id}"), Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(count("chat_attachments").await?, 0);
    assert!(disk.missing(&path).await?);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_voice_message_is_one_recording_written_down_after_it_is_sent(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    let chrome = || Attachment::from_data(WEBM.to_vec(), "voice.webm");

    let refused = upload(&app, c, &grace, vec![chrome()], &[("voice", "1")]).await;
    let two = upload(&app, c, &ada, vec![chrome(), chrome()], &[("voice", "1")]).await;
    let with_text = upload(&app, c, &ada, vec![chrome()], &[("voice", "1"), ("body", "<@all>")]).await;
    let picture = upload(
        &app,
        c,
        &ada,
        vec![Attachment::fake_image("voice.png", 4, 4)],
        &[("voice", "1")],
    )
    .await;
    let from_chrome = upload(&app, c, &ada, vec![chrome()], &[("voice", "1")]).await;
    let from_safari = upload(
        &app,
        c,
        &ada,
        vec![Attachment::from_data(MP4.to_vec(), "voice.mp4")],
        &[("voice", "1")],
    )
    .await;

    refused
        .assert_forbidden()
        .assert_json_path("message", json!(VOICE_NOT_ALLOWED));
    two.assert_invalid_messages(&[("files", VOICE_NEEDS_ONE_RECORDING)]);
    with_text.assert_invalid_messages(&[("body", VOICE_HAS_NO_TEXT)]);
    picture.assert_invalid_messages(&[("files", VOICE_NEEDS_ONE_RECORDING)]);
    from_chrome
        .assert_created()
        .assert_json_path("kind", json!("voice"))
        .assert_json_path("body", json!(null))
        .assert_json_path("attachments.0.media_type", json!("video/webm"));
    from_safari
        .assert_created()
        .assert_json_path("attachments.0.media_type", json!("video/mp4"));
    assert_eq!(
        count("chat_messages").await?,
        3,
        "the first message and the two recordings"
    );
    let transcripts = db::table("chat_attachments")
        .filter(col("transcript").eq(HEARD))
        .count()
        .await?;
    assert_eq!(transcripts, 2);
    let members = [ada.id, grace.id].map(|id| format!("private-chat.members.person.{id}"));
    broadcasts.assert_broadcasted_where::<MessageTranscribed>(|event| {
        event.channels == members
            && event.payload["message_id"] == from_chrome.json()["id"]
            && event.payload["transcript"] == HEARD
    });
    send(
        &app,
        "PUT",
        &format!("/chat/messages/{}", from_chrome.json()["id"]),
        Some(&ada),
        Some(json!({ "body": "Now with text" })),
    )
    .await
    .assert_invalid_messages(&[("body", VOICE_HAS_NO_TEXT)]);
    let recording = from_chrome.json()["attachments"][0]["id"].clone();
    let played = send(
        &app,
        "GET",
        &format!("/chat/attachments/{recording}"),
        Some(&grace),
        None,
    )
    .await;
    app.get(played.header("location").unwrap())
        .acting_as(&grace)
        .await
        .assert_ok()
        .assert_header("content-type", "video/webm")
        .assert_header_contains("content-disposition", "inline");
    if searches_uncommitted() {
        let found = send(&app, "GET", "/chat/search?q=bezahlt", Some(&grace), None).await;
        assert_eq!(found.json()["messages"][0]["id"], from_safari.json()["id"]);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_voice_message_keeps_how_long_it_is_of_at_most_an_hour(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let (c, _) = group_with(&ada, &[]).await?;
    let chrome = || Attachment::from_data(WEBM.to_vec(), "voice.webm");
    let voice = |ms: &'static str| [("voice", "1"), ("duration_ms", ms)];

    let no_time = upload(&app, c, &ada, vec![chrome()], &voice("0")).await;
    let too_long = upload(&app, c, &ada, vec![chrome()], &voice("3600001")).await;
    let not_voice = upload(&app, c, &ada, vec![chrome()], &[("duration_ms", "7250")]).await;
    assert_eq!(count("chat_attachments").await?, 0);
    let unmeasured = upload(&app, c, &ada, vec![chrome()], &[("voice", "1")]).await;
    let measured = upload(&app, c, &ada, vec![chrome()], &voice("3600000")).await;

    for wrong in [no_time, too_long, not_voice] {
        wrong.assert_invalid_messages(&[("duration_ms", VOICE_DURATION_INVALID)]);
    }
    unmeasured
        .assert_created()
        .assert_json_path("attachments.0.duration_ms", json!(null));
    measured
        .assert_created()
        .assert_json_path("attachments.0.duration_ms", json!(3_600_000));
    let kept: Option<i64> = db::table("chat_attachments")
        .filter(col("message_id").eq(measured.json()["id"].as_i64()))
        .value("duration_ms")
        .await?;
    assert_eq!(kept, Some(3_600_000));
    Ok(())
}
