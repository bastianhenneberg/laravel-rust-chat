//! A call as a line in the direct conversation of who called and who was called: written once, unread only for who was
//! called, and without anything of a caller who was forgotten.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{
    CallId, CallOutcome, CallRecord, ChatAccount, ConversationId, DIRECT_WITH_ONESELF, Member, MembersChanged, Message,
    MessageId, MessageKind, MessageSent, ONLY_THE_AUTHOR, Page, Refused, delete_as_moderator, edit, export,
    forget_member, mark_read, messages, open_direct, post_call,
};
use serde_json::json;

use crate::common::{self, ADA, GRACE, body, count, recording, said, unread};
use crate::web::{self, User, announced};

const CALL: CallId = CallId::new(7);

/// When the calls rang: before the job that writes them ran.
fn rang_at() -> Timestamp {
    "2026-12-26T14:02:00Z".parse().unwrap()
}

/// The call `id` of `caller` to `other`, which nobody took.
fn call(id: CallId, caller: Member, other: Member) -> CallRecord {
    CallRecord::missed(id, caller, other, rang_at())
}

fn missed() -> CallRecord {
    call(CALL, ADA, GRACE)
}

/// The newest message of the conversation, as Grace reads it.
async fn newest(conversation: ConversationId) -> laravel::Result<Message> {
    Ok(messages(conversation, GRACE, Page::Latest)
        .await?
        .messages
        .pop()
        .expect("the conversation has a message"))
}

