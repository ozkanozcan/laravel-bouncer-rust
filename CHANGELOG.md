# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.3.2] - 2026-12-25

### Changed

- Accept Laravel Rust 0.5 as well as 0.3 to 0.4 (`laravel-rust = ">=0.3, <0.6"`). No code changes; the package builds
  and its tests pass on 0.5.

## [0.3.1] - 2026-12-18

### Changed

- The `laravel` feature now accepts Laravel Rust 0.4 as well as 0.3 (`laravel-rust = ">=0.3, <0.5"`). No code
  changes; the package builds and its tests pass on 0.4.

## [0.3.0] - 2026-12-09

### Changed

- Requires Laravel Rust 0.3 (`laravel-rust = "0.3"`), which replaced sqlx with its own database drivers. The
  integration uses the renamed `laravel::db` types (`Transaction`, `Connection`, `Row`). Applications on Laravel
  Rust 0.2 or older stay on the previous release of this package.

## [0.2.0] - 2026-12-05

### Changed

- **Breaking:** the `laravel` feature now requires Laravel Rust 0.2 (`laravel-rust = "0.2"`). Laravel Rust
  0.2 changed how embedded migrations are declared, so this release no longer builds against 0.1. Applications
  on Laravel Rust 0.1 stay on the previous release. The framework-independent core is unchanged.

## [0.1.0] - 2026-12-04

First release: roles and abilities for Laravel Rust, the counterpart of `silber/bouncer`.

### Added

- Fluent API: `allow`, `disallow`, `forbid`, `unforbid` (and `_everyone`), `to`, `to_on`, `everything`, `to_manage`,
  `to_own`, `assign`, `retract`, `sync`, `is`.
- Model-scoped abilities (a kind, one record, or everything), forbids, ownership rules, wildcard abilities.
- Multi-tenancy scopes, including relation-only scopes.
- Cached clipboard with generation based invalidation and automatic refresh; framework cache adapter.
- Gate: defined abilities, `before` and `after` callbacks, `run_before_policies` slot.
- Ability constraints with the PHP package's storage format.
- Automatic titles for abilities and roles.
- Laravel integration: config section, provider, migration (four tables, configurable names), database store,
  `bouncer:clean` command, `CanAbility`, `RequiresRole` and `ScopeBouncer` middleware, `where_is` query condition.
- In-memory store for tests and tools.
