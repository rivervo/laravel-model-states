use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("test_models", |table| {
            table.increments("id");
            table.string("state").nullable();
            table.string("message").nullable();
            table.timestamps();
        })
        .await
}
