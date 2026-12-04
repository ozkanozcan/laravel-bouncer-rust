use std::collections::{BTreeMap, BTreeSet, HashMap};

use ::laravel::db::{self, Builder, Condition, Values, col};
use async_trait::async_trait;
use serde_json::Value;

use crate::ability::{Ability, AbilitySpec, Holder, NewAbility, Role};
use crate::entity::{Entity, ROLE_KIND};
use crate::error::{Error, Result};
use crate::scope::Scope;
use crate::store::{EntityLookup, Store, Tables};

#[derive(db::FromRow)]
struct AbilityRow {
    id: i64,
    name: String,
    title: Option<String>,
    entity_id: Option<i64>,
    entity_type: Option<String>,
    only_owned: bool,
    options: Option<Value>,
    scope: Option<i64>,
}

impl From<AbilityRow> for Ability {
    fn from(row: AbilityRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            title: row.title,
            entity_id: row.entity_id,
            entity_type: row.entity_type,
            only_owned: row.only_owned,
            options: row
                .options
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default(),
            scope: row.scope,
            created_at: None,
            updated_at: None,
        }
    }
}

#[derive(db::FromRow)]
struct RoleRow {
    id: i64,
    name: String,
    title: Option<String>,
    scope: Option<i64>,
}

impl From<RoleRow> for Role {
    fn from(row: RoleRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            title: row.title,
            scope: row.scope,
            created_at: None,
            updated_at: None,
        }
    }
}

fn fail<T>(result: ::laravel::Result<T>) -> Result<T> {
    result.map_err(Error::store)
}

/// `scope IS NULL OR scope = <current>`: the rows visible in the current scope.
pub(super) fn visible(scope: &Scope, column: &str) -> Condition {
    match scope.get() {
        Some(current) => col(column).is_null() | col(column).eq(current),
        None => col(column).is_null(),
    }
}

/// The visible-scope condition for model rows (abilities, roles): none when only relationships are scoped.
pub(super) fn model_visible(scope: &Scope, column: &str) -> Option<Condition> {
    if scope.is_only_relations() {
        None
    } else {
        Some(visible(scope, column))
    }
}

fn holder_condition(holder: &Holder) -> Condition {
    match holder {
        Holder::Everyone => col("entity_id").is_null(),
        Holder::Entity(entity) => match entity.id {
            Some(id) => col("entity_id").eq(id) & col("entity_type").eq(entity.kind.clone()),
            None => col("entity_id").is_null() & col("entity_type").eq(entity.kind.clone()),
        },
    }
}

/// A [`Store`] over the framework's database layer, with the four tables of the PHP package (`abilities`, `roles`,
/// `assigned_roles`, `permissions`). Create the tables with the package migration (`laravel migrate`).
#[derive(Debug, Clone, Default)]
pub struct DbStore {
    tables: Tables,
    connection: Option<String>,
    entity_tables: HashMap<String, String>,
}

impl DbStore {
    /// A store over the default connection and the default table names.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Use other table names.
    #[must_use]
    pub fn with_tables(mut self, tables: Tables) -> Self {
        self.tables = tables;
        self
    }

    /// Use a named connection instead of the default one.
    #[must_use]
    pub fn with_connection(mut self, connection: impl Into<String>) -> Self {
        self.connection = Some(connection.into());
        self
    }

    /// Say which table holds the records of a kind, for [`DbLookup`]. A kind without an entry is looked up in a table
    /// of the same name.
    #[must_use]
    pub fn with_entity_table(mut self, kind: impl Into<String>, table: impl Into<String>) -> Self {
        self.entity_tables.insert(kind.into(), table.into());
        self
    }

    /// The table names in use.
    #[must_use]
    pub fn tables(&self) -> &Tables {
        &self.tables
    }

    /// An [`EntityLookup`] over the tables registered with [`with_entity_table`](Self::with_entity_table).
    #[must_use]
    pub fn lookup(&self) -> DbLookup {
        DbLookup {
            connection: self.connection.clone(),
            tables: self.entity_tables.clone(),
        }
    }

