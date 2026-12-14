use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_attachments", |table| {
            // How long a voice message plays, as the page that recorded it measured: a recording from a browser
            // doesn't say so itself.
            table.integer("duration_ms").nullable();
        })
        .await
}
