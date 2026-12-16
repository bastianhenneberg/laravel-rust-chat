//! What each change tells the members' browsers, and on which channel.

use std::collections::HashMap;

use laravel::broadcast;
use laravel::db::col;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Availability, BROADCAST_TEXT_BYTES, ChatAccount, ChatDirectory, ChatServiceProvider, ClientRef,
    ConversationArchived, ConversationDeleted, ConversationUnarchived, Emoji, MAX_BODY_CHARS, Member, MembersChanged,
    MessageAppended, MessageDeleted, MessageEdited, MessageSent, MessagesForgotten, NewGroup, NewMessage, PinChanged,
    PresenceChanged, Profile, ReactionChanged, ReadUpTo, Status, StatusChanged, Typing, add_members,
    add_members_as_moderator, append, archive, beat, delete, delete_conversation, edit, forget_member, mark_read,
    open_direct, pin, react, remove_member, remove_member_as_moderator, send, set_status, unarchive, unpin,
};

use crate::common::{self, ADA, ALAN, GRACE, ROBOT, body, group_of, said};
use crate::web::{self, User};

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
    add_members_as_moderator(group.id, ADA, [ALAN]).await?;

    let how: Vec<(bool, bool)> = broadcasts
        .broadcasted::<MembersChanged>()
        .iter()
        .map(|event| (event.payload["opened"] == true, event.payload["by_moderator"] == true))
        .collect();
    assert_eq!(
        how,
        [
            (true, false),
            (false, false),
            (false, false),
            (false, true),
            (false, true)
        ]
    );
    Ok(())
}

/// The test application's directory, in which only who may use the chat hears of a change.
struct OnlyWhoMayUse;

impl ChatDirectory for OnlyWhoMayUse {
    fn profiles(&self, members: &[Member]) -> impl Future<Output = laravel::Result<HashMap<Member, Profile>>> + Send {
        ChatDirectory::profiles(&web::Directory, members)
    }

    fn search(
        &self,
        viewer: Member,
        text: &str,
        limit: usize,
    ) -> impl Future<Output = laravel::Result<Vec<(Member, Profile)>>> + Send {
        ChatDirectory::search(&web::Directory, viewer, text, limit)
    }

    fn reachable(&self, by: Member, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        ChatDirectory::reachable(&web::Directory, by, members)
    }

    async fn who_may_hear(&self, members: &[Member]) -> laravel::Result<Vec<Member>> {
        let people: Vec<i64> = members.iter().map(|member| member.id()).collect();
        let users: Vec<User> = User::query().filter(col("id").is_in(&people)).get().await?;
        Ok(users
            .iter()
            .filter(|user| user.abilities.split(',').any(|granted| granted == "Use"))
            .map(ChatAccount::member)
            .collect())
    }
}

fn create_app_where_only_who_may_use_hears() -> Application {
    web::configure_chat(
        ChatServiceProvider::new()
            .directory(OnlyWhoMayUse)
            .events(web::Announcer),
    )
    .refresh_database()
    .create()
}

// A page left open after its account was switched off stays connected to Reverb, which asked only when it subscribed:
// the change goes to who still may use the chat alone, asked once for all of them.
#[laravel::test(app = create_app_where_only_who_may_use_hears)]
async fn only_who_may_still_use_the_chat_hears_of_a_change_asked_once_for_all(
    _app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::may_do("Alan", &[]).await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        NewGroup::new().with_members([grace.member(), alan.member()]),
    )
    .await?;

    let statements = common::recording();
    said(group.id, ada.member(), "Hello").await?;
    let asked = common::queries(&statements)
        .into_iter()
        .filter(|sql| sql.contains("users"))
        .count();
    set_status(alan.member(), Status::new(Availability::Busy)).await?;

    assert_eq!(asked, 1, "one read for every member");
    broadcasts.assert_broadcasted_where::<MessageSent>(|event| {
        event.channels
            == [
                format!("private-chat.members.person.{}", ada.id),
                format!("private-chat.members.person.{}", grace.id),
            ]
            && event.payload["message"]["body"] == "Hello"
    });
    broadcasts.assert_broadcasted_where::<StatusChanged>(|event| {
        event.channels
            == [
                format!("private-chat.members.person.{}", ada.id),
                format!("private-chat.members.person.{}", grace.id),
            ]
    });
    Ok(())
}

