//! Entities: the thing that holds abilities (an authority) or that an ability is about (a target).

use std::collections::BTreeMap;

use serde_json::Value;

/// The `kind` of a role entity. Roles hold abilities as authorities, so they have a kind of their own.
pub const ROLE_KIND: &str = "roles";

/// The kind that stands for "every model" in an ability (`entity_type = '*'`).
pub const WILDCARD: &str = "*";

/// A model of your application as Bouncer sees it: a `kind` (what the PHP package calls the morph class, for
/// example `"users"` or `"posts"`), an optional `id`, and the attributes a rule may read.
///
/// - An entity with an id is one record (`Entity::new("posts", 5)`).
/// - An entity without an id is a whole class of records (`Entity::class("posts")`), which is what
///   "can edit posts" is about.
/// - [`Entity::any`] is the wildcard "every model".
///
/// Attributes are only needed for [ownership](crate::Bouncer::owned_via) and [constraints](crate::constraints).
/// `kind` should be a stable alias, not a type name: it is stored in the database.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entity {
    /// What the record is, for example `"users"`.
    pub kind: String,
    /// The record's key, `None` for a whole class.
    pub id: Option<i64>,
    /// Attribute values by name, read by ownership rules and constraints.
    pub attributes: BTreeMap<String, Value>,
}

impl Entity {
    /// One record.
    #[must_use]
    pub fn new(kind: impl Into<String>, id: i64) -> Self {
        Self {
            kind: kind.into(),
            id: Some(id),
            attributes: BTreeMap::new(),
        }
    }

    /// A whole class of records (no id).
    #[must_use]
    pub fn class(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            id: None,
            attributes: BTreeMap::new(),
        }
    }

    /// The wildcard: every model.
    #[must_use]
    pub fn any() -> Self {
        Self::class(WILDCARD)
    }

    /// A role as an entity (an authority that holds abilities).
    #[must_use]
    pub fn role(id: i64) -> Self {
        Self::new(ROLE_KIND, id)
    }

    /// Add an attribute (builder style).
    #[must_use]
    pub fn with(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.attributes.insert(name.into(), value.into());
        self
    }

    /// Whether this is the wildcard.
    #[must_use]
    pub fn is_wildcard(&self) -> bool {
        self.kind == WILDCARD
    }

    /// Whether this is one stored record (it has an id).
    #[must_use]
    pub fn exists(&self) -> bool {
        self.id.is_some()
    }

    /// An attribute value.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&Value> {
        self.attributes.get(name)
    }

    /// The id, or an error naming what was needed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidArgument`](crate::Error::InvalidArgument) for an entity without an id.
    pub fn require_id(&self) -> crate::Result<i64> {
        self.id.ok_or_else(|| {
            crate::Error::invalid(format!(
                "the `{}` entity has no id; use the class form only for abilities on all records",
                self.kind
            ))
        })
    }
}

impl From<(&str, i64)> for Entity {
    fn from((kind, id): (&str, i64)) -> Self {
        Self::new(kind, id)
    }
}

/// Turn your model into an [`Entity`]. Implement it for your user (and any model abilities are about):
///
/// ```
/// use laravel_bouncer::{AsEntity, Entity};
///
/// struct User { id: i64 }
///
/// impl AsEntity for User {
///     fn to_entity(&self) -> Entity {
///         Entity::new("users", self.id)
///     }
/// }
/// ```
pub trait AsEntity {
    /// The entity for this value.
    fn to_entity(&self) -> Entity;
}

impl AsEntity for Entity {
    fn to_entity(&self) -> Entity {
        self.clone()
    }
}

impl<T: AsEntity + ?Sized> AsEntity for &T {
    fn to_entity(&self) -> Entity {
        (**self).to_entity()
    }
}

/// Models that can be passed where a list of entities is expected.
pub trait IntoEntities {
    /// The entities.
    fn into_entities(self) -> Vec<Entity>;
}

impl IntoEntities for Entity {
    fn into_entities(self) -> Vec<Entity> {
        vec![self]
    }
}

impl<T: AsEntity> IntoEntities for &T {
    fn into_entities(self) -> Vec<Entity> {
        vec![self.to_entity()]
    }
}

impl IntoEntities for () {
    fn into_entities(self) -> Vec<Entity> {
        Vec::new()
    }
}

impl IntoEntities for Vec<Entity> {
    fn into_entities(self) -> Vec<Entity> {
        self
    }
}

impl IntoEntities for &[Entity] {
    fn into_entities(self) -> Vec<Entity> {
        self.to_vec()
    }
}

impl<const N: usize> IntoEntities for [Entity; N] {
    fn into_entities(self) -> Vec<Entity> {
        self.into()
    }
}

/// Whether an attribute value equals an id, the way PHP compares a key with a column (`1 == "1"`).
#[must_use]
pub(crate) fn value_equals_id(value: &Value, id: i64) -> bool {
    match value {
        Value::Number(number) => number.as_i64() == Some(id),
        Value::String(text) => text.trim().parse::<i64>().is_ok_and(|parsed| parsed == id),
        _ => false,
    }
}
