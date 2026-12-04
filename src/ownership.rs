//! Who owns a record.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::entity::{Entity, value_equals_id};

/// A function of `(model, authority)`.
pub type OwnerFn = Arc<dyn Fn(&Entity, &Entity) -> bool + Send + Sync>;

/// A rule that says whether an authority owns a model.
#[derive(Clone)]
pub enum OwnerRule {
    /// The model's attribute with this name holds the owner's id.
    Attribute(String),
    /// A function of `(model, authority)`.
    Callback(OwnerFn),
}

impl std::fmt::Debug for OwnerRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Attribute(name) => f.debug_tuple("Attribute").field(name).finish(),
            Self::Callback(_) => f.write_str("Callback(..)"),
        }
    }
}

impl OwnerRule {
    /// A rule from a function of `(model, authority)`.
    pub fn callback(rule: impl Fn(&Entity, &Entity) -> bool + Send + Sync + 'static) -> Self {
        Self::Callback(Arc::new(rule))
    }
}

/// The ownership rules: one per model kind, a default for all kinds, and the built-in fallback `<authority>_id`.
#[derive(Default)]
pub struct Ownership {
    default: RwLock<Option<OwnerRule>>,
    by_kind: RwLock<HashMap<String, OwnerRule>>,
}

impl Ownership {
    /// Set the rule for one model kind.
    pub fn owned_via(&self, kind: &str, rule: OwnerRule) {
        if let Ok(mut rules) = self.by_kind.write() {
            rules.insert(kind.to_owned(), rule);
        }
    }

    /// Set the rule for every kind without its own.
    pub fn owned_via_default(&self, rule: OwnerRule) {
        if let Ok(mut slot) = self.default.write() {
            *slot = Some(rule);
        }
    }

    /// Whether the authority owns the model.
    #[must_use]
    pub fn is_owned_by(&self, authority: &Entity, model: &Entity) -> bool {
        let rule = self
            .by_kind
            .read()
            .ok()
            .and_then(|rules| rules.get(&model.kind).cloned())
            .or_else(|| self.default.read().ok().and_then(|slot| slot.clone()))
            .unwrap_or_else(|| OwnerRule::Attribute(default_attribute(&authority.kind)));

        match rule {
            OwnerRule::Callback(rule) => rule(model, authority),
            OwnerRule::Attribute(name) => match (authority.id, model.attribute(&name)) {
                (Some(id), Some(value)) => value_equals_id(value, id),
                _ => false,
            },
        }
    }
}

/// `users` gives `user_id`, `Admin\User` gives `user_id`: the singular of the last segment, plus `_id`.
fn default_attribute(kind: &str) -> String {
    let base = kind.rsplit(['\\', '/']).next().unwrap_or(kind).to_lowercase();
    let singular = if let Some(stem) = base.strip_suffix("ies") {
        format!("{stem}y")
    } else if base.ends_with("ss") {
        base
    } else if let Some(stem) = base.strip_suffix('s') {
        stem.to_owned()
    } else {
        base
    };

    format!("{singular}_id")
}
