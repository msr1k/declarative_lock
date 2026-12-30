use std::fmt;

///
/// Errors that can occur when declaring resources with [`crate::DeclarativeLock`].
///
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclareError {
    AlreadyDeclared,
}

impl fmt::Display for DeclareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeclareError::AlreadyDeclared => {
                write!(f, "Resources have already been declared for this thread")
            }
        }
    }
}

impl std::error::Error for DeclareError {}

/// Errors that can occur when locking a resource with [`crate::DeclarativeLocker`].
///
/// This enum represents possible failure reasons for resource locking,
/// such as attempting to lock an undeclared resource or double-locking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    NotDeclared,
    AlreadyLocked,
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
