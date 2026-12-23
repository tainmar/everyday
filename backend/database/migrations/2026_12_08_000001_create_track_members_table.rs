use laravel::db::AnyTransaction;

/// One row per person per track, the owner included: holds what is personal about a track (its
/// reminder, its place in the list, whether new photos alert). Ownership itself is `tracks.user_id`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("track_members", |table| {
            table.id();
            table.foreign_uuid("track_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.jsonb("reminder");
            table.integer("position").default(0);
            table.boolean("notify_new_photos").default(true);
            table.timestamps();
            table.unique(["track_id", "user_id"]);
            table.index(["user_id", "position"]);
        })
        .await
}
