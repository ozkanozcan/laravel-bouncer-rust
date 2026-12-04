//! The fluent conductors behind `allow`, `forbid`, `disallow`, `unforbid`, `assign`, `retract`, `sync` and `is`.
//!
//! The PHP package starts a chain with a call and finishes it with a destructor when you write `->toOwn(..)`; Rust has
//! no destructors to hang work on, so every chain ends in an explicit `.await`.

use crate::ability::AbilityAttributes;
use crate::bouncer::Bouncer;
use crate::clipboard::RoleCheck;
use crate::entity::{AsEntity, Entity, IntoEntities};
use crate::error::{Error, Result};
use crate::refs::{AbilityRef, IntoAbilities, IntoRoles, RoleRef, Subject};

#[derive(Debug, Clone, Copy)]
enum Mode {
    /// Give (`forbidding = false`) or forbid (`true`).
    Give { forbidding: bool },
    /// Remove an allow (`forbidden = false`) or lift a forbid (`true`).
    Remove { forbidden: bool },
}

/// Gives, forbids, removes or unforbids abilities. Start it with [`Bouncer::allow`], [`Bouncer::forbid`],
/// [`Bouncer::disallow`] or [`Bouncer::unforbid`] (and their `_everyone` forms), and finish with one of the methods
/// below.
///
/// ```
/// # use std::sync::Arc;
/// # use laravel_bouncer::{Bouncer, Entity, MemoryStore, AbilityAttributes};
/// # async fn run() -> laravel_bouncer::Result<()> {
/// # let bouncer = Bouncer::new(Arc::new(MemoryStore::new()));
/// # let user = Entity::new("users", 1);
/// bouncer.allow(&user).to("edit-site").await?;                                    // a simple ability
/// bouncer.allow("editor").to_on(["edit", "delete"], Entity::class("posts")).await?; // on all posts
/// bouncer.allow(&user).to_on("view", Entity::new("posts", 7)).await?;             // on one post
/// bouncer.allow(&user).everything().await?;                                       // super admin
/// bouncer.allow(&user).to_own(Entity::class("posts")).to("edit").await?;          // only their own posts
/// bouncer.forbid(&user).to("delete-account").await?;
/// # Ok(()) }
/// ```
#[must_use = "a conductor does nothing until you call one of its methods and await it"]
pub struct Conductor<'a> {
    bouncer: &'a Bouncer,
    subject: Subject,
    mode: Mode,
}

impl<'a> Conductor<'a> {
    pub(crate) fn give(bouncer: &'a Bouncer, subject: Subject, forbidding: bool) -> Self {
        Self {
            bouncer,
            subject,
            mode: Mode::Give { forbidding },
        }
    }

    pub(crate) fn remove(bouncer: &'a Bouncer, subject: Subject, forbidden: bool) -> Self {
        Self {
            bouncer,
            subject,
            mode: Mode::Remove { forbidden },
        }
    }

    /// Simple abilities by name, or stored abilities by key or value.
    ///
    /// # Errors
    ///
    /// A store failure, or [`Error::RoleNotFound`] when removing from a role that does not exist.
    pub async fn to(self, abilities: impl IntoAbilities) -> Result<()> {
        self.run(abilities.into_abilities(), None, AbilityAttributes::new())
            .await
    }

    /// Simple abilities with extra attributes (a title, options, constraints).
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_with(self, abilities: impl IntoAbilities, attributes: AbilityAttributes) -> Result<()> {
        self.run(abilities.into_abilities(), None, attributes).await
    }

    /// Abilities on models: every ability on every target. Use [`Entity::class`] for all records of a kind,
    /// [`Entity::new`] for one record, [`Entity::any`] for everything.
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_on(self, abilities: impl IntoAbilities, targets: impl IntoEntities) -> Result<()> {
        self.run(
            abilities.into_abilities(),
            Some(targets.into_entities()),
            AbilityAttributes::new(),
        )
        .await
    }

