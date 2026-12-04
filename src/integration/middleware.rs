use std::marker::PhantomData;

use ::laravel::auth::Authenticatable;
use ::laravel::db::{self, Condition, col};
use ::laravel::http::{Middleware, Next, Request, Response};

use crate::bouncer::Bouncer;
use crate::clipboard::RoleCheck;
use crate::entity::{AsEntity, Entity, IntoEntities};
use crate::integration::db::{model_visible, visible};
use crate::integration::into_laravel_error;
use crate::refs::RoleRef;
use crate::scope::Scope;
use crate::store::Tables;

/// The tenant a request belongs to, in the request extensions. [`ScopeBouncer`] sets it and [`bouncer_for`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TenantScope(pub Scope);

/// Middleware that decides the tenant of a request with a function of your choosing (the PHP package publishes a
/// `ScopeBouncer` middleware stub for the same job):
///
/// ```ignore
/// route.group(|route| { /* ... */ }).middleware(ScopeBouncer::new(|request| tenant_id_of(request)));
/// ```
///
/// Handlers then call [`bouncer_for`] to get a bouncer scoped to that tenant. Requests where the function returns
/// `None` stay unscoped.
pub struct ScopeBouncer<F> {
    resolve: F,
    only_relations: bool,
}

impl<F> ScopeBouncer<F>
where
    F: Fn(&Request) -> Option<i64> + Send + Sync + 'static,
{
    /// A middleware that scopes by the id `resolve` returns.
    pub fn new(resolve: F) -> Self {
        Self {
            resolve,
            only_relations: false,
        }
    }

    /// Scope only assignments and permissions, so roles and abilities are shared by all tenants.
    #[must_use]
    pub fn only_relations(mut self) -> Self {
        self.only_relations = true;
        self
    }
}

impl<F> Middleware for ScopeBouncer<F>
where
    F: Fn(&Request) -> Option<i64> + Send + Sync + 'static,
{
    async fn handle(&self, mut request: Request, next: Next) -> ::laravel::Result<Response> {
        let mut scope = Scope::none().only_relations(self.only_relations);

        if let Some(id) = (self.resolve)(&request) {
            scope = scope.to(id);
        }

        request.extensions_mut().insert(TenantScope(scope));

        Ok(next.run(request).await)
    }
}

/// The bouncer for a request: the singleton, with the scope [`ScopeBouncer`] set (if it ran).
///
/// # Errors
///
/// The bouncer could not be resolved (the provider is not registered).
pub async fn bouncer_for(request: &Request) -> ::laravel::Result<Bouncer> {
    let bouncer = ::laravel::resolve::<Bouncer>().await?;

    Ok(match request.extension::<TenantScope>() {
        Some(TenantScope(scope)) => bouncer.with_scope(scope.clone()),
        None => (*bouncer).clone(),
    })
}

/// Fail with `401` for a guest and `403` unless the signed-in user has the ability. `arguments` are the models the
/// ability is about, `()` for none.
///
/// # Errors
///
/// `401`, `403`, or a store failure.
pub async fn authorize_ability<U>(
    request: &Request,
    ability: &str,
    arguments: impl IntoEntities,
) -> ::laravel::Result<()>
where
    U: Authenticatable + AsEntity,
{
    let user: Option<U> = request.user().await?;
    let Some(user) = user else {
        return Err(::laravel::abort_with(401, "Unauthenticated."));
    };

    bouncer_for(request)
        .await?
        .authorize(&user, ability, arguments)
        .await
        .map_err(into_laravel_error)?;

    Ok(())
}

/// Route middleware: only users who have an ability get through.
///
/// ```ignore
/// route.get("/admin", admin).middleware(CanAbility::<User>::new("view-admin"));
/// ```
pub struct CanAbility<U> {
    ability: String,
    target: Option<Entity>,
    user: PhantomData<fn() -> U>,
}

impl<U> CanAbility<U> {
    /// Require `ability`.
    pub fn new(ability: impl Into<String>) -> Self {
        Self {
            ability: ability.into(),
            target: None,
            user: PhantomData,
        }
    }

    /// Require the ability on a model (usually a class: `Entity::class("posts")`).
    #[must_use]
    pub fn on(mut self, target: Entity) -> Self {
        self.target = Some(target);
        self
    }
}

impl<U> Middleware for CanAbility<U>
where
    U: Authenticatable + AsEntity,
{
    async fn handle(&self, request: Request, next: Next) -> ::laravel::Result<Response> {
        authorize_ability::<U>(
            &request,
            &self.ability,
            self.target.clone().into_iter().collect::<Vec<_>>(),
        )
        .await?;

        Ok(next.run(request).await)
    }
}

/// Route middleware: only users who have the role get through.
///
/// ```ignore
/// route.get("/admin", admin).middleware(RequiresRole::<User>::any(["admin", "editor"]));
/// ```
pub struct RequiresRole<U> {
    roles: Vec<RoleRef>,
    mode: RoleCheck,
    user: PhantomData<fn() -> U>,
}

impl<U> RequiresRole<U> {
    /// At least one of the roles.
    pub fn any(roles: impl crate::refs::IntoRoles) -> Self {
        Self::with_mode(roles, RoleCheck::Or)
    }

    /// All of the roles.
    pub fn all(roles: impl crate::refs::IntoRoles) -> Self {
        Self::with_mode(roles, RoleCheck::And)
    }

    /// None of the roles.
    pub fn none(roles: impl crate::refs::IntoRoles) -> Self {
        Self::with_mode(roles, RoleCheck::Not)
    }

    fn with_mode(roles: impl crate::refs::IntoRoles, mode: RoleCheck) -> Self {
        Self {
            roles: roles.into_roles(),
            mode,
            user: PhantomData,
        }
    }
}

impl<U> Middleware for RequiresRole<U>
where
    U: Authenticatable + AsEntity,
{
    async fn handle(&self, request: Request, next: Next) -> ::laravel::Result<Response> {
        let user: Option<U> = request.user().await?;
        let Some(user) = user else {
            return Err(::laravel::abort_with(401, "Unauthenticated."));
        };
        let bouncer = bouncer_for(&request).await?;
        let passes = bouncer
            .clipboard()
            .check_role(bouncer.scope(), &user.to_entity(), &self.roles, self.mode)
            .await
            .map_err(into_laravel_error)?;

        if !passes {
            return Err(::laravel::abort_with(403, "This action is unauthorized."));
        }

        Ok(next.run(request).await)
    }
}

/// A condition for a model query: "the record's `id_column` belongs to an authority of `kind` that has one of these
/// roles" (the PHP package's `whereIs` scope).
///
/// ```ignore
/// let admins = User::query().filter(where_is(&tables, bouncer.scope(), "id", "users", &["admin"])).get().await?;
/// // `!where_is(..)` is `whereIsNot`.
/// ```
#[must_use]
pub fn where_is(tables: &Tables, scope: &Scope, id_column: &str, kind: &str, roles: &[&str]) -> Condition {
    let names: Vec<String> = roles.iter().map(|name| (*name).to_owned()).collect();
    let mut role_ids = db::table(tables.roles.clone())
        .select(["id"])
        .filter(col("name").is_in(names));

    if let Some(condition) = model_visible(scope, "scope") {
        role_ids = role_ids.filter(condition);
    }

    let assigned = db::table(tables.assigned_roles.clone())
        .select(["entity_id"])
        .filter(col("entity_type").eq(kind.to_owned()))
        .filter(visible(scope, "scope"))
        .filter(col("role_id").is_in(role_ids));

    col(id_column).is_in(assigned)
}
