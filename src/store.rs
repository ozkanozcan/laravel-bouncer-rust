//! Where abilities, roles, assignments and permissions live.
//!
//! [`Store`] is the storage seam. [`MemoryStore`] implements it in memory (tests, prototypes, small tools); the
//! `laravel` feature adds `DbStore`, which uses the framework's database layer and the same four tables as the PHP
//! package.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use async_trait::async_trait;

use crate::ability::{Ability, AbilitySpec, AssignedRole, Holder, NewAbility, Permission, Role};
use crate::entity::{Entity, ROLE_KIND};
use crate::error::{Error, Result};
use crate::scope::Scope;

/// The table names, so an application can rename or prefix them (`Bouncer::tables` in the PHP package).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    /// The abilities table.
    pub abilities: String,
    /// The roles table.
    pub roles: String,
    /// The role assignments table.
    pub assigned_roles: String,
    /// The permissions table.
    pub permissions: String,
}

impl Default for Tables {
    fn default() -> Self {
        Self::prefixed("")
    }
}

impl Tables {
    /// The default names with a prefix, for example `prefixed("acl_")` gives `acl_abilities`.
    #[must_use]
    pub fn prefixed(prefix: &str) -> Self {
        Self {
            abilities: format!("{prefix}abilities"),
            roles: format!("{prefix}roles"),
            assigned_roles: format!("{prefix}assigned_roles"),
            permissions: format!("{prefix}permissions"),
        }
    }
}

/// Tells which records of a kind still exist, for [`Bouncer::clean`](crate::Bouncer::clean) to find abilities about
/// records that were deleted.
#[async_trait]
pub trait EntityLookup: Send + Sync {
    /// Of `ids`, the ones that exist as records of `kind`.
    async fn existing(&self, kind: &str, ids: &[i64]) -> Result<BTreeSet<i64>>;
}

/// An [`EntityLookup`] over a fixed set of records, for tests and tools without a database.
#[derive(Debug, Clone, Default)]
pub struct StaticLookup {
    records: BTreeSet<(String, i64)>,
}

impl StaticLookup {
    /// A lookup that knows these records.
    #[must_use]
    pub fn new(records: impl IntoIterator<Item = (String, i64)>) -> Self {
        Self {
            records: records.into_iter().collect(),
        }
    }
}

#[async_trait]
impl EntityLookup for StaticLookup {
    async fn existing(&self, kind: &str, ids: &[i64]) -> Result<BTreeSet<i64>> {
        Ok(ids
            .iter()
            .copied()
            .filter(|id| self.records.contains(&(kind.to_owned(), *id)))
            .collect())
    }
}

/// The storage operations Bouncer needs. Every call that reads or writes tenant data gets the current [`Scope`].
#[async_trait]
pub trait Store: Send + Sync {
    /// The ability with exactly this shape and a visible scope, if any.
    async fn find_ability(&self, scope: &Scope, spec: &AbilitySpec) -> Result<Option<Ability>>;
    /// Simple abilities (no entity) with one of these names and a visible scope.
    async fn find_simple_abilities(&self, scope: &Scope, names: &[String]) -> Result<Vec<Ability>>;
    /// Create an ability, stamped with the scope.
    async fn insert_ability(&self, scope: &Scope, new: NewAbility) -> Result<Ability>;
    /// Abilities by key (visible scope only).
    async fn abilities_by_ids(&self, scope: &Scope, ids: &[i64]) -> Result<Vec<Ability>>;
    /// Every visible ability.
    async fn all_abilities(&self, scope: &Scope) -> Result<Vec<Ability>>;
    /// Save changed title, options or flags of an ability.
    async fn update_ability(&self, ability: &Ability) -> Result<()>;
    /// Delete abilities and their permissions.
    async fn delete_abilities(&self, ids: &[i64]) -> Result<u64>;

    /// Roles with one of these names or keys (visible scope only).
    async fn find_roles(&self, scope: &Scope, names: &[String], ids: &[i64]) -> Result<Vec<Role>>;
    /// Every visible role.
    async fn all_roles(&self, scope: &Scope) -> Result<Vec<Role>>;
    /// Create a role, stamped with the scope.
    async fn insert_role(&self, scope: &Scope, name: &str, title: &str) -> Result<Role>;
    /// Delete a role together with its permissions and assignments.
    async fn delete_role(&self, id: i64) -> Result<()>;