    fn table(&self, name: &str) -> Builder {
        let builder = db::table(name.to_owned());

        match &self.connection {
            Some(connection) => builder.connection(connection.clone()),
            None => builder,
        }
    }

    fn model_query(&self, table: &str, scope: &Scope) -> Builder {
        let query = self.table(table);

        match model_visible(scope, "scope") {
            Some(condition) => query.filter(condition),
            None => query,
        }
    }

    async fn visible_role_ids(&self, scope: &Scope, authority: &Entity) -> Result<Vec<i64>> {
        let Some(id) = authority.id else {
            return Ok(Vec::new());
        };

        let assigned: Vec<i64> = fail(
            self.table(&self.tables.assigned_roles)
                .filter(col("entity_id").eq(id) & col("entity_type").eq(authority.kind.clone()))
                .filter(visible(scope, "scope"))
                .pluck("role_id")
                .await,
        )?;

        if assigned.is_empty() {
            return Ok(assigned);
        }

        fail(
            self.model_query(&self.tables.roles, scope)
                .filter(col("id").is_in(&assigned))
                .pluck("id")
                .await,
        )
    }

    fn now() -> ::laravel::time::Timestamp {
        ::laravel::now().timestamp()
    }
}

#[async_trait]
impl Store for DbStore {
    async fn find_ability(&self, scope: &Scope, spec: &AbilitySpec) -> Result<Option<Ability>> {
        let mut query = self
            .model_query(&self.tables.abilities, scope)
            .filter(col("name").eq(spec.name.clone()))
            .filter(col("only_owned").eq(spec.only_owned))
            .filter(match &spec.entity_type {
                Some(kind) => col("entity_type").eq(kind.clone()),
                None => col("entity_type").is_null(),
            });

        query = query.filter(match spec.entity_id {
            Some(id) => col("entity_id").eq(id),
            None => col("entity_id").is_null(),
        });

        let row: Option<AbilityRow> = fail(query.first().await)?;

        Ok(row.map(Ability::from))
    }

    async fn find_simple_abilities(&self, scope: &Scope, names: &[String]) -> Result<Vec<Ability>> {
        let rows: Vec<AbilityRow> = fail(
            self.model_query(&self.tables.abilities, scope)
                .filter(col("entity_type").is_null())
                .filter(col("name").is_in(names))
                .get()
                .await,
        )?;

        Ok(rows.into_iter().map(Ability::from).collect())
    }

    async fn insert_ability(&self, scope: &Scope, new: NewAbility) -> Result<Ability> {
        let now = Self::now();
        let options = if new.options.is_empty() {
            None
        } else {
            Some(Value::Object(new.options.clone()))
        };
        let values = Values::new()
            .set("name", new.name.clone())
            .set("title", new.title.clone())
            .set("entity_id", new.entity_id)
            .set("entity_type", new.entity_type.clone())
            .set("only_owned", new.only_owned)
            .set("options", options)
            .set("scope", scope.model_scope())
            .set("created_at", now)
            .set("updated_at", now);
        let id = fail(self.table(&self.tables.abilities).insert_get_id(values, "id").await)?;

        Ok(Ability {
            id,
            name: new.name,
            title: new.title,
            entity_id: new.entity_id,
            entity_type: new.entity_type,
            only_owned: new.only_owned,
            options: new.options,
            scope: scope.model_scope(),
            created_at: None,
            updated_at: None,
        })
    }

    async fn abilities_by_ids(&self, scope: &Scope, ids: &[i64]) -> Result<Vec<Ability>> {
        let rows: Vec<AbilityRow> = fail(
            self.model_query(&self.tables.abilities, scope)
                .filter(col("id").is_in(ids))
                .get()
                .await,
        )?;

        Ok(rows.into_iter().map(Ability::from).collect())
    }

    async fn all_abilities(&self, scope: &Scope) -> Result<Vec<Ability>> {
        let rows: Vec<AbilityRow> = fail(self.model_query(&self.tables.abilities, scope).get().await)?;

        Ok(rows.into_iter().map(Ability::from).collect())
    }

