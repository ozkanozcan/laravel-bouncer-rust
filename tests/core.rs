//! The core against the in-memory store: the behavior of the PHP package's test suite.

use std::sync::Arc;

use laravel_bouncer::constraints::{Builder, Constraint, Operator};
use laravel_bouncer::title::{humanize, pluralize};
use laravel_bouncer::{
    AbilityAttributes, AsEntity, Bouncer, CleanOptions, Entity, MemoryCache, MemoryStore, OwnerRule, Scope,
    StaticLookup,
};

fn bouncer() -> Bouncer {
    Bouncer::new(Arc::new(MemoryStore::new()))
}

fn cached() -> Bouncer {
    bouncer().with_cache(Arc::new(MemoryCache::new()))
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

#[tokio::test]
async fn a_simple_ability_can_be_allowed_and_removed() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    assert!(bouncer.cannot(&alice, "edit-site", ()).await?);

    bouncer.allow(&alice).to("edit-site").await?;
    assert!(bouncer.can(&alice, "edit-site", ()).await?);
    assert!(bouncer.can(&alice, "edit-site", ()).await?);
    assert!(bouncer.cannot(&user(2), "edit-site", ()).await?);

    bouncer.disallow(&alice).to("edit-site").await?;
    assert!(bouncer.cannot(&alice, "edit-site", ()).await?);

    Ok(())
}

#[tokio::test]
async fn allowing_twice_creates_one_permission() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to("a").await?;
    bouncer.allow(&alice).to(["a", "b"]).await?;

    assert_eq!(bouncer.abilities_of(&alice).await?.len(), 2);
    assert_eq!(bouncer.abilities().await?.len(), 2);

    Ok(())
}

#[tokio::test]
async fn abilities_on_a_class_cover_every_record_of_it() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_on("edit", posts()).await?;

    assert!(bouncer.can(&alice, "edit", posts()).await?);
    assert!(bouncer.can(&alice, "edit", post(5)).await?);
    assert!(!bouncer.can(&alice, "delete", post(5)).await?);
    assert!(!bouncer.can(&alice, "edit", Entity::new("comments", 5)).await?);
    assert!(!bouncer.can(&alice, "edit", ()).await?);

    Ok(())
}

#[tokio::test]
async fn abilities_on_one_record_cover_only_that_record() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_on("edit", post(5)).await?;

    assert!(bouncer.can(&alice, "edit", post(5)).await?);
    assert!(!bouncer.can(&alice, "edit", post(6)).await?);
    assert!(!bouncer.can(&alice, "edit", posts()).await?);

    Ok(())
}

#[tokio::test]
async fn managing_a_class_allows_every_action_on_it() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_manage(posts()).await?;

    assert!(bouncer.can(&alice, "anything", post(1)).await?);
    assert!(!bouncer.can(&alice, "anything", Entity::new("comments", 1)).await?);
    assert!(!bouncer.can(&alice, "anything", ()).await?);

    Ok(())
}

#[tokio::test]
async fn everything_allows_everything() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).everything().await?;

    assert!(bouncer.can(&alice, "anything", ()).await?);
    assert!(bouncer.can(&alice, "anything", post(1)).await?);
    assert!(bouncer.can(&alice, "anything", Entity::class("comments")).await?);
    assert!(bouncer.can(&alice, "anything", Entity::any()).await?);

    Ok(())
}

#[tokio::test]
async fn forbidding_wins_over_everything_else() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).everything().await?;
    bouncer.forbid(&alice).to_on("delete", posts()).await?;

    assert!(bouncer.can(&alice, "edit", post(1)).await?);
    assert!(!bouncer.can(&alice, "delete", post(1)).await?);

    bouncer.unforbid(&alice).to_on("delete", posts()).await?;
    assert!(bouncer.can(&alice, "delete", post(1)).await?);

    Ok(())
}

