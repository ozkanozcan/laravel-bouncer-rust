//! The [`Bouncer`]: the entry point of the fluent API.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use crate::ability::{Ability, AbilityAttributes, AbilitySpec, Holder, NewAbility, Role};
use crate::cache::CacheStore;
use crate::clipboard::{Check, Clipboard};
use crate::conductors::{AssignsRoles, ChecksRoles, Conductor, RemovesRoles, Syncs};
use crate::entity::{AsEntity, Entity, IntoEntities};
use crate::error::{Error, Result};
use crate::gate::{AfterFn, BeforeFn, DefineFn, Gate, Slot};
use crate::ownership::{OwnerRule, Ownership};
use crate::refs::{AbilityRef, IntoRoles, Subject};
use crate::scope::Scope;
use crate::store::{EntityLookup, Store};
use crate::title::{ability_title, role_title};

pub(crate) struct Inner {
    pub(crate) store: Arc<dyn Store>,
    cache: RwLock<Option<Arc<dyn CacheStore>>>,
    pub(crate) ownership: Arc<Ownership>,
    gate: Gate,
    slot: RwLock<Slot>,
    auto_refresh: AtomicBool,
}

/// What [`Bouncer::clean`] deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CleanReport {
    /// Abilities that no permission referred to.
    pub unassigned: u64,
    /// Abilities about records that no longer exist.
    pub orphaned: u64,
}

/// Which clean-ups [`Bouncer::clean`] runs. With both `false`, it runs both (like `bouncer:clean` without options).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CleanOptions {
    /// Delete abilities not assigned to anyone.
    pub unassigned: bool,
    /// Delete abilities for missing models.
    pub orphaned: bool,
}

/// Roles and abilities.
///
/// A `Bouncer` is cheap to clone: clones share the store, cache, gate callbacks and ownership rules, and each carries
/// its own [`Scope`]. Build one over a [`Store`]:
///
/// ```
/// use std::sync::Arc;
/// use laravel_bouncer::{Bouncer, Entity, MemoryStore};
///
/// # async fn run() -> laravel_bouncer::Result<()> {
/// let bouncer = Bouncer::new(Arc::new(MemoryStore::new()));
/// let alice = Entity::new("users", 1);
///
/// bouncer.allow(&alice).to("ban-users").await?;
///
/// assert!(bouncer.can(&alice, "ban-users", ()).await?);
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Bouncer {
    pub(crate) inner: Arc<Inner>,
    pub(crate) scope: Scope,
}

impl std::fmt::Debug for Bouncer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bouncer")
            .field("scope", &self.scope)
            .field("cached", &self.uses_cached_clipboard())
            .finish_non_exhaustive()
    }
}

