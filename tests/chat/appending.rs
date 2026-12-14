//! Continuing a message while its author is still writing it, as an agent streams its answer.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    APPEND_NEW_MENTION, APPEND_TOO_LATE, APPEND_WINDOW_SECONDS, BODY_TOO_LONG, Body, FileName, MAX_BODY_CHARS,
    MessageAppended, NewAttachment, NewMessage, ONLY_THE_AUTHOR, Refused, VOICE_HAS_NO_TEXT, append, delete,
    open_direct, send,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, assert_invalid, group_of, recording, said, unread};

#[laravel::test(app = common::create_app)]
async fn the_parts_of_an_answer_make_one_message(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Let me").await?;
    let broadcasts = broadcast::fake();

    append(answer.id, ROBOT, " check").await?;
    let message = append(answer.id, ROBOT, " that.\n\n**Done.**").await?;

    assert_eq!(
        message.body.as_ref().map(Body::as_str),
        Some("Let me check that.\n\n**Done.**")
    );
    assert_eq!(message.edited_at, None);
    let stored: String = db::table("chat_messages")
        .filter(col("id").eq(answer.id))
        .value("body")
        .await?
        .unwrap();
    assert_eq!(stored, "Let me check that.\n\n**Done.**");
    // Continuing tells nobody of another message.
    assert_eq!(unread(direct.id, ADA).await?, (1, 0));
    broadcasts.assert_broadcasted_where::<MessageAppended>(|event| {
        event.channels == ["private-chat.members.person.1", "private-chat.members.agent.1"]
            && event.payload["message_id"] == answer.id.get()
            && event.payload["body"] == "Let me check"
    });
    broadcasts.assert_broadcasted_where::<MessageAppended>(|event| {
        event.payload["body"] == "Let me check that.\n\n**Done.**"
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_part_without_text_changes_nothing(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;
    let broadcasts = broadcast::fake();

    let message = append(answer.id, ROBOT, "  \n").await?;

    assert_eq!(message, answer);
    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_the_author_continues_a_message(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;

    let refused = append(answer.id, ADA, " there").await.unwrap_err();
    let outsider = append(answer.id, ALAN, " there").await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        refused.downcast_ref::<Refused>().map(|refused| refused.message),
        Some(ONLY_THE_AUTHOR)
    );
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    assert_eq!(said_now(answer.id).await?, "Hello");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_message_is_continued_only_in_its_first_two_minutes(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;

    app.travel(APPEND_WINDOW_SECONDS.seconds());
    append(answer.id, ROBOT, " there").await?;
    app.travel(1.seconds());
    let late = append(answer.id, ROBOT, ", too late").await.unwrap_err();

    assert_invalid(&late, "message", APPEND_TOO_LATE);
    assert_eq!(said_now(answer.id).await?, "Hello there");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_deleted_message_is_not_continued(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;
    delete(answer.id, ROBOT).await?;

    let refused = append(answer.id, ROBOT, " there").await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_part_mentions_nobody_new(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ROBOT]).await?;
    let answer = said(group.id, ROBOT, "Hello <@p:1>").await?;

    append(answer.id, ROBOT, ", and again <@p:1>").await?;
    let grace = append(answer.id, ROBOT, " and <@p:2>").await.unwrap_err();
    let everyone = append(answer.id, ROBOT, " and <@all>").await.unwrap_err();

    assert_invalid(&grace, "text", APPEND_NEW_MENTION);
    assert_invalid(&everyone, "text", APPEND_NEW_MENTION);
    assert_eq!(said_now(answer.id).await?, "Hello <@p:1>, and again <@p:1>");
    assert_eq!(unread(group.id, GRACE).await?, (1, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_whole_text_stays_a_message(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;

    let too_long = append(answer.id, ROBOT, &"a".repeat(MAX_BODY_CHARS)).await.unwrap_err();

    assert_invalid(&too_long, "text", BODY_TOO_LONG);
    assert_eq!(said_now(answer.id).await?, "Hello");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_voice_message_has_no_text_to_continue(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let recording = NewAttachment::stored("local", "chat/note.ogg", FileName::parse("note.ogg")?, "audio/ogg", 3);
    let voice = send(direct.id, ROBOT, NewMessage::voice(recording)).await?;

    let refused = append(voice.message.id, ROBOT, "Hello").await.unwrap_err();

    assert_invalid(&refused, "text", VOICE_HAS_NO_TEXT);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn continuing_takes_a_fixed_number_of_statements(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let answer = said(direct.id, ROBOT, "Hello").await?;
    append(answer.id, ROBOT, " warm").await?;
    let statements = recording();

    append(answer.id, ROBOT, " up").await?;

    let queries = crate::common::queries(&statements);
    // The conversation of the message, the lock, the membership, the message, its reactions and files, the change,
    // the members it goes to; SQLite takes its lock with a write first.
    let lock_on_sqlite = usize::from(statements.lock().unwrap()[0].0 == laravel::db::Driver::Sqlite);
    assert_eq!(queries.len(), 8 + lock_on_sqlite, "{queries:#?}");
    Ok(())
}

async fn said_now(id: laravel_rust_chat::MessageId) -> laravel::Result<String> {
    Ok(db::table("chat_messages")
        .filter(col("id").eq(id))
        .value("body")
        .await?
        .unwrap())
}
