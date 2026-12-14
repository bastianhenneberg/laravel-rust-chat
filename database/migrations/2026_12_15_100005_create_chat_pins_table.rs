use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_pins", |table| {
            table.id();
            table.foreign_id("conversation_id").references("chat_conversations").cascade_on_delete();
            table.foreign_id("message_id").references("chat_messages").cascade_on_delete();
            table.string("pinned_by_kind").length(8);
            table.big_integer("pinned_by_id");
            table.timestamp("created_at");

            table.check("chat_pins_pinned_by_kind_check", col("pinned_by_kind").is_in(["person", "agent"]));

            table.unique(["conversation_id", "message_id"]);
            table.index("message_id");
        })
        .await
}
