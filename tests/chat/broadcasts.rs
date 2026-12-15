//! What each change tells the members' browsers, and on which channel.

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    BROADCAST_TEXT_BYTES, ClientRef, Emoji, MAX_BODY_CHARS, MembersChanged, MessageAppended, MessageDeleted,
    MessageEdited, MessageSent, NewMessage, PinChanged, ReactionChanged, ReadUpTo, add_members, append, delete, edit,
    mark_read, open_direct, pin, react, remove_member, remove_member_as_moderator, send, unpin,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, body, group_of, said};

#[laravel::test(app = common::create_app)]
async fn a_message_goes_to_the_own_channel_of_each_member(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let broadcasts = broadcast::fake();

    let sent = said(direct.id, ADA, "Hello <@p:2>").await?;
    edit(sent.id, ADA, body("Hello again")).await?;
    delete(sent.id, ADA).await?;

    let both = ["private-chat.members.person.1", "private-chat.members.person.2"];
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.channels == both
            && event.payload["message"]["body"] == "Hello <@p:2>"
            && event.payload["message"]["author"] == serde_json::json!({ "kind": "person", "id": 1 })
            && event.payload["document"]["blocks"][0]["content"][1]
                == serde_json::json!({ "type": "mention", "member": { "kind": "person", "id": 2 } })
    });
    broadcasts.assert_broadcasted_where::<MessageEdited>(|event| {
        event.channels == both
            && event.payload["message"]["body"] == "Hello again"
            && event.payload["document"]["blocks"][0]["content"][0]
                == serde_json::json!({ "type": "text", "text": "Hello again" })
    });
    broadcasts.assert_broadcasted_where::<MessageDeleted>(|event| {
        event.channels == both && event.payload["message_id"] == sent.id.get() && event.payload.get("body").is_none()
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_key_of_a_message_stays_out_of_every_broadcast(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let broadcasts = broadcast::fake();

    let sent = send(
        direct.id,
        ADA,
        NewMessage::text(body("Hello")).with_client_ref(ClientRef::parse("web:1")?),
    )
    .await?;
    edit(sent.message.id, ADA, body("Hello again")).await?;

    assert!(sent.message.client_ref.is_some());
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.payload["message"]["id"] == sent.message.id.get() && event.payload["message"]["client_ref"].is_null()
    });
    broadcasts.assert_broadcasted_where::<MessageEdited>(|event| {
        event.payload["message"]["body"] == "Hello again" && event.payload["message"]["client_ref"].is_null()
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_long_text_stays_out_of_the_broadcast_and_the_page_reads_it(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let broadcasts = broadcast::fake();
    let longest = "ü".repeat(MAX_BODY_CHARS);

    let sent = said(direct.id, ADA, &longest).await?;
    edit(sent.id, ADA, body(&"ö".repeat(MAX_BODY_CHARS))).await?;
    let short = said(direct.id, ADA, "Short").await?;
    append(short.id, ADA, &"ä".repeat(3_000)).await?;

    let abridged = |payload: &serde_json::Value| {
        payload["abridged"] == true
            && payload["document"].is_null()
            && payload.to_string().len() <= BROADCAST_TEXT_BYTES
    };
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        abridged(&event.payload)
            && event.payload["message"]["body"].is_null()
            && event.payload["message"]["id"] == sent.id.get()
    });
    broadcasts.assert_broadcasted_where::<MessageEdited>(|event| {
        abridged(&event.payload) && event.payload["message"]["body"].is_null()
    });
    broadcasts.assert_broadcasted_where::<MessageAppended>(|event| {
        abridged(&event.payload) && event.payload["body"].is_null() && event.payload["message_id"] == short.id.get()
    });
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.payload["message"]["body"] == "Short" && event.payload.get("abridged").is_none()
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reading_is_told_to_the_reader_alone(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let sent = said(direct.id, ADA, "Hello").await?;
    let broadcasts = broadcast::fake();

    mark_read(direct.id, GRACE, sent.id).await?;

    broadcasts.assert_broadcasted_where::<ReadUpTo>(|event| {
        event.channels == ["private-chat.members.person.2"]
            && event.payload["up_to"] == sent.id.get()
            && event.payload["unread_count"] == 0
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn reactions_and_pins_go_to_the_members(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Shipped").await?;
    let broadcasts = broadcast::fake();

    react(sent.id, GRACE, Emoji::parse("🎉")?).await?;
    react(sent.id, GRACE, Emoji::parse("🎉")?).await?;
    pin(sent.id, GRACE).await?;
    unpin(sent.id, ADA).await?;

    broadcasts.assert_broadcasted_times::<ReactionChanged>(1);
    let both = ["private-chat.members.person.1", "private-chat.members.person.2"];
    broadcasts.assert_broadcasted_where::<ReactionChanged>(|event| {
        event.channels == both && event.payload["emoji"] == "🎉" && event.payload["change"] == "added"
    });
    broadcasts.assert_broadcasted_where::<PinChanged>(|event| {
        event.channels == both && event.payload["by"] == serde_json::json!({ "kind": "person", "id": 2 })
    });
    broadcasts
        .assert_broadcasted_where::<PinChanged>(|event| event.channels == both && event.payload["change"] == "removed");
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn who_joins_or_leaves_hears_of_it_on_their_own_channel(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let broadcasts = broadcast::fake();

    add_members(group.id, ADA, [ALAN, ROBOT]).await?;
    remove_member(group.id, ADA, GRACE).await?;

    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.channels
            == [
                "private-chat.members.person.1",
                "private-chat.members.person.2",
                "private-chat.members.person.3",
                "private-chat.members.agent.1",
            ]
    });
    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.channels
            == [
                "private-chat.members.person.1",
                "private-chat.members.person.3",
                "private-chat.members.agent.1",
                "private-chat.members.person.2",
            ]
            && event.payload["removed"] == serde_json::json!([{ "kind": "person", "id": 2 }])
    });
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_refused_change_tells_nobody(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let sent = said(group.id, ADA, "Mine").await?;
    let broadcasts = broadcast::fake();

    assert_eq!(
        delete(sent.id, GRACE).await.unwrap_err().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        edit(sent.id, GRACE, body("Hijacked")).await.unwrap_err().status(),
        StatusCode::FORBIDDEN
    );

    broadcasts.assert_nothing_broadcasted();
    Ok(())
}

// The log of an application tells an opening from a change, and a moderator's removal from an owner's.
#[laravel::test(app = common::create_app)]
async fn a_change_of_members_says_how_it_came_about(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();

    let group = group_of(&[GRACE]).await?;
    add_members(group.id, ADA, [ALAN]).await?;
    remove_member(group.id, ADA, GRACE).await?;
    remove_member_as_moderator(group.id, ADA, ALAN).await?;

    let how: Vec<(bool, bool)> = broadcasts
        .broadcasted::<MembersChanged>()
        .iter()
        .map(|event| (event.payload["opened"] == true, event.payload["by_moderator"] == true))
        .collect();
    assert_eq!(how, [(true, false), (false, false), (false, false), (false, true)]);
    Ok(())
}
