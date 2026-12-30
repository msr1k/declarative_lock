#![doc = include_str!("../README.md")]

mod core;
mod error;
mod implicit;
mod strict;

pub use error::{DeclareError, LockError};
pub use implicit::{DeclarationGuard, DeclarativeLock, DeclarativeLocker, LockGuard};
pub use strict::{
    StrictDeclarationGuard, StrictDeclarativeLock, StrictDeclarativeLocker, StrictLockGuard,
};

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
