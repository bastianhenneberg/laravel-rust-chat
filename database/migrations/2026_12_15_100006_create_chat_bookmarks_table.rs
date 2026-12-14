use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_bookmarks", |table| {
            table.id();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.foreign_id("message_id").references("chat_messages").cascade_on_delete();
            table.timestamp("created_at");

            table.check("chat_bookmarks_member_kind_check", col("member_kind").is_in(["person", "agent"]));

            // A member's bookmarks by their messages, which `bookmarks_of` reads the newest first.
            table.unique(["member_kind", "member_id", "message_id"]);
            table.index("message_id");
        })
        .await
}
