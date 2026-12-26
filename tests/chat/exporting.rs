//! A member's export of their own data: their messages and files, where they were mentioned without who mentioned
//! them, and nothing of others; as one ZIP archive, through a page, an MCP tool and the console.

use std::io::{Cursor, Read};
use std::pin::pin;

use laravel::broadcast;
#[cfg(feature = "mcp")]
use laravel::db::{self, col, values};
use laravel::event;
use laravel::storage;
use laravel::stream::StreamExt;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Availability, ChatAccount, ChatExported, Emoji, Export, FileName, NewAttachment, NewMessage, Status, bookmark,
    delete, export, react, send, set_status,
};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::ARGUMENT_UNKNOWN;
use serde_json::{Value, json};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, said};
use crate::routes::group_with;
#[cfg(feature = "mcp")]
use crate::web::mcp::{self, FORBIDDEN, done, invalid, refused, token};
use crate::web::{self, User};

/// The archive `export` writes, read back.
async fn unzipped(export: Export) -> laravel::Result<zip::ZipArchive<Cursor<Vec<u8>>>> {
    let mut bytes = Vec::new();
    let mut chunks = pin!(export.into_zip());
    while let Some(chunk) = chunks.next().await {
        bytes.extend(chunk?);
    }
    Ok(zip::ZipArchive::new(Cursor::new(bytes))?)
}

/// The names of the files in `archive`, in their order.
fn names(archive: &zip::ZipArchive<Cursor<Vec<u8>>>) -> laravel::Result<Vec<String>> {
    archive.file_names().map(|name| Ok(name?.into_owned())).collect()
}

/// The contents of the file `name` in `archive`.
fn entry(archive: &mut zip::ZipArchive<Cursor<Vec<u8>>>, name: &str) -> laravel::Result<Vec<u8>> {
    let mut contents = Vec::new();
    archive.by_name(name)?.read_to_end(&mut contents)?;
    Ok(contents)
}

