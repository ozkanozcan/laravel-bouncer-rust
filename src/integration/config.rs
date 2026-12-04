use ::laravel::config::Section;

use crate::store::Tables;

/// The `bouncer` configuration section, read from the environment.
///
/// Change single fields in `src/app.rs` with `config.section_mut::<BouncerConfig>().cache = false`.
#[derive(Debug, Clone, Section)]
pub struct BouncerConfig {
    /// Cache each authority's abilities and roles in the framework cache.
    #[env("BOUNCER_CACHE", default = true)]
    pub cache: bool,
    /// The framework cache store to use. The default store when unset.
    #[env("BOUNCER_CACHE_STORE")]
    pub cache_store: Option<String>,
    /// Refresh the cache whenever the fluent API changes something.
    #[env("BOUNCER_AUTO_REFRESH", default = true)]
    pub auto_refresh: bool,
    /// Run the clipboard check before defined abilities (the PHP package's `runBeforePolicies`).
    #[env("BOUNCER_RUN_BEFORE_POLICIES", default = false)]
    pub run_before_policies: bool,
    /// A prefix for the four table names, for example `acl_`.
    #[env("BOUNCER_TABLE_PREFIX", default = "")]
    pub table_prefix: String,
    /// The abilities table (after the prefix is applied when unset).
    #[env("BOUNCER_TABLE_ABILITIES")]
    pub abilities_table: Option<String>,
    /// The roles table.
    #[env("BOUNCER_TABLE_ROLES")]
    pub roles_table: Option<String>,
    /// The role assignments table.
    #[env("BOUNCER_TABLE_ASSIGNED_ROLES")]
    pub assigned_roles_table: Option<String>,
    /// The permissions table.
    #[env("BOUNCER_TABLE_PERMISSIONS")]
    pub permissions_table: Option<String>,
    /// The database connection. The default connection when unset.
    #[env("BOUNCER_CONNECTION")]
    pub connection: Option<String>,
    /// Which table holds the records of a model kind, as `kind:table` pairs, for `bouncer:clean --orphaned`. A kind
    /// without a pair is looked up in a table of the same name.
    #[env("BOUNCER_ENTITY_TABLES", separator = ",")]
    pub entity_tables: Vec<String>,
}

impl BouncerConfig {
    /// The table names.
    #[must_use]
    pub fn tables(&self) -> Tables {
        let base = Tables::prefixed(&self.table_prefix);
        let pick = |custom: &Option<String>, default: String| {
            custom.clone().filter(|name| !name.trim().is_empty()).unwrap_or(default)
        };

        Tables {
            abilities: pick(&self.abilities_table, base.abilities),
            roles: pick(&self.roles_table, base.roles),
            assigned_roles: pick(&self.assigned_roles_table, base.assigned_roles),
            permissions: pick(&self.permissions_table, base.permissions),
        }
    }

    /// The `kind:table` pairs as `(kind, table)`.
    #[must_use]
    pub fn entity_table_pairs(&self) -> Vec<(String, String)> {
        self.entity_tables
            .iter()
            .filter_map(|pair| {
                let (kind, table) = pair.split_once(':')?;

                Some((kind.trim().to_owned(), table.trim().to_owned()))
            })
            .filter(|(kind, table)| !kind.is_empty() && !table.is_empty())
            .collect()
    }
}
