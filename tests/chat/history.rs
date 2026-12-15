//! Reading messages and conversations a page at a time, each page in a fixed number of queries.

use laravel::testing::prelude::*;
use laravel_rust_chat::{
    Emoji, MessageId, NewMessage, PER_PAGE, Page, Shelf, conversations_of, messages, open_direct, react, send, thread,
};

use crate::common::{self, ADA, ALAN, GRACE, body, group_of, queries, recording, said};

async fn sent(count: u64, conversation: laravel_rust_chat::ConversationId) -> laravel::Result<Vec<MessageId>> {
    let mut ids = Vec::new();
    for index in 0..count {
        let author = if index % 2 == 0 { ADA } else { GRACE };
        ids.push(said(conversation, author, &format!("Message {index}")).await?.id);
    }
    Ok(ids)
}

#[laravel::test(app = common::create_app)]
async fn a_page_of_messages_takes_four_queries(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let ids = sent(PER_PAGE + 10, direct.id).await?;
    for id in &ids[ids.len() - 5..] {
        react(*id, GRACE, Emoji::parse("👍")?).await?;
    }
    let statements = recording();

    let page = messages(direct.id, ADA, Page::Latest).await?;

    let queries = queries(&statements);
    // The reader's membership, the page, its reactions and its files.
    assert_eq!(queries.len(), 4, "{queries:#?}");
    assert!(
        queries[1].contains("order by") && queries[1].contains("limit 51"),
        "{}",
        queries[1]
    );
    assert!(page.has_more);
    let page_ids: Vec<MessageId> = page.messages.iter().map(|message| message.id).collect();
    assert_eq!(page_ids, ids[10..]);
    assert_eq!(page.messages[page.messages.len() - 1].reactions.len(), 1);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn pages_go_back_and_forth_from_a_message(_app: Application) -> laravel::Result<()> {
    let direct = open_direct(ADA, GRACE).await?;
    let ids = sent(PER_PAGE + 10, direct.id).await?;

    let before = messages(direct.id, ADA, Page::Before(ids[10])).await?;
    let after = messages(direct.id, ADA, Page::After(ids[4])).await?;

    let before_ids: Vec<MessageId> = before.messages.iter().map(|message| message.id).collect();
    let after_ids: Vec<MessageId> = after.messages.iter().map(|message| message.id).collect();
    assert_eq!(before_ids, ids[..10]);
    assert!(!before.has_more);
    assert_eq!(after_ids, ids[5..55]);
    assert!(after.has_more);
    let last_page = messages(direct.id, ADA, Page::After(ids[9])).await?;
    assert_eq!(last_page.messages.len(), 50);
    assert!(!last_page.has_more);
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn a_thread_takes_four_queries_and_only_a_member_reads_it(_app: Application) -> laravel::Result<()> {
    let group = group_of(&[GRACE]).await?;
    let question = said(group.id, ADA, "Ship?").await?;
    for index in 0..5 {
        send(
            group.id,
            GRACE,
            NewMessage::text(body(&format!("Reply {index}"))).in_thread_of(question.id),
        )
        .await?;
    }
    let statements = recording();

    let read = thread(question.id, ADA, Page::Latest).await?;

    let queries = queries(&statements);
    // The root with the reader's membership, the replies, and the reactions and files of both.
    assert_eq!(queries.len(), 4, "{queries:#?}");
    assert_eq!(
        (read.root.id, read.replies.messages.len(), read.replies.has_more),
        (question.id, 5, false)
    );
    assert_eq!(
        thread(question.id, ALAN, Page::Latest).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    let reply = read.replies.messages[0].id;
    assert_eq!(
        thread(reply, ADA, Page::Latest).await.unwrap_err().status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[laravel::test(app = common::create_app)]
async fn the_list_of_conversations_takes_four_queries_most_recent_first(_app: Application) -> laravel::Result<()> {
    let older = open_direct(ADA, GRACE).await?;
    let newer = group_of(&[ALAN]).await?;
    said(older.id, GRACE, "Old news").await?;
    let latest = said(newer.id, ALAN, "Fresh <@p:1>").await?;
    let statements = recording();

    let listed = conversations_of(ADA, Shelf::inbox()).await?;

    let queries = queries(&statements);
    // The memberships with their order, the conversations, their last messages and the mentions of those that
    // mention someone.
    assert_eq!(queries.len(), 4, "{queries:#?}");
    let ids: Vec<_> = listed.iter().map(|listed| listed.conversation.id).collect();
    assert_eq!(ids, [newer.id, older.id]);
    assert_eq!(
        listed[0].last_message.as_ref().map(|message| message.id),
        Some(latest.id)
    );
    assert_eq!(
        (listed[0].membership.unread_count, listed[0].membership.unread_mentions),
        (1, 1)
    );
    let rest = conversations_of(ADA, Shelf::inbox().after(&listed[0].conversation)).await?;
    assert_eq!(
        rest.iter().map(|listed| listed.conversation.id).collect::<Vec<_>>(),
        [older.id]
    );
    assert_eq!(conversations_of(ALAN, Shelf::inbox()).await?.len(), 1);
    Ok(())
}
