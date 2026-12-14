use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_conversations", |table| {
            table.id();
            table.string("kind").length(16);
            table.string("title").length(120).nullable();
            // The two members of a direct conversation, the lower first: the database keeps one conversation per pair,
            // however many people open it at the same time.
            table.string("direct_key").length(64).nullable().unique();
            // What a channel belongs to, as the application names it: one channel per project, customer or file.
            table.string("context_kind").length(32).nullable();
            table.big_integer("context_id").nullable();
            // No foreign key: the message points back at its conversation, and both go together.
            table.big_integer("last_message_id").nullable();
            table.timestamp("last_activity_at");
            table.big_integer("version").default(1);
            table.timestamps();

            table.check(
                "chat_conversations_kind_check",
                (col("kind").eq("direct") & col("direct_key").is_not_null() & col("context_kind").is_null())
                    | (col("kind").eq("group") & col("direct_key").is_null() & col("context_kind").is_null())
                    | (col("kind").eq("channel") & col("direct_key").is_null()),
            );
            table.check(
                "chat_conversations_context_check",
                (col("context_kind").is_null() & col("context_id").is_null())
                    | (col("context_kind").is_not_null() & col("context_id").is_not_null()),
            );

            // NULLs differ from each other on every database: conversations without a context don't collide.
            table.unique(["context_kind", "context_id"]);
            table.index(["last_activity_at", "id"]);
        })
        .await
}
