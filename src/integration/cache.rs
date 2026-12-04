use ::laravel::cache;
use ::laravel::prelude::*;
use async_trait::async_trait;

use crate::cache::CacheStore;
use crate::error::{Error, Result};

/// A [`CacheStore`] over the framework cache (`laravel::cache`), so cached abilities are shared by every process that
/// uses the same store (database, Redis) and survive restarts.
///
/// Values are written with a 30 day lifetime, which Bouncer's generation counter makes harmless: a refresh changes
/// the keys instead of deleting them.
#[derive(Debug, Clone, Default)]
pub struct LaravelCache {
    store: Option<String>,
}

impl LaravelCache {
    /// The default cache store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A named cache store (`cache::store(name)`).
    #[must_use]
    pub fn on_store(store: impl Into<String>) -> Self {
        Self {
            store: Some(store.into()),
        }
    }
}

#[async_trait]
impl CacheStore for LaravelCache {
    async fn get(&self, key: &str) -> Result<Option<String>> {
        match &self.store {
            Some(name) => cache::store(name)
                .map_err(Error::store)?
                .get::<String>(key)
                .await
                .map_err(Error::store),
            None => cache::get::<String>(key).await.map_err(Error::store),
        }
    }

    async fn put(&self, key: &str, value: &str) -> Result<()> {
        match &self.store {
            Some(name) => cache::store(name)
                .map_err(Error::store)?
                .put(key, value, 30.days())
                .await
                .map_err(Error::store),
            None => cache::put(key, value, 30.days()).await.map_err(Error::store),
        }
    }

    async fn forget(&self, key: &str) -> Result<()> {
        match &self.store {
            Some(name) => cache::store(name)
                .map_err(Error::store)?
                .forget(key)
                .await
                .map(|_| ())
                .map_err(Error::store),
            None => cache::forget(key).await.map(|_| ()).map_err(Error::store),
        }
    }
}