    /// Abilities on models, with extra attributes.
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_on_with(
        self,
        abilities: impl IntoAbilities,
        targets: impl IntoEntities,
        attributes: AbilityAttributes,
    ) -> Result<()> {
        self.run(abilities.into_abilities(), Some(targets.into_entities()), attributes)
            .await
    }

    /// A map of ability to model: `[("edit", Entity::class("posts")), ("delete", Entity::new("comments", 3))]`.
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_map<S: Into<String>>(self, pairs: impl IntoIterator<Item = (S, Entity)>) -> Result<()> {
        let mut ids = Vec::new();

        for (name, target) in pairs {
            ids.extend(
                self.bouncer
                    .ability_ids(
                        vec![AbilityRef::Name(name.into())],
                        Some(vec![target]),
                        &AbilityAttributes::new(),
                        self.creates(),
                    )
                    .await?,
            );
        }

        self.apply(ids).await
    }

    /// Every ability on everything (`*` on `*`).
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn everything(self) -> Result<()> {
        self.everything_with(AbilityAttributes::new()).await
    }

    /// Every ability on everything, with extra attributes.
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn everything_with(self, attributes: AbilityAttributes) -> Result<()> {
        self.run(
            vec![AbilityRef::Name("*".into())],
            Some(vec![Entity::any()]),
            attributes,
        )
        .await
    }

    /// Every ability on these models (`*` on each).
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_manage(self, models: impl IntoEntities) -> Result<()> {
        self.run(
            vec![AbilityRef::Name("*".into())],
            Some(models.into_entities()),
            AbilityAttributes::new(),
        )
        .await
    }

    /// Abilities only on records the authority owns: `.to_own(Entity::class("posts")).to("edit")`.
    pub fn to_own(self, model: Entity) -> Owning<'a> {
        Owning {
            conductor: self,
            model,
            attributes: AbilityAttributes::new().only_owned(),
        }
    }

    /// Every ability on everything the authority owns.
    ///
    /// # Errors
    ///
    /// See [`to`](Self::to).
    pub async fn to_own_everything(self) -> Result<()> {
        self.to_own(Entity::any()).all().await
    }

    fn creates(&self) -> bool {
        matches!(self.mode, Mode::Give { .. })
    }

    async fn run(
        self,
        abilities: Vec<AbilityRef>,
        targets: Option<Vec<Entity>>,
        attributes: AbilityAttributes,
    ) -> Result<()> {
        let ids = self
            .bouncer
            .ability_ids(abilities, targets, &attributes, self.creates())
            .await?;

        self.apply(ids).await
    }

    async fn apply(self, ids: Vec<i64>) -> Result<()> {
        let store = &self.bouncer.inner.store;
        let scope = &self.bouncer.scope;

        match self.mode {
            Mode::Give { forbidding } => {
                let holder = self.bouncer.holder(&self.subject, true).await?;
                let existing = store.permission_ability_ids(scope, &holder, &ids, forbidding).await?;
                let missing: Vec<i64> = ids.into_iter().filter(|id| !existing.contains(id)).collect();

                if !missing.is_empty() {
                    store.attach_permissions(scope, &holder, &missing, forbidding).await?;
                }
            }
            Mode::Remove { forbidden } => {
                if ids.is_empty() {
                    return Ok(());
                }

                let holder = self.bouncer.holder(&self.subject, false).await?;
                store.detach_permissions(scope, &holder, &ids, Some(forbidden)).await?;
            }
        }

        self.bouncer.changed().await
    }
}

/// `to_own(model)` waiting for the abilities.
#[must_use = "an ownership chain does nothing until you finish it with `to`, `to_with` or `all`"]
pub struct Owning<'a> {
    conductor: Conductor<'a>,
    model: Entity,
    attributes: AbilityAttributes,
}

