use std::sync::Arc;

use ::laravel::config::{Config, Env};
use ::laravel::container::{Container, Registrar};
use ::laravel::foundation::ServiceProvider;

use crate::bouncer::Bouncer;
use crate::gate::Slot;
use crate::integration::cache::LaravelCache;
use crate::integration::config::BouncerConfig;
use crate::integration::db::{DbLookup, DbStore};
use crate::integration::set_tables;

/// The entity lookup the `bouncer:clean` command uses.
#[derive(Debug, Clone)]
pub struct LookupHandle(pub DbLookup);

fn store_from(config: &BouncerConfig) -> DbStore {
    let mut store = DbStore::new().with_tables(config.tables());

    if let Some(connection) = config.connection.clone().filter(|name| !name.trim().is_empty()) {
        store = store.with_connection(connection);
    }

    for (kind, table) in config.entity_table_pairs() {
        store = store.with_entity_table(kind, table);
    }

    store
}

fn bouncer_from(config: &BouncerConfig) -> Bouncer {
    let bouncer = Bouncer::new(Arc::new(store_from(config)));

    if config.cache {
        let cache = match config.cache_store.clone().filter(|name| !name.trim().is_empty()) {
            Some(name) => LaravelCache::on_store(name),
            None => LaravelCache::new(),
        };
        bouncer.cache(Arc::new(cache));
    }

    bouncer.auto_refresh(config.auto_refresh);
    bouncer.run_before_policies(config.run_before_policies);

    bouncer
}

/// Registers the `bouncer` config section, the package migration (`abilities`, `roles`, `assigned_roles`,
/// `permissions`), the [`Bouncer`] singleton over a [`DbStore`], and the `bouncer:clean` command.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_bouncer::BouncerServiceProvider);
/// })
/// ```
///
/// Then run `laravel migrate`. Resolve the bouncer with `laravel::resolve::<Bouncer>().await?` or `Inject<Bouncer>`.
/// Set ownership rules and gate callbacks in a `boot` of your own, or in `with_services`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BouncerServiceProvider;

::laravel::db::migrations!(fn migrations = "database/migrations");

impl ServiceProvider for BouncerServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        set_tables(app.config().section::<BouncerConfig>().tables());

        app.migrations().add(migrations());

        app.singleton(async |app| Ok(bouncer_from(app.config().section::<BouncerConfig>())));

        app.singleton(async |app| {
            Ok(LookupHandle(
                store_from(app.config().section::<BouncerConfig>()).lookup(),
            ))
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, app: &Container) -> ::laravel::Result<()> {
        let config = app.config().section::<BouncerConfig>();
        let tables = config.tables();

        if [
            &tables.abilities,
            &tables.roles,
            &tables.assigned_roles,
            &tables.permissions,
        ]
        .iter()
        .any(|name| name.trim().is_empty())
        {
            return Err(::laravel::Error::msg("bouncer: a table name is empty"));
        }

        let _ = Slot::After;

        Ok(())
    }
}
