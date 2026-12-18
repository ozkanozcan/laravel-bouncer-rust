# laravel-bouncer

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

Roles and abilities for [Laravel Rust](https://laravel.com/rust). **Laravel Rust counterpart of
[`silber/bouncer`](https://github.com/JosephSilber/bouncer)**, by Joseph Silber and contributors. A community package, not an official Laravel package.

> **Beta notice.** Laravel Rust (`laravel-rust` 0.3.x to 0.4.x) is pre-1.0 and its API may change. All framework code lives in the
> `integration` module behind the `laravel` feature. The core (fluent API, clipboard, gate, scopes, constraints) does not
> depend on the framework.

## Installation

```shell
cargo add laravel-bouncer
cargo add laravel-bouncer --no-default-features   # core only, with the in-memory store
```

## Register the provider

```rust
use laravel::Application;
use laravel_bouncer::BouncerServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(BouncerServiceProvider);
})
```

Then run `laravel migrate`. The migration creates the PHP package's four tables: `abilities`, `roles`, `assigned_roles`,
`permissions`.

## Usage

Tell Bouncer what your models are by implementing `AsEntity` (a `kind` string such as `"users"` plus the key):

```rust
impl AsEntity for User {
    fn to_entity(&self) -> Entity { Entity::new("users", self.id) }
}
```

```rust
let bouncer = laravel::resolve::<Bouncer>().await?;

bouncer.allow(&user).to("ban-users").await?;                                  // simple ability
bouncer.allow("editor").to_on(["edit", "delete"], Entity::class("posts")).await?; // all posts
bouncer.allow(&user).to_on("view", Entity::new("posts", 7)).await?;           // one post
bouncer.allow(&user).everything().await?;                                     // super admin
bouncer.allow(&user).to_own(Entity::class("posts")).to("edit").await?;        // own posts only
bouncer.forbid(&user).to("delete-account").await?;                            // wins over everything
bouncer.allow_everyone().to("see-landing").await?;

bouncer.assign("admin").to(&user).await?;
bouncer.retract("admin").from(&user).await?;
bouncer.sync(&user).roles(["admin", "editor"]).await?;

bouncer.is(&user).a("admin").await?;           // an / not_a / not_an / all
bouncer.can(&user, "edit", &post_entity).await?; // gate: defined abilities, callbacks, then the clipboard
bouncer.authorize(&user, "edit", &post_entity).await?;
```

Ownership compares the model's attribute (default `<authority>_id`, for kind `users` that is `user_id`) with the
authority's id. Put the attributes on the entity (`Entity::new("posts", 7).with("user_id", 1)`) and change the rule with
`owned_via("posts", OwnerRule::Attribute("author_id".into()))` or `OwnerRule::callback(..)`.

### Multi-tenancy

```rust
let tenant = bouncer.scoped_to(42);              // a copy of the bouncer for tenant 42
let shared = bouncer.with_scope(Scope::none().only_relations(true).to(42));
```

`ScopeBouncer::new(|request| tenant_id(request))` middleware stores the scope on the request; `bouncer_for(&request)` reads it.

### Middleware and queries

```rust
route.get("/admin", admin).middleware(CanAbility::<User>::new("view-admin"));
route.get("/staff", staff).middleware(RequiresRole::<User>::any(["admin", "editor"]));
User::query().filter(where_is(&laravel_bouncer::tables(), bouncer.scope(), "id", "users", &["admin"]));
```

`User` must implement `Authenticatable` and `AsEntity`. Use `into_laravel_error` to turn a Bouncer error into the right HTTP status.

### Plain Rust

```rust
let bouncer = Bouncer::new(Arc::new(MemoryStore::new())).with_cache(Arc::new(MemoryCache::new()));
```

See `examples/plain.rs` and `examples/app.rs`.

## Configuration (env)

| Variable | Default | Meaning |
| --- | --- | --- |
| `BOUNCER_CACHE` | `true` | Cache abilities and roles in the framework cache |
| `BOUNCER_CACHE_STORE` | default store | Which cache store |
| `BOUNCER_AUTO_REFRESH` | `true` | Refresh the cache after every change made through the API |
| `BOUNCER_RUN_BEFORE_POLICIES` | `false` | Run the clipboard before defined abilities |
| `BOUNCER_TABLE_PREFIX` | empty | Prefix of the four tables |
| `BOUNCER_TABLE_ABILITIES`, `_ROLES`, `_ASSIGNED_ROLES`, `_PERMISSIONS` | | Rename one table |
| `BOUNCER_CONNECTION` | default | Database connection |
| `BOUNCER_ENTITY_TABLES` | | `kind:table` pairs for `bouncer:clean --orphaned` |

`laravel bouncer:clean [--unassigned] [--orphaned]` deletes unused abilities.

## Differences from the PHP package

- No Eloquent: authorities and targets are `Entity` values (kind, id, attributes), not model classes.
- Laravel Rust has compile-time policies and no runtime gate to hook, so Bouncer ships its own small gate.
- Chains end in `.await` instead of a destructor (`toOwn(..)` finishes with `.to(..)`).
- The scope is a value on a bouncer copy, not a static. The cache is invalidated with a generation counter (any cache
  store works, no tags) and refreshes automatically after changes.
- Removing an ability does not create it first. Constraints are stored and evaluated with `Constraint::check`, like the original (the clipboard does not evaluate them).

## Coverage of silber/bouncer (about 85%)

| Feature | Status |
| --- | --- |
| allow / disallow / forbid / unforbid, everyone variants | done |
| to, to-on models, everything, toManage, toOwn, toOwnEverything | done |
| assign / retract / sync roles and abilities, is / isNot / isAll | done |
| Model-scoped, wildcard, owned-only abilities; forbids win | done |
| Multi-tenancy scope (to, onlyRelations, dontScopeRoleAbilities, per-copy) | done (`onceTo` is `with_scope`) |
| Cached clipboard, refresh, refreshFor, dontCache | done |
| Gate: define, before / after callbacks, runBeforePolicies, authorize, can, canAny | done (own gate) |
| Constraints (builder, groups, storage format) | done |
| Auto titles | done |
| Migrations, table names / prefix | done |
| `bouncer:clean` | done |
| Middleware stub, config, provider | done (`ScopeBouncer`, `CanAbility`, `RequiresRole`) |
| `whereIs`, `whereIsAll`, `whereIsNot` | done (ids and `where_is` condition; `where_is_all` as ids) |
| Custom ability / role / user models (`useAbilityModel`...) | not applicable (no Eloquent; use table names) |
| HasRolesAndAbilities trait, deletion hooks | partly (`bouncer.authority(&user)`, `forget_authority`) |
| `restricted_to` columns | columns created, unused (also unused in the PHP package) |

## Features

`laravel` (default) adds the integration; pick a database backend with `sqlite` (default), `postgres` or `mysql`.

## Testing

`cargo test`. The core is tested against `MemoryStore`, the integration against the framework's in-memory SQLite.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-bouncer-rust): I reply within one working day.

## License

MIT. See [LICENSE](LICENSE). The design follows `silber/bouncer` (MIT, Copyright (c) Joseph Silber); its notice is in [NOTICE](NOTICE).
