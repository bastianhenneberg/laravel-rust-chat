//! The chat's tools for MCP clients: each asks for the holder's rights, then for the membership, then for its
//! arguments, and does what its route does, for the same member.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::event;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    CHANNEL_STAYS_ARCHIVED, ChatAbility, ChatAccount, ChatExported, Context, ConversationId, FileName,
    MENTION_EVERYONE_NOT_ALLOWED, MessageAppended, MessageDeleted, MessageId, NewAttachment, NewChannel, NewMessage,
    ONLY_OWNERS, ONLY_THE_AUTHOR, Page, Typing, VOICE_NOT_ALLOWED, add_members, archive_context, open_channel, send,
};
use laravel_rust_mcp_access::ARGUMENT_UNKNOWN;
use serde_json::{Value, json};

use crate::common::{body, count, unread};
use crate::routes::group_with;
use crate::web::mcp::{
    FORBIDDEN, NOT_FOUND, call, call_as_agent, create_app, done, invalid, reading_token, refused,
    refusing_once_deleted, rpc, token,
};
use crate::web::{ASSISTANT, OPEN_PROJECT, User};

/// What the tools name: a group of Ada and Grace, Ada's first message in it with a file, and the channel of the
/// project everyone takes part in.
struct Chat {
    conversation: ConversationId,
    message: MessageId,
    attachment: i64,
    channel: ConversationId,
}

impl Chat {
    async fn of(ada: &User, grace: &User) -> laravel::Result<Self> {
        let (conversation, _) = group_with(ada, &[grace]).await?;
        let file = NewAttachment::stored(
            "local",
            "chat/plan.pdf",
            FileName::parse("plan.pdf")?,
            "application/pdf",
            4,
        );
        let sent = send(
            conversation,
            ada.member(),
            NewMessage::text(body("The plan")).with_attachments(vec![file]),
        )
        .await?;
        let attachment: i64 = db::table("chat_attachments").value("id").await?.unwrap();
        let channel = laravel_rust_chat::open_channel(
            ada.member(),
            laravel_rust_chat::NewChannel::of(laravel_rust_chat::Context::new("project", OPEN_PROJECT)?),
        )
        .await?;
        Ok(Self {
            conversation,
            message: sent.message.id,
            attachment,
            channel: channel.id,
        })
    }

    /// Each tool with arguments that do what it does, as Ada.
    fn calls(&self, alan: &User) -> Vec<(&'static str, Value)> {
        let c = self.conversation.get();
        let m = self.message.get();
        vec![
            ("chat_conversations_list", json!({})),
            ("chat_conversation_get", json!({ "conversation": c })),
            ("chat_messages_list", json!({ "conversation": c })),
            ("chat_thread_get", json!({ "conversation": c, "message": m })),
            ("chat_pins_list", json!({ "conversation": c })),
            ("chat_bookmarks_list", json!({})),
            ("chat_search", json!({ "q": "plan" })),
            ("chat_unread", json!({})),
            ("chat_people", json!({ "q": "Person" })),
            (
                "chat_attachment_get",
                json!({ "conversation": c, "attachment": self.attachment }),
            ),
            ("chat_attachment_upload_url", json!({ "conversation": c })),
            ("chat_direct_open", json!({ "member": alan.member().to_string() })),
            ("chat_group_create", json!({ "title": "Launch" })),
            ("chat_channel_open", json!({ "title": "Team" })),
            ("chat_channel_join", json!({ "conversation": self.channel.get() })),
            (
                "chat_members_add",
                json!({ "conversation": c, "members": [alan.member().to_string()] }),
            ),
            (
                "chat_member_remove",
                json!({ "conversation": c, "member": alan.member().to_string() }),
            ),
            (
                "chat_preferences_set",
                json!({ "conversation": c, "notify": "mentions" }),
            ),
            ("chat_read_mark", json!({ "conversation": c, "up_to": m })),
            ("chat_typing", json!({ "conversation": c })),
            ("chat_message_send", json!({ "conversation": c, "body": "Hello" })),
            ("chat_draft_save", json!({ "conversation": c, "draft": "Later" })),
            (
                "chat_message_append",
                json!({ "conversation": c, "message": m, "text": " v2" }),
            ),
            (
                "chat_message_edit",
                json!({ "conversation": c, "message": m, "body": "The new plan" }),
            ),
            ("chat_react", json!({ "conversation": c, "message": m, "emoji": "👍" })),
            (
                "chat_unreact",
                json!({ "conversation": c, "message": m, "emoji": "👍" }),
            ),
            ("chat_pin", json!({ "conversation": c, "message": m })),
            ("chat_unpin", json!({ "conversation": c, "message": m })),
            ("chat_bookmark", json!({ "conversation": c, "message": m })),
            ("chat_unbookmark", json!({ "conversation": c, "message": m })),
            ("chat_message_delete", json!({ "conversation": c, "message": m })),
            ("chat_status_clear", json!({})),
            ("chat_status_set", json!({ "availability": "busy", "note": "Workshop" })),
            ("chat_conversation_archive", json!({ "conversation": c })),
            ("chat_conversation_unarchive", json!({ "conversation": c })),
            ("chat_export", json!({})),
        ]
    }

