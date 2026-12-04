use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let tables = crate::integration::tables();

    tx.schema()
        .create(&tables.abilities, |table| {
            table.id();
            table.string("name");
            table.string("title").nullable();
            table.big_integer("entity_id").nullable();
            table.string("entity_type").nullable();
            table.boolean("only_owned").default(false);
            table.json("options").nullable();
            table.integer("scope").nullable().index();
            table.timestamps();

            table.index(["entity_id", "entity_type"]);
        })
        .await?;

    tx.schema()
        .create(&tables.roles, |table| {
            table.id();
            table.string("name");
            table.string("title").nullable();
            table.integer("scope").nullable().index();
            table.timestamps();

            table.unique(["name", "scope"]).name(format!("{}_name_unique", tables.roles));
        })
        .await?;

    tx.schema()
        .create(&tables.assigned_roles, |table| {
            table.id();
            table.big_integer("role_id").index();
            table.big_integer("entity_id");
            table.string("entity_type");
            table.big_integer("restricted_to_id").nullable();
            table.string("restricted_to_type").nullable();
            table.integer("scope").nullable().index();

            table
                .index(["entity_id", "entity_type", "scope"])
                .name(format!("{}_entity_index", tables.assigned_roles));
        })
        .await?;

    tx.schema()
        .create(&tables.permissions, |table| {
            table.id();
            table.big_integer("ability_id").index();
            table.big_integer("entity_id").nullable();
            table.string("entity_type").nullable();
            table.boolean("forbidden").default(false);
            table.integer("scope").nullable().index();

            table
                .index(["entity_id", "entity_type", "scope"])
                .name(format!("{}_entity_index", tables.permissions));
        })
        .await
}
