use laravel::db::Transaction;

/// Who is on the team of which project, for the channels that follow their project's team.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_members", |table| {
            table.id();
            table.big_integer("project_id");
            table.big_integer("person_id");
        })
        .await
}
