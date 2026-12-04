//! The Laravel Rust integration: config, provider, migration, database store, cache, command and middleware.
#![cfg(feature = "laravel")]

use laravel::config::database::ConnectionConfig;
use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel_bouncer::{AbilityAttributes, Bouncer, BouncerConfig, BouncerServiceProvider, Entity, OwnerRule, Scope};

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

async fn app() -> Application {
    migrated(configure().create()).await
}

fn user(id: i64) -> Entity {
    Entity::new("users", id)
}

fn posts() -> Entity {
    Entity::class("posts")
}

fn post(id: i64) -> Entity {
    Entity::new("posts", id)
}

#[laravel::test]
async fn the_config_section_has_defaults() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(BouncerServiceProvider);
        })
        .create();
    let config = app.config().section::<BouncerConfig>().clone();

    assert!(config.cache);
    assert!(config.auto_refresh);
    assert!(!config.run_before_policies);
    assert_eq!(config.tables().abilities, "abilities");
    assert_eq!(config.tables().assigned_roles, "assigned_roles");
}

#[laravel::test]
async fn the_migration_creates_the_four_tables() {
    let app = app().await;

    for table in ["abilities", "roles", "assigned_roles", "permissions"] {
        app.assert_database_count(table, 0).await;
    }
}

#[laravel::test]
async fn abilities_roles_and_forbids_work_against_the_database() {
    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let (alice, bob) = (user(1), user(2));

        assert!(bouncer.cannot(&alice, "edit-site", ()).await?);
        bouncer.allow(&alice).to("edit-site").await?;
        assert!(bouncer.can(&alice, "edit-site", ()).await?);
        assert!(bouncer.cannot(&bob, "edit-site", ()).await?);

        bouncer.allow("editor").to_on(["edit", "delete"], posts()).await?;
        bouncer.assign("editor").to(&bob).await?;
        assert!(bouncer.can(&bob, "edit", post(3)).await?);
        assert!(bouncer.is(&bob).a("editor").await?);
        assert!(bouncer.is(&bob).all(["editor"]).await?);

        bouncer.forbid(&bob).to_on("delete", posts()).await?;
        assert!(bouncer.can(&bob, "edit", post(3)).await?);
        assert!(bouncer.cannot(&bob, "delete", post(3)).await?);
        bouncer.unforbid(&bob).to_on("delete", posts()).await?;
        assert!(bouncer.can(&bob, "delete", post(3)).await?);

        bouncer.retract("editor").from(&bob).await?;
        assert!(bouncer.cannot(&bob, "edit", post(3)).await?);
        assert!(bouncer.is(&bob).not_a("editor").await?);

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();

    app.assert_database_count("permissions", 3).await;
}

