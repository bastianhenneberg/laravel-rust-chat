use laravel::db::Transaction;

/// What the application was told of new messages, one row per member who hears of one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("announcements", |table| {
            table.id();
            table.big_integer("message_id");
            table.string("member");
            table.boolean("mentioned");
        })
        .await
}
