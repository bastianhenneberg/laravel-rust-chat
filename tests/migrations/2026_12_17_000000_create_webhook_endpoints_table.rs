use laravel::db::Transaction;

/// The endpoints that hear of the chat's events for a member, such as the service of an AI agent.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("webhook_endpoints", |table| {
            table.id();
            table.string("member");
            table.string("url");
            table.string("secret");
            table.boolean("gone").default(false);
        })
        .await
}