    /// The roles an authority has.
    async fn roles_of(&self, scope: &Scope, authority: &Entity) -> Result<Vec<Role>>;
    /// Assign roles to authorities; pairs that already exist are skipped.
    async fn attach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<()>;
    /// Remove assignments. Returns how many rows were removed.
    async fn detach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<u64>;
    /// For `kind`, the keys of authorities that have at least one of the named roles, with how many of them each has.
    async fn count_roles_by_authority(
        &self,
        scope: &Scope,
        kind: &str,
        role_names: &[String],
    ) -> Result<BTreeMap<i64, usize>>;
    /// The authorities of `kind` that have a role (by role key), within the visible scope.
    async fn authorities_with_roles(&self, scope: &Scope, kind: &str, role_ids: &[i64]) -> Result<Vec<i64>>;

    /// Of `ability_ids`, those already attached to the holder with the given forbidden flag.
    async fn permission_ability_ids(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<Vec<i64>>;
    /// Attach abilities to a holder (callers skip those already attached).
    async fn attach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<()>;
    /// Detach abilities from a holder. `forbidden` limits it to allows or forbids; `None` removes both.
    async fn detach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: Option<bool>,
    ) -> Result<u64>;
    /// Every ability id attached to a holder with the forbidden flag.
    async fn holder_ability_ids(&self, scope: &Scope, holder: &Holder, forbidden: bool) -> Result<Vec<i64>>;

    /// The abilities an authority has (`allowed = true`) or is forbidden (`false`): its own, its roles', and everyone's.
    async fn abilities_for(&self, scope: &Scope, authority: &Entity, allowed: bool) -> Result<Vec<Ability>>;

    /// Abilities no permission refers to.
    async fn unassigned_ability_ids(&self) -> Result<Vec<i64>>;
    /// Abilities about one specific record: `(ability id, kind, record id)`, wildcards excluded.
    async fn entity_targets(&self) -> Result<Vec<(i64, String, i64)>>;
    /// Remove every role assignment and permission of a deleted authority.
    async fn purge_authority(&self, authority: &Entity) -> Result<()>;
}

#[derive(Default)]
struct MemoryData {
    abilities: Vec<Ability>,
    roles: Vec<Role>,
    assigned: Vec<AssignedRole>,
    permissions: Vec<Permission>,
    next_id: i64,
}

impl MemoryData {
    fn id(&mut self) -> i64 {
        self.next_id += 1;

        self.next_id
    }
}

/// A [`Store`] in memory. Cloning is not supported; share it with an `Arc`.
#[derive(Default)]
pub struct MemoryStore {
    data: Mutex<MemoryData>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, MemoryData>> {
        self.data.lock().map_err(|_| Error::store("memory store lock poisoned"))
    }
}

fn holder_matches(permission: &Permission, holder: &Holder) -> bool {
    match holder {
        Holder::Everyone => permission.entity_id.is_none(),
        Holder::Entity(entity) => {
            permission.entity_id == entity.id && permission.entity_type.as_deref() == Some(entity.kind.as_str())
        }
    }
}

