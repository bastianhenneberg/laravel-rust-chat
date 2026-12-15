use laravel::db::{Transaction, col};

/// A member whose account is gone keeps a place without anything of theirs, so that a channel following its context
/// never brings them back.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_members", |table| {
            table.drop_check("chat_members_left_how_check");
            table.check(
                "chat_members_left_how_check",
                col("left_how").is_in(["self", "owner", "moderator", "sync", "forgotten"]),
            );
        })
        .await
}