impl Owning<'_> {
    /// Add attributes (a title, options) to the abilities.
    pub fn with(mut self, attributes: AbilityAttributes) -> Self {
        let only_owned = true;
        self.attributes = AbilityAttributes {
            only_owned,
            ..attributes
        };

        self
    }

    /// These abilities on owned records.
    ///
    /// # Errors
    ///
    /// See [`Conductor::to`].
    pub async fn to(self, abilities: impl IntoAbilities) -> Result<()> {
        self.conductor
            .run(abilities.into_abilities(), Some(vec![self.model]), self.attributes)
            .await
    }

    /// Every ability on owned records.
    ///
    /// # Errors
    ///
    /// See [`Conductor::to`].
    pub async fn all(self) -> Result<()> {
        self.conductor
            .run(
                vec![AbilityRef::Name("*".into())],
                Some(vec![self.model]),
                self.attributes,
            )
            .await
    }
}

/// Assigns roles: `bouncer.assign("admin").to(&user)`.
#[must_use = "a conductor does nothing until you call one of its methods and await it"]
pub struct AssignsRoles<'a> {
    bouncer: &'a Bouncer,
    roles: Vec<RoleRef>,
}

impl<'a> AssignsRoles<'a> {
    pub(crate) fn new(bouncer: &'a Bouncer, roles: Vec<RoleRef>) -> Self {
        Self { bouncer, roles }
    }

    /// Assign to one authority. Missing roles (by name) are created; a key that matches no role is ignored.
    ///
    /// # Errors
    ///
    /// The store failed, or the authority has no id.
    pub async fn to(self, authority: &impl AsEntity) -> Result<()> {
        self.to_many(vec![authority.to_entity()]).await
    }

    /// Assign to several authorities.
    ///
    /// # Errors
    ///
    /// The store failed, or an authority has no id.
    pub async fn to_many(self, authorities: Vec<Entity>) -> Result<()> {
        let ids = self.bouncer.role_ids(self.roles, true).await?;

        self.bouncer
            .inner
            .store
            .attach_roles(&self.bouncer.scope, &ids, &authorities)
            .await?;

        self.bouncer.changed().await
    }

    /// Assign to records of a kind by key (the PHP package treats bare ids as users).
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn to_ids(self, kind: &str, ids: &[i64]) -> Result<()> {
        self.to_many(ids.iter().map(|id| Entity::new(kind, *id)).collect())
            .await
    }
}

/// Retracts roles: `bouncer.retract("admin").from(&user)`.
#[must_use = "a conductor does nothing until you call one of its methods and await it"]
pub struct RemovesRoles<'a> {
    bouncer: &'a Bouncer,
    roles: Vec<RoleRef>,
}

impl<'a> RemovesRoles<'a> {
    pub(crate) fn new(bouncer: &'a Bouncer, roles: Vec<RoleRef>) -> Self {
        Self { bouncer, roles }
    }

    /// Retract from one authority. Roles that do not exist are ignored.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn from(self, authority: &impl AsEntity) -> Result<()> {
        self.from_many(vec![authority.to_entity()]).await
    }

    /// Retract from several authorities.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn from_many(self, authorities: Vec<Entity>) -> Result<()> {
        let ids = self.bouncer.role_ids(self.roles, false).await?;

        if ids.is_empty() {
            return Ok(());
        }

        self.bouncer
            .inner
            .store
            .detach_roles(&self.bouncer.scope, &ids, &authorities)
            .await?;

        self.bouncer.changed().await
    }
}

/// Makes an authority's roles or abilities exactly what you list: `bouncer.sync(&user).roles(["a", "b"])`.
#[must_use = "a conductor does nothing until you call one of its methods and await it"]
pub struct Syncs<'a> {
    bouncer: &'a Bouncer,
    subject: Subject,
}

impl<'a> Syncs<'a> {
    pub(crate) fn new(bouncer: &'a Bouncer, subject: Subject) -> Self {
        Self { bouncer, subject }
    }