    /// Each tool that reads arguments beyond its keys, with arguments it refuses, and the field it names.
    fn invalid_calls(&self) -> Vec<(&'static str, Value, &'static str)> {
        let c = self.conversation.get();
        let m = self.message.get();
        vec![
            ("chat_conversations_list", json!({ "after": "x" }), "after"),
            (
                "chat_messages_list",
                json!({ "conversation": c, "before": "x" }),
                "before",
            ),
            ("chat_bookmarks_list", json!({ "before": "x" }), "before"),
            ("chat_search", json!({ "q": "" }), "q"),
            ("chat_people", json!({}), "q"),
            ("chat_direct_open", json!({ "member": "nobody" }), "member"),
            ("chat_group_create", json!({ "title": "x".repeat(121) }), "title"),
            ("chat_channel_open", json!({ "title": "x".repeat(121) }), "title"),
            (
                "chat_members_add",
                json!({ "conversation": c, "members": ["nobody"] }),
                "members",
            ),
            (
                "chat_member_remove",
                json!({ "conversation": c, "member": "nobody" }),
                "member",
            ),
            (
                "chat_preferences_set",
                json!({ "conversation": c, "notify": "loud" }),
                "notify",
            ),
            ("chat_draft_save", json!({ "conversation": c, "draft": 3 }), "draft"),
            ("chat_read_mark", json!({ "conversation": c }), "up_to"),
            ("chat_message_send", json!({ "conversation": c }), "body"),
            (
                "chat_message_append",
                json!({ "conversation": c, "message": m }),
                "text",
            ),
            (
                "chat_message_edit",
                json!({ "conversation": c, "message": m, "body": "" }),
                "body",
            ),
            (
                "chat_react",
                json!({ "conversation": c, "message": m, "emoji": "not one" }),
                "emoji",
            ),
            ("chat_status_set", json!({ "availability": "asleep" }), "availability"),
            (
                "chat_status_set",
                json!({ "availability": "away", "note": "back \u{202e}yadnom" }),
                "note",
            ),
            (
                "chat_status_set",
                json!({ "availability": "away", "until": "2001-01-01T00:00:00Z" }),
                "until",
            ),
        ]
    }
}

/// How many rows the chat's tables hold, to see that a refused call changed nothing.
async fn rows() -> laravel::Result<Vec<u64>> {
    let mut rows = Vec::new();
    for table in [
        "chat_conversations",
        "chat_members",
        "chat_messages",
        "chat_reactions",
        "chat_pins",
        "chat_bookmarks",
        "chat_attachments",
        "chat_statuses",
    ] {
        rows.push(count(table).await?);
    }
    Ok(rows)
}

/// Waits out the limit of fifty calls a minute that MCP sets each holder, after every twentieth.
fn pace(app: &Application, calls: &mut u32) {
    *calls += 1;
    if calls.is_multiple_of(20) {
        app.travel(61.seconds());
    }
}

/// `url` with the account it was signed for changed from `from` to `to`.
fn forged(url: &str, from: &User, to: &User) -> String {
    let changed = url.replace(&format!("/{}?", from.in_address()), &format!("/{}?", to.in_address()));
    assert_ne!(changed, url, "{url}");
    changed
}

/// The arguments of a call with every value that isn't a key of the conversation, message or file made unreadable.
fn unreadable(arguments: &Value) -> Value {
    let mut arguments = arguments.clone();
    if let Some(fields) = arguments.as_object_mut() {
        for (name, value) in fields.iter_mut() {
            if !["conversation", "message", "attachment"].contains(&name.as_str()) {
                *value = json!({ "not": "readable" });
            }
        }
        fields.insert("unknown".to_owned(), json!(true));
    }
    arguments
}

