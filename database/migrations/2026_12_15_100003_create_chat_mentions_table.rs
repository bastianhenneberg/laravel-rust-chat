use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_mentions", |table| {
            table.id();
            table.foreign_id("message_id").references("chat_messages").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");

            table.check("chat_mentions_member_kind_check", col("member_kind").is_in(["person", "agent"]));

            table.unique(["message_id", "member_kind", "member_id"]);
            // Where someone was mentioned.
            table.index(["member_kind", "member_id", "message_id"]);
        })
        .await
}
