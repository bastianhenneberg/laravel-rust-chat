use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_attachments", |table| {
            table.id();
            table.foreign_id("message_id").references("chat_messages").cascade_on_delete();
            table.string("disk").length(32);
            table.string("path").length(255);
            table.string("name").length(255);
            // The type read from the file's first bytes, never from its name.
            table.string("media_type").length(127);
            table.big_integer("size");
            // Filled in for a voice message once its transcription ran.
            table.text("transcript").nullable();
            table.timestamp("created_at");

            table.check("chat_attachments_size_check", col("size").ge(0));

            table.index("message_id");
        })
        .await
}
