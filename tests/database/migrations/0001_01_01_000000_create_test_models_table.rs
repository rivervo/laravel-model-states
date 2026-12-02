use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("test_models", |table| {
            table.increments("id");
            table.string("state").nullable();
            table.string("message").nullable();
            table.timestamps();
        })
        .await
}
