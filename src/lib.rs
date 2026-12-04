//! # laravel-bouncer
//!
//! Roles and abilities for [Laravel Rust](https://laravel.com/rust): the Rust counterpart of the PHP package
//! [`silber/bouncer`](https://github.com/JosephSilber/bouncer). A community package, not an official Laravel package.
//!
//! The core (this crate with `--no-default-features`) has no framework dependency: a [`Bouncer`] over a [`Store`]
//! ([`MemoryStore`] here, `DbStore` with the `laravel` feature), a fluent API, a gate, ownership, scopes, constraints
//! and an optional cache.
//!
//! ```
//! use std::sync::Arc;
//! use laravel_bouncer::{Bouncer, Entity, MemoryStore};
//!
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> laravel_bouncer::Result<()> {
//! let bouncer = Bouncer::new(Arc::new(MemoryStore::new()));
//! let alice = Entity::new("users", 1);
//! let post = Entity::new("posts", 9);
//!
//! bouncer.assign("editor").to(&alice).await?;
//! bouncer.allow("editor").to_on("edit", Entity::class("posts")).await?;
//! bouncer.forbid(&alice).to_on("edit", &post).await?;
//!
//! assert!(bouncer.is(&alice).a("editor").await?);
//! assert!(bouncer.can(&alice, "edit", Entity::new("posts", 3)).await?);
//! assert!(!bouncer.can(&alice, "edit", &post).await?);
//! # Ok(()) }
//! ```

mod ability;
mod bouncer;
mod cache;
mod clipboard;
mod conductors;
pub mod constraints;
mod entity;
mod error;
mod gate;
mod ownership;
mod refs;
mod scope;
mod store;
pub mod title;

#[cfg(feature = "laravel")]
pub mod integration;

pub use ability::{Ability, AbilityAttributes, AbilitySpec, AssignedRole, Holder, NewAbility, Permission, Role};
pub use bouncer::{Authority, Bouncer, CleanOptions, CleanReport};
pub use cache::{CacheStore, MemoryCache};
pub use clipboard::{Check, Clipboard, RoleCheck};
pub use conductors::{AssignsRoles, ChecksRoles, Conductor, Owning, RemovesRoles, Syncs};
pub use entity::{AsEntity, Entity, IntoEntities, ROLE_KIND, WILDCARD};
pub use error::{Error, Result};
pub use gate::{AfterFn, BeforeFn, DefineFn, Gate, Slot};
pub use ownership::{OwnerFn, OwnerRule, Ownership};
pub use refs::{AbilityRef, IntoAbilities, IntoRoles, RoleRef, Subject};
pub use scope::Scope;
pub use store::{EntityLookup, MemoryStore, StaticLookup, Store, Tables};

#[cfg(feature = "laravel")]
pub use integration::{
    BouncerConfig, BouncerServiceProvider, CanAbility, DbLookup, DbStore, LaravelCache, RequiresRole, ScopeBouncer,
    TenantScope, authorize_ability, bouncer_for, into_laravel_error, tables, where_is,
};
