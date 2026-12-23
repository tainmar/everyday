use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("access_tokens", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("kind").length(16);
            table.string("name");
            table.string("token_hash").length(64).unique();
            table.string("hint").length(16);
            table.timestamp("last_used_at").nullable();
            // Apple push token of the device this session belongs to; signing out drops it with the row...
            table.string("apns_token").length(200).nullable().index();
            table.boolean("apns_sandbox").default(false);
            table.timestamps();

            table.index(["user_id", "kind"]);
        })
        .await
}
