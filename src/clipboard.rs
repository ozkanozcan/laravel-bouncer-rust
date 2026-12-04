//! The clipboard: answers "does this authority have this ability?" and "does it have this role?", optionally through a
//! cache.

use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ability::{Ability, Role};
use crate::cache::CacheStore;
use crate::entity::Entity;
use crate::error::{Error, Result};
use crate::ownership::Ownership;
use crate::refs::RoleRef;
use crate::scope::Scope;
use crate::store::Store;

const TAG: &str = "silber-bouncer";

/// The outcome of an ability check at the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// An ability allows it; the key of the first one found.
    Allowed(i64),
    /// An ability explicitly forbids it. Nothing else can allow it.
    Forbidden,
    /// No ability decides.
    Unknown,
}

impl Check {
    /// Whether the check passes.
    #[must_use]
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed(_))
    }
}

/// How roles are combined in [`Clipboard::check_role`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleCheck {
    /// At least one of the roles.
    Or,
    /// All of the roles.
    And,
    /// None of the roles.
    Not,
}

/// Reads abilities and roles from a [`Store`], through the cache when one is set.
pub struct Clipboard {
    store: Arc<dyn Store>,
    cache: Option<Arc<dyn CacheStore>>,
    ownership: Arc<Ownership>,
}

impl Clipboard {
    /// A clipboard over a store.
    pub fn new(store: Arc<dyn Store>, cache: Option<Arc<dyn CacheStore>>, ownership: Arc<Ownership>) -> Self {
        Self {
            store,
            cache,
            ownership,
        }
    }

    /// Whether the clipboard caches.
    #[must_use]
    pub fn is_cached(&self) -> bool {
        self.cache.is_some()
    }

    /// Whether the authority owns the model.
    #[must_use]
    pub fn is_owned_by(&self, authority: &Entity, model: Option<&Entity>) -> bool {
        model.is_some_and(|model| self.ownership.is_owned_by(authority, model))
    }

    /// Check an ability: forbidden abilities first, then allowing ones.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn check_get_id(
        &self,
        scope: &Scope,
        authority: &Entity,
        ability: &str,
        model: Option<&Entity>,
    ) -> Result<Check> {
        let owned = self.is_owned_by(authority, model);
        let forbidden = self.abilities(scope, authority, false).await?;

        if forbidden
            .iter()
            .any(|candidate| candidate.matches(ability, model, owned))
        {
            return Ok(Check::Forbidden);
        }

        let allowed = self.abilities(scope, authority, true).await?;

        Ok(allowed
            .iter()
            .find(|candidate| candidate.matches(ability, model, owned))
            .map_or(Check::Unknown, |found| Check::Allowed(found.id)))
    }

    /// Whether the authority has the ability.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn check(
        &self,
        scope: &Scope,
        authority: &Entity,
        ability: &str,
        model: Option<&Entity>,
    ) -> Result<bool> {
        Ok(self.check_get_id(scope, authority, ability, model).await?.is_allowed())
    }

    /// The abilities of an authority: allowed ones, or forbidden ones.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn abilities(&self, scope: &Scope, authority: &Entity, allowed: bool) -> Result<Vec<Ability>> {
        let Some(cache) = &self.cache else {
            return self.store.abilities_for(scope, authority, allowed).await;
        };

        let key = self.key(cache.as_ref(), scope, authority, "abilities", allowed).await?;

        if let Some(found) = read::<Vec<Ability>>(cache.as_ref(), &key).await? {
            return Ok(found);
        }

        let fresh = self.store.abilities_for(scope, authority, allowed).await?;
        write(cache.as_ref(), &key, &fresh).await?;

        Ok(fresh)
    }

    /// The roles of an authority.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn roles(&self, scope: &Scope, authority: &Entity) -> Result<Vec<Role>> {
        let Some(cache) = &self.cache else {
            return self.store.roles_of(scope, authority).await;
        };

        let key = self.key(cache.as_ref(), scope, authority, "roles", true).await?;

        if let Some(found) = read::<Vec<Role>>(cache.as_ref(), &key).await? {
            return Ok(found);
        }

        let fresh = self.store.roles_of(scope, authority).await?;
        write(cache.as_ref(), &key, &fresh).await?;

        Ok(fresh)
    }

    /// Check roles of an authority.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn check_role(
        &self,
        scope: &Scope,
        authority: &Entity,
        roles: &[RoleRef],
        mode: RoleCheck,
    ) -> Result<bool> {
        let owned = self.roles(scope, authority).await?;
        let count = roles
            .iter()
            .filter(|wanted| match wanted {
                RoleRef::Name(name) => owned.iter().any(|role| &role.name == name),
                RoleRef::Id(id) => owned.iter().any(|role| role.id == *id),
                RoleRef::Role(role) => owned.iter().any(|candidate| candidate.id == role.id),
            })
            .count();

        Ok(match mode {
            RoleCheck::Or => count > 0,
            RoleCheck::Not => count == 0,
            RoleCheck::And => count == roles.len(),
        })
    }

    /// Forget everything cached for every authority (all scopes' generations are separate: this bumps the current
    /// scope's).
    ///
    /// # Errors
    ///
    /// The cache failed.
    pub async fn refresh(&self, scope: &Scope) -> Result<()> {
        let Some(cache) = &self.cache else {
            return Ok(());
        };

        let key = generation_key(scope);
        let next = generation(cache.as_ref(), &key).await?.wrapping_add(1);

        cache.put(&key, &next.to_string()).await
    }

    /// Forget what is cached for one authority.
    ///
    /// # Errors
    ///
    /// The cache failed.
    pub async fn refresh_for(&self, scope: &Scope, authority: &Entity) -> Result<()> {
        let Some(cache) = &self.cache else {
            return Ok(());
        };

        for (kind, allowed) in [("abilities", true), ("abilities", false), ("roles", true)] {
            let key = self.key(cache.as_ref(), scope, authority, kind, allowed).await?;
            cache.forget(&key).await?;
        }

        Ok(())
    }

    async fn key(
        &self,
        cache: &dyn CacheStore,
        scope: &Scope,
        authority: &Entity,
        kind: &str,
        allowed: bool,
    ) -> Result<String> {
        let generation = generation(cache, &generation_key(scope)).await?;

        Ok(format!(
            "{}-g{generation}-{kind}-{}-{}-{}",
            scope.append_to_cache_key(TAG),
            authority.kind,
            authority.id.map_or_else(String::new, |id| id.to_string()),
            if allowed { "a" } else { "f" }
        ))
    }
}

fn generation_key(scope: &Scope) -> String {
    format!("{}-generation", scope.append_to_cache_key(TAG))
}

async fn generation(cache: &dyn CacheStore, key: &str) -> Result<u64> {
    Ok(cache.get(key).await?.and_then(|text| text.parse().ok()).unwrap_or(0))
}

async fn read<T: DeserializeOwned>(cache: &dyn CacheStore, key: &str) -> Result<Option<T>> {
    match cache.get(key).await? {
        Some(text) => Ok(serde_json::from_str(&text).ok()),
        None => Ok(None),
    }
}

async fn write<T: Serialize>(cache: &dyn CacheStore, key: &str, value: &T) -> Result<()> {
    let text = serde_json::to_string(value).map_err(Error::store)?;

    cache.put(key, &text).await
}
