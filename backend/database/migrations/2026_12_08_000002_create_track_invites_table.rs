use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("track_invites", |table| {
            table.id();
            table.foreign_uuid("track_id").constrained().cascade_on_delete();
            table.foreign_id("created_by").references("users").cascade_on_delete();
            // Only the SHA-256 of the code is kept, like API keys...
            table.string("code_hash").length(64).unique();
            table.string("hint").length(16);
            table.timestamp("expires_at");
            table.integer("max_uses").nullable();
            table.integer("uses").default(0);
            table.timestamp("revoked_at").nullable();
            table.timestamps();
            table.index(["track_id"]);
            table.index(["created_by"]);
        })
        .await
}
