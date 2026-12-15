use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_presence", |table| {
            table.id();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.timestamp("seen_at");
            table.boolean("gone").default(false);
            table.timestamp("left_at").nullable();

            table.check("chat_presence_member_kind_check", col("member_kind").is_in(["person", "agent"]));

            // One row per member, when their page last said they were there and whether it said goodbye since: no
            // history of who was online when.
            table.unique(["member_kind", "member_id"]);
        })
        .await
}