    async fn update_ability(&self, ability: &Ability) -> Result<()> {
        let options = if ability.options.is_empty() {
            None
        } else {
            Some(Value::Object(ability.options.clone()))
        };
        let values = Values::new()
            .set("name", ability.name.clone())
            .set("title", ability.title.clone())
            .set("only_owned", ability.only_owned)
            .set("options", options)
            .set("updated_at", Self::now());

        fail(
            self.table(&self.tables.abilities)
                .filter(col("id").eq(ability.id))
                .update(values)
                .await,
        )?;

        Ok(())
    }

    async fn delete_abilities(&self, ids: &[i64]) -> Result<u64> {
        if ids.is_empty() {
            return Ok(0);
        }

        fail(
            db::transaction(async |_| {
                self.table(&self.tables.permissions)
                    .filter(col("ability_id").is_in(ids))
                    .delete()
                    .await?;

                self.table(&self.tables.abilities)
                    .filter(col("id").is_in(ids))
                    .delete()
                    .await
            })
            .await,
        )
    }

    async fn find_roles(&self, scope: &Scope, names: &[String], ids: &[i64]) -> Result<Vec<Role>> {
        if names.is_empty() && ids.is_empty() {
            return Ok(Vec::new());
        }

        let rows: Vec<RoleRow> = fail(
            self.model_query(&self.tables.roles, scope)
                .filter(col("name").is_in(names) | col("id").is_in(ids))
                .get()
                .await,
        )?;

        Ok(rows.into_iter().map(Role::from).collect())
    }

    async fn all_roles(&self, scope: &Scope) -> Result<Vec<Role>> {
        let rows: Vec<RoleRow> = fail(self.model_query(&self.tables.roles, scope).get().await)?;

        Ok(rows.into_iter().map(Role::from).collect())
    }

    async fn insert_role(&self, scope: &Scope, name: &str, title: &str) -> Result<Role> {
        let now = Self::now();
        let values = Values::new()
            .set("name", name.to_owned())
            .set("title", title.to_owned())
            .set("scope", scope.model_scope())
            .set("created_at", now)
            .set("updated_at", now);
        let id = fail(self.table(&self.tables.roles).insert_get_id(values, "id").await)?;

        Ok(Role {
            id,
            name: name.to_owned(),
            title: Some(title.to_owned()),
            scope: scope.model_scope(),
            created_at: None,
            updated_at: None,
        })
    }

    async fn delete_role(&self, id: i64) -> Result<()> {
        fail(
            db::transaction(async |_| {
                self.table(&self.tables.permissions)
                    .filter(col("entity_type").eq(ROLE_KIND) & col("entity_id").eq(id))
                    .delete()
                    .await?;
                self.table(&self.tables.assigned_roles)
                    .filter(col("role_id").eq(id))
                    .delete()
                    .await?;
                self.table(&self.tables.roles).filter(col("id").eq(id)).delete().await?;

                Ok(())
            })
            .await,
        )
    }

    async fn roles_of(&self, scope: &Scope, authority: &Entity) -> Result<Vec<Role>> {
        let ids = self.visible_role_ids(scope, authority).await?;

        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let rows: Vec<RoleRow> = fail(
            self.model_query(&self.tables.roles, scope)
                .filter(col("id").is_in(&ids))
                .get()
                .await,
        )?;

        Ok(rows.into_iter().map(Role::from).collect())
    }

