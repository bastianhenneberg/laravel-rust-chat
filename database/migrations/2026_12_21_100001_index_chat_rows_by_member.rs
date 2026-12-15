use laravel::db::Transaction;

/// What a member wrote, reacted with or pinned, found by the member: for their export, and for deleting it once their
/// account is gone.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_messages", |table| {
            table.index(["author_kind", "author_id", "id"]);
            // The threads whose retention ran out: roots by when they were sent.
            table.index(["thread_root_id", "created_at"]);
        })
        .await?;
    tx.schema()
        .alter("chat_reactions", |table| {
            table.index(["member_kind", "member_id", "message_id"]);
        })
        .await?;
    tx.schema()
        .alter("chat_pins", |table| {
            table.index(["pinned_by_kind", "pinned_by_id"]);
        })
        .await
}