    /// Sync roles. Names without a role are skipped (not created).
    ///
    /// # Errors
    ///
    /// The store failed, or the subject is not an entity.
    pub async fn roles(self, roles: impl IntoRoles) -> Result<()> {
        let Subject::Entity(authority) = &self.subject else {
            return Err(Error::invalid("roles can only be synced for an entity"));
        };

        authority.require_id()?;

        let store = &self.bouncer.inner.store;
        let scope = &self.bouncer.scope;
        let wanted = self.bouncer.role_ids(roles.into_roles(), false).await?;
        let current: Vec<i64> = store
            .roles_of(scope, authority)
            .await?
            .into_iter()
            .map(|role| role.id)
            .collect();
        let stale: Vec<i64> = current.iter().copied().filter(|id| !wanted.contains(id)).collect();
        let missing: Vec<i64> = wanted.iter().copied().filter(|id| !current.contains(id)).collect();

        if !stale.is_empty() {
            store
                .detach_roles(scope, &stale, std::slice::from_ref(authority))
                .await?;
        }

        if !missing.is_empty() {
            store
                .attach_roles(scope, &missing, std::slice::from_ref(authority))
                .await?;
        }

        self.bouncer.changed().await
    }

    /// Sync the allowed abilities.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn abilities(self, abilities: impl IntoAbilities) -> Result<()> {
        self.sync_abilities(abilities.into_abilities(), None, false).await
    }

    /// Sync the allowed abilities on models.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn abilities_on(self, abilities: impl IntoAbilities, targets: impl IntoEntities) -> Result<()> {
        self.sync_abilities(abilities.into_abilities(), Some(targets.into_entities()), false)
            .await
    }

    /// Sync the forbidden abilities.
    ///
    /// # Errors
    ///
    /// The store failed.
    pub async fn forbidden_abilities(self, abilities: impl IntoAbilities) -> Result<()> {
        self.sync_abilities(abilities.into_abilities(), None, true).await
    }

    async fn sync_abilities(
        self,
        abilities: Vec<AbilityRef>,
        targets: Option<Vec<Entity>>,
        forbidden: bool,
    ) -> Result<()> {
        let store = &self.bouncer.inner.store;
        let scope = &self.bouncer.scope;
        let ids = self
            .bouncer
            .ability_ids(abilities, targets, &AbilityAttributes::new(), true)
            .await?;
        let holder = self.bouncer.holder(&self.subject, true).await?;
        let current = store.holder_ability_ids(scope, &holder, forbidden).await?;
        let stale: Vec<i64> = current.iter().copied().filter(|id| !ids.contains(id)).collect();
        let missing: Vec<i64> = ids.iter().copied().filter(|id| !current.contains(id)).collect();

        if !stale.is_empty() {
            store
                .detach_permissions(scope, &holder, &stale, Some(forbidden))
                .await?;
        }

        if !missing.is_empty() {
            store.attach_permissions(scope, &holder, &missing, forbidden).await?;
        }

        self.bouncer.changed().await
    }
}

/// Checks roles: `bouncer.is(&user).a("admin").await?`.
#[must_use = "a conductor does nothing until you call one of its methods and await it"]
pub struct ChecksRoles<'a> {
    bouncer: &'a Bouncer,
    authority: Entity,
}

impl<'a> ChecksRoles<'a> {
    pub(crate) fn new(bouncer: &'a Bouncer, authority: Entity) -> Self {
        Self { bouncer, authority }
    }

    async fn check(&self, roles: Vec<RoleRef>, mode: RoleCheck) -> Result<bool> {
        self.bouncer
            .clipboard()
            .check_role(&self.bouncer.scope, &self.authority, &roles, mode)
            .await
    }

    /// Has at least one of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn a(&self, roles: impl IntoRoles) -> Result<bool> {
        self.check(roles.into_roles(), RoleCheck::Or).await
    }

    /// Alias of [`a`](Self::a).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn an(&self, roles: impl IntoRoles) -> Result<bool> {
        self.a(roles).await
    }

    /// Has none of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn not_a(&self, roles: impl IntoRoles) -> Result<bool> {
        self.check(roles.into_roles(), RoleCheck::Not).await
    }

    /// Alias of [`not_a`](Self::not_a).
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn not_an(&self, roles: impl IntoRoles) -> Result<bool> {
        self.not_a(roles).await
    }

    /// Has all of the roles.
    ///
    /// # Errors
    ///
    /// The store or cache failed.
    pub async fn all(&self, roles: impl IntoRoles) -> Result<bool> {
        self.check(roles.into_roles(), RoleCheck::And).await
    }
}
