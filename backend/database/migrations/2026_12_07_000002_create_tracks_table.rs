use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tracks", |table| {
            table.uuid("id").primary();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("subject").length(16).default("person");
            table.string("storage").length(24).default("photos");
            table.jsonb("guides");
            table.jsonb("reminder");
            table.string("timezone").length(64).default("UTC");
            table.integer("position").default(0);
            table.timestamps();

            table.index(["user_id", "position"]);
        })
        .await
}
