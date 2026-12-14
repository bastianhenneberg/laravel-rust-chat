use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_messages", |table| {
            table.id();
            table.foreign_id("conversation_id").references("chat_conversations").cascade_on_delete();
            table.string("author_kind").length(8).nullable();
            table.big_integer("author_id").nullable();
            table.string("kind").length(12);
            // CommonMark without HTML, mentions as `<@p:12>`; empty once the message is deleted.
            table.text("body").nullable();
            table.foreign_id("thread_root_id").nullable().references("chat_messages").cascade_on_delete();
            table.integer("thread_reply_count").default(0);
            table.timestamp("thread_last_reply_at").nullable();
            table.timestamp("edited_at").nullable();
            // A deleted message stays as a tombstone, so its thread keeps its place.
            table.timestamp("deleted_at").nullable();
            // The sender's own key for the message: sent again, it is the same message.
            table.string("client_ref").length(64).nullable();
            table.timestamp("created_at");

            table.check("chat_messages_kind_check", col("kind").is_in(["text", "system", "transcript", "voice"]));
            table.check(
                "chat_messages_author_check",
                (col("author_kind").is_null() & col("author_id").is_null() & col("client_ref").is_null())
                    | (col("author_kind").is_in(["person", "agent"]) & col("author_id").is_not_null()),
            );
            table.check(
                "chat_messages_body_check",
                (col("deleted_at").is_null() & col("body").is_not_null())
                    | (col("deleted_at").is_not_null() & col("body").is_null()),
            );
            table.check("chat_messages_thread_check", col("thread_reply_count").ge(0));

            // A conversation's messages, and a thread's replies, a page at a time.
            table.index(["conversation_id", "thread_root_id", "id"]);
            table.index(["conversation_id", "id"]);
            table.index(["thread_root_id", "id"]);
            table
                .unique(["conversation_id", "author_kind", "author_id", "client_ref"])
                .name("chat_messages_client_ref_unique");
        })
        .await
}
