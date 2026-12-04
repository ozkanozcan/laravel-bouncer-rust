//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local. The core
//! ([`crate::Bouncer`], [`crate::Store`], the fluent API) never depends on it.

use std::sync::{OnceLock, RwLock};

mod cache;
mod command;
mod config;
mod db;
mod middleware;
mod provider;

pub use cache::LaravelCache;
pub use command::bouncer_clean;
pub use config::BouncerConfig;
pub use db::{DbLookup, DbStore};
pub use middleware::{CanAbility, RequiresRole, ScopeBouncer, TenantScope, authorize_ability, bouncer_for, where_is};
pub use provider::BouncerServiceProvider;

use crate::error::Error;
use crate::store::Tables;

static TABLES: OnceLock<RwLock<Tables>> = OnceLock::new();

/// The table names the migration creates: set from [`BouncerConfig`] when the provider registers.
#[must_use]
pub fn tables() -> Tables {
    TABLES
        .get_or_init(|| RwLock::new(Tables::default()))
        .read()
        .map(|tables| tables.clone())
        .unwrap_or_default()
}

pub(crate) fn set_tables(tables: Tables) {
    if let Ok(mut slot) = TABLES.get_or_init(|| RwLock::new(Tables::default())).write() {
        *slot = tables;
    }
}

/// Turn a Bouncer error into a framework error with the right status: `403` for [`Error::Unauthorized`], `422` for
/// an invalid argument, `500` for everything else. (`?` alone gives `500` for all, because the framework converts any
/// error that way.)
pub fn into_laravel_error(error: Error) -> ::laravel::Error {
    match error {
        Error::Unauthorized => ::laravel::abort_with(403, "This action is unauthorized."),
        Error::InvalidArgument(_) => ::laravel::Error::new(422, error),
        other => ::laravel::Error::new(500, other),
    }
}
