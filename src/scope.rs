//! Multi-tenancy scopes.

/// Which tenant Bouncer's rows belong to.
///
/// With a scope set, new abilities, roles, assignments and permissions are stamped with it, and queries see rows of that
/// scope plus rows with no scope. `Scope` is a plain value held by the [`Bouncer`](crate::Bouncer): change it with the
/// builder methods and [`Bouncer::with_scope`](crate::Bouncer::with_scope), which returns a copy of the Bouncer with
/// another scope, so one request's tenant never leaks into another's (the PHP package keeps it in a static).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    scope: Option<i64>,
    only_relations: bool,
    scope_role_abilities: bool,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            scope: None,
            only_relations: false,
            scope_role_abilities: true,
        }
    }
}

impl Scope {
    /// No scope.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Scope to a tenant id.
    #[must_use]
    pub fn to(mut self, id: i64) -> Self {
        self.scope = Some(id);
        self
    }

    /// Remove the scope.
    #[must_use]
    pub fn remove(mut self) -> Self {
        self.scope = None;
        self
    }

    /// Scope only the relationships (assignments and permissions), so roles and abilities are shared by all tenants.
    #[must_use]
    pub fn only_relations(mut self, only: bool) -> Self {
        self.only_relations = only;
        self
    }

    /// Do not stamp the abilities given to roles with the scope.
    #[must_use]
    pub fn dont_scope_role_abilities(mut self) -> Self {
        self.scope_role_abilities = false;
        self
    }

    /// The current scope id.
    #[must_use]
    pub fn get(&self) -> Option<i64> {
        self.scope
    }

    /// Whether only relationships are scoped.
    #[must_use]
    pub fn is_only_relations(&self) -> bool {
        self.only_relations
    }

    /// The cache key with the scope appended.
    #[must_use]
    pub fn append_to_cache_key(&self, key: &str) -> String {
        match self.scope {
            Some(scope) => format!("{key}-{scope}"),
            None => key.to_owned(),
        }
    }

    /// The scope to stamp on a new row of a model table (abilities, roles): none when only relationships are scoped.
    #[must_use]
    pub fn model_scope(&self) -> Option<i64> {
        if self.only_relations { None } else { self.scope }
    }

    /// The scope to stamp on a new relationship row (assignment, permission). `holder_is_role` is true when the holder
    /// is a role.
    #[must_use]
    pub fn attach_scope(&self, holder_is_role: bool) -> Option<i64> {
        if !self.scope_role_abilities && holder_is_role {
            return None;
        }

        self.scope
    }

    /// Whether a model row (ability, role) with this scope is visible.
    #[must_use]
    pub fn sees_model(&self, row_scope: Option<i64>) -> bool {
        self.only_relations || self.sees_relation(row_scope)
    }

    /// Whether a relationship row with this scope is visible.
    #[must_use]
    pub fn sees_relation(&self, row_scope: Option<i64>) -> bool {
        row_scope.is_none() || row_scope == self.scope
    }
}