#[tokio::test]
async fn a_forbidden_role_ability_beats_a_direct_allow() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.assign("banned").to(&alice).await?;
    bouncer.forbid("banned").to("comment").await?;
    bouncer.allow(&alice).to("comment").await?;

    assert!(bouncer.cannot(&alice, "comment", ()).await?);

    Ok(())
}

#[tokio::test]
async fn roles_carry_abilities_to_their_members() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let (alice, bob) = (user(1), user(2));

    bouncer.allow("admin").to("ban-users").await?;
    bouncer.assign("admin").to(&alice).await?;

    assert!(bouncer.can(&alice, "ban-users", ()).await?);
    assert!(bouncer.cannot(&bob, "ban-users", ()).await?);

    bouncer.retract("admin").from(&alice).await?;
    assert!(bouncer.cannot(&alice, "ban-users", ()).await?);

    Ok(())
}

#[tokio::test]
async fn role_checks_support_any_all_and_none() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.assign(["admin", "editor"]).to(&alice).await?;

    assert!(bouncer.is(&alice).a("admin").await?);
    assert!(bouncer.is(&alice).an(["admin", "nobody"]).await?);
    assert!(bouncer.is(&alice).all(["admin", "editor"]).await?);
    assert!(!bouncer.is(&alice).all(["admin", "nobody"]).await?);
    assert!(bouncer.is(&alice).not_a("nobody").await?);
    assert!(!bouncer.is(&alice).not_a("admin").await?);

    let mut names = bouncer.roles_of(&alice).await?;
    names.sort();
    assert_eq!(names, ["admin", "editor"]);

    Ok(())
}

#[tokio::test]
async fn abilities_for_everyone_apply_to_every_authority() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();

    bouncer.allow_everyone().to("see-landing").await?;
    assert!(bouncer.can(&user(7), "see-landing", ()).await?);

    bouncer.forbid_everyone().to("see-landing").await?;
    assert!(bouncer.cannot(&user(7), "see-landing", ()).await?);

    bouncer.unforbid_everyone().to("see-landing").await?;
    bouncer.disallow_everyone().to("see-landing").await?;
    assert!(bouncer.cannot(&user(7), "see-landing", ()).await?);

    Ok(())
}

#[tokio::test]
async fn ownership_limits_an_ability_to_owned_records() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_own(posts()).to("edit").await?;

    assert!(bouncer.can(&alice, "edit", post(1).with("user_id", 1)).await?);
    assert!(!bouncer.can(&alice, "edit", post(2).with("user_id", 2)).await?);
    assert!(!bouncer.can(&alice, "edit", post(3)).await?);
    assert!(!bouncer.can(&alice, "delete", post(1).with("user_id", 1)).await?);

    Ok(())
}

#[tokio::test]
async fn ownership_can_be_customized_per_kind() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.owned_via("posts", OwnerRule::Attribute("author_id".into()));
    bouncer.owned_via(
        "comments",
        OwnerRule::callback(|model, authority| {
            model.attribute("by") == Some(&"alice".into()) && authority.id == Some(1)
        }),
    );
    bouncer.allow(&alice).to_own_everything().await?;

    assert!(bouncer.can(&alice, "edit", post(1).with("author_id", 1)).await?);
    assert!(!bouncer.can(&alice, "edit", post(1).with("user_id", 1)).await?);
    assert!(
        bouncer
            .can(&alice, "edit", Entity::new("comments", 3).with("by", "alice"))
            .await?
    );

    Ok(())
}