#[async_trait]
impl Store for MemoryStore {
    async fn find_ability(&self, scope: &Scope, spec: &AbilitySpec) -> Result<Option<Ability>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .find(|ability| {
                scope.sees_model(ability.scope)
                    && ability.name == spec.name
                    && ability.entity_type == spec.entity_type
                    && ability.entity_id == spec.entity_id
                    && ability.only_owned == spec.only_owned
            })
            .cloned())
    }

    async fn find_simple_abilities(&self, scope: &Scope, names: &[String]) -> Result<Vec<Ability>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .filter(|ability| {
                scope.sees_model(ability.scope) && ability.entity_type.is_none() && names.contains(&ability.name)
            })
            .cloned()
            .collect())
    }

    async fn insert_ability(&self, scope: &Scope, new: NewAbility) -> Result<Ability> {
        let mut data = self.lock()?;
        let id = data.id();
        let ability = Ability {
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
        };
        data.abilities.push(ability.clone());

        Ok(ability)
    }

    async fn abilities_by_ids(&self, scope: &Scope, ids: &[i64]) -> Result<Vec<Ability>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .filter(|ability| ids.contains(&ability.id) && scope.sees_model(ability.scope))
            .cloned()
            .collect())
    }

    async fn all_abilities(&self, scope: &Scope) -> Result<Vec<Ability>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .filter(|ability| scope.sees_model(ability.scope))
            .cloned()
            .collect())
    }

    async fn update_ability(&self, ability: &Ability) -> Result<()> {
        let mut data = self.lock()?;

        if let Some(slot) = data.abilities.iter_mut().find(|slot| slot.id == ability.id) {
            *slot = ability.clone();
        }

        Ok(())
    }

    async fn delete_abilities(&self, ids: &[i64]) -> Result<u64> {
        let mut data = self.lock()?;
        let before = data.abilities.len();
        data.abilities.retain(|ability| !ids.contains(&ability.id));
        data.permissions
            .retain(|permission| !ids.contains(&permission.ability_id));

        Ok((before - data.abilities.len()) as u64)
    }

    async fn find_roles(&self, scope: &Scope, names: &[String], ids: &[i64]) -> Result<Vec<Role>> {
        let data = self.lock()?;

        Ok(data
            .roles
            .iter()
            .filter(|role| scope.sees_model(role.scope) && (names.contains(&role.name) || ids.contains(&role.id)))
            .cloned()
            .collect())
    }

    async fn all_roles(&self, scope: &Scope) -> Result<Vec<Role>> {
        let data = self.lock()?;

        Ok(data
            .roles
            .iter()
            .filter(|role| scope.sees_model(role.scope))
            .cloned()
            .collect())
    }

    async fn insert_role(&self, scope: &Scope, name: &str, title: &str) -> Result<Role> {
        let mut data = self.lock()?;
        let model_scope = scope.model_scope();

        if data
            .roles
            .iter()
            .any(|role| role.name == name && role.scope == model_scope)
        {
            return Err(Error::store(format!("role `{name}` already exists in this scope")));
        }

        let id = data.id();
        let role = Role {
            id,
            name: name.to_owned(),
            title: Some(title.to_owned()),
            scope: model_scope,
            created_at: None,
            updated_at: None,
        };
        data.roles.push(role.clone());

        Ok(role)
    }

    async fn delete_role(&self, id: i64) -> Result<()> {
        let mut data = self.lock()?;
        data.roles.retain(|role| role.id != id);
        data.assigned.retain(|row| row.role_id != id);
        data.permissions.retain(|permission| {
            !(permission.entity_type.as_deref() == Some(ROLE_KIND) && permission.entity_id == Some(id))
        });

        Ok(())
    }

    async fn roles_of(&self, scope: &Scope, authority: &Entity) -> Result<Vec<Role>> {
        let data = self.lock()?;
        let ids: BTreeSet<i64> = data
            .assigned
            .iter()
            .filter(|row| {
                Some(row.entity_id) == authority.id
                    && row.entity_type == authority.kind
                    && scope.sees_relation(row.scope)
            })
            .map(|row| row.role_id)
            .collect();

        Ok(data
            .roles
            .iter()
            .filter(|role| ids.contains(&role.id) && scope.sees_model(role.scope))
            .cloned()
            .collect())
    }

    async fn attach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<()> {
        let mut data = self.lock()?;

        for &role_id in role_ids {
            for authority in authorities {
                let entity_id = authority.require_id()?;
                let exists = data.assigned.iter().any(|row| {
                    row.role_id == role_id
                        && row.entity_id == entity_id
                        && row.entity_type == authority.kind
                        && scope.sees_relation(row.scope)
                });

                if !exists {
                    let id = data.id();
                    data.assigned.push(AssignedRole {
                        id,
                        role_id,
                        entity_id,
                        entity_type: authority.kind.clone(),
                        scope: scope.attach_scope(false),
                    });
                }
            }
        }

        Ok(())
    }

    async fn detach_roles(&self, scope: &Scope, role_ids: &[i64], authorities: &[Entity]) -> Result<u64> {
        let mut data = self.lock()?;
        let before = data.assigned.len();

        data.assigned.retain(|row| {
            let hit = role_ids.contains(&row.role_id)
                && authorities
                    .iter()
                    .any(|authority| authority.id == Some(row.entity_id) && authority.kind == row.entity_type)
                && scope
                    .attach_scope(false)
                    .is_none_or(|current| row.scope == Some(current));

            !hit
        });

        Ok((before - data.assigned.len()) as u64)
    }

    async fn count_roles_by_authority(
        &self,
        scope: &Scope,
        kind: &str,
        role_names: &[String],
    ) -> Result<BTreeMap<i64, usize>> {
        let data = self.lock()?;
        let mut counts: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();

        for row in &data.assigned {
            if row.entity_type != kind || !scope.sees_relation(row.scope) {
                continue;
            }

            let named = data
                .roles
                .iter()
                .any(|role| role.id == row.role_id && scope.sees_model(role.scope) && role_names.contains(&role.name));

            if named {
                counts.entry(row.entity_id).or_default().insert(row.role_id);
            }
        }

        Ok(counts.into_iter().map(|(id, roles)| (id, roles.len())).collect())
    }

    async fn authorities_with_roles(&self, scope: &Scope, kind: &str, role_ids: &[i64]) -> Result<Vec<i64>> {
        let data = self.lock()?;
        let ids: BTreeSet<i64> = data
            .assigned
            .iter()
            .filter(|row| {
                row.entity_type == kind
                    && role_ids.contains(&row.role_id)
                    && scope.sees_relation(row.scope)
                    && data
                        .roles
                        .iter()
                        .any(|role| role.id == row.role_id && scope.sees_model(role.scope))
            })
            .map(|row| row.entity_id)
            .collect();

        Ok(ids.into_iter().collect())
    }

    async fn permission_ability_ids(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<Vec<i64>> {
        let data = self.lock()?;

        Ok(data
            .permissions
            .iter()
            .filter(|permission| {
                holder_matches(permission, holder)
                    && permission.forbidden == forbidden
                    && ability_ids.contains(&permission.ability_id)
                    && scope.sees_relation(permission.scope)
            })
            .map(|permission| permission.ability_id)
            .collect())
    }

    async fn attach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: bool,
    ) -> Result<()> {
        let mut data = self.lock()?;

        for &ability_id in ability_ids {
            let id = data.id();
            let (entity_id, entity_type) = match holder {
                Holder::Everyone => (None, None),
                Holder::Entity(entity) => (Some(entity.require_id()?), Some(entity.kind.clone())),
            };
            data.permissions.push(Permission {
                id,
                ability_id,
                entity_id,
                entity_type,
                forbidden,
                scope: scope.attach_scope(holder.is_role()),
            });
        }

        Ok(())
    }

    async fn detach_permissions(
        &self,
        scope: &Scope,
        holder: &Holder,
        ability_ids: &[i64],
        forbidden: Option<bool>,
    ) -> Result<u64> {
        let mut data = self.lock()?;
        let before = data.permissions.len();

        data.permissions.retain(|permission| {
            let hit = holder_matches(permission, holder)
                && ability_ids.contains(&permission.ability_id)
                && forbidden.is_none_or(|flag| permission.forbidden == flag)
                && scope.sees_relation(permission.scope);

            !hit
        });

        Ok((before - data.permissions.len()) as u64)
    }

    async fn holder_ability_ids(&self, scope: &Scope, holder: &Holder, forbidden: bool) -> Result<Vec<i64>> {
        let data = self.lock()?;

        Ok(data
            .permissions
            .iter()
            .filter(|permission| {
                holder_matches(permission, holder)
                    && permission.forbidden == forbidden
                    && scope.sees_relation(permission.scope)
            })
            .map(|permission| permission.ability_id)
            .collect())
    }

    async fn abilities_for(&self, scope: &Scope, authority: &Entity, allowed: bool) -> Result<Vec<Ability>> {
        let data = self.lock()?;
        let forbidden = !allowed;
        let role_ids: BTreeSet<i64> = data
            .assigned
            .iter()
            .filter(|row| {
                Some(row.entity_id) == authority.id
                    && row.entity_type == authority.kind
                    && scope.sees_relation(row.scope)
            })
            .filter(|row| {
                data.roles
                    .iter()
                    .any(|role| role.id == row.role_id && scope.sees_model(role.scope))
            })
            .map(|row| row.role_id)
            .collect();
        let mut ability_ids = BTreeSet::new();

        for permission in &data.permissions {
            if permission.forbidden != forbidden || !scope.sees_relation(permission.scope) {
                continue;
            }

            let via_role = permission.entity_type.as_deref() == Some(ROLE_KIND)
                && permission.entity_id.is_some_and(|id| role_ids.contains(&id));
            let direct = permission.entity_id.is_some()
                && permission.entity_id == authority.id
                && permission.entity_type.as_deref() == Some(authority.kind.as_str());
            let everyone = permission.entity_id.is_none();

            if via_role || direct || everyone {
                ability_ids.insert(permission.ability_id);
            }
        }

        Ok(data
            .abilities
            .iter()
            .filter(|ability| ability_ids.contains(&ability.id) && scope.sees_model(ability.scope))
            .cloned()
            .collect())
    }

    async fn unassigned_ability_ids(&self) -> Result<Vec<i64>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .filter(|ability| {
                !data
                    .permissions
                    .iter()
                    .any(|permission| permission.ability_id == ability.id)
            })
            .map(|ability| ability.id)
            .collect())
    }

    async fn entity_targets(&self) -> Result<Vec<(i64, String, i64)>> {
        let data = self.lock()?;

        Ok(data
            .abilities
            .iter()
            .filter_map(|ability| match (&ability.entity_type, ability.entity_id) {
                (Some(kind), Some(id)) if kind != "*" => Some((ability.id, kind.clone(), id)),
                _ => None,
            })
            .collect())
    }

    async fn purge_authority(&self, authority: &Entity) -> Result<()> {
        let mut data = self.lock()?;
        data.assigned
            .retain(|row| !(Some(row.entity_id) == authority.id && row.entity_type == authority.kind));
        data.permissions.retain(|permission| {
            !(permission.entity_id.is_some()
                && permission.entity_id == authority.id
                && permission.entity_type.as_deref() == Some(authority.kind.as_str()))
        });

        Ok(())
    }
}