// A misspelled field would otherwise report a change that never happened.
#[laravel::test(app = create_app)]
async fn every_tool_refuses_a_field_it_does_not_know_by_its_name_and_does_nothing(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let events = event::fake().only::<ChatExported>();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    // Each tool could do its part: who is taken out is there.
    add_members(chat.conversation, ada.member(), [alan.member()]).await?;
    let writing = token(&ada).await?;
    let before = rows().await?;
    let shown = laravel_rust_chat::messages(chat.conversation, ada.member(), Page::Latest)
        .await?
        .messages;
    let mut calls = 0;

    for (tool, mut arguments) in chat.calls(&alan) {
        arguments["titel"] = json!("Launch");
        pace(&app, &mut calls);
        assert_eq!(
            invalid(&app, &writing, tool, arguments).await,
            json!({ "titel": [ARGUMENT_UNKNOWN] }),
            "{tool}"
        );
    }

    assert_eq!(rows().await?, before);
    assert_eq!(
        laravel_rust_chat::messages(chat.conversation, ada.member(), Page::Latest)
            .await?
            .messages,
        shown
    );
    broadcasts.assert_not_broadcasted::<Typing>();
    events.assert_not_dispatched::<ChatExported>();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn every_tool_is_offered_and_a_reading_token_gets_only_those_that_read(app: Application) -> laravel::Result<()> {
    let ada = User::admin("Ada").await?;
    let writing = token(&ada).await?;
    let reading = reading_token(&ada).await?;

    let all = rpc(&app, &writing, "tools/list", json!({})).await.json();
    let german: serde_json::Map<String, Value> = serde_json::from_str(include_str!("../../lang/de.json"))?;
    let read = rpc(&app, &reading, "tools/list", json!({})).await.json();

    let names = |listed: &Value| -> Vec<String> {
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&all).len(), 37);
    assert_eq!(
        names(&read),
        [
            "chat_conversations_list",
            "chat_conversation_get",
            "chat_messages_list",
            "chat_thread_get",
            "chat_pins_list",
            "chat_bookmarks_list",
            "chat_search",
            "chat_unread",
            "chat_people",
            "chat_attachment_get",
            "chat_export",
        ]
    );
    for tool in all["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], json!("object"), "{}", tool["name"]);
        assert_eq!(
            tool["inputSchema"]["additionalProperties"],
            json!(false),
            "{}",
            tool["name"]
        );
        let description = tool["description"].as_str().unwrap();
        assert!(german.contains_key(description), "{}", tool["name"]);
    }
    Ok(())
}