#[tokio::test]
async fn syncing_roles_and_abilities_replaces_the_set() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.assign(["a", "b"]).to(&alice).await?;
    bouncer.allow("c").to("x").await?;
    bouncer.sync(&alice).roles(["b", "c"]).await?;

    let mut names = bouncer.roles_of(&alice).await?;
    names.sort();
    assert_eq!(names, ["b", "c"]);

    bouncer.sync(&alice).abilities(["one", "two"]).await?;
    bouncer.sync(&alice).abilities(["two", "three"]).await?;

    let mut abilities: Vec<String> = bouncer
        .abilities_of(&alice)
        .await?
        .into_iter()
        .map(|ability| ability.name)
        .collect();
    abilities.sort();
    // "x" comes from the role "c".
    assert_eq!(abilities, ["three", "two", "x"]);

    bouncer.sync(&alice).forbidden_abilities(["three"]).await?;
    assert!(bouncer.cannot(&alice, "three", ()).await?);

    Ok(())
}

#[tokio::test]
async fn titles_are_generated() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();

    let simple = bouncer
        .create_ability("ban-users", None, &AbilityAttributes::new())
        .await?;
    let all = bouncer
        .create_ability("*", Some(&Entity::any()), &AbilityAttributes::new())
        .await?;
    let blanket = bouncer
        .create_ability("edit", Some(&Entity::class("Post")), &AbilityAttributes::new())
        .await?;
    let manage = bouncer
        .create_ability("*", Some(&Entity::class("Category")), &AbilityAttributes::new())
        .await?;
    let one = bouncer
        .create_ability("edit", Some(&Entity::new("Post", 4)), &AbilityAttributes::new())
        .await?;
    let owned = bouncer
        .create_ability("edit", Some(&Entity::any()), &AbilityAttributes::new().only_owned())
        .await?;
    let titled = bouncer
        .create_ability("x", None, &AbilityAttributes::new().title("Custom"))
        .await?;

    assert_eq!(simple.title.as_deref(), Some("Ban users"));
    assert_eq!(all.title.as_deref(), Some("All abilities"));
    assert_eq!(blanket.title.as_deref(), Some("Edit posts"));
    assert_eq!(manage.title.as_deref(), Some("Manage categories"));
    assert_eq!(one.title.as_deref(), Some("Edit post #4"));
    assert_eq!(owned.title.as_deref(), Some("Edit everything owned"));
    assert_eq!(titled.title.as_deref(), Some("Custom"));
    assert_eq!(
        bouncer.create_role("super-admin", None).await?.title.as_deref(),
        Some("Super admin")
    );

    assert_eq!(humanize("edit_posts"), "Edit posts");
    assert_eq!(pluralize("Person"), "People");
    assert_eq!(pluralize("Box"), "Boxes");

    Ok(())
}

#[tokio::test]
async fn scopes_isolate_tenants() -> laravel_bouncer::Result<()> {
    let root = bouncer();
    let tenant_one = root.scoped_to(1);
    let tenant_two = root.scoped_to(2);
    let alice = user(1);

    tenant_one.assign("admin").to(&alice).await?;
    tenant_one.allow("admin").to("manage").await?;

    assert!(tenant_one.can(&alice, "manage", ()).await?);
    assert!(tenant_two.cannot(&alice, "manage", ()).await?);
    assert!(root.cannot(&alice, "manage", ()).await?);
    assert!(tenant_two.is(&alice).not_a("admin").await?);

    // An unscoped (global) ability is visible in every tenant.
    root.allow(&alice).to("global").await?;
    assert!(tenant_one.can(&alice, "global", ()).await?);
    assert!(tenant_two.can(&alice, "global", ()).await?);

    Ok(())
}

#[tokio::test]
async fn only_relations_shares_roles_and_abilities_between_tenants() -> laravel_bouncer::Result<()> {
    let root = bouncer().with_scope(Scope::none().only_relations(true));
    let one = root.with_scope(Scope::none().only_relations(true).to(1));
    let two = root.with_scope(Scope::none().only_relations(true).to(2));
    let alice = user(1);

    one.assign("admin").to(&alice).await?;
    one.allow("admin").to("manage").await?;

    assert!(one.can(&alice, "manage", ()).await?);
    assert!(two.cannot(&alice, "manage", ()).await?);
    // Two tenants share the one `admin` role.
    assert_eq!(root.roles().await?.len(), 1);

    Ok(())
}