// Every change a conversation hears of goes past the same question: the page left open of who may no longer use the
// chat hears of none of them, while the others do.
#[laravel::test(app = create_app_where_only_who_may_use_hears)]
async fn who_may_no_longer_use_the_chat_hears_of_no_change(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::may_do("Alan", &[]).await?;
    let linus = User::using("Linus").await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        NewGroup::new().with_members([grace.member(), alan.member()]),
    )
    .await?;
    let first = said(group.id, ada.member(), "Hello").await?;

    edit(first.id, ada.member(), body("Hello again")).await?;
    append(first.id, ada.member(), "and more").await?;
    react(first.id, grace.member(), Emoji::parse("👍")?).await?;
    pin(first.id, grace.member()).await?;
    unpin(first.id, grace.member()).await?;
    web::send(
        &app,
        "POST",
        &format!("/chat/conversations/{}/typing", group.id),
        Some(&ada),
        None,
    )
    .await
    .assert_no_content();
    add_members(group.id, ada.member(), [linus.member()]).await?;
    said(group.id, linus.member(), "Hi all").await?;
    beat(ada.member()).await?;
    delete(first.id, ada.member()).await?;
    archive(group.id, ada.member()).await?;
    unarchive(group.id, ada.member()).await?;
    forget_member(linus.member()).await?;
    delete_conversation(group.id, ada.member()).await?;

    let his = format!("private-chat.members.person.{}", alan.id);
    let hers = format!("private-chat.members.person.{}", grace.id);
    for (name, events) in [
        ("MessageEdited", broadcasts.broadcasted::<MessageEdited>()),
        ("MessageAppended", broadcasts.broadcasted::<MessageAppended>()),
        ("ReactionChanged", broadcasts.broadcasted::<ReactionChanged>()),
        ("PinChanged", broadcasts.broadcasted::<PinChanged>()),
        ("Typing", broadcasts.broadcasted::<Typing>()),
        ("MembersChanged", broadcasts.broadcasted::<MembersChanged>()),
        ("PresenceChanged", broadcasts.broadcasted::<PresenceChanged>()),
        ("MessageDeleted", broadcasts.broadcasted::<MessageDeleted>()),
        ("ConversationArchived", broadcasts.broadcasted::<ConversationArchived>()),
        (
            "ConversationUnarchived",
            broadcasts.broadcasted::<ConversationUnarchived>(),
        ),
        ("MessagesForgotten", broadcasts.broadcasted::<MessagesForgotten>()),
        ("ConversationDeleted", broadcasts.broadcasted::<ConversationDeleted>()),
    ] {
        assert!(
            events.iter().any(|event| event.channels.contains(&hers)),
            "{name} reaches Grace"
        );
        assert!(
            events.iter().all(|event| !event.channels.contains(&his)),
            "{name} doesn't reach Alan"
        );
    }
    Ok(())
}

// Who is taken out after they may no longer use the chat isn't told either: their page hears nothing at all any more.
#[laravel::test(app = create_app_where_only_who_may_use_hears)]
async fn who_may_no_longer_use_the_chat_isnt_told_they_were_taken_out(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::may_do("Alan", &[]).await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        NewGroup::new().with_members([grace.member(), alan.member()]),
    )
    .await?;

    remove_member(group.id, ada.member(), alan.member()).await?;

    broadcasts.assert_broadcasted_where::<MembersChanged>(|event| {
        event.payload["removed"] == serde_json::json!([{ "kind": "person", "id": alan.id }])
            && event.channels
                == [
                    format!("private-chat.members.person.{}", ada.id),
                    format!("private-chat.members.person.{}", grace.id),
                ]
    });
    Ok(())
}

// Nor is a new message announced to them, by a push or by the webhook that goes before it: both are told the same.
#[laravel::test(app = create_app_where_only_who_may_use_hears)]
async fn who_may_no_longer_use_the_chat_gets_no_announcement(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::admin("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::may_do("Alan", &[]).await?;
    let group = laravel_rust_chat::create_group(
        ada.member(),
        NewGroup::new().with_members([grace.member(), alan.member()]),
    )
    .await?;

    let sent = said(group.id, ada.member(), "Hello").await?;

    assert_eq!(web::announced(sent.id).await?, [(grace.member().to_string(), false)]);
    Ok(())
}
