//! Abilities, roles and the rows between them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constraints::{Constraint, Group};
use crate::entity::{Entity, WILDCARD};
use crate::error::Result;

/// A stored ability: a name, optionally about a kind of model (or one record), optionally only for owned records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ability {
    /// The key.
    pub id: i64,
    /// The name, for example `edit` or `*` (everything).
    pub name: String,
    /// The human title, filled in automatically.
    pub title: Option<String>,
    /// The record the ability is about; `None` for all records of the kind.
    pub entity_id: Option<i64>,
    /// The kind the ability is about; `None` for a simple ability, `*` for every kind.
    pub entity_type: Option<String>,
    /// Whether it applies only to records the authority owns.
    pub only_owned: bool,
    /// Free-form options (constraints live here).
    pub options: Map<String, Value>,
    /// The tenant scope.
    pub scope: Option<i64>,
    /// Creation time (unix seconds), when the store records it.
    pub created_at: Option<i64>,
    /// Last update time (unix seconds), when the store records it.
    pub updated_at: Option<i64>,
}

impl Ability {
    /// The lower-case identifier `name[-entity_type[-entity_id]][-owned]`. Two abilities with the same identifier are the
    /// same ability.
    #[must_use]
    pub fn identifier(&self) -> String {
        let mut slug = self.name.clone();

        if let Some(kind) = &self.entity_type {
            slug.push('-');
            slug.push_str(kind);
        }

        if let Some(id) = self.entity_id {
            slug.push('-');
            slug.push_str(&id.to_string());
        }

        if self.only_owned {
            slug.push_str("-owned");
        }

        slug.to_lowercase()
    }

    /// Whether constraints are stored.
    #[must_use]
    pub fn has_constraints(&self) -> bool {
        self.options
            .get("constraints")
            .is_some_and(|value| !value.is_null() && value != &Value::Array(Vec::new()))
    }

    /// The stored constraints (an empty group when there are none).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConstraint`](crate::Error::InvalidConstraint) for unreadable data.
    pub fn constraints(&self) -> Result<Group> {
        match self.options.get("constraints") {
            Some(data) if self.has_constraints() => Group::from_data(data),
            _ => Ok(Group::with_and()),
        }
    }

    /// Store constraints in the options. Call [`Bouncer::save_ability`](crate::Bouncer::save_ability) to persist.
    pub fn set_constraints(&mut self, constraint: &Constraint) {
        self.options.insert("constraints".to_owned(), constraint.data());
    }

    /// Whether this ability answers a check of `name` against `model` (or no model).
    ///
    /// The rules of the PHP package's query: an ability named `*` covers every name; kind `*` covers every kind; an
    /// ability without an `entity_id` covers every record of its kind; an owned-only ability needs `owned`.
    #[must_use]
    pub fn matches(&self, name: &str, model: Option<&Entity>, owned: bool) -> bool {
        if self.only_owned && !owned {
            return false;
        }

        let Some(model) = model else {
            let simple = self.entity_type.is_none();

            return (self.name == name && simple)
                || (self.name == "*" && (simple || self.entity_type.as_deref() == Some(WILDCARD)));
        };

        let name_matches = self.name == name || (name != "*" && self.name == "*");

        if !name_matches {
            return false;
        }

        let Some(kind) = self.entity_type.as_deref() else {
            return false;
        };

        if model.is_wildcard() {
            return kind == WILDCARD;
        }

        if kind == WILDCARD {
            return true;
        }

        kind == model.kind
            && match self.entity_id {
                None => true,
                Some(id) => model.id == Some(id),
            }
    }
}

/// A stored role.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Role {
    /// The key.
    pub id: i64,
    /// The name, for example `admin`.
    pub name: String,
    /// The human title, filled in automatically.
    pub title: Option<String>,
    /// The tenant scope.
    pub scope: Option<i64>,
    /// Creation time (unix seconds), when the store records it.
    pub created_at: Option<i64>,
    /// Last update time (unix seconds), when the store records it.
    pub updated_at: Option<i64>,
}

impl Role {
    /// The role as an authority.
    #[must_use]
    pub fn to_entity(&self) -> Entity {
        Entity::role(self.id)
    }
}

impl crate::entity::AsEntity for Role {
    fn to_entity(&self) -> Entity {
        Role::to_entity(self)
    }
}

/// Extra attributes of an ability you create through the fluent API.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AbilityAttributes {
    /// A title; the default is generated from the name.
    pub title: Option<String>,
    /// Restrict the ability to records the authority owns.
    pub only_owned: bool,
    /// Free-form options.
    pub options: Map<String, Value>,
}

impl AbilityAttributes {
    /// No extra attributes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the title.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Restrict to owned records.
    #[must_use]
    pub fn only_owned(mut self) -> Self {
        self.only_owned = true;
        self
    }

    /// Set one option.
    #[must_use]
    pub fn option(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.options.insert(key.into(), value.into());
        self
    }

    /// Store constraints in the options.
    #[must_use]
    pub fn constraints(mut self, constraint: &Constraint) -> Self {
        self.options.insert("constraints".to_owned(), constraint.data());
        self
    }
}

/// An ability about to be created.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAbility {
    /// The name.
    pub name: String,
    /// The title (generated when `None`).
    pub title: Option<String>,
    /// The record, if the ability is about one.
    pub entity_id: Option<i64>,
    /// The kind (`*` for all), `None` for a simple ability.
    pub entity_type: Option<String>,
    /// Owned records only.
    pub only_owned: bool,
    /// Options.
    pub options: Map<String, Value>,
}

/// The exact shape to look an ability up by (no wildcards expanded).
#[derive(Debug, Clone, PartialEq)]
pub struct AbilitySpec {
    /// The name.
    pub name: String,
    /// The kind, `None` for simple.
    pub entity_type: Option<String>,
    /// The record.
    pub entity_id: Option<i64>,
    /// Owned only.
    pub only_owned: bool,
}

/// A permission row: an ability given to (or forbidden for) a holder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Permission {
    /// The key.
    pub id: i64,
    /// The ability.
    pub ability_id: i64,
    /// The holder's key; `None` for everyone.
    pub entity_id: Option<i64>,
    /// The holder's kind; `None` for everyone.
    pub entity_type: Option<String>,
    /// Whether it forbids instead of allows.
    pub forbidden: bool,
    /// The tenant scope.
    pub scope: Option<i64>,
}

/// A role assignment row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssignedRole {
    /// The key.
    pub id: i64,
    /// The role.
    pub role_id: i64,
    /// The authority's key.
    pub entity_id: i64,
    /// The authority's kind.
    pub entity_type: String,
    /// The tenant scope.
    pub scope: Option<i64>,
}

/// Who holds a permission.
#[derive(Debug, Clone, PartialEq)]
pub enum Holder {
    /// Everyone (a row without an entity).
    Everyone,
    /// An authority: a user, or a role as [`Entity::role`].
    Entity(Entity),
}

impl Holder {
    /// Whether the holder is a role.
    #[must_use]
    pub fn is_role(&self) -> bool {
        matches!(self, Self::Entity(entity) if entity.kind == crate::entity::ROLE_KIND)
    }
}
