//! A member's own settings of a conversation: notifications, muting, pinning, archiving and the draft.

use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Body, DRAFT_TOO_LONG, Draft, FileName, MAX_BODY_CHARS, NewAttachment, NewMessage, Notify, ParseError, Preferences,
    Shelf, conversations_of, membership_of, open_direct, save_draft, send, set_preferences,
};

use crate::common::{self, ADA, ALAN, GRACE};

#[laravel::test(app = common::create_app)]
async fn a_member_sets_how_they_hear_of_a_conversation(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let until: laravel::time::Timestamp = "2027-01-04T08:00:00Z".parse()?;

    let set = set_preferences(
        direct.id,
        GRACE,
        Preferences::new().notify(Notify::Mentions).muted_until(until).pinned(),
    )
    .await?;

    assert_eq!(
        (set.notify, set.muted_until, set.is_pinned),
        (Notify::Mentions, Some(until), true)
    );
    let ada = membership_of(direct.id, ADA).await?;
    assert_eq!(
        (ada.notify, ada.muted_until, ada.is_pinned),
        (Notify::Everything, None, false)
    );

    let unset = set_preferences(direct.id, GRACE, Preferences::new().unmuted().unpinned()).await?;
    assert_eq!(
        (unset.notify, unset.muted_until, unset.is_pinned),
        (Notify::Mentions, None, false)
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn an_archived_conversation_leaves_the_inbox(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    set_preferences(direct.id, GRACE, Preferences::new().archived()).await?;

    assert!(conversations_of(GRACE, Shelf::inbox()).await?.is_empty());
    assert_eq!(conversations_of(GRACE, Shelf::archive()).await?.len(), 1);
    assert_eq!(conversations_of(ADA, Shelf::inbox()).await?.len(), 1);
    set_preferences(direct.id, GRACE, Preferences::new().unarchived()).await?;
    assert_eq!(conversations_of(GRACE, Shelf::inbox()).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_draft_is_kept_for_its_member_alone(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    save_draft(direct.id, GRACE, Some(Draft::parse("Half a thought")?)).await?;

    let draft = membership_of(direct.id, GRACE).await?.draft;
    assert_eq!(draft.as_ref().map(Draft::as_str), Some("Half a thought"));
    assert_eq!(membership_of(direct.id, ADA).await?.draft, None);
    save_draft(direct.id, GRACE, Some(Draft::parse("  \n ")?)).await?;
    assert_eq!(membership_of(direct.id, GRACE).await?.draft, None);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_message_to_the_conversation_takes_the_place_of_the_draft(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let root = send(direct.id, ADA, NewMessage::text(Body::parse("Monday?")?))
        .await?
        .message;
    save_draft(direct.id, GRACE, Some(Draft::parse("Agreed")?)).await?;
    save_draft(direct.id, ADA, Some(Draft::parse("Still writing")?)).await?;

    send(
        direct.id,
        GRACE,
        NewMessage::text(Body::parse("In the thread")?).in_thread_of(root.id),
    )
    .await?;
    let draft = membership_of(direct.id, GRACE).await?.draft;
    assert_eq!(draft.as_ref().map(Draft::as_str), Some("Agreed"));
    let recording = NewAttachment::stored("local", "chat/note.ogg", FileName::parse("note.ogg")?, "audio/ogg", 3);
    send(direct.id, GRACE, NewMessage::voice(recording)).await?;
    let draft = membership_of(direct.id, GRACE).await?.draft;
    assert_eq!(draft.as_ref().map(Draft::as_str), Some("Agreed"));

    send(direct.id, GRACE, NewMessage::text(Body::parse("Agreed")?)).await?;
    assert_eq!(membership_of(direct.id, GRACE).await?.draft, None);
    let draft = membership_of(direct.id, ADA).await?.draft;
    assert_eq!(draft.as_ref().map(Draft::as_str), Some("Still writing"));
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_a_member_changes_their_settings(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;

    let refused = set_preferences(direct.id, ALAN, Preferences::new().pinned())
        .await
        .unwrap_err();
    let draft = save_draft(direct.id, ALAN, None).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(draft.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[test]
fn a_draft_is_as_long_as_a_message_at_most() {
    Draft::parse(&"a".repeat(MAX_BODY_CHARS)).unwrap();
    let too_long = Draft::parse(&"a".repeat(MAX_BODY_CHARS + 1)).unwrap_err();
    assert_eq!(too_long, ParseError::Draft);
    assert_eq!(too_long.message(), DRAFT_TOO_LONG);
}
