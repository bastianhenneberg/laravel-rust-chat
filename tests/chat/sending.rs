//! Sending, changing and deleting messages.

use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Body, ClientRef, MENTIONED_NOT_A_MEMBER, MessageId, MessageKind, NewMessage, ONLY_THE_AUTHOR, Page, Refused, Shelf,
    THREAD_ROOT_INVALID, archive, bookmark, bookmarks_of, conversations_of, delete, edit, messages, open_direct, pin,
    pins_of, react, remove_member, send, thread,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, assert_invalid, body, count, group_of, rows_of, said};

#[laravel::test(app = common::create_app)]
async fn a_message_is_stored_and_moves_its_conversation_up(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    let sent = send(direct.id, ADA, NewMessage::text(body("Hello **Grace**"))).await?;

    assert!(sent.is_new);
    let message = sent.message;
    assert_eq!((message.conversation_id, message.author), (direct.id, Some(ADA)));
    assert_eq!(message.kind, MessageKind::Text);
    assert_eq!(message.body.as_ref().map(Body::as_str), Some("Hello **Grace**"));
    assert_eq!(
        messages(direct.id, GRACE, Page::Latest).await?.messages,
        std::slice::from_ref(&message)
    );
    let (last, activity): (Option<MessageId>, laravel::time::Timestamp) = db::table("chat_conversations")
        .select(["last_message_id", "last_activity_at"])
        .first()
        .await?
        .unwrap();
    assert_eq!((last, activity), (Some(message.id), message.created_at));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_transcript_is_a_message_of_its_own_kind(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[ROBOT]).await?;

    let sent = send(group.id, ROBOT, NewMessage::transcript(body("Ada: Let's ship."))).await?;

    assert_eq!(sent.message.kind, MessageKind::Transcript);
    let kind: String = db::table("chat_messages").value("kind").await?.unwrap();
    assert_eq!(kind, "transcript");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_a_member_sends(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    let refused = send(direct.id, ALAN, NewMessage::text(body("Hi"))).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_messages").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_message_sent_twice_under_its_key_is_sent_once(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, ROBOT).await?;
    let key = ClientRef::parse("0193b2c4-7d1e-7c3a-9f00-5a1b2c3d4e5f")?;
    let message = NewMessage::text(body("Done.")).with_client_ref(key.clone());

    let first = send(direct.id, ROBOT, message.clone()).await?;
    let again = send(direct.id, ROBOT, message).await?;
    let from_someone_else = send(direct.id, ADA, NewMessage::text(body("Thanks")).with_client_ref(key)).await?;

    assert!(first.is_new && !again.is_new && from_someone_else.is_new);
    assert_eq!(again.message, first.message);
    assert_eq!(count("chat_messages").await?, 2);
    assert_eq!(crate::common::unread(direct.id, ADA).await?, (1, 0));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_message_sent_before_is_found_in_a_conversation_archived_since(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let message = NewMessage::text(body("Done.")).with_client_ref(ClientRef::parse("web:1")?);
    let first = send(group.id, ADA, message.clone()).await?;
    archive(group.id, ADA).await?;

    let again = send(group.id, ADA, message).await?;
    let new = send(group.id, ADA, NewMessage::text(body("More"))).await.unwrap_err();

    assert!(!again.is_new);
    assert_eq!(again.message, first.message);
    assert_eq!(new.status(), StatusCode::FORBIDDEN);
    assert_eq!(count("chat_messages").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_its_author_reads_the_key_of_a_message(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let key = ClientRef::parse("web:1")?;
    let sent = send(
        group.id,
        ADA,
        NewMessage::text(body("Done.")).with_client_ref(key.clone()),
    )
    .await?;
    bookmark(sent.message.id, GRACE).await?;
    bookmark(sent.message.id, ADA).await?;
    pin(sent.message.id, ADA).await?;

    let key_for = async |reader| -> laravel::Result<[Option<ClientRef>; 5]> {
        Ok([
            thread(sent.message.id, reader, Page::Latest).await?.root.client_ref,
            pins_of(group.id, reader).await?[0].client_ref.clone(),
            messages(group.id, reader, Page::Latest).await?.messages[0]
                .client_ref
                .clone(),
            bookmarks_of(reader, None).await?.messages[0].client_ref.clone(),
            conversations_of(reader, Shelf::default()).await?[0]
                .last_message
                .as_ref()
                .and_then(|message| message.client_ref.clone()),
        ])
    };

    assert_eq!(sent.message.client_ref.as_ref(), Some(&key));
    assert_eq!(key_for(ADA).await?, [0, 1, 2, 3, 4].map(|_| Some(key.clone())));
    assert_eq!(key_for(GRACE).await?, [None, None, None, None, None]);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_members_are_mentioned(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;

    // A mention of someone outside is refused rather than kept as text: the author would believe Alan was told, and
    // nobody may reach a person through a conversation they are not in.
    let refused = send(group.id, ADA, NewMessage::text(body("Hi <@p:2> and <@p:3>")))
        .await
        .unwrap_err();

    assert_invalid(&refused, "body", MENTIONED_NOT_A_MEMBER);
    assert_eq!(count("chat_messages").await?, 0);
    assert_eq!(count("chat_mentions").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_edit_keeps_the_mention_of_who_has_left_but_adds_none(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE, ALAN]).await?;
    let sent = said(group.id, ADA, "Hi <@p:2>").await?;
    remove_member(group.id, GRACE, GRACE).await?;

    edit(sent.id, ADA, body("Hi <@p:2>, see you")).await?;
    assert_eq!(rows_of("chat_mentions", &sent).await?, 1);

    remove_member(group.id, ALAN, ALAN).await?;
    let refused = edit(sent.id, ADA, body("Hi <@p:2> and <@p:3>")).await.unwrap_err();
    assert_invalid(&refused, "body", MENTIONED_NOT_A_MEMBER);
    assert_eq!(rows_of("chat_mentions", &sent).await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_reply_counts_in_its_thread(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let question = said(group.id, ADA, "Ship today?").await?;

    let reply = send(group.id, GRACE, NewMessage::text(body("Yes")).in_thread_of(question.id))
        .await?
        .message;

    let read = thread(question.id, ADA, Page::Latest).await?;
    assert_eq!(read.root.thread_reply_count, 1);
    assert_eq!(read.root.thread_last_reply_at, Some(reply.created_at));
    assert_eq!(read.replies.messages, std::slice::from_ref(&reply));
    assert_eq!(messages(group.id, ADA, Page::Latest).await?.messages.len(), 1);
    assert_eq!(reply.thread_root_id, Some(question.id));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_deleted_reply_leaves_its_thread(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let question = said(group.id, ADA, "Ship today?").await?;
    let reply = |text| send(group.id, GRACE, NewMessage::text(body(text)).in_thread_of(question.id));
    let first = reply("Yes").await?.message;
    let second = reply("Or tomorrow").await?.message;

    delete(second.id, GRACE).await?;
    let read = thread(question.id, ADA, Page::Latest).await?.root;
    assert_eq!(
        (read.thread_reply_count, read.thread_last_reply_at),
        (1, Some(first.created_at))
    );

    delete(first.id, GRACE).await?;
    let read = thread(question.id, ADA, Page::Latest).await?.root;
    assert_eq!((read.thread_reply_count, read.thread_last_reply_at), (0, None));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_reply_goes_to_a_message_of_the_conversation_that_isnt_a_reply(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let elsewhere = open_direct(ADA, GRACE).await?;
    let question = said(group.id, ADA, "Ship today?").await?;
    let reply = send(group.id, GRACE, NewMessage::text(body("Yes")).in_thread_of(question.id))
        .await?
        .message;
    let other = said(elsewhere.id, ADA, "Elsewhere").await?;
    let gone = said(group.id, ADA, "Oops").await?;
    delete(gone.id, ADA).await?;

    for root in [reply.id, other.id, gone.id, MessageId::new(gone.id.get() + 100)] {
        let refused = send(group.id, ADA, NewMessage::text(body("No")).in_thread_of(root))
            .await
            .unwrap_err();
        assert_invalid(&refused, "thread_root", THREAD_ROOT_INVALID);
    }
    assert_eq!(count("chat_messages").await?, 4);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn its_author_changes_a_message(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let sent = said(direct.id, ADA, "Helo").await?;

    let changed = edit(sent.id, ADA, body("Hello")).await?;
    let refused = edit(sent.id, GRACE, body("Hijacked")).await.unwrap_err();

    assert_eq!(changed.body.as_ref().map(Body::as_str), Some("Hello"));
    assert!(changed.edited_at.is_some());
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        refused.downcast_ref::<Refused>().map(|refused| refused.message),
        Some(ONLY_THE_AUTHOR)
    );
    let stored: String = db::table("chat_messages").value("body").await?.unwrap();
    assert_eq!(stored, "Hello");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_same_text_again_is_no_change(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let sent = said(direct.id, ADA, "Hello").await?;

    let unchanged = edit(sent.id, ADA, body("Hello")).await?;

    assert_eq!(unchanged, sent);
    let edited = db::table("chat_messages")
        .filter(col("edited_at").is_not_null())
        .count()
        .await?;
    assert_eq!(edited, 0);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_deleted_message_leaves_a_tombstone_without_anything_on_it(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Secret <@p:2>").await?;
    react(sent.id, GRACE, laravel_rust_chat::Emoji::parse("👍")?).await?;
    pin(sent.id, GRACE).await?;
    bookmark(sent.id, GRACE).await?;

    delete(sent.id, ADA).await?;

    let tombstone = messages(group.id, GRACE, Page::Latest).await?.messages.remove(0);
    assert_eq!(
        (tombstone.id, tombstone.body, tombstone.reactions),
        (sent.id, None, Vec::new())
    );
    assert!(tombstone.deleted_at.is_some());
    for table in ["chat_mentions", "chat_reactions", "chat_pins", "chat_bookmarks"] {
        assert_eq!(rows_of(table, &sent).await?, 0, "{table}");
    }
    assert_eq!(delete(sent.id, ADA).await.unwrap_err().status(), StatusCode::NOT_FOUND);
    assert_eq!(
        edit(sent.id, ADA, body("Back")).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_its_author_deletes_a_message(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Mine").await?;

    let refused = delete(sent.id, GRACE).await.unwrap_err();
    let outsider = delete(sent.id, ALAN).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    let deleted = db::table("chat_messages")
        .filter(col("deleted_at").is_not_null())
        .count()
        .await?;
    assert_eq!(deleted, 0);
    Ok(())
}
