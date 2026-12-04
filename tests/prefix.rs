//! Table-name settings change a process-wide value the migration reads, so they live in their own test binary.
#![cfg(feature = "laravel")]

use laravel::config::database::ConnectionConfig;
use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel_bouncer::{BouncerConfig, BouncerServiceProvider, tables};

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(BouncerServiceProvider);
        })
        .with_config(|config, _| {
            let mut connection = ConnectionConfig::new("sqlite::memory:");
            connection.max_connections = 1;
            config.database.default = "app".into();
            config.database.add_connection("app", connection);
        })
}

async fn migrated(app: Application) -> Application {
    app.command("migrate").await.assert_successful();

    app
}

#[laravel::test]
async fn table_settings_are_read_and_followed_by_the_migration() {
    the_config_section_reads_the_environment().await;
    the_migration_follows_the_table_prefix().await;
}

async fn the_config_section_reads_the_environment() {
    let app = configure()
        .with_envs([
            ("BOUNCER_CACHE", "false"),
            ("BOUNCER_TABLE_PREFIX", "acl_"),
            ("BOUNCER_TABLE_ROLES", "acl_groups"),
            ("BOUNCER_ENTITY_TABLES", "posts:blog_posts, users:accounts"),
        ])
        .create();
    let config = app.config().section::<BouncerConfig>().clone();

    assert!(!config.cache);
    assert_eq!(config.tables().abilities, "acl_abilities");
    assert_eq!(config.tables().roles, "acl_groups");
    assert_eq!(
        config.entity_table_pairs(),
        [
            ("posts".to_owned(), "blog_posts".to_owned()),
            ("users".to_owned(), "accounts".to_owned())
        ]
    );
}

async fn the_migration_follows_the_table_prefix() {
    let app = migrated(configure().with_env("BOUNCER_TABLE_PREFIX", "acl_").create()).await;

    assert_eq!(tables().permissions, "acl_permissions");
    app.assert_database_count("acl_abilities", 0).await;
    app.assert_database_count("acl_roles", 0).await;
}
