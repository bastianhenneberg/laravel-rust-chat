//! What the database itself refuses, for a row written past the package's functions.

use laravel::db::{self, Values, values};
use laravel::testing::prelude::*;
use laravel_rust_chat::open_direct;

use crate::common::{self, ADA, GRACE};

fn conversation(kind: &str, direct_key: Option<&str>) -> Values {
    values! {
        kind: kind,
        direct_key: direct_key,
        last_activity_at: laravel::now(),
        created_at: laravel::now(),
        updated_at: laravel::now(),
    }
}

#[laravel::test(app = common::create_app)]
async fn a_conversation_row_keeps_to_its_kind(_app: Application) -> laravel::Result<()> {
    db::table("chat_conversations")
        .insert(conversation("group", None))
        .await?;

    for row in [
        conversation("robot", None),
        conversation("direct", None),
        conversation("group", Some("p:1/p:2")),
    ] {
        let refused = db::table("chat_conversations").insert(row).await.unwrap_err();
        assert!(refused.to_string().contains("chat_conversations_"), "{refused}");
    }
    assert_eq!(db::table("chat_conversations").count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_deleted_message_row_has_no_text(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let message = |body: Option<&'static str>, deleted: bool| {
        values! {
            conversation_id: direct.id,
            author_kind: "person",
            author_id: 1,
            kind: "text",
            body: body,
            deleted_at: deleted.then(laravel::now),
            created_at: laravel::now(),
        }
    };
    db::table("chat_messages").insert(message(Some("Hi"), false)).await?;
    db::table("chat_messages").insert(message(None, false)).await?;
    db::table("chat_messages").insert(message(None, true)).await?;

    let refused = db::table("chat_messages")
        .insert(message(Some("Hi"), true))
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("chat_messages_body_check"), "{refused}");
    assert_eq!(db::table("chat_messages").count().await?, 3);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_member_never_has_more_unread_mentions_than_messages_and_replies(_app: Application) -> laravel::Result<()> {
    open_direct(ADA, GRACE).await?;

    let refused = db::table("chat_members")
        .update(values! { unread_count: 1, unread_replies: 1, unread_mentions: 3 })
        .await
        .unwrap_err();

    assert!(refused.to_string().contains("chat_members_"), "{refused}");
    Ok(())
}
