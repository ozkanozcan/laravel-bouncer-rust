//! Bouncer in a Laravel Rust application: register the provider, run `laravel migrate`, resolve the bouncer.
//!
//! ```shell
//! cargo run --example app
//! ```

use laravel::Application;
use laravel::container::Inject;
use laravel_bouncer::{Bouncer, BouncerServiceProvider, Entity};

/// `GET /can/{id}`: whether user `id` may edit posts.
async fn can_edit(bouncer: Inject<Bouncer>) -> laravel::Result<String> {
    let user = Entity::new("users", 1);
    let allowed = bouncer
        .can(&user, "edit", Entity::class("posts"))
        .await
        .map_err(laravel_bouncer::into_laravel_error)?;

    Ok(allowed.to_string())
}

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(BouncerServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/can-edit", can_edit);
            });
        })
        .create();

    let _ = app;

    Ok(())
}
