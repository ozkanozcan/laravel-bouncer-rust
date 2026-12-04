//! Bouncer without the framework: an in-memory store.

use std::sync::Arc;

use laravel_bouncer::{Bouncer, Entity, MemoryCache, MemoryStore};

#[tokio::main]
async fn main() -> laravel_bouncer::Result<()> {
    let bouncer = Bouncer::new(Arc::new(MemoryStore::new())).with_cache(Arc::new(MemoryCache::new()));
    let alice = Entity::new("users", 1);
    let posts = Entity::class("posts");

    bouncer.allow("editor").to_on(["edit", "delete"], posts.clone()).await?;
    bouncer.assign("editor").to(&alice).await?;
    bouncer.forbid(&alice).to_on("delete", &posts).await?;

    println!("edit: {}", bouncer.can(&alice, "edit", Entity::new("posts", 3)).await?);
    println!(
        "delete: {}",
        bouncer.can(&alice, "delete", Entity::new("posts", 3)).await?
    );
    println!("editor: {}", bouncer.is(&alice).a("editor").await?);

    Ok(())
}
