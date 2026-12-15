//! Archiving a conversation for everyone, bringing it back, and deleting it for everyone.

use laravel::broadcast;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    CONVERSATION_ARCHIVED, Context, ConversationArchived, ConversationDeleted, ConversationUnarchived, DIRECT_STAYS,
    Emoji, FileName, NewAttachment, NewChannel, NewMessage, ONLY_OWNERS_ARCHIVE, Refused, Shelf, add_members, archive,
    archive_as_moderator, conversations_of, delete, delete_conversation, edit, join_channel, mark_read, open_channel,
    open_direct, pin, react, remove_member, send, unarchive, unarchive_as_moderator,
};

use crate::common::{self, ADA, ALAN, GRACE, body, count, group_of, said};

fn refusal(error: &laravel::Error) -> Option<&'static str> {
    error.downcast_ref::<Refused>().map(|refused| refused.message)
}

#[laravel::test(app = common::create_app)]
async fn an_owner_archives_a_group_and_nobody_writes_in_it_any_more(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let group = group_of(&[GRACE]).await?;
    let hello = said(group.id, GRACE, "Hello").await?;

    let archived = archive(group.id, ADA).await?;

    assert!(archived.is_archived());
    let refused = [
        send(group.id, GRACE, NewMessage::text(body("Still there?")))
            .await
            .map(|_| ()),
        edit(hello.id, GRACE, body("Hi")).await.map(|_| ()),
        react(hello.id, ADA, Emoji::parse("👍")?).await,
        pin(hello.id, ADA).await,
        add_members(group.id, ADA, [ALAN]).await,
    ];
    for refused in refused {
        let refused = refused.unwrap_err();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(refusal(&refused), Some(CONVERSATION_ARCHIVED));
    }
    mark_read(group.id, ADA, hello.id).await?;
    delete(hello.id, GRACE).await?;
    remove_member(group.id, GRACE, GRACE).await?;
    assert_eq!(count("chat_reactions").await?, 0);
    broadcasts.assert_broadcasted_where::<ConversationArchived>(|event| {
        event.channels == ["private-chat.members.person.1", "private-chat.members.person.2"]
            && event.payload["conversation_id"] == group.id.get()
            && event.payload["by"] == serde_json::json!({ "kind": "person", "id": 1 })
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn nobody_joins_an_archived_channel_but_its_members_still_open_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let project = Context::new("project", 1)?;
    let channel = open_channel(ADA, NewChannel::of(project.clone())).await?;
    archive(channel.id, ADA).await?;

    let refused = [
        open_channel(GRACE, NewChannel::of(project.clone()).or_join())
            .await
            .map(|_| ()),
        join_channel(channel.id, GRACE).await.map(|_| ()),
    ];

    for refused in refused {
        assert_eq!(refusal(&refused.unwrap_err()), Some(CONVERSATION_ARCHIVED));
    }
    assert_eq!(count("chat_members").await?, 1);
    let opened = open_channel(ADA, NewChannel::of(project).or_join()).await?;
    assert_eq!(opened.id, channel.id);
    assert_eq!(join_channel(channel.id, ADA).await?.id, channel.id);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_archived_conversation_is_in_everyones_archive_and_comes_back(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let group = group_of(&[GRACE]).await?;

    archive(group.id, ADA).await?;
    assert!(conversations_of(GRACE, Shelf::inbox()).await?.is_empty());
    assert_eq!(conversations_of(GRACE, Shelf::archive()).await?.len(), 1);

    let back = unarchive(group.id, ADA).await?;

    assert!(!back.is_archived());
    assert_eq!(conversations_of(GRACE, Shelf::inbox()).await?.len(), 1);
    said(group.id, GRACE, "Back again").await?;
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_an_owner_or_a_moderator_archives(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake()
        .only::<ConversationArchived>()
        .only::<ConversationUnarchived>();
    let group = group_of(&[GRACE]).await?;

    let refused = archive(group.id, GRACE).await.unwrap_err();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(refusal(&refused), Some(ONLY_OWNERS_ARCHIVE));
    events.assert_not_dispatched::<ConversationArchived>();

    archive_as_moderator(group.id, GRACE).await?;
    archive_as_moderator(group.id, GRACE).await?;
    unarchive_as_moderator(group.id, GRACE).await?;

    events.assert_dispatched_times::<ConversationArchived>(1);
    events.assert_dispatched_where::<ConversationArchived>(|archived| archived.by == Some(GRACE));
    events.assert_dispatched_where::<ConversationUnarchived>(|back| back.by == Some(GRACE));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn who_isnt_a_member_neither_archives_nor_deletes(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;

    assert_eq!(
        archive_as_moderator(group.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        delete_conversation(group.id, ALAN).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(count("chat_conversations").await?, 1);
    assert!(
        !laravel_rust_chat::conversation(group.id, ADA)
            .await?
            .conversation
            .is_archived()
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_direct_conversation_is_archived_only_for_oneself(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    for refused in [
        archive_as_moderator(direct.id, ADA).await.map(|_| ()),
        delete_conversation(direct.id, ADA).await,
    ] {
        let refused = refused.unwrap_err();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(refusal(&refused), Some(DIRECT_STAYS));
    }
    assert_eq!(count("chat_conversations").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_moderator_deletes_a_group_for_everyone_with_all_it_held(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let disk = storage::fake("local")?;
    storage::disk("local")?
        .put("chat/minutes.txt", b"minutes".to_vec())
        .await?;
    let group = group_of(&[GRACE, ALAN]).await?;
    let root = said(group.id, ADA, "Minutes for <@p:2>").await?;
    let file = NewAttachment::stored(
        "local",
        "chat/minutes.txt",
        FileName::parse("minutes.txt")?,
        "text/plain",
        7,
    );
    send(
        group.id,
        GRACE,
        NewMessage::text(body("Attached"))
            .in_thread_of(root.id)
            .with_attachments(vec![file]),
    )
    .await?;
    react(root.id, ALAN, Emoji::parse("👍")?).await?;
    let other = group_of(&[GRACE]).await?;
    said(other.id, ADA, "Elsewhere").await?;

    delete_conversation(group.id, ADA).await?;

    for table in ["chat_mentions", "chat_reactions", "chat_attachments"] {
        assert_eq!(count(table).await?, 0, "{table}");
    }
    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(count("chat_messages").await?, 1);
    assert_eq!(count("chat_members").await?, 2);
    disk.assert_missing("chat/minutes.txt").await;
    broadcasts.assert_broadcasted_where::<ConversationDeleted>(|event| {
        event.channels.len() == 3
            && event.channels.contains(&"private-chat.members.person.3".to_owned())
            && event.payload["messages"] == 2
            && event.payload["files"] == 1
    });
    Ok(())
}
