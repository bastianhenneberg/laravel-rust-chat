use laravel::db::Transaction;

/// The rows a change locks when the row it changes may not be there yet: `opening`, which every opening of a direct
/// conversation or of a context's channel locks first, so that two never look for the same one at the same time.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_locks", |table| {
            table.string("name").length(32).primary();
        })
        .await?;
    tx.query("insert into chat_locks (name) values ('opening')").insert().await?;
    Ok(())
}