#[laravel::test(app = common::create_app)]
async fn an_export_holds_their_own_data_and_of_others_only_what_mentions_them(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    disk.put("chat/plan.pdf", b"%PDF".to_vec()).await?;
    let group = group_of(&[GRACE, ALAN]).await?;
    let file = NewAttachment::stored(
        "local",
        "chat/plan.pdf",
        FileName::parse("plan.pdf")?,
        "application/pdf",
        4,
    );
    let mine = send(
        group.id,
        GRACE,
        NewMessage::text(body("The plan")).with_attachments(vec![file]),
    )
    .await?
    .message;
    let regretted = said(group.id, GRACE, "Wrong room").await?;
    delete(regretted.id, GRACE).await?;
    let mention = said(group.id, ADA, "<@p:2> please look").await?;
    let withdrawn = said(group.id, ADA, "<@p:2> never mind").await?;
    delete(withdrawn.id, ADA).await?;
    said(group.id, ALAN, "Alan's own thoughts").await?;
    react(mention.id, GRACE, Emoji::parse("👍")?).await?;
    react(mention.id, ALAN, Emoji::parse("🎉")?).await?;
    bookmark(mention.id, GRACE).await?;
    set_status(GRACE, Status::new(Availability::Busy)).await?;
    let events = event::fake().only::<ChatExported>();

    let exported = export(GRACE).await?;
    let json = serde_json::to_value(&exported)?;

    assert_eq!(json["member"], json!({ "kind": "person", "id": 2 }));
    assert_eq!(json["conversations"].as_array().map(Vec::len), Some(1));
    assert_eq!(json["conversations"][0]["role"], json!("member"));
    assert_eq!(
        json["messages"].as_array().map(Vec::len),
        Some(1),
        "not the deleted one"
    );
    assert_eq!(json["messages"][0]["id"], json!(mine.id));
    assert_eq!(json["messages"][0]["body"], json!("The plan"));
    let path = json["messages"][0]["files"][0]["path"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(path.starts_with("files/") && path.ends_with("-plan.pdf"), "{path}");
    assert_eq!(
        json["mentions"],
        json!([{
            "message_id": mention.id,
            "conversation_id": group.id,
            "body": "<@p:2> please look",
            "created_at": json["mentions"][0]["created_at"],
        }]),
        "without who mentioned them"
    );
    assert_eq!(json["reactions"].as_array().map(Vec::len), Some(1));
    assert_eq!(json["reactions"][0]["emoji"], json!("👍"));
    assert_eq!(json["bookmarks"][0]["message_id"], json!(mention.id));
    assert_eq!(json["status"]["availability"], json!("busy"));
    let text = json.to_string();
    for of_others in [
        "Alan's own thoughts",
        "🎉",
        "Wrong room",
        r#"{"kind":"person","id":1}"#,
        r#"{"kind":"person","id":3}"#,
    ] {
        assert!(!text.contains(of_others), "{of_others} in {text}");
    }
    events.assert_dispatched_times::<ChatExported>(1);
    events.assert_dispatched_where::<ChatExported>(|event| {
        event.member == GRACE && !event.on_the_console && event.messages == 1 && event.files == 1
    });

    let mut archive = unzipped(exported).await?;
    assert_eq!(names(&archive)?, ["export.json".to_owned(), path.clone()]);
    assert_eq!(entry(&mut archive, &path)?, b"%PDF");
    let document: Value = serde_json::from_slice(&entry(&mut archive, "export.json")?)?;
    assert_eq!(document, json);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn someone_who_never_chatted_gets_an_empty_export(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<ChatExported>();

    let exported = export(GRACE).await?;

    assert!(exported.conversations.is_empty() && exported.messages.is_empty() && exported.mentions.is_empty());
    assert!(exported.status.is_none());
    let mut archive = unzipped(exported).await?;
    assert_eq!(names(&archive)?, ["export.json"]);
    assert!(entry(&mut archive, "export.json")?.starts_with(b"{"));
    events.assert_dispatched_times::<ChatExported>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_user_downloads_their_export_as_one_archive(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let using = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&using]).await?;
    said(c, using.member(), "Grace was here").await?;
    let events = event::fake().only::<ChatExported>();

    app.get("/chat/export").acting_as(&using).await.assert_forbidden();
    events.assert_not_dispatched::<ChatExported>();

    let response = app.get("/chat/export").acting_as(&ada).await;

    response.assert_ok();
    response.assert_download(&format!("chat-export-{}.zip", laravel::now().strftime("%Y-%m-%d")));
    assert!(response.text().starts_with("PK"), "a ZIP archive");
    events.assert_dispatched_where::<ChatExported>(|event| {
        event.member == ada.member() && !event.on_the_console && event.messages == 1
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_console_writes_a_persons_export_to_a_file(app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    said(group.id, GRACE, "Before I left").await?;
    let events = event::fake().only::<ChatExported>();
    let folder = std::env::temp_dir().join(format!("chat-export-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let to = folder.join("grace.zip");
    let _ = std::fs::remove_file(&to);

    app.command_args(["chat:export", "--person", "2", "--to", to.to_str().unwrap_or_default()])
        .await
        .assert_successful()
        .assert_error_output_contains("Wrote the chat export of p:2");
    app.command_args(["chat:export", "--person", "2", "--to", to.to_str().unwrap_or_default()])
        .await
        .assert_failed();

    let mut archive = zip::ZipArchive::new(Cursor::new(std::fs::read(&to)?))?;
    let document: Value = serde_json::from_slice(&entry(&mut archive, "export.json")?)?;
    assert_eq!(document["messages"][0]["body"], json!("Before I left"));
    events.assert_dispatched_where::<ChatExported>(|event| event.member == GRACE && event.on_the_console);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = mcp::create_app)]
async fn the_tool_exports_only_the_holders_data_with_an_address_of_the_archive(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let (c, _) = group_with(&ada, &[&grace]).await?;
    said(c, grace.member(), "Grace was here").await?;
    let events = event::fake().only::<ChatExported>();

    assert_eq!(
        refused(&app, &token(&grace).await?, "chat_export", json!({})).await,
        FORBIDDEN
    );
    // No argument names whose data it is: asking for someone else's is refused.
    assert_eq!(
        invalid(&app, &token(&ada).await?, "chat_export", json!({ "member": "p:2" })).await,
        json!({ "member": [ARGUMENT_UNKNOWN] })
    );
    events.assert_not_dispatched::<ChatExported>();

    let answer = done(&app, &token(&ada).await?, "chat_export", json!({})).await;

    assert_eq!(answer["export"]["member"], json!({ "kind": "person", "id": ada.id }));
    assert_eq!(answer["export"]["messages"][0]["body"], json!("Hello"));
    assert_eq!(answer["expires_in_seconds"], json!(300));
    let url = answer["download_url"].as_str().unwrap_or_default();
    let path = url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..]));
    let path = path.unwrap_or_default().to_owned();
    app.get(&path)
        .await
        .assert_ok()
        .assert_download(&format!("chat-export-{}.zip", laravel::now().strftime("%Y-%m-%d")));
    app.get(path.replace(&format!("/{}?", ada.in_address()), &format!("/{}?", grace.in_address())))
        .await
        .assert_forbidden();
    db::table("users")
        .filter(col("id").eq(ada.id))
        .update(values! { abilities: "Use" })
        .await?;
    app.get(&path).await.assert_forbidden();
    events.assert_dispatched_times::<ChatExported>(2);
    Ok(())
}
