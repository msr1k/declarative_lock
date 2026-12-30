use std::fmt;

/// Errors when declaring IDs with either API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclareError {
    /// This thread still holds a declaration or locks from a previous declaration.
    /// Drop the remaining guards before declaring again, even for unrelated IDs.
    AlreadyDeclared,
}

impl fmt::Display for DeclareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeclareError::AlreadyDeclared => {
                write!(
                    f,
                    "This thread still holds a declaration or locks from a previous declaration"
                )
            }
        }
    }
}

impl std::error::Error for DeclareError {}

/// Errors when locking a resource with either API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    /// This thread lacks a valid declaration for the ID on this manager.
    NotDeclared,
    /// A locker already holds the declared ID.
    AlreadyLocked,
    /// The resource mutex is poisoned.
    LockFailed,
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LockError::NotDeclared => write!(f, "Resource has not been declared for this thread"),
            LockError::AlreadyLocked => write!(f, "Resource is already locked"),
            LockError::LockFailed => write!(f, "Failed to acquire lock on resource"),
        }
    }
}

impl std::error::Error for LockError {}
