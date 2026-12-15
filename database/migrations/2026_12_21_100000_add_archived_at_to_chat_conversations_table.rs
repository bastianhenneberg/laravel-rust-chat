use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_conversations", |table| {
            // Archived for everyone: nobody writes in it any more, and it is deleted once its retention ran out.
            table.timestamp("archived_at").nullable();

            table.index("archived_at");
        })
        .await
}
