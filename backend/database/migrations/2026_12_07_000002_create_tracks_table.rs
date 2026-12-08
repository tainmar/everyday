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
            table.string("timezone").length(64).default("UTC");
            table.timestamps();
            // Recently Deleted: purged for good 7 days later (see `trash::purge_expired`)...
            table.timestamp("deleted_at").nullable().index();
            table.timestamp("files_purged_at").nullable();

            table.index(["user_id"]);
        })
        .await
}