    async fn attach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<()> {
        let attach = scope.attach_scope(false);

        fail(
            db::transaction(async |_| {
                for authority in authorities {
                    let entity_id = authority
                        .id
                        .ok_or_else(|| ::laravel::Error::msg("cannot assign a role to an entity without an id"))?;
                    let existing: Vec<i64> = self
                        .table(&self.tables.assigned_roles)
                        .filter(col("entity_id").eq(entity_id) & col("entity_type").eq(authority.kind.clone()))
                        .filter(col("role_id").is_in(role_ids))
                        .filter(visible(scope, "scope"))
                        .pluck("role_id")
                        .await?;

                    for &role_id in role_ids.iter().filter(|id| !existing.contains(id)) {
                        self.table(&self.tables.assigned_roles)
                            .insert(
                                Values::new()
                                    .set("role_id", role_id)
                                    .set("entity_id", entity_id)
                                    .set("entity_type", authority.kind.clone())
                                    .set("scope", attach),
                            )
                            .await?;
                    }
                }

                Ok(())
            })
            .await,
        )
    }

    async fn detach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<u64> {
        let attach = scope.attach_scope(false);
        let mut removed = 0;

        for authority in authorities {
            let Some(entity_id) = authority.id else { continue };
            let mut query = self
                .table(&self.tables.assigned_roles)
                .filter(col("role_id").is_in(role_ids))
                .filter(col("entity_id").eq(entity_id) & col("entity_type").eq(authority.kind.clone()));

            if let Some(current) = attach {
                query = query.filter(col("scope").eq(current));
            }

            removed += fail(query.delete().await)?;
        }

        Ok(removed)
    }

    async fn count_roles_by_authority(
        &self,
        scope: &Scope,
        kind: &str,
        role_names: &[String],
    ) -> Result<BTreeMap<i64, usize>> {
        if role_names.is_empty() {
            return Ok(BTreeMap::new());
        }

        let role_ids: Vec<i64> = fail(
            self.model_query(&self.tables.roles, scope)
                .filter(col("name").is_in(role_names))
                .pluck("id")
                .await,
        )?;
        let rows: Vec<(i64, i64)> = fail(
            self.table(&self.tables.assigned_roles)
                .select(["entity_id", "role_id"])
                .filter(col("entity_type").eq(kind.to_owned()) & col("role_id").is_in(&role_ids))
                .filter(visible(scope, "scope"))
                .get()
                .await,
        )?;
        let mut sets: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();

        for (entity, role) in rows {
            sets.entry(entity).or_default().insert(role);
        }

        Ok(sets.into_iter().map(|(entity, roles)| (entity, roles.len())).collect())
    }

    async fn authorities_with_roles(&self, scope: &Scope, kind: &str, role_ids: &[i64]) -> Result<Vec<i64>> {
        if role_ids.is_empty() {
            return Ok(Vec::new());
        }

        let visible_roles: Vec<i64> = fail(
            self.model_query(&self.tables.roles, scope)
                .filter(col("id").is_in(role_ids))
                .pluck("id")
                .await,
        )?;
        let ids: Vec<i64> = fail(
            self.table(&self.tables.assigned_roles)
                .distinct()
                .filter(col("entity_type").eq(kind.to_owned()) & col("role_id").is_in(&visible_roles))
                .filter(visible(scope, "scope"))
                .order_by(col("entity_id").asc())
                .pluck("entity_id")
                .await,
        )?;

        Ok(ids)
    }

    async fn permission_ability_ids(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<Vec<i64>> {
        fail(
            self.table(&self.tables.permissions)
                .filter(holder_condition(holder))
                .filter(col("forbidden").eq(forbidden) & col("ability_id").is_in(ability_ids))
                .filter(visible(scope, "scope"))
                .pluck("ability_id")
                .await,
        )
    }

    async fn attach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<()> {
        let attach = scope.attach_scope(holder.is_role());
        let (entity_id, entity_type) = match holder {
            Holder::Everyone => (None, None),
            Holder::Entity(entity) => (Some(entity.require_id()?), Some(entity.kind.clone())),
        };

        fail(
            db::transaction(async |_| {
                for &ability_id in ability_ids {
                    self.table(&self.tables.permissions)
                        .insert(
                            Values::new()
                                .set("ability_id", ability_id)
                                .set("entity_id", entity_id)
                                .set("entity_type", entity_type.clone())
                                .set("forbidden", forbidden)
                                .set("scope", attach),
                        )
                        .await?;
                }

                Ok(())
            })
            .await,
        )
    }

    async fn detach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: Option<bool>,
    ) -> Result<u64> {
        let mut query = self
            .table(&self.tables.permissions)
            .filter(holder_condition(holder))
            .filter(col("ability_id").is_in(ability_ids))
            .filter(visible(scope, "scope"));

        if let Some(flag) = forbidden {
            query = query.filter(col("forbidden").eq(flag));
        }

        fail(query.delete().await)
    }