impl Bouncer {
    /// A bouncer over a store, without a cache.
    #[must_use]
    pub fn new(store: Arc<dyn Store>) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                cache: RwLock::new(None),
                ownership: Arc::new(Ownership::default()),
                gate: Gate::default(),
                slot: RwLock::new(Slot::After),
                auto_refresh: AtomicBool::new(true),
            }),
            scope: Scope::none(),
        }
    }

    /// The same bouncer with a cache (builder style).
    #[must_use]
    pub fn with_cache(self, cache: Arc<dyn CacheStore>) -> Self {
        self.cache(cache);

        self
    }

    // ---------------------------------------------------------------- configuration

    /// Use a cache for the clipboard.
    pub fn cache(&self, cache: Arc<dyn CacheStore>) -> &Self {
        if let Ok(mut slot) = self.inner.cache.write() {
            *slot = Some(cache);
        }

        self
    }

    /// Stop caching.
    pub fn dont_cache(&self) -> &Self {
        if let Ok(mut slot) = self.inner.cache.write() {
            *slot = None;
        }

        self
    }

    /// Whether the clipboard caches.
    #[must_use]
    pub fn uses_cached_clipboard(&self) -> bool {
        self.inner.cache.read().is_ok_and(|slot| slot.is_some())
    }

    /// Whether changes made through the fluent API refresh the cache by themselves (default `true`).
    ///
    /// The PHP package leaves refreshing to you because its cache lives for one request. Here the cache outlives
    /// requests, so a change refreshes it unless you turn this off and call [`refresh`](Self::refresh) yourself.
    pub fn auto_refresh(&self, enabled: bool) -> &Self {
        self.inner.auto_refresh.store(enabled, Ordering::Relaxed);

        self
    }

    /// Run the clipboard check before defined abilities and `before` callbacks (`true`), or after (`false`, default).
    pub fn run_before_policies(&self, before: bool) -> &Self {
        if let Ok(mut slot) = self.inner.slot.write() {
            *slot = if before { Slot::Before } else { Slot::After };
        }

        self
    }

    /// Set how ownership of a model kind is decided.
    pub fn owned_via(&self, kind: &str, rule: OwnerRule) -> &Self {
        self.inner.ownership.owned_via(kind, rule);

        self
    }

    /// Set how ownership is decided for every kind without its own rule.
    pub fn owned_via_default(&self, rule: OwnerRule) -> &Self {
        self.inner.ownership.owned_via_default(rule);

        self
    }

    /// The current scope.
    #[must_use]
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// A copy of this bouncer with another scope.
    #[must_use]
    pub fn with_scope(&self, scope: Scope) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            scope,
        }
    }

    /// A copy scoped to a tenant id.
    #[must_use]
    pub fn scoped_to(&self, id: i64) -> Self {
        self.with_scope(self.scope.clone().to(id))
    }

    /// A copy without a scope.
    #[must_use]
    pub fn unscoped(&self) -> Self {
        self.with_scope(self.scope.clone().remove())
    }

    /// The store.
    #[must_use]
    pub fn store(&self) -> &Arc<dyn Store> {
        &self.inner.store
    }

    /// The clipboard with the current cache setting.
    #[must_use]
    pub fn clipboard(&self) -> Clipboard {
        let cache = self.inner.cache.read().ok().and_then(|slot| slot.clone());

        Clipboard::new(Arc::clone(&self.inner.store), cache, Arc::clone(&self.inner.ownership))
    }

    /// Forget every cached ability and role (of the current scope).
    ///
    /// # Errors
    ///
    /// The cache failed.
    pub async fn refresh(&self) -> Result<&Self> {
        self.clipboard().refresh(&self.scope).await?;

        Ok(self)
    }

    /// Forget what is cached for one authority.
    ///
    /// # Errors
    ///
    /// The cache failed.
    pub async fn refresh_for(&self, authority: &impl AsEntity) -> Result<&Self> {
        self.clipboard()
            .refresh_for(&self.scope, &authority.to_entity())
            .await?;

        Ok(self)
    }

    pub(crate) async fn changed(&self) -> Result<()> {
        if self.inner.auto_refresh.load(Ordering::Relaxed) {
            self.clipboard().refresh(&self.scope).await?;
        }

        Ok(())
    }

    // ---------------------------------------------------------------- fluent API

    /// Give abilities to a user, a role (by name) or another entity.
    pub fn allow(&self, subject: impl Into<Subject>) -> Conductor<'_> {
        Conductor::give(self, subject.into(), false)
    }

    /// Give abilities to everyone.
    pub fn allow_everyone(&self) -> Conductor<'_> {
        Conductor::give(self, Subject::Everyone, false)
    }

    /// Remove abilities from a user, a role or another entity.
    pub fn disallow(&self, subject: impl Into<Subject>) -> Conductor<'_> {
        Conductor::remove(self, subject.into(), false)
    }

    /// Remove abilities from everyone.
    pub fn disallow_everyone(&self) -> Conductor<'_> {
        Conductor::remove(self, Subject::Everyone, false)
    }

    /// Forbid abilities for a user, a role or another entity. A forbidden ability cannot be allowed by anything else.
    pub fn forbid(&self, subject: impl Into<Subject>) -> Conductor<'_> {
        Conductor::give(self, subject.into(), true)
    }

    /// Forbid abilities for everyone.
    pub fn forbid_everyone(&self) -> Conductor<'_> {
        Conductor::give(self, Subject::Everyone, true)
    }

    /// Lift a forbid.
    pub fn unforbid(&self, subject: impl Into<Subject>) -> Conductor<'_> {
        Conductor::remove(self, subject.into(), true)
    }

    /// Lift a forbid for everyone.
    pub fn unforbid_everyone(&self) -> Conductor<'_> {
        Conductor::remove(self, Subject::Everyone, true)
    }

    /// Assign roles (created when missing): `bouncer.assign("admin").to(&user)`.
    pub fn assign(&self, roles: impl IntoRoles) -> AssignsRoles<'_> {
        AssignsRoles::new(self, roles.into_roles())
    }

    /// Retract roles: `bouncer.retract("admin").from(&user)`.
    pub fn retract(&self, roles: impl IntoRoles) -> RemovesRoles<'_> {
        RemovesRoles::new(self, roles.into_roles())
    }

    /// Make an authority's roles or abilities exactly the given list.
    pub fn sync(&self, subject: impl Into<Subject>) -> Syncs<'_> {
        Syncs::new(self, subject.into())
    }

    /// Check an authority's roles: `bouncer.is(&user).a("admin").await?`.
    pub fn is(&self, authority: &impl AsEntity) -> ChecksRoles<'_> {
        ChecksRoles::new(self, authority.to_entity())
    }

    /// Everything about one authority in one handle (the PHP package's `HasRolesAndAbilities` trait).
    #[must_use]
    pub fn authority(&self, authority: &impl AsEntity) -> Authority<'_> {
        Authority {
            bouncer: self,
            entity: authority.to_entity(),
        }
    }

    // ---------------------------------------------------------------- checks

    /// Check an ability through the gate: `before` callbacks, the defined ability, `after` callbacks, and the clipboard
    /// in its slot. `arguments` are the models the ability is about (`()` for none). The clipboard looks at the first
    /// argument, and only when there are at most two.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn can(&self, authority: &impl AsEntity, ability: &str, arguments: impl IntoEntities) -> Result<bool> {
        let authority = authority.to_entity();
        let arguments = arguments.into_entities();

        Ok(self.inspect(&authority, ability, &arguments).await? == Some(true))
    }

    /// Whether the authority has at least one of the abilities.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn can_any(
        &self,
        authority: &impl AsEntity,
        abilities: &[&str],
        arguments: impl IntoEntities,
    ) -> Result<bool> {
        let authority = authority.to_entity();
        let arguments = arguments.into_entities();

        for ability in abilities {
            if self.inspect(&authority, ability, &arguments).await? == Some(true) {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// The opposite of [`can`](Self::can).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn cannot(&self, authority: &impl AsEntity, ability: &str, arguments: impl IntoEntities) -> Result<bool> {
        Ok(!self.can(authority, ability, arguments).await?)
    }

    /// Same as [`can`](Self::can).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn allows(&self, authority: &impl AsEntity, ability: &str, arguments: impl IntoEntities) -> Result<bool> {
        self.can(authority, ability, arguments).await
    }

    /// Same as [`cannot`](Self::cannot).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn denies(&self, authority: &impl AsEntity, ability: &str, arguments: impl IntoEntities) -> Result<bool> {
        self.cannot(authority, ability, arguments).await
    }

    /// Fail with [`Error::Unauthorized`] unless the check passes.
    ///
    /// # Errors
    ///
    /// [`Error::Unauthorized`], or a store failure.
    pub async fn authorize(
        &self,
        authority: &impl AsEntity,
        ability: &str,
        arguments: impl IntoEntities,
    ) -> Result<()> {
        if self.can(authority, ability, arguments).await? {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }

    /// Ask the clipboard directly, skipping the gate: the PHP package's `$user->can()` from its `Authorizable` trait.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn check(&self, authority: &impl AsEntity, ability: &str, model: Option<&Entity>) -> Result<bool> {
        self.clipboard()
            .check(&self.scope, &authority.to_entity(), ability, model)
            .await
    }

    /// Like [`check`](Self::check), returning who decided.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn check_get_id(
        &self,
        authority: &impl AsEntity,
        ability: &str,
        model: Option<&Entity>,
    ) -> Result<Check> {
        self.clipboard()
            .check_get_id(&self.scope, &authority.to_entity(), ability, model)
            .await
    }

    /// Define an ability in code, for the gate.
    pub fn define(
        &self,
        ability: &str,
        callback: impl Fn(&Entity, &[Entity]) -> bool + Send + Sync + 'static,
    ) -> &Self {
        let callback: DefineFn = Arc::new(callback);
        self.inner.gate.define(ability, callback);

        self
    }

    /// Register a gate `before` callback.
    pub fn before(&self, callback: impl Fn(&Entity, &str, &[Entity]) -> Option<bool> + Send + Sync + 'static) -> &Self {
        let callback: BeforeFn = Arc::new(callback);
        self.inner.gate.before(callback);

        self
    }

    /// Register a gate `after` callback.
    pub fn after(
        &self,
        callback: impl Fn(&Entity, &str, Option<bool>, &[Entity]) -> Option<bool> + Send + Sync + 'static,
    ) -> &Self {
        let callback: AfterFn = Arc::new(callback);
        self.inner.gate.after(callback);

        self
    }

    async fn inspect(&self, authority: &Entity, ability: &str, arguments: &[Entity]) -> Result<Option<bool>> {
        let slot = self.inner.slot.read().map(|slot| *slot).unwrap_or_default();
        let at_clipboard = arguments.len() <= 2;
        let model = arguments.first();

        let mut result = None;

        if slot == Slot::Before && at_clipboard {
            result = self.decide(authority, ability, model).await?;
        }

        if result.is_none() {
            result = self.inner.gate.run_before(authority, ability, arguments);
        }

        if result.is_none() {
            result = self.inner.gate.run_defined(authority, ability, arguments);
        }

        if result.is_none() && slot == Slot::After && at_clipboard {
            result = self.decide(authority, ability, model).await?;
        }

        Ok(self.inner.gate.run_after(authority, ability, result, arguments))
    }

    async fn decide(&self, authority: &Entity, ability: &str, model: Option<&Entity>) -> Result<Option<bool>> {
        Ok(
            match self
                .clipboard()
                .check_get_id(&self.scope, authority, ability, model)
                .await?
            {
                Check::Allowed(_) => Some(true),
                Check::Forbidden => Some(false),
                Check::Unknown => None,
            },
        )
    }

    // ---------------------------------------------------------------- reading

    /// The abilities an authority has (its own, its roles', and everyone's).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn abilities_of(&self, authority: &impl AsEntity) -> Result<Vec<Ability>> {
        self.clipboard()
            .abilities(&self.scope, &authority.to_entity(), true)
            .await
    }

    /// The abilities forbidden for an authority.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn forbidden_abilities_of(&self, authority: &impl AsEntity) -> Result<Vec<Ability>> {
        self.clipboard()
            .abilities(&self.scope, &authority.to_entity(), false)
            .await
    }

    /// The names of an authority's roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn roles_of(&self, authority: &impl AsEntity) -> Result<Vec<String>> {
        Ok(self
            .clipboard()
            .roles(&self.scope, &authority.to_entity())
            .await?
            .into_iter()
            .map(|role| role.name)
            .collect())
    }

    /// Keys of the authorities of `kind` that have at least one of the roles (`whereIs`).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn where_is(&self, kind: &str, roles: impl IntoRoles) -> Result<Vec<i64>> {
        let ids = self.role_ids(roles.into_roles(), false).await?;

        self.inner.store.authorities_with_roles(&self.scope, kind, &ids).await
    }

    /// Keys of the authorities of `kind` that have all of the roles (`whereIsAll`).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn where_is_all(&self, kind: &str, roles: impl IntoRoles) -> Result<Vec<i64>> {
        let roles = roles.into_roles();
        let ids: BTreeSet<i64> = self.role_ids(roles.clone(), false).await?.into_iter().collect();

        if ids.len() < roles.len() {
            return Ok(Vec::new());
        }

        let names: Vec<String> = self
            .inner
            .store
            .find_roles(&self.scope, &[], &ids.iter().copied().collect::<Vec<_>>())
            .await?
            .into_iter()
            .map(|role| role.name)
            .collect();
        let counts = self
            .inner
            .store
            .count_roles_by_authority(&self.scope, kind, &names)
            .await?;

        Ok(counts
            .into_iter()
            .filter(|(_, count)| *count == names.len())
            .map(|(id, _)| id)
            .collect())
    }

    // ---------------------------------------------------------------- models

    /// Create a role (or return the existing one with the name).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn create_role(&self, name: &str, title: Option<&str>) -> Result<Role> {
        if let Some(existing) = self
            .inner
            .store
            .find_roles(&self.scope, &[name.to_owned()], &[])
            .await?
            .into_iter()
            .next()
        {
            return Ok(existing);
        }

        let title = title.map_or_else(|| role_title(name), str::to_owned);
        let role = self.inner.store.insert_role(&self.scope, name, &title).await?;
        self.changed().await?;

        Ok(role)
    }

    /// A role by name.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn find_role(&self, name: &str) -> Result<Option<Role>> {
        Ok(self
            .inner
            .store
            .find_roles(&self.scope, &[name.to_owned()], &[])
            .await?
            .into_iter()
            .next())
    }

    /// Every role.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn roles(&self) -> Result<Vec<Role>> {
        self.inner.store.all_roles(&self.scope).await
    }

    /// Delete a role with its assignments and permissions.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn delete_role(&self, role: &Role) -> Result<()> {
        self.inner.store.delete_role(role.id).await?;
        self.changed().await
    }

    /// Every ability.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn abilities(&self) -> Result<Vec<Ability>> {
        self.inner.store.all_abilities(&self.scope).await
    }

    /// Create an ability (or return the existing one of the same shape). `target` is what it is about: `None` for a
    /// simple ability, a class (`Entity::class("posts")`), one record, or [`Entity::any`].
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn create_ability(
        &self,
        name: &str,
        target: Option<&Entity>,
        attributes: &AbilityAttributes,
    ) -> Result<Ability> {
        let (entity_type, entity_id) = match target {
            None => (None, None),
            Some(entity) => (Some(entity.kind.clone()), entity.id),
        };
        let spec = AbilitySpec {
            name: name.to_owned(),
            entity_type: entity_type.clone(),
            entity_id,
            only_owned: attributes.only_owned,
        };

        if let Some(existing) = self.inner.store.find_ability(&self.scope, &spec).await? {
            return Ok(existing);
        }

        let mut new = NewAbility {
            name: name.to_owned(),
            title: attributes.title.clone(),
            entity_id,
            entity_type,
            only_owned: attributes.only_owned,
            options: attributes.options.clone(),
        };

        if new.title.is_none() {
            new.title = Some(ability_title(&Ability {
                id: 0,
                name: new.name.clone(),
                title: None,
                entity_id: new.entity_id,
                entity_type: new.entity_type.clone(),
                only_owned: new.only_owned,
                options: new.options.clone(),
                scope: None,
                created_at: None,
                updated_at: None,
            }));
        }

        let ability = self.inner.store.insert_ability(&self.scope, new).await?;
        self.changed().await?;

        Ok(ability)
    }

    /// Save a changed ability (its title, options or flags).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn save_ability(&self, ability: &Ability) -> Result<()> {
        self.inner.store.update_ability(ability).await?;
        self.changed().await
    }

    /// Delete abilities (and every permission that refers to them).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn delete_abilities(&self, abilities: &[Ability]) -> Result<u64> {
        let ids: Vec<i64> = abilities.iter().map(|ability| ability.id).collect();
        let count = self.inner.store.delete_abilities(&ids).await?;
        self.changed().await?;

        Ok(count)
    }

    /// Remove every role and permission of an authority you deleted (the PHP package does this from a model event).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn forget_authority(&self, authority: &impl AsEntity) -> Result<()> {
        self.inner.store.purge_authority(&authority.to_entity()).await?;
        self.changed().await
    }

    /// Delete abilities that are no longer in use (`bouncer:clean`).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn clean(&self, options: CleanOptions, lookup: &dyn EntityLookup) -> Result<CleanReport> {
        let both = !options.unassigned && !options.orphaned;
        let mut report = CleanReport::default();

        if options.unassigned || both {
            let ids = self.inner.store.unassigned_ability_ids().await?;
            report.unassigned = self.inner.store.delete_abilities(&ids).await?;
        }

        if options.orphaned || both {
            let targets = self.inner.store.entity_targets().await?;
            let mut by_kind: std::collections::BTreeMap<&str, Vec<i64>> = std::collections::BTreeMap::new();

            for (_, kind, id) in &targets {
                by_kind.entry(kind.as_str()).or_default().push(*id);
            }

            let mut existing: BTreeSet<(String, i64)> = BTreeSet::new();

            for (kind, ids) in by_kind {
                for id in lookup.existing(kind, &ids).await? {
                    existing.insert((kind.to_owned(), id));
                }
            }

            let orphaned: Vec<i64> = targets
                .into_iter()
                .filter(|(_, kind, id)| !existing.contains(&(kind.clone(), *id)))
                .map(|(ability, _, _)| ability)
                .collect();
            report.orphaned = self.inner.store.delete_abilities(&orphaned).await?;
        }

        self.changed().await?;

        Ok(report)
    }

    // ---------------------------------------------------------------- internals for the conductors

    /// Resolve role references to keys. Names are created when `create` is set, otherwise only existing roles count.
    pub(crate) async fn role_ids(&self, roles: Vec<crate::refs::RoleRef>, create: bool) -> Result<Vec<i64>> {
        use crate::refs::RoleRef;

        let mut ids = Vec::new();
        let mut names = Vec::new();
        let mut keys = Vec::new();

        for role in roles {
            match role {
                RoleRef::Name(name) => names.push(name),
                RoleRef::Id(id) => keys.push(id),
                RoleRef::Role(role) => ids.push(role.id),
            }
        }

        if !names.is_empty() || !keys.is_empty() {
            let found = self.inner.store.find_roles(&self.scope, &names, &keys).await?;

            for name in &names {
                match found.iter().find(|role| &role.name == name) {
                    Some(role) => ids.push(role.id),
                    None if create => {
                        let role = self
                            .inner
                            .store
                            .insert_role(&self.scope, name, &role_title(name))
                            .await?;
                        ids.push(role.id);
                    }
                    None => {}
                }
            }

            ids.extend(found.iter().filter(|role| keys.contains(&role.id)).map(|role| role.id));
        }

        let mut seen = BTreeSet::new();
        ids.retain(|id| seen.insert(*id));

        Ok(ids)
    }

    /// The holder a subject stands for. A role name is created when `create` is set, otherwise it must exist.
    pub(crate) async fn holder(&self, subject: &Subject, create: bool) -> Result<Holder> {
        match subject {
            Subject::Everyone => Ok(Holder::Everyone),
            Subject::Entity(entity) => {
                entity.require_id()?;

                Ok(Holder::Entity(entity.clone()))
            }
            Subject::RoleName(name) => {
                let found = self.find_role(name).await?;

                match found {
                    Some(role) => Ok(Holder::Entity(role.to_entity())),
                    None if create => Ok(Holder::Entity(self.create_role(name, None).await?.to_entity())),
                    None => Err(Error::RoleNotFound(name.clone())),
                }
            }
        }
    }

    /// Resolve abilities (with optional targets) to keys, creating what is missing when `create` is set.
    pub(crate) async fn ability_ids(
        &self,
        abilities: Vec<AbilityRef>,
        targets: Option<Vec<Entity>>,
        attributes: &AbilityAttributes,
        create: bool,
    ) -> Result<Vec<i64>> {
        let mut ids = Vec::new();
        let mut names = Vec::new();

        for ability in abilities {
            match ability {
                AbilityRef::Id(id) => ids.push(id),
                AbilityRef::Ability(ability) => ids.push(ability.id),
                AbilityRef::Name(name) => names.push(name),
            }
        }

        match targets {
            Some(targets) => {
                for name in &names {
                    for target in &targets {
                        if let Some(id) = self.model_ability_id(name, target, attributes, create).await? {
                            ids.push(id);
                        }
                    }
                }
            }
            None => ids.extend(self.simple_ability_ids(&names, attributes, create).await?),
        }

        let mut seen = BTreeSet::new();
        ids.retain(|id| seen.insert(*id));

        Ok(ids)
    }

    async fn model_ability_id(
        &self,
        name: &str,
        target: &Entity,
        attributes: &AbilityAttributes,
        create: bool,
    ) -> Result<Option<i64>> {
        let spec = AbilitySpec {
            name: name.to_owned(),
            entity_type: Some(target.kind.clone()),
            entity_id: target.id,
            only_owned: attributes.only_owned,
        };

        if let Some(existing) = self.inner.store.find_ability(&self.scope, &spec).await? {
            return Ok(Some(existing.id));
        }

        if !create {
            return Ok(None);
        }

        Ok(Some(self.create_ability(name, Some(target), attributes).await?.id))
    }

    async fn simple_ability_ids(
        &self,
        names: &[String],
        attributes: &AbilityAttributes,
        create: bool,
    ) -> Result<Vec<i64>> {
        let mut unique: Vec<String> = Vec::new();

        for name in names {
            if !unique.contains(name) {
                unique.push(name.clone());
            }
        }

        if unique.is_empty() {
            return Ok(Vec::new());
        }

        let existing = self.inner.store.find_simple_abilities(&self.scope, &unique).await?;
        let mut ids: Vec<i64> = existing.iter().map(|ability| ability.id).collect();

        if create {
            for name in unique
                .iter()
                .filter(|name| !existing.iter().any(|ability| &ability.name == *name))
            {
                ids.push(self.create_ability(name, None, attributes).await?.id);
            }
        }

        Ok(ids)
    }
}

