use crate::core::{Core, Held, Reservation, Resource};
use crate::{DeclareError, LockError};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// A lock manager that tracks declarations by thread.
/// Clones share the same reservations.
#[derive(Clone, Debug)]
pub struct DeclarativeLock<E: Eq + Hash + Clone + Debug> {
    core: Arc<Core<E>>,
}

impl<E: Eq + Hash + Clone + Debug> DeclarativeLock<E> {
    /// Creates an independent manager.
    pub fn new() -> Self {
        Self { core: Core::new() }
    }

    /// Reserves all requested IDs together for this thread.
    ///
    /// If any ID is unavailable, the thread waits without reserving any IDs.
    /// The [`DeclarationGuard`] and any outstanding locks keep the reservation alive.
    ///
    /// # Errors
    /// Returns [`DeclareError::AlreadyDeclared`] if this thread still holds a
    /// declaration or any lock from a previous declaration on this manager.
    /// This also applies when the new IDs are disjoint.
    pub fn declare(&self, resources: &[E]) -> Result<DeclarationGuard<E>, DeclareError> {
        self.core.declare(resources).map(DeclarationGuard)
    }

    /// Checks whether this thread has an active declaration for the ID.
    ///
    /// Returns `false` after the declaration is dropped, even if an outstanding
    /// lock still keeps the ID reserved.
    pub fn is_declared(&self, resource: &E) -> bool {
        self.core.is_declared(resource)
    }
}

/// Authorizes this thread to lock the declared IDs.
///
/// Dropping the guard ends that permission. Existing locks remain usable
/// and keep all declared IDs reserved until the last lock is released.
#[must_use]
#[derive(Debug)]
pub struct DeclarationGuard<E: Eq + Hash + Clone + Debug>(Reservation<E>);

impl<E: Eq + Hash + Clone + Debug> DeclarationGuard<E> {
    /// Checks whether this declaration covers the ID.
    pub fn is_declared(&self, resource: &E) -> bool {
        self.0.is_declared(resource)
    }
}

/// A resource protected by the current thread's declaration.
///
/// Within a manager, only one locker can hold an ID at a time, even across resource types.
///
/// # Examples
/// ```rust
/// use declarative_lock::{DeclarativeLock, DeclarativeLocker, LockError};
///
/// let manager = DeclarativeLock::new();
/// let a = DeclarativeLocker::new(&manager, 1, 42);
/// let b = DeclarativeLocker::new(&manager, 1, "text");
/// let _declaration = manager.declare(&[1]).unwrap();
/// let _guard = a.lock().unwrap();
/// assert_eq!(b.lock().unwrap_err(), LockError::AlreadyLocked);
/// ```
#[derive(Clone, Debug)]
pub struct DeclarativeLocker<E: Eq + Hash + Clone + Debug, R>(Resource<E, R>);

impl<E: Eq + Hash + Clone + Debug, R> DeclarativeLocker<E, R> {
    /// Associates the resource with an ID in the given manager.
    ///
    /// # Examples
    /// ```rust
    /// use declarative_lock::{DeclarativeLock, DeclarativeLocker};
    ///
    /// let manager = DeclarativeLock::new();
    /// let locker = DeclarativeLocker::new(&manager, "counter", 0);
    /// let _declaration = manager.declare(&["counter"]).unwrap();
    /// assert_eq!(*locker.lock().unwrap(), 0);
    /// ```
    pub fn new(locker: &DeclarativeLock<E>, resource_type: E, resource: R) -> Self {
        Self(Resource::new(&locker.core, resource_type, resource))
    }

    /// Locks the resource using the current thread's declaration.
    ///
    /// # Errors
    /// Returns [`LockError::NotDeclared`] if this thread has no declaration for the ID,
    /// [`LockError::AlreadyLocked`] if the ID is in use, or [`LockError::LockFailed`]
    /// if the resource mutex is poisoned.
    ///
    /// # Examples
    /// ```rust
    /// use declarative_lock::{DeclarativeLock, DeclarativeLocker, LockError};
    ///
    /// let manager = DeclarativeLock::new();
    /// let locker = DeclarativeLocker::new(&manager, 1, 0);
    /// assert_eq!(locker.lock().unwrap_err(), LockError::NotDeclared);
    /// let _declaration = manager.declare(&[1]).unwrap();
    /// *locker.lock().unwrap() += 1;
    /// assert_eq!(*locker.lock().unwrap(), 1);
    /// ```
    pub fn lock(&self) -> Result<LockGuard<'_, E, R>, LockError> {
        self.0.lock().map(LockGuard)
    }
}

/// Provides exclusive access to the resource until dropped.
#[must_use]
#[derive(Debug)]
pub struct LockGuard<'a, E: Eq + Hash + Clone + Debug, R>(Held<'a, E, R>);

impl<'a, E: Eq + Hash + Clone + Debug, R> Deref for LockGuard<'a, E, R> {
    type Target = R;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a, E: Eq + Hash + Clone + Debug, R> DerefMut for LockGuard<'a, E, R> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

// Preserve the original public Drop bounds. The inner guards perform cleanup.
impl<E: Eq + Hash + Clone + Debug> Drop for DeclarationGuard<E> {
    fn drop(&mut self) {}
}

impl<E: Eq + Hash + Clone + Debug, R> Drop for LockGuard<'_, E, R> {
    fn drop(&mut self) {}
}