    async fn holder_ability_ids(&self, scope: &Scope, holder: &Holder, forbidden: bool) -> Result<Vec<i64>> {
        fail(
            self.table(&self.tables.permissions)
                .filter(holder_condition(holder))
                .filter(col("forbidden").eq(forbidden))
                .filter(visible(scope, "scope"))
                .pluck("ability_id")
                .await,
        )
    }

    async fn abilities_for(&self, scope: &Scope, authority: &Entity, allowed: bool) -> Result<Vec<Ability>> {
        let forbidden = !allowed;
        let role_ids = self.visible_role_ids(scope, authority).await?;
        let mut holders = vec![col("entity_id").is_null()];

        if !role_ids.is_empty() {
            holders.push(col("entity_type").eq(ROLE_KIND) & col("entity_id").is_in(&role_ids));
        }

        if let Some(id) = authority.id {
            holders.push(col("entity_type").eq(authority.kind.clone()) & col("entity_id").eq(id));
        }

        let ability_ids: Vec<i64> = fail(
            self.table(&self.tables.permissions)
                .distinct()
                .filter(db::any(holders))
                .filter(col("forbidden").eq(forbidden))
                .filter(visible(scope, "scope"))
                .pluck("ability_id")
                .await,
        )?;

        if ability_ids.is_empty() {
            return Ok(Vec::new());
        }

        self.abilities_by_ids(scope, &ability_ids).await
    }

    async fn unassigned_ability_ids(&self) -> Result<Vec<i64>> {
        let used = self.table(&self.tables.permissions).select(["ability_id"]);

        fail(
            self.table(&self.tables.abilities)
                .filter(col("id").is_not_in(used))
                .pluck("id")
                .await,
        )
    }

    async fn entity_targets(&self) -> Result<Vec<(i64, String, i64)>> {
        fail(
            self.table(&self.tables.abilities)
                .select(["id", "entity_type", "entity_id"])
                .filter(col("entity_id").is_not_null() & col("entity_type").is_not_null() & col("entity_type").ne("*"))
                .get()
                .await,
        )
    }

    async fn purge_authority(&self, authority: &Entity) -> Result<()> {
        let Some(id) = authority.id else {
            return Ok(());
        };

        fail(
            db::transaction(async |_| {
                self.table(&self.tables.assigned_roles)
                    .filter(col("entity_id").eq(id) & col("entity_type").eq(authority.kind.clone()))
                    .delete()
                    .await?;
                self.table(&self.tables.permissions)
                    .filter(col("entity_id").eq(id) & col("entity_type").eq(authority.kind.clone()))
                    .delete()
                    .await?;

                Ok(())
            })
            .await,
        )
    }
}

/// An [`EntityLookup`] that asks the database which records of a kind still exist, for
/// [`Bouncer::clean`](crate::Bouncer::clean). Get one from [`DbStore::lookup`].
#[derive(Debug, Clone, Default)]
pub struct DbLookup {
    connection: Option<String>,
    tables: HashMap<String, String>,
}

#[async_trait]
impl EntityLookup for DbLookup {
    async fn existing(&self, kind: &str, ids: &[i64]) -> Result<BTreeSet<i64>> {
        let table = self.tables.get(kind).cloned().unwrap_or_else(|| kind.to_owned());
        let builder = db::table(table);
        let builder = match &self.connection {
            Some(connection) => builder.connection(connection.clone()),
            None => builder,
        };
        let found: Vec<i64> = fail(builder.filter(col("id").is_in(ids)).pluck("id").await)?;

        Ok(found.into_iter().collect())
    }
}
