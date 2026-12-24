//! Finding messages by their words: German on PostgreSQL, with what a member may read and nothing else.

use laravel::db::{self, Driver};
use laravel::testing::prelude::*;
use laravel_rust_chat::{MessageId, NewMessage, Search, add_members, delete, open_direct, remove_member, search, send};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, said, searches_uncommitted};

/// The texts of the messages `viewer` finds with `search`, the newest first.
async fn found(viewer: laravel_rust_chat::Member, search_for: Search) -> laravel::Result<Vec<String>> {
    Ok(search(viewer, search_for)
        .await?
        .messages
        .into_iter()
        .filter_map(|message| message.body.map(|body| body.as_str().to_owned()))
        .collect())
}

#[laravel::test(app = common::create_app)]
async fn words_are_found_whatever_their_case_and_umlauts(_app: Application) -> laravel::Result<()> {
    if !searches_uncommitted() {
        return Ok(());
    }
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Die Größe der Bücher stimmt").await?;
    said(group.id, ADA, "Nichts davon").await?;

    for words in ["bücher", "BÜCHER", "größe", "Bücher Größe"] {
        assert_eq!(
            found(GRACE, Search::words(words)?).await?,
            ["Die Größe der Bücher stimmt"],
            "{words}"
        );
    }
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn postgres_finds_a_word_in_its_other_forms(_app: Application) -> laravel::Result<()> {
    if db::default_connection()?.driver() != Driver::Postgres {
        return Ok(());
    }
    let group = group_of(&[GRACE]).await?;
    said(group.id, ADA, "Die Rechnung ist bezahlt").await?;
    said(group.id, ADA, "Zwei Rechnungen fehlen").await?;
    said(group.id, ADA, "Keine Ahnung").await?;

    assert_eq!(
        found(GRACE, Search::words("Rechnungen")?).await?,
        ["Zwei Rechnungen fehlen", "Die Rechnung ist bezahlt"]
    );
    assert_eq!(
        found(GRACE, Search::words("rechnung -bezahlt")?).await?,
        ["Zwei Rechnungen fehlen"]
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn only_what_the_viewer_may_read_now_is_found(_app: Application) -> laravel::Result<()> {
    if !searches_uncommitted() {
        return Ok(());
    }
    let group = group_of(&[GRACE]).await?;
    let direct = open_direct(ADA, ALAN).await?;
    said(group.id, ADA, "Treffen am Montag").await?;
    said(direct.id, ADA, "Treffen nur mit Alan").await?;
    let deleted = said(group.id, ADA, "Treffen abgesagt").await?;
    delete(deleted.id, ADA).await?;

    assert_eq!(found(GRACE, Search::words("treffen")?).await?, ["Treffen am Montag"]);
    remove_member(group.id, GRACE, GRACE).await?;
    assert_eq!(found(GRACE, Search::words("treffen")?).await?, Vec::<String>::new());
    add_members(group.id, ADA, [ALAN]).await?;
    assert_eq!(
        found(ALAN, Search::words("treffen")?).await?,
        ["Treffen nur mit Alan", "Treffen am Montag"]
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn filters_narrow_a_search_and_pages_go_back_by_key(_app: Application) -> laravel::Result<()> {
    if !searches_uncommitted() {
        return Ok(());
    }
    let group = group_of(&[GRACE]).await?;
    let other = group_of(&[GRACE]).await?;
    let first = said(group.id, ADA, "Termin eins").await?;
    said(group.id, GRACE, "Termin zwei").await?;
    said(other.id, ADA, "Termin drei").await?;
    for index in 0..60 {
        send(other.id, GRACE, NewMessage::text(body(&format!("Termin {index}")))).await?;
    }

    assert_eq!(
        found(GRACE, Search::words("termin")?.in_conversation(group.id)).await?,
        ["Termin zwei", "Termin eins"]
    );
    assert_eq!(
        found(GRACE, Search::words("termin")?.in_conversation(group.id).by(ADA)).await?,
        ["Termin eins"]
    );
    let later = first.created_at;
    assert_eq!(
        found(
            GRACE,
            Search::words("termin")?.in_conversation(group.id).sent_before(later)
        )
        .await?,
        Vec::<String>::new()
    );
    assert_eq!(
        found(
            GRACE,
            Search::words("termin")?.in_conversation(group.id).sent_after(later)
        )
        .await?
        .len(),
        2
    );
    assert_eq!(
        found(GRACE, Search::words("termin")?.with_files()).await?,
        Vec::<String>::new()
    );

    let page = search(GRACE, Search::words("termin")?).await?;
    let last: MessageId = page.messages.last().unwrap().id;
    let next = search(GRACE, Search::words("termin")?.before(last)).await?;
    assert_eq!((page.messages.len(), page.has_more), (50, true));
    assert_eq!((next.messages.len(), next.has_more), (13, false));
    assert!(next.messages.iter().all(|message| message.id < last));
    Ok(())
}

#[laravel::test(app = common::create_app)]
fn a_search_has_words_and_no_control_characters(_app: Application) {
    for refused in ["", "   ", "\u{200b}", "a\u{7}b", "a\u{202E}b", &"x".repeat(201)] {
        assert!(Search::words(refused).is_err(), "{refused:?}");
    }
}