#[laravel::test(app = create_app)]
async fn without_a_token_nothing_is_called(app: Application) -> laravel::Result<()> {
    let response = rpc(
        &app,
        "cht_not-a-token",
        "tools/call",
        json!({ "name": "chat_unread", "arguments": {} }),
    )
    .await;

    response.assert_unauthorized();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_may_not_use_the_chat_is_refused_by_every_tool_before_its_arguments(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let nobody = User::may_do("Nobody", &[]).await?;
    let robot = User::admin("Robot").await?;
    let before = rows().await?;
    let mut calls = 0;

    for user in [&nobody, &robot] {
        let token = token(user).await?;
        for (tool, arguments) in chat.calls(&alan) {
            assert_eq!(
                refused(&app, &token, tool, arguments.clone()).await,
                FORBIDDEN,
                "{tool}"
            );
            assert_eq!(
                refused(&app, &token, tool, unreadable(&arguments)).await,
                FORBIDDEN,
                "{tool}"
            );
            pace(&app, &mut calls);
        }
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

/// An agent at one of the application's MCP entrances, which comes without a token: not the chat's own agents.
#[laravel::test(app = create_app)]
async fn an_entrances_agent_acts_only_as_far_as_its_person_and_its_access_may(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let nobody = User::may_do("Nobody", &[]).await?.id.to_string();
    let before = rows().await?;
    let mut calls = 0;

    for (tool, arguments) in chat.calls(&alan) {
        let answer = call_as_agent(&app, &nobody, tool, arguments).await;
        assert_eq!(
            answer["result"]["content"][0]["text"],
            json!(FORBIDDEN),
            "{tool}: {answer}"
        );
        pace(&app, &mut calls);
    }
    let hello = json!({ "conversation": chat.conversation, "body": "From the agent" });
    let reading = call_as_agent(&app, &format!("{};read", grace.id), "chat_message_send", hello.clone()).await;
    assert_eq!(
        reading["error"]["message"],
        json!("Unknown tool: chat_message_send"),
        "{reading}"
    );
    assert_eq!(rows().await?, before);

    let sent = call_as_agent(&app, &grace.id.to_string(), "chat_message_send", hello).await;
    assert_eq!(sent["result"]["isError"], json!(false), "{sent}");
    let author: Option<(String, i64)> = db::table("chat_messages")
        .filter(col("body").eq("From the agent"))
        .select(["author_kind", "author_id"])
        .first()
        .await?;
    assert_eq!(author, Some(("person".to_owned(), grace.id)));

    Ok(())
}

#[laravel::test(app = create_app)]
async fn groups_and_channels_need_their_own_right(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let grace = User::using("Grace").await?;
    let token = token(&grace).await?;

    let group = refused(&app, &token, "chat_group_create", json!({ "title": 7 })).await;
    let channel = refused(&app, &token, "chat_channel_open", json!({ "title": 7 })).await;

    assert_eq!((group.as_str(), channel.as_str()), (FORBIDDEN, FORBIDDEN));
    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_isnt_a_member_finds_nothing_before_their_arguments_are_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&alan).await?;
    let before = rows().await?;
    let mut calls = 0;

    for (tool, arguments) in chat.calls(&alan) {
        if arguments.get("conversation").is_none() || tool == "chat_channel_join" {
            continue;
        }
        assert_eq!(
            refused(&app, &token, tool, arguments.clone()).await,
            NOT_FOUND,
            "{tool}"
        );
        assert_eq!(
            refused(&app, &token, tool, unreadable(&arguments)).await,
            NOT_FOUND,
            "{tool}"
        );
        pace(&app, &mut calls);
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_message_or_file_is_named_with_its_own_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let (elsewhere, _) = group_with(&ada, &[]).await?;
    let token = token(&ada).await?;
    let before = rows().await?;

    for (tool, mut arguments) in chat.calls(&alan) {
        if arguments.get("message").is_none() && arguments.get("attachment").is_none() {
            continue;
        }
        arguments["conversation"] = json!(elsewhere.get());
        assert_eq!(refused(&app, &token, tool, arguments).await, NOT_FOUND, "{tool}");
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn invalid_arguments_are_refused_by_field(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&ada).await?;
    let before = rows().await?;

    for (tool, arguments, field) in chat.invalid_calls() {
        let errors = invalid(&app, &token, tool, arguments).await;
        assert!(errors[field][0].is_string(), "{tool}: {errors}");
    }
    for tool in [
        "chat_conversation_get",
        "chat_message_send",
        "chat_pin",
        "chat_conversation_archive",
        "chat_conversation_unarchive",
        "chat_conversation_delete",
    ] {
        let errors = invalid(&app, &token, tool, json!({ "conversation": "first" })).await;
        assert!(errors["conversation"][0].is_string(), "{tool}: {errors}");
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn every_tool_does_what_its_route_does(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let alan = User::admin("Alan").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&ada).await?;

    for (tool, arguments) in chat.calls(&alan) {
        let result = call(&app, &token, tool, arguments).await;
        assert_eq!(result["isError"], json!(false), "{tool}: {result}");
        assert!(result["structuredContent"].is_object(), "{tool}: {result}");
    }

    let c = chat.conversation;
    let conversations: i64 = db::table("chat_conversations").count().await?.try_into().unwrap();
    assert_eq!(
        conversations, 5,
        "the group, the channel, a direct, a group and a channel"
    );
    let message: (Option<String>, Option<laravel::time::Timestamp>) = db::table("chat_messages")
        .filter(col("id").eq(chat.message))
        .select(["body", "deleted_at"])
        .first()
        .await?
        .unwrap();
    assert!(message.0.is_none() && message.1.is_some(), "deleted last: {message:?}");
    let hello: u64 = db::table("chat_messages")
        .filter(col("conversation_id").eq(c))
        .filter(col("body").eq("Hello"))
        .count()
        .await?;
    assert_eq!(hello, 2, "the first message of the group, and the one sent");
    let alan_left: bool = db::table("chat_members")
        .filter(col("conversation_id").eq(c))
        .filter(col("member_id").eq(alan.id))
        .filter(col("left_at").is_not_null())
        .exists()
        .await?;
    assert!(alan_left, "added, then taken out");
    let (notify, draft): (String, Option<String>) = db::table("chat_members")
        .filter(col("conversation_id").eq(c))
        .filter(col("member_id").eq(ada.id))
        .filter(col("member_kind").eq("person"))
        .select(["notify", "draft"])
        .first()
        .await?
        .unwrap();
    assert_eq!((notify.as_str(), draft.as_deref()), ("mentions", Some("Later")));
    assert_eq!(
        (
            count("chat_reactions").await?,
            count("chat_pins").await?,
            count("chat_bookmarks").await?
        ),
        (0, 0, 0)
    );
    let grace_joined: bool = db::table("chat_members")
        .filter(col("conversation_id").eq(chat.channel))
        .filter(col("member_id").eq(ada.id))
        .exists()
        .await?;
    assert!(grace_joined);
    let status: (String, Option<String>) = db::table("chat_statuses")
        .filter(col("member_id").eq(ada.id))
        .select(["availability", "note"])
        .first()
        .await?
        .unwrap();
    assert_eq!(
        status,
        ("busy".to_owned(), Some("Workshop".to_owned())),
        "taken away, then set"
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_agent_answers_as_itself_and_streams_its_answer(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let assistant = User::using("Assistant").await?;
    let direct = laravel_rust_chat::open_direct(ada.member(), ASSISTANT).await?;
    let token = token(&assistant).await?;
    let c = direct.id.get();

    let sent = done(
        &app,
        &token,
        "chat_message_send",
        json!({ "conversation": c, "body": "Let me", "client_ref": "answer-1" }),
    )
    .await;
    let m = sent["message"]["id"].as_i64().unwrap();
    for part in [" look", " that up."] {
        done(
            &app,
            &token,
            "chat_message_append",
            json!({ "conversation": c, "message": m, "text": part }),
        )
        .await;
    }
    let again = done(
        &app,
        &token,
        "chat_message_send",
        json!({ "conversation": c, "body": "Let me", "client_ref": "answer-1" }),
    )
    .await;

    assert_eq!(sent["message"]["author"], json!({ "kind": "agent", "id": 1 }));
    assert_eq!(
        (sent["is_new"].clone(), again["is_new"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(again["message"]["body"], json!("Let me look that up."));
    assert_eq!(count("chat_messages").await?, 1);
    assert_eq!(unread(direct.id, ada.member()).await?, (1, 0));
    let appended: Vec<String> = broadcasts
        .broadcasted::<MessageAppended>()
        .iter()
        .map(|event| event.payload["body"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(appended, ["Let me look", "Let me look that up."]);
    Ok(())
}

// A call runs in one transaction with its entry in the log, and mcp-access may run it again: its broadcasts and the
// removal of its files wait for the commit, and a rollback leaves nothing sent and nothing removed. A deletion queues
// no job, so there is none to hold back.
#[laravel::test(app = refusing_once_deleted)]
async fn a_deletion_rolled_back_after_its_event_tells_why_sends_nothing_and_keeps_its_file(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    disk.put("chat/plan.pdf", b"%PDF".to_vec()).await?;
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;

    let said = call(
        &app,
        &token(&ada).await?,
        "chat_message_delete",
        json!({ "conversation": chat.conversation.get(), "message": chat.message.get() }),
    )
    .await;

    assert_eq!(said["isError"], json!(true), "{said}");
    assert_eq!(said["content"][0]["text"], json!("The message is kept."));
    let outcome: Option<String> = db::table("mcp_actions")
        .filter(col("tool").eq("chat_message_delete"))
        .value("outcome")
        .await?;
    assert_eq!(outcome.as_deref(), Some("denied"));
    broadcasts.assert_not_broadcasted::<MessageDeleted>();
    assert!(disk.exists("chat/plan.pdf").await?);
    assert_eq!(count("chat_attachments").await?, 1);
    let kept: Option<String> = db::table("chat_messages")
        .filter(col("id").eq(chat.message.get()))
        .value("body")
        .await?;
    assert_eq!(kept.as_deref(), Some("The plan"));
    Ok(())
}

#[laravel::test(app = create_app)]
async fn only_the_author_continues_or_edits_a_message(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&grace).await?;
    let (c, m) = (chat.conversation.get(), chat.message.get());

    let appended = refused(
        &app,
        &token,
        "chat_message_append",
        json!({ "conversation": c, "message": m, "text": "!" }),
    );
    let edited = refused(
        &app,
        &token,
        "chat_message_edit",
        json!({ "conversation": c, "message": m, "body": "!" }),
    );

    assert_eq!(appended.await, ONLY_THE_AUTHOR);
    assert_eq!(edited.await, ONLY_THE_AUTHOR);
    for (tool, field) in [("chat_message_append", "text"), ("chat_message_edit", "body")] {
        let unreadable = json!({ "conversation": c, "message": m, field: 3 });
        assert_eq!(refused(&app, &token, tool, unreadable).await, ONLY_THE_AUTHOR, "{tool}");
    }
    let said: String = db::table("chat_messages")
        .filter(col("id").eq(m))
        .value("body")
        .await?
        .unwrap();
    assert_eq!(said, "The plan");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_file_is_handed_out_through_its_address_to_a_member_only(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    disk.put("chat/plan.pdf", b"%PDF".to_vec()).await?;
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&grace).await?;
    let arguments = json!({ "conversation": chat.conversation.get(), "attachment": chat.attachment });

    let shown = done(&app, &token, "chat_attachment_get", arguments.clone()).await;
    let url = shown["url"].as_str().unwrap().to_owned();
    let downloaded = app.get(&url).await;
    let forged = app.get(forged(&url, &grace, &ada)).await;

    assert_eq!(shown["attachment"]["name"], json!("plan.pdf"));
    assert_eq!(shown["expires_in_seconds"], json!(300));
    downloaded.assert_ok();
    assert_eq!(downloaded.text(), "%PDF");
    forged.assert_forbidden();
    let may_do = |abilities: &'static str| {
        db::table("users")
            .filter(col("id").eq(grace.id))
            .update(laravel::db::values! { abilities: abilities })
    };
    may_do("").await?;
    app.get(&url).await.assert_forbidden();
    may_do("Use").await?;
    app.get(&url).await.assert_ok();
    laravel_rust_chat::remove_member(chat.conversation, ada.member(), grace.member()).await?;
    app.get(&url).await.assert_not_found();
    app.travel(301.seconds());
    app.get(&url).await.assert_forbidden();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_agents_upload_address_names_the_agent_and_sends_as_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let assistant = User::using("Assistant").await?;
    let direct = laravel_rust_chat::open_direct(ada.member(), ASSISTANT).await?;
    let token = token(&assistant).await?;

    let given = done(
        &app,
        &token,
        "chat_attachment_upload_url",
        json!({ "conversation": direct.id.get() }),
    )
    .await;
    let url = given["url"].as_str().unwrap().to_owned();
    let as_person = url.replace("/a%3A1?", &format!("/p%3A{}?", assistant.id));
    let file = || laravel::http::client::Attachment::fake_image("chart.png", 4, 4);
    let forged = app
        .post(&as_person)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "A chart")])
        .await;
    let sent = app
        .post(&url)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "A chart")])
        .await;

    assert!(url.contains("/a%3A1?"), "{url}");
    assert_ne!(as_person, url);
    forged
        .assert_forbidden()
        .assert_json_path("message", json!("Invalid signature."));
    sent.assert_created()
        .assert_json_path("author", json!({ "kind": "agent", "id": 1 }));
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_agents_file_and_export_addresses_name_the_agent_and_hand_out_to_it(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    disk.put("chat/plan.pdf", b"%PDF".to_vec()).await?;
    let ada = User::admin("Ada").await?;
    let assistant = User::admin("Assistant").await?;
    let direct = laravel_rust_chat::open_direct(ada.member(), ASSISTANT).await?;
    let file = NewAttachment::stored(
        "local",
        "chat/plan.pdf",
        FileName::parse("plan.pdf")?,
        "application/pdf",
        4,
    );
    send(
        direct.id,
        ada.member(),
        NewMessage::text(body("The plan")).with_attachments(vec![file]),
    )
    .await?;
    let attachment: i64 = db::table("chat_attachments").value("id").await?.unwrap();
    let token = token(&assistant).await?;

    let shown = done(
        &app,
        &token,
        "chat_attachment_get",
        json!({ "conversation": direct.id.get(), "attachment": attachment }),
    )
    .await;
    let file_url = shown["url"].as_str().unwrap().to_owned();
    let exported = done(&app, &token, "chat_export", json!({})).await;
    let export_url = exported["download_url"].as_str().unwrap().to_owned();

    // Each address names the agent, never the person with the account's id, and is handed out to the agent.
    for url in [&file_url, &export_url] {
        assert!(url.contains("/a%3A1?"), "{url}");
        assert!(!url.contains(&format!("/p%3A{}?", assistant.id)), "{url}");
    }
    let downloaded = app.get(&file_url).await;
    downloaded.assert_ok();
    assert_eq!(downloaded.text(), "%PDF");
    assert_eq!(exported["export"]["member"], json!({ "kind": "agent", "id": 1 }));
    let path = export_url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| rest[at..].to_owned()))
        .unwrap_or_default();
    app.get(&path).await.assert_ok();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn files_are_sent_through_an_upload_address_as_its_member(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&grace).await?;

    let given = done(
        &app,
        &token,
        "chat_attachment_upload_url",
        json!({ "conversation": chat.conversation.get() }),
    )
    .await;
    let url = given["url"].as_str().unwrap().to_owned();
    let file = || laravel::http::client::Attachment::fake_image("photo.png", 4, 4);
    let sent = app
        .post(&url)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "A photo")])
        .await;
    let everyone = app
        .post(&url)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "<@all>")])
        .await;
    let as_ada = url.replace(&format!("/{}?", grace.in_address()), &format!("/{}?", ada.in_address()));
    assert_ne!(as_ada, url);
    let raised = app
        .post(url.replace("everyone=0", "everyone=1"))
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "<@all>")])
        .await;
    let other_account = app
        .post(as_ada)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "<@all>")])
        .await;

    sent.assert_created()
        .assert_json_path("author", json!({ "kind": "person", "id": grace.id }));
    everyone
        .assert_forbidden()
        .assert_json_path("message", json!(MENTION_EVERYONE_NOT_ALLOWED));
    raised
        .assert_forbidden()
        .assert_json_path("message", json!("Invalid signature."));
    other_account
        .assert_forbidden()
        .assert_json_path("message", json!("Invalid signature."));
    assert_eq!(count("chat_attachments").await?, 2);
    db::table("users")
        .filter(col("id").eq(grace.id))
        .update(laravel::db::values! { abilities: "Use,MentionEveryone" })
        .await?;
    app.post(&url)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "<@all>")])
        .await
        .assert_forbidden()
        .assert_json_path("message", json!(MENTION_EVERYONE_NOT_ALLOWED));
    app.travel(301.seconds());
    app.post(&url)
        .header("accept", "application/json")
        .attach("files[]", file())
        .form(vec![("body", "Late")])
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_upload_address_sends_one_message_and_none_after_its_member_left(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&grace).await?;
    let address = || {
        done(
            &app,
            &token,
            "chat_attachment_upload_url",
            json!({ "conversation": chat.conversation.get() }),
        )
    };
    let post = |url: String, text: &'static str| {
        app.post(url)
            .header("accept", "application/json")
            .attach(
                "files[]",
                laravel::http::client::Attachment::fake_image("photo.png", 4, 4),
            )
            .form(vec![("body", text)])
    };
    let url = address().await["url"].as_str().unwrap().to_owned();
    let left = address().await["url"].as_str().unwrap().to_owned();
    let messages = count("chat_messages").await?;

    let first = post(url.clone(), "Once").await;
    let again = post(url, "Twice").await;

    first.assert_created();
    again.assert_ok().assert_json_path("body", json!("Once"));
    assert_eq!(first.json()["id"], again.json()["id"]);
    assert_eq!(count("chat_messages").await?, messages + 1);
    laravel_rust_chat::remove_member(chat.conversation, ada.member(), grace.member()).await?;
    post(left, "Gone").await.assert_not_found();
    assert_eq!(count("chat_messages").await?, messages + 1);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_doesnt_own_a_conversation_adds_nobody_before_their_list_is_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::admin("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&grace).await?;

    let refused = refused(
        &app,
        &token,
        "chat_members_add",
        json!({ "conversation": chat.conversation.get(), "members": "nobody" }),
    )
    .await;

    assert_eq!(refused, ONLY_OWNERS);
    Ok(())
}