#[tokio::test]
async fn cached_checks_follow_changes_through_auto_refresh() -> laravel_bouncer::Result<()> {
    let bouncer = cached();
    let alice = user(1);

    assert!(bouncer.cannot(&alice, "x", ()).await?);
    bouncer.allow(&alice).to("x").await?;
    assert!(bouncer.can(&alice, "x", ()).await?);
    bouncer.assign("r").to(&alice).await?;
    assert!(bouncer.is(&alice).a("r").await?);
    bouncer.retract("r").from(&alice).await?;
    assert!(bouncer.is(&alice).not_a("r").await?);

    Ok(())
}

#[tokio::test]
async fn without_auto_refresh_the_cache_is_stale_until_refreshed() -> laravel_bouncer::Result<()> {
    let bouncer = cached();
    let alice = user(1);

    bouncer.auto_refresh(false);
    assert!(bouncer.cannot(&alice, "x", ()).await?);
    bouncer.allow(&alice).to("x").await?;
    assert!(bouncer.cannot(&alice, "x", ()).await?);

    bouncer.refresh_for(&alice).await?;
    assert!(bouncer.can(&alice, "x", ()).await?);

    bouncer.disallow(&alice).to("x").await?;
    assert!(bouncer.can(&alice, "x", ()).await?);
    bouncer.refresh().await?;
    assert!(bouncer.cannot(&alice, "x", ()).await?);

    Ok(())
}

#[tokio::test]
async fn the_gate_runs_defined_abilities_and_callbacks() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.define("only-one", |authority, _| authority.id == Some(1));
    assert!(bouncer.can(&alice, "only-one", ()).await?);
    assert!(bouncer.cannot(&user(2), "only-one", ()).await?);

    // A defined ability decides before the clipboard in the default slot.
    bouncer.allow(user(2)).to("only-one").await?;
    assert!(bouncer.cannot(&user(2), "only-one", ()).await?);

    // In the "before" slot the clipboard decides first.
    bouncer.run_before_policies(true);
    assert!(bouncer.can(&user(2), "only-one", ()).await?);
    bouncer.run_before_policies(false);

    bouncer.before(|authority, _, _| (authority.id == Some(99)).then_some(true));
    assert!(bouncer.can(&user(99), "whatever", ()).await?);

    assert!(bouncer.authorize(&user(5), "whatever", ()).await.is_err());

    Ok(())
}

#[tokio::test]
async fn the_clipboard_ignores_calls_with_more_than_two_arguments() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_on("edit", posts()).await?;

    assert!(bouncer.can(&alice, "edit", vec![post(1), post(2)]).await?);
    assert!(!bouncer.can(&alice, "edit", vec![post(1), post(2), post(3)]).await?);

    Ok(())
}

#[tokio::test]
async fn where_is_lists_authorities_by_role() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();

    bouncer.assign("admin").to(&user(1)).await?;
    bouncer.assign(["admin", "editor"]).to(&user(2)).await?;
    bouncer.assign("editor").to(&user(3)).await?;

    assert_eq!(bouncer.where_is("users", "admin").await?, [1, 2]);
    assert_eq!(bouncer.where_is_all("users", ["admin", "editor"]).await?, [2]);

    Ok(())
}

#[tokio::test]
async fn the_authority_handle_wraps_the_calls() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);
    let handle = bouncer.authority(&alice);

    handle.assign("editor").await?;
    handle.allow().to("x").await?;

    assert!(handle.is_a("editor").await?);
    assert!(handle.can("x", None).await?);
    assert_eq!(handle.roles().await?, ["editor"]);
    assert_eq!(handle.abilities().await?.len(), 1);

    Ok(())
}

