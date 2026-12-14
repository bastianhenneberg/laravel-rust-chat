use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_reactions", |table| {
            table.id();
            table.foreign_id("message_id").references("chat_messages").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.string("emoji").length(32);
            table.timestamp("created_at");

            table.check("chat_reactions_member_kind_check", col("member_kind").is_in(["person", "agent"]));

            table.unique(["message_id", "member_kind", "member_id", "emoji"]);
        })
        .await
}