/// The first bytes of what Chrome records, enough for its type to be read from its content.
const WEBM: &[u8] =
    b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x84webm";

#[laravel::test(app = create_app)]
async fn what_an_upload_address_sends_is_asked_of_its_account_when_it_is_used(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _disk = storage::fake("local")?;
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let chat = Chat::of(&ada, &grace).await?;
    let token = token(&ada).await?;
    let address = || {
        done(
            &app,
            &token,
            "chat_attachment_upload_url",
            json!({ "conversation": chat.conversation.get() }),
        )
    };
    let voice = address().await["url"].as_str().unwrap().to_owned();
    let everyone = address().await["url"].as_str().unwrap().to_owned();
    let text = address().await["url"].as_str().unwrap().to_owned();
    let messages = count("chat_messages").await?;
    let may_do = |abilities: &'static str| {
        db::table("users")
            .filter(col("id").eq(ada.id))
            .update(laravel::db::values! { abilities: abilities })
    };

    may_do("Use").await?;
    let recorded = app
        .post(&voice)
        .header("accept", "application/json")
        .attach(
            "files[]",
            laravel::http::client::Attachment::from_data(WEBM.to_vec(), "note.webm"),
        )
        .form(vec![("voice", "1")])
        .await;
    let to_everyone = app
        .post(&everyone)
        .header("accept", "application/json")
        .attach(
            "files[]",
            laravel::http::client::Attachment::fake_image("photo.png", 4, 4),
        )
        .form(vec![("body", "<@all>")])
        .await;
    may_do("").await?;
    let without_the_chat = app
        .post(&text)
        .header("accept", "application/json")
        .attach(
            "files[]",
            laravel::http::client::Attachment::fake_image("photo.png", 4, 4),
        )
        .form(vec![("body", "Still here?")])
        .await;

    recorded
        .assert_forbidden()
        .assert_json_path("message", json!(VOICE_NOT_ALLOWED));
    to_everyone
        .assert_forbidden()
        .assert_json_path("message", json!(MENTION_EVERYONE_NOT_ALLOWED));
    without_the_chat.assert_forbidden();
    assert_eq!(count("chat_messages").await?, messages);
    assert_eq!(
        count("chat_attachments").await?,
        1,
        "the file of the first message alone"
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_may_not_use_voice_gets_no_address_that_sends_one(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::may_do("Grace", &[ChatAbility::Use]).await?;
    let chat = Chat::of(&ada, &grace).await?;

    let grace_url = done(
        &app,
        &token(&grace).await?,
        "chat_attachment_upload_url",
        json!({ "conversation": chat.conversation.get() }),
    )
    .await;
    let ada_url = done(
        &app,
        &token(&ada).await?,
        "chat_attachment_upload_url",
        json!({ "conversation": chat.conversation.get() }),
    )
    .await;

    assert!(grace_url["url"].as_str().unwrap().contains("voice=0"));
    assert!(ada_url["url"].as_str().unwrap().contains("voice=1"));
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_streamed_part_takes_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let assistant = User::using("Assistant").await?;
    let direct = laravel_rust_chat::open_direct(ada.member(), ASSISTANT).await?;
    let token = token(&assistant).await?;
    let c = direct.id.get();
    let sent = done(
        &app,
        &token,
        "chat_message_send",
        json!({ "conversation": c, "body": "Let me" }),
    )
    .await;
    let m = sent["message"]["id"].as_i64().unwrap();
    let statements = crate::common::recording();

    done(
        &app,
        &token,
        "chat_message_append",
        json!({ "conversation": c, "message": m, "text": " see" }),
    )
    .await;

    let queries = crate::common::queries(&statements);
    // The record of the call takes one statement, and one more to read it back where the database can't return it.
    let (record, chat): (Vec<String>, Vec<String>) = queries.into_iter().partition(|sql| sql.contains("mcp_actions"));
    assert!(record[0].starts_with("insert") && record.len() <= 2, "{record:#?}");
    // The token and its holder; the lock, the membership and the message of the conversation, before the arguments
    // are read; what continuing a message takes on its own (`appending.rs`). SQLite takes each lock with a write first.
    let on_sqlite = statements.lock().unwrap()[0].0 == laravel::db::Driver::Sqlite;
    assert_eq!(chat.len(), 2 + 3 + 8 + 2 * usize::from(on_sqlite), "{chat:#?}");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_status_note_of_only_spaces_is_no_note(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let token = token(&ada).await?;

    let result = call(
        &app,
        &token,
        "chat_status_set",
        json!({ "availability": "away", "note": "   " }),
    )
    .await;

    assert_eq!(result["isError"], json!(false), "{result}");
    let note: Option<Option<String>> = db::table("chat_statuses").value("note").await.map(Some)?;
    assert_eq!(note, Some(None));
    Ok(())
}

// The channel of a record its owner may no longer open stays archived, by the route with the reason as by the tool;
// the channel of a record they may open comes back either way.
#[laravel::test(app = create_app)]
async fn the_channel_of_a_record_one_may_no_longer_open_stays_archived(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let key = token(&ada).await?;
    let gone = Context::new("project", OPEN_PROJECT + 1)?;
    let open = Context::new("project", OPEN_PROJECT)?;
    let closed = open_channel(ada.member(), NewChannel::of(gone.clone())).await?;
    let opened = open_channel(ada.member(), NewChannel::of(open.clone())).await?;
    for context in [&gone, &open] {
        archive_context(context).await?;
    }

    crate::web::send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{}/archive", closed.id),
        Some(&ada),
        None,
    )
    .await
    .assert_forbidden()
    .assert_json_path("message", json!(CHANNEL_STAYS_ARCHIVED));
    let said = refused(
        &app,
        &key,
        "chat_conversation_unarchive",
        json!({ "conversation": closed.id }),
    )
    .await;
    assert_eq!(said, CHANNEL_STAYS_ARCHIVED);
    assert!(is_archived(closed.id).await?);

    crate::web::send(
        &app,
        "DELETE",
        &format!("/chat/conversations/{}/archive", opened.id),
        Some(&ada),
        None,
    )
    .await
    .assert_ok();
    archive_context(&open).await?;
    done(
        &app,
        &key,
        "chat_conversation_unarchive",
        json!({ "conversation": opened.id }),
    )
    .await;
    assert!(!is_archived(opened.id).await?);
    Ok(())
}

async fn is_archived(id: ConversationId) -> laravel::Result<bool> {
    let archived: Option<laravel::time::Timestamp> = db::table("chat_conversations")
        .filter(col("id").eq(id))
        .value("archived_at")
        .await?;
    Ok(archived.is_some())
}
