use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_members", |table| {
            table.id();
            table.foreign_id("conversation_id").references("chat_conversations").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.string("role").length(8);
            table.string("notify").length(12).default("all");
            table.timestamp("muted_until").nullable();
            table.big_integer("last_read_message_id").nullable();
            // Kept with every message, so the unread counts of a list are read from these rows instead of counted.
            table.integer("unread_count").default(0);
            table.integer("unread_replies").default(0);
            table.integer("unread_mentions").default(0);
            table.boolean("is_pinned").default(false);
            table.timestamp("archived_at").nullable();
            table.text("draft").nullable();
            table.timestamp("joined_at");
            // A member who left keeps the row: their messages still name them.
            table.timestamp("left_at").nullable();

            table.check("chat_members_member_kind_check", col("member_kind").is_in(["person", "agent"]));
            table.check("chat_members_role_check", col("role").is_in(["owner", "member"]));
            table.check("chat_members_notify_check", col("notify").is_in(["all", "mentions", "none"]));
            table.check(
                "chat_members_unread_check",
                col("unread_count").ge(0)
                    & col("unread_replies").ge(0)
                    & col("unread_mentions").ge(0)
                    & col("unread_mentions").le(col("unread_count") + col("unread_replies")),
            );

            table.unique(["conversation_id", "member_kind", "member_id"]);
            // A member's conversations.
            table.index(["member_kind", "member_id", "left_at", "archived_at"]);
        })
        .await
}
