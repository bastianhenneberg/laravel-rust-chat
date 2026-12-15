use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_members", |table| {
            // How a member left: a channel following its context brings back only who it took out itself, never who
            // left or whom an owner or a moderator took out.
            table.string("left_how").length(9).nullable();
            table.check(
                "chat_members_left_how_check",
                col("left_how").is_in(["self", "owner", "moderator", "sync"]),
            );
        })
        .await
}
