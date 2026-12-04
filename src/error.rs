//! Errors of the core.

/// The result type of every fallible call in this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The gate refused an ability ([`Bouncer::authorize`](crate::Bouncer::authorize)).
    #[error("This action is unauthorized.")]
    Unauthorized,
    /// An argument was invalid, for example an entity without an id where one is required.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// A role named in a call does not exist (removing from a missing role).
    #[error("role `{0}` does not exist")]
    RoleNotFound(String),
    /// A constraint could not be built or read back.
    #[error("invalid constraint: {0}")]
    InvalidConstraint(String),
    /// The store (database or cache) failed.
    #[error("store error: {0}")]
    Store(String),
}

impl Error {
    /// A store failure with a message.
    pub fn store(message: impl std::fmt::Display) -> Self {
        Self::Store(message.to_string())
    }

    /// An invalid argument with a message.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidArgument(message.into())
    }
}
