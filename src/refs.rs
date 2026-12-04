//! The ways a call may name abilities, roles and holders.

use crate::ability::Ability;
use crate::ability::Role;
use crate::entity::{AsEntity, Entity};

/// An ability named by its name, its key, or the stored ability itself.
#[derive(Debug, Clone, PartialEq)]
pub enum AbilityRef {
    /// A name, found or created.
    Name(String),
    /// A key of an existing ability.
    Id(i64),
    /// A stored ability.
    Ability(Ability),
}

impl From<&str> for AbilityRef {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl From<&String> for AbilityRef {
    fn from(name: &String) -> Self {
        Self::Name(name.clone())
    }
}

impl From<String> for AbilityRef {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<i64> for AbilityRef {
    fn from(id: i64) -> Self {
        Self::Id(id)
    }
}

impl From<Ability> for AbilityRef {
    fn from(ability: Ability) -> Self {
        Self::Ability(ability)
    }
}

impl From<&Ability> for AbilityRef {
    fn from(ability: &Ability) -> Self {
        Self::Ability(ability.clone())
    }
}

/// One or several abilities: a name, a list of names, a key, a stored ability.
pub trait IntoAbilities {
    /// The abilities.
    fn into_abilities(self) -> Vec<AbilityRef>;
}

impl<T: Into<AbilityRef>> IntoAbilities for T {
    fn into_abilities(self) -> Vec<AbilityRef> {
        vec![self.into()]
    }
}

impl<T: Into<AbilityRef>> IntoAbilities for Vec<T> {
    fn into_abilities(self) -> Vec<AbilityRef> {
        self.into_iter().map(Into::into).collect()
    }
}

impl<T: Into<AbilityRef>, const N: usize> IntoAbilities for [T; N] {
    fn into_abilities(self) -> Vec<AbilityRef> {
        self.into_iter().map(Into::into).collect()
    }
}

/// A role named by its name, its key, or the stored role itself.
#[derive(Debug, Clone, PartialEq)]
pub enum RoleRef {
    /// A name.
    Name(String),
    /// A key.
    Id(i64),
    /// A stored role.
    Role(Role),
}

impl From<&str> for RoleRef {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl From<&String> for RoleRef {
    fn from(name: &String) -> Self {
        Self::Name(name.clone())
    }
}

impl From<String> for RoleRef {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<i64> for RoleRef {
    fn from(id: i64) -> Self {
        Self::Id(id)
    }
}

impl From<Role> for RoleRef {
    fn from(role: Role) -> Self {
        Self::Role(role)
    }
}

impl From<&Role> for RoleRef {
    fn from(role: &Role) -> Self {
        Self::Role(role.clone())
    }
}

/// One or several roles.
pub trait IntoRoles {
    /// The roles.
    fn into_roles(self) -> Vec<RoleRef>;
}

impl<T: Into<RoleRef>> IntoRoles for T {
    fn into_roles(self) -> Vec<RoleRef> {
        vec![self.into()]
    }
}

impl<T: Into<RoleRef>> IntoRoles for Vec<T> {
    fn into_roles(self) -> Vec<RoleRef> {
        self.into_iter().map(Into::into).collect()
    }
}

impl<T: Into<RoleRef>, const N: usize> IntoRoles for [T; N] {
    fn into_roles(self) -> Vec<RoleRef> {
        self.into_iter().map(Into::into).collect()
    }
}

/// Who an ability is given to or taken from.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    /// Everyone, including guests.
    Everyone,
    /// A role by name (created when giving, required to exist when removing).
    RoleName(String),
    /// A user, another model, or a role as an entity.
    Entity(Entity),
}

impl From<&str> for Subject {
    fn from(name: &str) -> Self {
        Self::RoleName(name.to_owned())
    }
}

impl From<String> for Subject {
    fn from(name: String) -> Self {
        Self::RoleName(name)
    }
}

impl From<Entity> for Subject {
    fn from(entity: Entity) -> Self {
        Self::Entity(entity)
    }
}

impl<T: AsEntity> From<&T> for Subject {
    fn from(value: &T) -> Self {
        Self::Entity(value.to_entity())
    }
}
