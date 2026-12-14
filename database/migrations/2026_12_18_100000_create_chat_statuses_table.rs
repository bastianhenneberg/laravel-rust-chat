use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_statuses", |table| {
            table.id();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.string("availability").length(16);
            table.string("note").length(80).nullable();
            table.timestamp("until").nullable();
            table.timestamp("updated_at");

            table.check("chat_statuses_member_kind_check", col("member_kind").is_in(["person", "agent"]));
            table.check(
                "chat_statuses_availability_check",
                col("availability").is_in(["available", "busy", "away", "do_not_disturb"]),
            );

            // One status per member, overwritten when it changes: no history of who was reachable when.
            table.unique(["member_kind", "member_id"]);
        })
        .await
}