#[laravel::test(app = common::create_app)]
async fn a_missed_call_opens_the_direct_conversation_with_a_line(_app: Application) -> laravel::Result<()> {
    let sent = post_call(missed()).await?;

    assert!(sent.is_new);
    let direct = open_direct(GRACE, ADA).await?;
    let line = newest(direct.id).await?;
    assert_eq!(line, sent.message);
    assert_eq!((line.kind, line.author, line.body), (MessageKind::Call, None, None));
    let call = line.call.expect("the line tells of the call");
    assert_eq!(
        (call.id, call.caller, call.outcome, call.at),
        (CALL, ADA, CallOutcome::Missed, rang_at())
    );
    assert!(line.created_at > call.at, "the line was written after the call");
    assert_eq!(direct.last_message_id, Some(line.id));
    assert_eq!(
        serde_json::to_value(call)?,
        json!({ "id": 7, "caller": { "kind": "person", "id": 1 }, "outcome": "missed", "at": "2026-12-26T14:02:00Z" })
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_time_finer_than_the_database_keeps_is_the_same_live_and_read_later(
    _app: Application,
) -> laravel::Result<()> {
    let rang_at = "2026-12-26T14:02:00.123456789Z".parse().unwrap();

    let sent = post_call(CallRecord::missed(CALL, ADA, GRACE, rang_at)).await?;

    assert_eq!(newest(sent.message.conversation_id).await?, sent.message);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_call_is_written_once(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let first = post_call(missed()).await?;
    let events = event::fake().only::<MessageSent>();

    let again = post_call(missed()).await?;

    assert!(!again.is_new);
    assert_eq!(again.message, first.message);
    assert_eq!(first.message.conversation_id, direct.id);
    assert_eq!(unread(direct.id, GRACE).await?, (1, 0));
    events.assert_not_dispatched::<MessageSent>();
    post_call(call(CallId::new(8), GRACE, ADA)).await?;
    assert_eq!(count("chat_messages").await?, 2, "another call is another line");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_who_was_called_has_it_unread(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let hello = said(direct.id, GRACE, "Hello").await?;

    let line = post_call(missed()).await?.message;

    assert_eq!(unread(direct.id, GRACE).await?, (1, 0));
    assert_eq!(unread(direct.id, ADA).await?, (1, 0), "only Grace's message");
    mark_read(direct.id, ADA, hello.id).await?;
    assert_eq!(
        unread(direct.id, ADA).await?,
        (0, 0),
        "counted anew, her own call isn't"
    );
    mark_read(direct.id, GRACE, line.id).await?;
    assert_eq!(unread(direct.id, GRACE).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn both_hear_of_it_live(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();

    post_call(missed()).await?;

    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.payload["message"]["kind"] == "call"
            && event.payload["message"]["call"]["caller"]["id"] == 1
            && event.payload["document"].is_null()
            && event.channels.len() == 2
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_application_is_not_asked_to_announce_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    let line = post_call(call(CALL, ada.member(), grace.member())).await?.message;
    let text = said(line.conversation_id, ada.member(), "Call me").await?;

    assert_eq!(announced(line.id).await?, []);
    assert_eq!(announced(text.id).await?.len(), 1, "a message is announced");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nobody_calls_themselves(_app: Application) -> laravel::Result<()> {
    let refused = post_call(call(CALL, ADA, ADA)).await.unwrap_err();

    common::assert_invalid(&refused, "member", DIRECT_WITH_ONESELF);
    assert_eq!(count("chat_messages").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_call_with_a_forgotten_member_is_refused(_app: Application) -> laravel::Result<()> {
    open_direct(ADA, GRACE).await?;
    forget_member(ADA).await?;

    for call in [missed(), call(CALL, GRACE, ADA)] {
        let refused = post_call(call).await.unwrap_err();
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    }
    assert_eq!(count("chat_messages").await?, 0);
    Ok(())
}

/// Asserts that the message `id` is a tombstone that says nothing of its call.
async fn assert_tombstone(conversation: ConversationId, id: MessageId) -> laravel::Result<()> {
    let line = newest(conversation).await?;
    assert_eq!((line.id, line.call), (id, None));
    assert!(line.deleted_at.is_some());
    let of_a_call = db::table("chat_messages")
        .filter(
            col("call_id").is_not_null()
                | col("caller_kind").is_not_null()
                | col("caller_id").is_not_null()
                | col("call_outcome").is_not_null()
                | col("called_at").is_not_null(),
        )
        .count()
        .await?;
    assert_eq!(of_a_call, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_forgotten_callers_call_becomes_a_tombstone(_app: Application) -> laravel::Result<()> {
    let line = post_call(missed()).await?.message;

    let forgotten = forget_member(ADA).await?;

    assert_eq!(forgotten.messages, 1);
    assert_tombstone(line.conversation_id, line.id).await?;
    assert_eq!(unread(line.conversation_id, GRACE).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_call_to_a_forgotten_member_stays_its_callers(_app: Application) -> laravel::Result<()> {
    let line = post_call(call(CALL, GRACE, ADA)).await?.message;

    forget_member(ADA).await?;

    assert_eq!(newest(line.conversation_id).await?.call, line.call);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nobody_edits_a_call_and_a_moderator_deletes_it_whole(_app: Application) -> laravel::Result<()> {
    let line = post_call(missed()).await?.message;

    let refused = edit(line.id, ADA, body("Never happened")).await.unwrap_err();
    assert_eq!(
        refused.downcast_ref::<Refused>().map(|refused| refused.message),
        Some(ONLY_THE_AUTHOR)
    );
    delete_as_moderator(line.id, GRACE).await?;

    assert_tombstone(line.conversation_id, line.id).await?;
    assert_eq!(unread(line.conversation_id, GRACE).await?, (0, 0));
    assert_eq!(unread(line.conversation_id, ADA).await?, (0, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_export_holds_their_calls_without_the_other(_app: Application) -> laravel::Result<()> {
    let made = post_call(call(CALL, GRACE, ADA)).await?.message;
    let got = post_call(call(CallId::new(8), ADA, GRACE)).await?.message;

    let json = serde_json::to_value(export(GRACE).await?)?;

    let line = |message: &Message, direction: &str| {
        json!({
            "message_id": message.id,
            "conversation_id": message.conversation_id,
            "direction": direction,
            "outcome": "missed",
            "at": "2026-12-26T14:02:00Z",
            "created_at": message.created_at,
        })
    };
    assert_eq!(json["calls"], json!([line(&made, "outgoing"), line(&got, "incoming")]));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_row_is_a_call_with_all_of_it_or_not_at_all(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let row = |kind: &str,
               call: Option<i64>,
               caller: Option<&'static str>,
               outcome: Option<&'static str>,
               at: Option<Timestamp>| {
        values! {
            conversation_id: direct.id,
            kind: kind,
            call_id: call,
            caller_kind: caller,
            caller_id: caller.map(|_| 1),
            call_outcome: outcome,
            called_at: at,
            created_at: laravel::now(),
        }
    };
    db::table("chat_messages")
        .insert(row("call", Some(1), Some("person"), Some("missed"), Some(rang_at())))
        .await?;

    for wrong in [
        row("call", None, None, None, None),
        row("call", Some(2), None, Some("missed"), Some(rang_at())),
        row("call", Some(2), Some("person"), None, Some(rang_at())),
        row("call", Some(2), Some("person"), Some("won"), Some(rang_at())),
        row("call", Some(2), Some("robot"), Some("missed"), Some(rang_at())),
        row("call", Some(2), Some("person"), Some("missed"), None),
        row("text", None, None, None, Some(rang_at())),
        row("system", Some(2), Some("person"), Some("missed"), Some(rang_at())),
    ] {
        let refused = db::table("chat_messages").insert(wrong).await.unwrap_err();
        assert!(refused.to_string().contains("chat_messages_call_check"), "{refused}");
    }
    let twice = db::table("chat_messages")
        .insert(row("call", Some(1), Some("person"), Some("missed"), Some(rang_at())))
        .await;
    assert!(twice.is_err(), "one line per call");
    assert_eq!(count("chat_messages").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_call_in_a_conversation_there_already_takes_a_fixed_number_of_statements(
    _app: Application,
) -> laravel::Result<()> {
    open_direct(ADA, GRACE).await?;
    let events = event::fake().only::<MembersChanged>();
    let statements = recording();

    post_call(missed()).await?;

    let queries = common::queries(&statements);
    let on_sqlite = usize::from(matches!(statements.lock().unwrap()[0].0, db::Driver::Sqlite));
    // Opening: the shared row, the conversation, its row unless it is there, the conversation again. Then the members,
    // the call, the message, the unread message, the conversation; SQLite takes its lock with a write first.
    assert_eq!(queries.len(), 9 + on_sqlite, "{queries:#?}");
    events.assert_not_dispatched::<MembersChanged>();
    Ok(())
}