/// An authority and the bouncer, in one handle: the PHP package's `HasRolesAndAbilities` trait.
pub struct Authority<'a> {
    bouncer: &'a Bouncer,
    entity: Entity,
}

impl Authority<'_> {
    /// The entity.
    #[must_use]
    pub fn entity(&self) -> &Entity {
        &self.entity
    }

    /// Whether the authority has the ability (the clipboard, not the gate).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn can(&self, ability: &str, model: Option<&Entity>) -> Result<bool> {
        self.bouncer.check(&self.entity, ability, model).await
    }

    /// The opposite of [`can`](Self::can).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn cannot(&self, ability: &str, model: Option<&Entity>) -> Result<bool> {
        Ok(!self.can(ability, model).await?)
    }

    /// Whether the authority has at least one of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn is_a(&self, roles: impl IntoRoles) -> Result<bool> {
        self.bouncer.is(&self.entity).a(roles).await
    }

    /// Alias of [`is_a`](Self::is_a).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn is_an(&self, roles: impl IntoRoles) -> Result<bool> {
        self.is_a(roles).await
    }

    /// Whether the authority has none of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn is_not_a(&self, roles: impl IntoRoles) -> Result<bool> {
        self.bouncer.is(&self.entity).not_a(roles).await
    }

    /// Whether the authority has all of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn is_all(&self, roles: impl IntoRoles) -> Result<bool> {
        self.bouncer.is(&self.entity).all(roles).await
    }

    /// Give abilities.
    pub fn allow(&self) -> Conductor<'_> {
        self.bouncer.allow(&self.entity)
    }

    /// Remove abilities.
    pub fn disallow(&self) -> Conductor<'_> {
        self.bouncer.disallow(&self.entity)
    }

    /// Forbid abilities.
    pub fn forbid(&self) -> Conductor<'_> {
        self.bouncer.forbid(&self.entity)
    }

    /// Lift forbids.
    pub fn unforbid(&self) -> Conductor<'_> {
        self.bouncer.unforbid(&self.entity)
    }

    /// Assign roles to the authority.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn assign(&self, roles: impl IntoRoles) -> Result<()> {
        self.bouncer.assign(roles).to(&self.entity).await
    }

    /// Retract roles from the authority.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn retract(&self, roles: impl IntoRoles) -> Result<()> {
        self.bouncer.retract(roles).from(&self.entity).await
    }

    /// The abilities the authority has.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn abilities(&self) -> Result<Vec<Ability>> {
        self.bouncer.abilities_of(&self.entity).await
    }

    /// The abilities forbidden for the authority.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn forbidden_abilities(&self) -> Result<Vec<Ability>> {
        self.bouncer.forbidden_abilities_of(&self.entity).await
    }

    /// The names of the authority's roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn roles(&self) -> Result<Vec<String>> {
        self.bouncer.roles_of(&self.entity).await
    }
}
