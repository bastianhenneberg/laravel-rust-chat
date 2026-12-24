//! The package's messages in the application's language, with the German it brings.

use laravel::broadcast;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::routes::group_with;
use crate::web::mcp::{self, refused, rpc, token};
use crate::web::{User, send};

#[laravel::test(app = mcp::german)]
async fn a_german_application_answers_in_german(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let (c, m) = group_with(&ada, &[&grace]).await?;
    let only_the_author = "Nur wer sie geschrieben hat, kann eine Nachricht ändern oder löschen.";

    send(
        &app,
        "PUT",
        &format!("/chat/messages/{m}"),
        Some(&grace),
        Some(json!({ "body": "Mine" })),
    )
    .await
    .assert_forbidden()
    .assert_json_path("message", only_the_author);
    send(
        &app,
        "POST",
        &format!("/chat/conversations/{c}/messages"),
        Some(&ada),
        Some(json!({ "body": "[Plan](ftp://example.com/plan.pdf)" })),
    )
    .await
    .assert_unprocessable()
    .assert_json_path("errors.body.0", "Links beginnen mit http://, https:// oder mailto:.");

    let tools = rpc(&app, &token(&ada).await?, "tools/list", json!({})).await.json();
    let unread = tools["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "chat_unread"));
    assert_eq!(
        unread.map(|tool| &tool["description"]),
        Some(&json!(
            "Zählt die Nachrichten und Erwähnungen, die du nicht gelesen hast."
        ))
    );
    let edited = json!({ "conversation": c.get(), "message": m.get(), "body": "Mine" });
    assert_eq!(
        refused(&app, &token(&grace).await?, "chat_message_edit", edited).await,
        only_the_author
    );
    Ok(())
}
