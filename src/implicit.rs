use crate::core::{Core, Held, Reservation, Resource};
use crate::{DeclareError, LockError};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

#[cfg(test)]
mod tests;

///
/// A thread-aware lock manager for declarative resource locking.
///
/// The [`DeclarativeLock`] struct enables threads to explicitly declare which resources they intend to lock,
/// helping to prevent deadlocks and ensuring safe, coordinated access to shared resources.
///
/// Before a resource can be locked, it must be declared using this lock manager. Declarations are tracked per thread,
/// and are managed via the [`DeclarationGuard`], which automatically unregisters resources when dropped.
///
/// This approach provides fine-grained control over resource usage and improves safety in concurrent environments.
///
/// # Type Parameters
/// - `E`: The resource type identifier. Must implement `Eq`, `Hash`, `Clone`, and `Debug`.
///
#[derive(Clone, Debug)]
pub struct DeclarativeLock<E: Eq + Hash + Clone + Debug> {
    core: Arc<Core<E>>,
}

impl<E: Eq + Hash + Clone + Debug> DeclarativeLock<E> {
    pub fn new() -> Self {
        Self { core: Core::new() }
    }

    ///
    /// Declares one or more resource types for the current thread.
    ///
    /// This method registers the specified resource types as intended for locking by the current thread.
    /// Resources must be declared before they can be locked. Returns a [`DeclarationGuard`] that manages
    /// the lifetime of the declarations and automatically unregisters them when dropped.
    ///
    /// # Parameters
    /// - `resources`: An iterator over resource types to declare.
    ///
    /// # Returns
    /// - `DeclarationGuard<E>`: A guard that keeps the resources declared for the current thread.
    ///
    pub fn declare(&self, resources: &[E]) -> Result<DeclarationGuard<E>, DeclareError> {
        self.core.declare(resources).map(DeclarationGuard)
    }

    ///
    /// Checks whether the specified resource type has been declared for the current thread.
    ///
    /// This method is functionally equivalent to [`DeclarationGuard::is_declared`], and returns `true`
    /// if the resource type is registered for the current thread, otherwise returns `false`.
    ///
    /// # Parameters
    /// - `resource`: The resource type to check.
    ///
    /// # Returns
    /// - `bool`: `true` if declared, `false` otherwise.
    ///
    pub fn is_declared(&self, resource: &E) -> bool {
        self.core.is_declared(resource)
    }
}

///
/// A guard that represents a successful declaration of resources in the [`DeclarativeLock`].
///
/// [`DeclarationGuard`] ensures that the declared resources remain registered for the lifetime of the guard.
/// When dropped, it automatically unregisters the resources for the current thread and notifies other waiting threads.
///
/// # Type Parameters
/// - `E`: The resource type identifier. Must implement `Eq`, `Hash`, `Clone`, and `Debug`.
///
#[must_use]
#[derive(Debug)]
pub struct DeclarationGuard<E: Eq + Hash + Clone + Debug>(Reservation<E>);

impl<E: Eq + Hash + Clone + Debug> DeclarationGuard<E> {
    ///
    /// Checks whether the specified resource type has been declared for the current thread.
    ///
    /// Returns `true` if the resource type is registered in this guard, otherwise returns `false`.
    ///
    /// # Parameters
    /// - `resource_type`: The resource type to check.
    ///
    /// # Returns
    /// - `bool`: `true` if declared, `false` otherwise.
    ///
    pub fn is_declared(&self, resource: &E) -> bool {
        self.0.is_declared(resource)
    }
}

///
/// A wrapper for managing declarative locking of a resource.
///
/// [`DeclarativeLocker`] provides safe access and locking for a resource of type `R`,
/// associated with a resource type identifier `E`. It ensures that resources are only
/// locked if declared and prevents double locking.
///
/// # Type Parameters
/// - `E`: The resource type identifier. Must implement `Eq`, `Hash`, `Clone`, and `Debug`.
/// - `R`: The resource to be protected by the locker.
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
///
#[derive(Clone, Debug)]
pub struct DeclarativeLocker<E: Eq + Hash + Clone + Debug, R>(Resource<E, R>);

impl<E: Eq + Hash + Clone + Debug, R> DeclarativeLocker<E, R> {
    ///
    /// Creates a new [`DeclarativeLocker`] for the specified resource type and resource.
    ///
    /// # Arguments
    /// * `locker` - Reference to the core declarative lock manager.
    /// * `resource_type` - The identifier for the resource type.
    /// * `resource` - The resource to be managed and locked.
    ///
    /// # Returns
    /// Returns a new instance of [`DeclarativeLocker`].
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
    ///
    pub fn new(locker: &DeclarativeLock<E>, resource_type: E, resource: R) -> Self {
        Self(Resource::new(&locker.core, resource_type, resource))
    }

    ///
    /// Acquires a lock on the managed resource.
    ///
    /// This method attempts to lock the underlying resource, returning a [`LockGuard`] that provides access
    /// to the resource and ensures proper cleanup when dropped.
    ///
    /// # Returns
    /// Returns `Ok(LockGuard<E, R>)` if the lock is successfully acquired, or an error if locking fails.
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
    ///
    pub fn lock(&self) -> Result<LockGuard<'_, E, R>, LockError> {
        self.0.lock().map(LockGuard)
    }
}

///
/// A guard that provides access to a locked resource and ensures proper cleanup.
///
/// [`LockGuard`] wraps a [`std::sync::MutexGuard`] for a resource of type `R`, associated with a resource type `E`.
/// When dropped, it removes the resource type from the set of active locks.
///
/// # Type Parameters
/// - `E`: The resource type identifier. Must implement `Eq`, `Hash`, `Clone`, and `Debug`.
/// - `R`: The locked resource.
///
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
