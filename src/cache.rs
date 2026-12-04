//! The cache behind the cached clipboard.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::error::{Error, Result};

/// A key-value store of strings that never expires on its own. Bouncer keeps each authority's abilities and roles in
/// it and invalidates them by changing a generation number (see [`Bouncer::refresh`](crate::Bouncer::refresh)), so
/// the store needs no tag support.
#[async_trait]
pub trait CacheStore: Send + Sync {
    /// Read a value.
    async fn get(&self, key: &str) -> Result<Option<String>>;
    /// Store a value without an expiry.
    async fn put(&self, key: &str, value: &str) -> Result<()>;
    /// Remove a value.
    async fn forget(&self, key: &str) -> Result<()>;
}

/// A [`CacheStore`] in this process's memory.
///
/// Fine for one process. With several processes, each keeps its own copy, so another process's changes show up only
/// after they refresh: use the framework cache adapter (`LaravelCache`) with a shared store instead.
#[derive(Default)]
pub struct MemoryCache {
    values: Mutex<HashMap<String, String>>,
}

impl MemoryCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl CacheStore for MemoryCache {
    async fn get(&self, key: &str) -> Result<Option<String>> {
        let values = self.values.lock().map_err(|_| Error::store("cache lock poisoned"))?;

        Ok(values.get(key).cloned())
    }

    async fn put(&self, key: &str, value: &str) -> Result<()> {
        let mut values = self.values.lock().map_err(|_| Error::store("cache lock poisoned"))?;
        values.insert(key.to_owned(), value.to_owned());

        Ok(())
    }

    async fn forget(&self, key: &str) -> Result<()> {
        let mut values = self.values.lock().map_err(|_| Error::store("cache lock poisoned"))?;
        values.remove(key);

        Ok(())
    }
}
