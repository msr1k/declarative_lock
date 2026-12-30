#![doc = include_str!("../README.md")]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, Condvar};
use std::thread::ThreadId;
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::fmt;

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

#[derive(Debug)]
struct Core<E: Eq + Hash + Clone + Debug> {
    declared: Mutex<HashMap<ThreadId, HashSet<E>>>,
    condvar: Condvar,
    #[cfg(test)]
    waiting: std::sync::OnceLock<std::sync::mpsc::Sender<ThreadId>>,
    counter: Mutex<HashMap<E, isize>>,
}

impl<E: Eq + Hash + Clone + Debug> Core<E> {
    fn release(&self, resource: &E) {
        self.counter.lock().unwrap().remove(resource);
    }

    fn is_declared(&self, resource: &E) -> bool {
        let tid = std::thread::current().id();
        self.declared
            .lock()
            .unwrap()
            .get(&tid)
            .map_or(false, |set| set.contains(resource))
    }
}

impl<E: Eq + Hash + Clone + Debug> DeclarativeLock<E> {
    pub fn new() -> Self {
        Self {
            core: Arc::new(Core {
                declared: Mutex::new(HashMap::new()),
                condvar: Condvar::new(),
                #[cfg(test)]
                waiting: std::sync::OnceLock::new(),
                counter: Mutex::new(HashMap::new()),
            }),
        }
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
        let tid = std::thread::current().id();
        let mut declared = self.core.declared.lock().unwrap();

        if !declared.get(&tid).is_none() {
            return Err(DeclareError::AlreadyDeclared)
        }

        let is_declared_by_other_context = |declared: &MutexGuard<'_, HashMap<ThreadId, HashSet<E>>>| -> bool {
            resources.iter().any(|r| {
                declared.iter().any(|(thread_id, set)| {
                    *thread_id != tid && set.contains(&r)
                })
            })
        };

        while is_declared_by_other_context(&declared) {
            #[cfg(test)]
            if let Some(waiting) = self.core.waiting.get() {
                // Notify under the declaration mutex so a release cannot race ahead of wait.
                let _ = waiting.send(tid);
            }
            declared = self.core.condvar.wait(declared).unwrap();
        }

        let entry = declared.entry(tid).or_insert_with(HashSet::new);
        for r in resources {
            entry.insert(r.clone());
        }

        Ok(DeclarationGuard {
            core: self.core.clone(),
            _not_send_sync: std::marker::PhantomData,
        })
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
/// Errors that can occur when declaring resources with [`DeclarativeLock`].
///
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclareError {
    AlreadyDeclared,
}

impl fmt::Display for DeclareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeclareError::AlreadyDeclared => write!(f, "Resources have already been declared for this thread"),
        }
    }
}

impl std::error::Error for DeclareError {}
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
pub struct DeclarationGuard<E: Eq + Hash + Clone + Debug> {
    core: Arc<Core<E>>,
    _not_send_sync: std::marker::PhantomData<std::rc::Rc<()>>,
}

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
        self.core.is_declared(resource)
    }
}

impl<E: Eq + Hash + Clone + Debug> Drop for DeclarationGuard<E> {
    fn drop(&mut self) {
        let tid = std::thread::current().id();
        let mut declared = self.core.declared.lock().unwrap();
        declared.remove(&tid);
        self.core.condvar.notify_all();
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
pub struct DeclarativeLocker<E: Eq + Hash + Clone + Debug, R> {
    core: Arc<Core<E>>,
    resource_type: E,
    resource: Arc<Mutex<R>>,
}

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
    pub fn new(
        locker: &DeclarativeLock<E>,
        resource_type: E,
        resource: R,
    ) -> Self {
        Self {
            core: locker.core.clone(),
            resource_type,
            resource: Arc::new(Mutex::new(resource)),
        }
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

        // Prevents locking if the resource has not been declared.
        //
        // This check ensures that only declared resources can be locked, helping to avoid
        // accidental access or modification of undeclared resources.
        if !self.core.is_declared(&self.resource_type) {
            return Err(LockError::NotDeclared)
        }

        // Ensures that a resource cannot be locked more than once simultaneously.
        //
        // This check prevents double-locking, which could lead to deadlocks or inconsistent state
        // by making sure that the same resource is not locked multiple times at once.
        use std::collections::hash_map::Entry;
        match self.core.counter.lock().unwrap().entry(self.resource_type.clone()) {
            Entry::Occupied(_) => return Err(LockError::AlreadyLocked),
            Entry::Vacant(e) => { e.insert(1); },
        }

        // Attempts to acquire a lock on the resource, returning a `LockGuard` on success.
        //
        // If the lock cannot be acquired, returns an error. The guard provides access to the resource
        // and ensures proper cleanup when dropped.
        //
        // In general, if all previous checks have passed, lock acquisition should not fail.
        let guard = self.resource.lock().map_err(|_| {
            self.core.release(&self.resource_type);
            LockError::LockFailed
        })?;
        Ok(LockGuard {
            guard,
            resource_type: self.resource_type.clone(),
            core: self.core.clone(),
        })
    }
}

/// Errors that can occur when locking a resource with [`DeclarativeLocker`].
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

/// 
/// A guard that provides access to a locked resource and ensures proper cleanup.
///
/// [`LockGuard`] wraps a [`MutexGuard`] for a resource of type `R`, associated with a resource type `E`.
/// When dropped, it removes the resource type from the set of active locks.
/// 
/// # Type Parameters
/// - `E`: The resource type identifier. Must implement `Eq`, `Hash`, `Clone`, and `Debug`.
/// - `R`: The locked resource.
///
#[must_use]
#[derive(Debug)]
pub struct LockGuard<'a, E: Eq + Hash + Clone + Debug, R> {
    guard: MutexGuard<'a, R>,
    resource_type: E,
    core: Arc<Core<E>>,
}

