use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_messages", |table| {
            // A message of only files, or a voice message, has no text; a deleted message never has one.
            table.drop_check("chat_messages_body_check");
            table.check(
                "chat_messages_body_check",
                col("deleted_at").is_null() | col("body").is_null(),
            );
        })
        .await
}
