use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_messages", |table| {
            // The application's key of a call between the two of a direct conversation, who called, how it went and
            // when it rang.
            table.big_integer("call_id").nullable();
            table.string("caller_kind").length(8).nullable();
            table.big_integer("caller_id").nullable();
            table.string("call_outcome").length(12).nullable();
            table.timestamp("called_at").nullable();

            table.drop_check("chat_messages_kind_check");
            table.check(
                "chat_messages_kind_check",
                col("kind").is_in(["text", "system", "transcript", "voice", "call"]),
            );
            // A call has all five until it is deleted; any other message has none.
            table.check(
                "chat_messages_call_check",
                (col("kind").eq("call")
                    & col("deleted_at").is_null()
                    & col("call_id").is_not_null()
                    & col("caller_kind").is_not_null()
                    & col("caller_kind").is_in(["person", "agent"])
                    & col("caller_id").is_not_null()
                    & col("call_outcome").is_not_null()
                    & col("call_outcome").is_in(["missed"])
                    & col("called_at").is_not_null())
                    | ((col("kind").ne("call") | col("deleted_at").is_not_null())
                        & col("call_id").is_null()
                        & col("caller_kind").is_null()
                        & col("caller_id").is_null()
                        & col("call_outcome").is_null()
                        & col("called_at").is_null()),
            );
            table
                .unique(["conversation_id", "call_id"])
                .name("chat_messages_call_unique");
        })
        .await
}