#[laravel::test]
async fn model_abilities_everything_and_everyone_work_against_the_database() {
    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let alice = user(1);

        bouncer.allow(&alice).to_on("view", post(5)).await?;
        assert!(bouncer.can(&alice, "view", post(5)).await?);
        assert!(bouncer.cannot(&alice, "view", post(6)).await?);
        assert!(bouncer.cannot(&alice, "view", posts()).await?);

        bouncer.allow(&alice).to_manage(Entity::class("comments")).await?;
        assert!(bouncer.can(&alice, "anything", Entity::new("comments", 9)).await?);

        bouncer.allow_everyone().to("see-landing").await?;
        assert!(bouncer.can(&user(77), "see-landing", ()).await?);

        bouncer.allow(&alice).everything().await?;
        assert!(bouncer.can(&alice, "whatever", Entity::any()).await?);
        assert!(bouncer.can(&alice, "whatever", ()).await?);

        bouncer.disallow_everyone().to("see-landing").await?;
        assert!(bouncer.cannot(&user(77), "see-landing", ()).await?);

        let titles: Vec<Option<String>> = bouncer
            .abilities()
            .await?
            .into_iter()
            .map(|ability| ability.title)
            .collect();
        assert!(titles.contains(&Some("View posts #5".to_owned())));
        assert!(titles.contains(&Some("All abilities".to_owned())));

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn ownership_works_against_the_database() {
    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let alice = user(1);

        bouncer.owned_via("articles", OwnerRule::Attribute("author_id".into()));
        bouncer.allow(&alice).to_own(posts()).to("edit").await?;
        bouncer
            .allow(&alice)
            .to_own(Entity::class("articles"))
            .to("edit")
            .await?;

        assert!(bouncer.can(&alice, "edit", post(1).with("user_id", 1)).await?);
        assert!(!bouncer.can(&alice, "edit", post(2).with("user_id", 2)).await?);
        assert!(
            bouncer
                .can(&alice, "edit", Entity::new("articles", 1).with("author_id", 1))
                .await?
        );
        assert!(
            !bouncer
                .can(&alice, "edit", Entity::new("articles", 1).with("user_id", 1))
                .await?
        );

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn scopes_isolate_tenants_in_the_database() {
    let app = app().await;

    app.scope(async || {
        let root = laravel::resolve::<Bouncer>().await?;
        let one = root.scoped_to(1);
        let two = root.scoped_to(2);
        let alice = user(1);

        one.assign("admin").to(&alice).await?;
        one.allow("admin").to("manage").await?;

        assert!(one.can(&alice, "manage", ()).await?);
        assert!(two.cannot(&alice, "manage", ()).await?);
        assert!(root.cannot(&alice, "manage", ()).await?);

        // The same role name can exist once per tenant.
        two.assign("admin").to(&alice).await?;
        assert_eq!(root.roles().await?.len(), 0);
        assert_eq!(one.roles().await?.len(), 1);
        assert_eq!(two.roles().await?.len(), 1);

        let shared = root.with_scope(Scope::none().only_relations(true));
        let shared_one = shared.with_scope(Scope::none().only_relations(true).to(1));
        shared_one.assign("staff").to(&alice).await?;
        assert!(shared_one.is(&alice).a("staff").await?);
        assert!(
            shared
                .with_scope(Scope::none().only_relations(true).to(2))
                .is(&alice)
                .not_a("staff")
                .await?
        );

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn sync_where_is_and_the_authority_handle_work_against_the_database() {
    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let alice = user(1);

        bouncer.assign(["a", "b"]).to(&alice).await?;
        bouncer.assign("a").to(&user(2)).await?;
        bouncer.sync(&alice).roles(["b", "a"]).await?;
        bouncer.sync(&alice).roles(["b"]).await?;

        assert_eq!(bouncer.roles_of(&alice).await?, ["b"]);
        assert_eq!(bouncer.where_is("users", "a").await?, [2]);
        assert_eq!(bouncer.where_is("users", ["a", "b"]).await?, [1, 2]);
        assert_eq!(bouncer.where_is_all("users", ["a", "b"]).await?, Vec::<i64>::new());

        bouncer.sync(&alice).abilities(["one", "two"]).await?;
        bouncer.sync(&alice).abilities(["two", "three"]).await?;
        let mut names: Vec<String> = bouncer
            .abilities_of(&alice)
            .await?
            .into_iter()
            .map(|ability| ability.name)
            .collect();
        names.sort();
        assert_eq!(names, ["three", "two"]);

        let handle = bouncer.authority(&alice);
        handle.forbid().to("two").await?;
        assert!(handle.cannot("two", None).await?);
        assert_eq!(handle.forbidden_abilities().await?.len(), 1);

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn constraints_are_stored_in_the_options_column() {
    use laravel_bouncer::constraints::{Builder, Operator};

    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let constraint = Builder::new().where_value("active", Operator::Eq, true).build();
        let attributes = AbilityAttributes::new()
            .constraints(&constraint)
            .title("Edit active posts");

        bouncer.allow(user(1)).to_on_with("edit", posts(), attributes).await?;

        let ability = bouncer.abilities().await?.remove(0);
        assert_eq!(ability.title.as_deref(), Some("Edit active posts"));
        assert!(ability.has_constraints());
        assert!(ability.constraints()?.check(&post(1).with("active", true), None));

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn the_cache_follows_changes_and_can_be_turned_off() {
    let app = app().await;

    app.scope(async || {
        let bouncer = laravel::resolve::<Bouncer>().await?;
        let alice = user(1);

        assert!(bouncer.uses_cached_clipboard());
        assert!(bouncer.cannot(&alice, "x", ()).await?);
        bouncer.allow(&alice).to("x").await?;
        assert!(bouncer.can(&alice, "x", ()).await?);
        bouncer.disallow(&alice).to("x").await?;
        assert!(bouncer.cannot(&alice, "x", ()).await?);

        bouncer.dont_cache();
        bouncer.allow(&alice).to("y").await?;
        assert!(bouncer.can(&alice, "y", ()).await?);

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn the_clean_command_deletes_unassigned_and_orphaned_abilities() {
    let app = migrated(
        configure()
            .with_env("BOUNCER_ENTITY_TABLES", "posts:blog_posts")
            .create(),
    )
    .await;

    app.scope(async || {
        laravel::db::query!("CREATE TABLE blog_posts (id INTEGER PRIMARY KEY)")
            .statement()
            .await?;
        laravel::db::query!("INSERT INTO blog_posts (id) VALUES (1)")
            .insert()
            .await?;

        let bouncer = laravel::resolve::<Bouncer>().await?;
        let alice = user(1);

        bouncer.allow(&alice).to_on("edit", post(1)).await?;
        bouncer.allow(&alice).to_on("edit", post(2)).await?;
        bouncer.allow(&alice).to("kept").await?;
        bouncer
            .create_ability("unused", None, &AbilityAttributes::new())
            .await?;

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();

    app.command("bouncer:clean")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 1 unassigned abilities.")
        .assert_error_output_contains("Deleted 1 orphaned abilities.");

    app.assert_database_count("abilities", 2).await;

    app.command("bouncer:clean --unassigned")
        .await
        .assert_successful()
        .assert_error_output_contains("No unassigned abilities.")
        .assert_error_output_missing("orphaned");
}