#[tokio::test]
async fn clean_removes_unassigned_and_orphaned_abilities() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.allow(&alice).to_on("edit", post(1)).await?;
    bouncer.allow(&alice).to_on("edit", post(2)).await?;
    bouncer.allow(&alice).to("kept").await?;
    bouncer
        .create_ability("unused", None, &AbilityAttributes::new())
        .await?;

    let lookup = StaticLookup::new([("posts".to_owned(), 1)]);
    let report = bouncer.clean(CleanOptions::default(), &lookup).await?;

    assert_eq!((report.unassigned, report.orphaned), (1, 1));
    let mut names: Vec<String> = bouncer
        .abilities()
        .await?
        .into_iter()
        .map(|ability| ability.name)
        .collect();
    names.sort();
    assert_eq!(names, ["edit", "kept"]);
    assert!(bouncer.can(&alice, "edit", post(1)).await?);
    assert!(!bouncer.can(&alice, "edit", post(2)).await?);

    Ok(())
}

#[tokio::test]
async fn deleting_a_role_or_an_authority_cleans_up() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let alice = user(1);

    bouncer.assign("admin").to(&alice).await?;
    bouncer.allow("admin").to("x").await?;
    bouncer.allow(&alice).to("y").await?;

    let role = bouncer.find_role("admin").await?.expect("role");
    bouncer.delete_role(&role).await?;
    assert!(bouncer.cannot(&alice, "x", ()).await?);
    assert!(bouncer.can(&alice, "y", ()).await?);

    bouncer.forget_authority(&alice).await?;
    assert!(bouncer.cannot(&alice, "y", ()).await?);

    Ok(())
}

#[tokio::test]
async fn removing_from_a_missing_role_is_an_error() {
    let bouncer = bouncer();

    assert!(bouncer.disallow("ghost").to("x").await.is_ok());
    let created = bouncer.allow(user(1)).to("x").await;
    assert!(created.is_ok());
    assert!(matches!(
        bouncer.disallow("ghost").to("x").await,
        Err(laravel_bouncer::Error::RoleNotFound(name)) if name == "ghost"
    ));
}

#[test]
fn constraints_round_trip_and_evaluate() {
    let constraint = Builder::new()
        .where_value("active", Operator::Eq, true)
        .where_value("votes", Operator::Ge, 10)
        .or_where_column("owner_id", Operator::Eq, "id")
        .build();
    let data = constraint.data();
    let read = Constraint::from_data(&data).expect("read back");

    assert_eq!(read, constraint);

    let entity = Entity::new("posts", 1).with("active", true).with("votes", 12);
    let authority = Entity::new("users", 5).with("id", 5);

    assert!(constraint.check(&entity, Some(&authority)));
    assert!(!constraint.check(&entity.clone().with("votes", 3), Some(&authority)));
    assert!(constraint.check(&entity.clone().with("votes", 3).with("owner_id", 5), Some(&authority)));
    assert!(Operator::parse("~").is_err());
}

#[tokio::test]
async fn ability_constraints_are_stored_in_the_options() -> laravel_bouncer::Result<()> {
    let bouncer = bouncer();
    let constraint = Builder::new().where_value("active", Operator::Eq, true).build();
    let mut ability = bouncer
        .create_ability("edit", Some(&posts()), &AbilityAttributes::new())
        .await?;

    assert!(!ability.has_constraints());
    ability.set_constraints(&constraint);
    bouncer.save_ability(&ability).await?;

    let stored = bouncer.abilities().await?.remove(0);
    assert!(stored.has_constraints());
    assert!(
        stored
            .constraints()?
            .check(&Entity::new("posts", 1).with("active", true), None)
    );

    Ok(())
}

#[test]
fn entities_convert_from_models() {
    struct User(i64);

    impl AsEntity for User {
        fn to_entity(&self) -> Entity {
            Entity::new("users", self.0)
        }
    }

    assert_eq!(User(4).to_entity(), user(4));
}