impl<'a, E: Eq + Hash + Clone + Debug, R> Deref for LockGuard<'a, E, R> {
    type Target = R;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl<'a, E: Eq + Hash + Clone + Debug, R> DerefMut for LockGuard<'a, E, R> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

impl<'a, E: Eq + Hash + Clone + Debug, R> Drop for LockGuard<'a, E, R> {
    fn drop(&mut self) {
        self.core.release(&self.resource_type);
    }
}



#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    enum ResourceType {
        Foo,
        Bar,
    }

    #[test]
    fn different_types_share_the_same_lock_id() {
        let manager = DeclarativeLock::new();
        let number = DeclarativeLocker::new(&manager, 1, 42);
        let text = DeclarativeLocker::new(&manager, 1, "ok");
        let _declaration = manager.declare(&[1]).unwrap();

        let guard = number.lock().unwrap();
        assert_eq!(text.lock().unwrap_err(), LockError::AlreadyLocked);
        drop(guard);
        assert_eq!(*text.lock().unwrap(), "ok");
    }

    #[test]
    fn poisoned_locker_releases_id() {
        let manager = DeclarativeLock::new();
        let broken = DeclarativeLocker::new(&manager, 1, 42);
        let healthy = DeclarativeLocker::new(&manager, 1, "ok");
        let _declaration = manager.declare(&[1]).unwrap();
        assert!(std::panic::catch_unwind(|| {
            let _guard = broken.lock().unwrap();
            panic!("poison resource");
        }).is_err());

        assert_eq!(broken.lock().unwrap_err(), LockError::LockFailed);
        assert_eq!(*healthy.lock().unwrap(), "ok");
        assert_eq!(broken.lock().unwrap_err(), LockError::LockFailed);
    }

    #[test]
    fn released_ids_are_removed() {
        let manager = DeclarativeLock::new();
        for id in 0..32 {
            let _declaration = manager.declare(&[id]).unwrap();
            let locker = DeclarativeLocker::new(&manager, id, ());
            drop(locker.lock().unwrap());
        }
        assert!(manager.core.counter.lock().unwrap().is_empty());
    }

    #[test]
    fn test_declaration_and_locking() {
        let lock = DeclarativeLock::<ResourceType>::new();

        // Declare Foo for this thread
        let guard = lock.declare(&[ResourceType::Foo]).expect("Declaration failed");
        assert!(guard.is_declared(&ResourceType::Foo));
        assert!(lock.is_declared(&ResourceType::Foo));

        // Locker for Foo
        let locker = DeclarativeLocker::new(&lock, ResourceType::Foo, 42);
        let lock_guard = locker.lock().expect("Lock failed");
        assert_eq!(*lock_guard, 42);
        // Drop lock_guard, counter should reset
        drop(lock_guard);

        let mut lock_guard = locker.lock().expect("Lock failed");
        *lock_guard = 100;
        assert_eq!(*lock_guard, 100);

        // Drop declaration guard, declaration should be removed
        drop(guard);
        assert!(!lock.is_declared(&ResourceType::Foo));
    }

    #[test]
    fn test_double_declare_fails() {
        let lock = DeclarativeLock::<ResourceType>::new();
        let guard1 = lock.declare(&[ResourceType::Foo]).expect("First declaration should succeed");
        let result = lock.declare(&[ResourceType::Foo]);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), DeclareError::AlreadyDeclared);
        drop(guard1);
    }

    // Bound blocking declarations and joins without measuring scheduler latency.
    fn run_with_timeout(test: impl FnOnce() + Send + 'static) {
        let (done, finished) = mpsc::channel();
        let worker = thread::spawn(move || {
            test();
            let _ = done.send(());
        });
        if finished.recv_timeout(Duration::from_secs(10)) == Err(mpsc::RecvTimeoutError::Timeout) {
            panic!("declaration test did not finish");
        }
        worker.join().unwrap();
    }

    #[test]
    fn waiting_declaration_does_not_reserve_partial_set() {
        run_with_timeout(|| {
            use ResourceType::{Bar, Foo};
            let lock = DeclarativeLock::new();
            let (notify, waiting) = mpsc::channel();
            lock.core.waiting.set(notify).unwrap();
            let first = lock.declare(&[Foo]).unwrap();

            thread::scope(|scope| {
                let both = scope.spawn(|| {
                    let guard = lock.declare(&[Bar, Foo]).unwrap();
                    assert!(guard.is_declared(&Bar));
                    assert!(guard.is_declared(&Foo));
                });
                assert_eq!(waiting.recv().unwrap(), both.thread().id());

                // Bar must remain available while the first thread still holds Foo.
                scope.spawn(|| {
                    let bar = lock.declare(&[Bar]).unwrap();
                    assert!(bar.is_declared(&Bar));
                }).join().unwrap();

                drop(first);
                both.join().unwrap();
            });
        });
    }

    #[test]
    fn test_declare_different_resources_in_threads() {

        let start = Instant::now();

        let lock = DeclarativeLock::<ResourceType>::new();

        let lock1 = lock.clone();
        let handle1 = thread::spawn(move || {
            let _d1 = lock1.declare(&[ResourceType::Foo]).expect("Thread 1 should declare Foo");
            thread::sleep(Duration::from_millis(100));
        });

        let lock2 = lock.clone();
        let handle2 = thread::spawn(move || {
            let _d2 = lock2.declare(&[ResourceType::Bar]).expect("Thread 2 should declare Bar");
            thread::sleep(Duration::from_millis(100));
        });

        handle1.join().expect("Thread 1 panicked");
        handle2.join().expect("Thread 2 panicked");

        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(100), "Elapsed: {:?}", elapsed);
        assert!(elapsed <= Duration::from_millis(110), "Elapsed: {:?}", elapsed);
    }

    #[test]
    fn test_declare_same_resources_in_threads() {

        let start = Instant::now();

        let lock = DeclarativeLock::<ResourceType>::new();

        let lock1 = lock.clone();
        let handle1 = thread::spawn(move || {
            let _d1 = lock1.declare(&[ResourceType::Foo]).expect("Thread 1 should declare Foo");
            thread::sleep(Duration::from_millis(100));
        });

        let lock2 = lock.clone();
        let handle2 = thread::spawn(move || {
            let _d2 = lock2.declare(&[ResourceType::Foo]).expect("Thread 2 should declare Bar");
            thread::sleep(Duration::from_millis(100));
        });

        handle1.join().expect("Thread 1 panicked");
        handle2.join().expect("Thread 2 panicked");

        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(200), "Elapsed: {:?}", elapsed);
        assert!(elapsed <= Duration::from_millis(220), "Elapsed: {:?}", elapsed);
    }

    #[test]
    fn test_lock_without_declaration_fails() {
        let lock = DeclarativeLock::<ResourceType>::new();
        let locker = DeclarativeLocker::new(&lock, ResourceType::Bar, 100);
        let result = locker.lock();
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), LockError::NotDeclared);
    }

    #[test]
    fn test_double_lock_fails() {
        let lock = DeclarativeLock::<ResourceType>::new();
        let _guard = lock.declare(&[ResourceType::Foo]).unwrap();
        let locker = DeclarativeLocker::new(&lock, ResourceType::Foo, 1);

        let g1 = locker.lock().unwrap();
        let g2 = locker.lock();
        assert!(g2.is_err());
        assert_eq!(g2.unwrap_err(), LockError::AlreadyLocked);
        drop(g1);

        // After dropping, should be able to lock again
        let g3 = locker.lock();
        assert!(g3.is_ok());
    }

    #[test]
    fn test_multithreaded_declaration_and_locking() {
        let lock = DeclarativeLock::<ResourceType>::new();
        let locker = DeclarativeLocker::new(&lock, ResourceType::Bar, 999);

        let handle = {
            let lock = lock.clone();
            let locker = locker.clone();
            thread::spawn(move || {
                let guard = lock.declare(&[ResourceType::Bar]).unwrap();
                let g = locker.lock().unwrap();
                assert_eq!(*g, 999);
                drop(g);
                drop(guard);
            })
        };

        handle.join().unwrap();

        // After thread exits, declaration should be gone
        assert!(!lock.is_declared(&ResourceType::Bar));
    }

    #[test]
    fn test_declare_conflict_waits() {
        use std::sync::{Arc, Barrier};
        let lock = DeclarativeLock::<ResourceType>::new();
        let barrier = Arc::new(Barrier::new(2));

        let lock1 = lock.clone();
        let barrier1 = Arc::clone(&barrier);
        let t1 = thread::spawn(move || {
            let _guard = lock1.declare(&[ResourceType::Foo]).unwrap();
            barrier1.wait(); // Let t2 try to declare
            thread::sleep(Duration::from_millis(200));
            // guard dropped here
        });

        let lock2 = lock.clone();
        let barrier2 = Arc::clone(&barrier);
        let t2 = thread::spawn(move || {
            barrier2.wait();
            let guard = lock2.declare(&[ResourceType::Foo]).unwrap();
            assert!(guard.is_declared(&ResourceType::Foo));
        });

        t1.join().unwrap();
        t2.join().unwrap();
    }
}
