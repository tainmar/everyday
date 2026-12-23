use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("photos", |table| {
            table.uuid("id").primary();
            table.foreign_uuid("track_id").constrained().cascade_on_delete();
            table.date("taken_on");
            table.timestamp("captured_at");
            table.string("source").length(16);
            // Who added it. Photos outlive their contributor: deleting an account only drops the credit...
            table.foreign_id("uploaded_by").nullable().references("users").null_on_delete();
            table.string("blob_path").nullable();
            table.string("content_type").length(64).nullable();
            table.big_integer("byte_size").nullable();
            table.string("device_ref").nullable();
            table.jsonb("alignment").nullable();
            table.string("note").length(500).nullable();
            table.timestamps();
            table.timestamp("deleted_at").nullable().index();
            table.timestamp("files_purged_at").nullable();

            table.index(["track_id", "taken_on", "captured_at", "id"]);
            // Account deletion nulls uploaded_by; without this it scans every photo...
            table.index(["uploaded_by"]);
        })
        .await
}
