use super::{
    DeclarationGuard, DeclarativeLock, DeclarativeLocker, DeclareError, LockError, LockGuard,
};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// A manager whose lockers require an explicit declaration.
/// Clones share the same reservations.
#[derive(Clone, Debug)]
pub struct StrictDeclarativeLock<E: Eq + Hash + Clone + Debug>(DeclarativeLock<E>);

impl<E: Eq + Hash + Clone + Debug> StrictDeclarativeLock<E> {
    /// Creates an independent manager.
    pub fn new() -> Self {
        Self(DeclarativeLock::new())
    }

    /// Waits until all IDs are available, then reserves them together.
    /// Returns [`DeclareError::AlreadyDeclared`] if this thread already holds
    /// a declaration for this manager.
    pub fn declare(&self, resources: &[E]) -> Result<StrictDeclarationGuard<E>, DeclareError> {
        self.0.declare(resources).map(StrictDeclarationGuard)
    }

    /// Checks whether this thread has reserved the ID.
    pub fn is_declared(&self, resource: &E) -> bool {
        self.0.is_declared(resource)
    }
}

impl<E: Eq + Hash + Clone + Debug> Default for StrictDeclarativeLock<E> {
    fn default() -> Self {
        Self::new()
    }
}

/// Holds this thread's reservations until dropped.
/// Pass a shared reference to [`StrictDeclarativeLocker::lock`].
#[derive(Debug)]
#[must_use]
pub struct StrictDeclarationGuard<E: Eq + Hash + Clone + Debug>(DeclarationGuard<E>);

impl<E: Eq + Hash + Clone + Debug> StrictDeclarationGuard<E> {
    /// Checks whether this declaration covers the ID.
    pub fn is_declared(&self, resource: &E) -> bool {
        self.0.is_declared(resource)
    }
}

/// A resource that requires a [`StrictDeclarationGuard`] to lock.
#[derive(Clone, Debug)]
pub struct StrictDeclarativeLocker<E: Eq + Hash + Clone + Debug, R>(DeclarativeLocker<E, R>);

impl<E: Eq + Hash + Clone + Debug, R> StrictDeclarativeLocker<E, R> {
    /// Associates a resource with an ID in the given manager.
    pub fn new(manager: &StrictDeclarativeLock<E>, id: E, resource: R) -> Self {
        Self(DeclarativeLocker::new(&manager.0, id, resource))
    }

    /// Locks the resource for at most the lifetime of both shared borrows.
    ///
    /// Returns [`LockError::NotDeclared`] for a different manager or a missing ID,
    /// [`LockError::AlreadyLocked`] if any locker holds the ID, and
    /// [`LockError::LockFailed`] if the resource mutex is poisoned.
    ///
    /// A declaration is required even when this thread has reserved the ID.
    ///
    /// ```compile_fail,E0061
    /// use declarative_lock::{StrictDeclarativeLock, StrictDeclarativeLocker};
    /// let manager = StrictDeclarativeLock::new();
    /// let locker = StrictDeclarativeLocker::new(&manager, 1, ());
    /// let declaration = manager.declare(&[1]).unwrap();
    /// let guard = locker.lock().unwrap();
    /// ```
    ///
    /// The two APIs cannot exchange declarations.
    ///
    /// ```compile_fail,E0308
    /// use declarative_lock::{DeclarativeLock, StrictDeclarativeLock, StrictDeclarativeLocker};
    /// let manager = StrictDeclarativeLock::new();
    /// let locker = StrictDeclarativeLocker::new(&manager, 1, ());
    /// let declaration = DeclarativeLock::new().declare(&[1]).unwrap();
    /// let guard = locker.lock(&declaration).unwrap();
    /// ```
    ///
    /// ```compile_fail,E0061
    /// use declarative_lock::{DeclarativeLock, DeclarativeLocker, StrictDeclarativeLock};
    /// let manager = DeclarativeLock::new();
    /// let locker = DeclarativeLocker::new(&manager, 1, ());
    /// let declaration = StrictDeclarativeLock::new().declare(&[1]).unwrap();
    /// let guard = locker.lock(&declaration).unwrap();
    /// ```
    pub fn lock<'a>(
        &'a self,
        declaration: &'a StrictDeclarationGuard<E>,
    ) -> Result<StrictLockGuard<'a, E, R>, LockError> {
        if !Arc::ptr_eq(&self.0.core, &declaration.0.core) {
            return Err(LockError::NotDeclared);
        }
        self.0.lock().map(StrictLockGuard)
    }
}

/// Provides exclusive access to a resource and releases its ID on drop.
///
/// The declaration must outlive the lock.
///
/// ```compile_fail,E0505
/// use declarative_lock::{StrictDeclarativeLock, StrictDeclarativeLocker};
/// let manager = StrictDeclarativeLock::new();
/// let locker = StrictDeclarativeLocker::new(&manager, 1, ());
/// let declaration = manager.declare(&[1]).unwrap();
/// let guard = locker.lock(&declaration).unwrap();
/// drop(declaration);
/// drop(guard);
/// ```
///
/// The locker must also outlive the lock.
///
/// ```compile_fail,E0505
/// use declarative_lock::{StrictDeclarativeLock, StrictDeclarativeLocker};
/// let manager = StrictDeclarativeLock::new();
/// let locker = StrictDeclarativeLocker::new(&manager, 1, ());
/// let declaration = manager.declare(&[1]).unwrap();
/// let guard = locker.lock(&declaration).unwrap();
/// drop(locker);
/// drop(guard);
/// ```
#[derive(Debug)]
#[must_use]
pub struct StrictLockGuard<'a, E: Eq + Hash + Clone + Debug, R>(LockGuard<'a, E, R>);

impl<E: Eq + Hash + Clone + Debug, R> Deref for StrictLockGuard<'_, E, R> {
    type Target = R;

    fn deref(&self) -> &R {
        &self.0
    }
}

impl<E: Eq + Hash + Clone + Debug, R> DerefMut for StrictLockGuard<'_, E, R> {
    fn deref_mut(&mut self) -> &mut R {
        &mut self.0
    }
}
