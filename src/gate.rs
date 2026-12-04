//! A small gate: abilities defined in code, and callbacks that run around the clipboard check.
//!
//! Laravel Rust authorizes through compile-time policies and has no runtime gate to hook into, so Bouncer carries its
//! own with the semantics of Laravel's gate and the PHP package's guard: `before` callbacks, a defined ability, then
//! `after` callbacks, with the clipboard consulted in the `after` slot (default) or the `before` slot
//! ([`Bouncer::run_before_policies`](crate::Bouncer::run_before_policies)).

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::entity::Entity;

/// A defined ability: `(authority, arguments)` to allowed or not.
pub type DefineFn = Arc<dyn Fn(&Entity, &[Entity]) -> bool + Send + Sync>;
/// A `before` callback: `Some(result)` decides, `None` passes on.
pub type BeforeFn = Arc<dyn Fn(&Entity, &str, &[Entity]) -> Option<bool> + Send + Sync>;
/// An `after` callback, given the result so far. Its answer is used only when the result is still `None`.
pub type AfterFn = Arc<dyn Fn(&Entity, &str, Option<bool>, &[Entity]) -> Option<bool> + Send + Sync>;

/// Where the clipboard check runs relative to defined abilities and callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Slot {
    /// After the defined ability (default): a defined ability that decides wins over the clipboard.
    #[default]
    After,
    /// Before everything else: the clipboard decides first.
    Before,
}

/// The registered abilities and callbacks.
#[derive(Default)]
pub struct Gate {
    abilities: RwLock<HashMap<String, DefineFn>>,
    before: RwLock<Vec<BeforeFn>>,
    after: RwLock<Vec<AfterFn>>,
}

impl Gate {
    /// Define an ability.
    pub fn define(&self, name: &str, callback: DefineFn) {
        if let Ok(mut abilities) = self.abilities.write() {
            abilities.insert(name.to_owned(), callback);
        }
    }

    /// Register a `before` callback.
    pub fn before(&self, callback: BeforeFn) {
        if let Ok(mut list) = self.before.write() {
            list.push(callback);
        }
    }

    /// Register an `after` callback.
    pub fn after(&self, callback: AfterFn) {
        if let Ok(mut list) = self.after.write() {
            list.push(callback);
        }
    }

    pub(crate) fn run_before(&self, authority: &Entity, ability: &str, arguments: &[Entity]) -> Option<bool> {
        let list = self.before.read().ok()?.clone();

        list.iter().find_map(|callback| callback(authority, ability, arguments))
    }

    pub(crate) fn run_defined(&self, authority: &Entity, ability: &str, arguments: &[Entity]) -> Option<bool> {
        let callback = self.abilities.read().ok()?.get(ability).cloned()?;

        Some(callback(authority, arguments))
    }

    pub(crate) fn run_after(
        &self,
        authority: &Entity,
        ability: &str,
        mut result: Option<bool>,
        arguments: &[Entity],
    ) -> Option<bool> {
        let list = self.after.read().ok().map(|list| list.clone()).unwrap_or_default();

        for callback in &list {
            let answer = callback(authority, ability, result, arguments);

            if result.is_none() {
                result = answer;
            }
        }

        result
    }
}
