use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let driver = tx.driver();
    tx.schema()
        .alter("chat_messages", |table| {
            // What a search reads of a message: its words in lowercase, without Markdown or mentions, and the
            // transcript of a voice message; empty once the message is deleted.
            table.text("search_text").nullable();
            // SQLite has no full-text index; a search there reads the column with `like`.
            match driver {
                Driver::Postgres => {
                    table.full_text(["search_text"]).language("german");
                }
                Driver::MySql | Driver::MariaDb => {
                    table.full_text(["search_text"]);
                }
                Driver::Sqlite => {}
            }
        })
        .await
}
