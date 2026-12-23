use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("exports", |table| {
            table.uuid("id").primary();
            table.foreign_uuid("track_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // The API key that asked. Revoking it ends its exports...
            table.foreign_id("access_token_id").constrained().cascade_on_delete();
            table.timestamp("approved_at").nullable();
            table.timestamp("declined_at").nullable();
            table.timestamp("expires_at");
            table.timestamp("files_purged_at").nullable();
            table.timestamps();

            table.index(["user_id", "expires_at"]);
            table.index(["track_id"]);
            table.index(["access_token_id"]);
        })
        .await
}
