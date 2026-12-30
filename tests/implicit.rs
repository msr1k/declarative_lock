mod common;

use common::run_with_timeout;
use declarative_lock::{DeclarativeLock, DeclarativeLocker, DeclareError, LockError};
use std::thread;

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
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = broken.lock().unwrap();
            panic!("poison resource");
        })
        .is_err()
    );

    assert_eq!(broken.lock().unwrap_err(), LockError::LockFailed);
    assert_eq!(*healthy.lock().unwrap(), "ok");
    assert_eq!(broken.lock().unwrap_err(), LockError::LockFailed);
}

#[test]
fn test_declaration_and_locking() {
    let lock = DeclarativeLock::<ResourceType>::new();

    // Declare Foo for this thread
    let guard = lock
        .declare(&[ResourceType::Foo])
        .expect("Declaration failed");
    assert!(guard.is_declared(&ResourceType::Foo));
    assert!(lock.is_declared(&ResourceType::Foo));

    // Locker for Foo
    let locker = DeclarativeLocker::new(&lock, ResourceType::Foo, 42);
    let lock_guard = locker.lock().expect("Lock failed");
    assert_eq!(*lock_guard, 42);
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
    let guard1 = lock
        .declare(&[ResourceType::Foo])
        .expect("First declaration should succeed");
    let result = lock.declare(&[ResourceType::Foo]);
    assert!(result.is_err());
    assert_eq!(result.unwrap_err(), DeclareError::AlreadyDeclared);
    drop(guard1);
}

#[test]
fn disjoint_declarations_can_overlap() {
    run_with_timeout(|| {
        let lock = DeclarativeLock::new();
        let foo = lock.declare(&[ResourceType::Foo]).unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                let bar = lock.declare(&[ResourceType::Bar]).unwrap();
                assert!(bar.is_declared(&ResourceType::Bar));
            });
        });
        assert!(foo.is_declared(&ResourceType::Foo));
    });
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
fn parent_can_redeclare_after_child_exits() {
    run_with_timeout(|| {
        let lock = DeclarativeLock::new();
        let locker = DeclarativeLocker::new(&lock, ResourceType::Bar, 999);

        thread::scope(|scope| {
            scope.spawn(|| {
                let _declaration = lock.declare(&[ResourceType::Bar]).unwrap();
                *locker.lock().unwrap() += 1;
            });
        });

        let _declaration = lock.declare(&[ResourceType::Bar]).unwrap();
        assert_eq!(*locker.lock().unwrap(), 1000);
    });
}

#[test]
fn early_drop_ends_access_but_redeclaration_requires_the_last_unlock() {
    let manager = DeclarativeLock::new();
    let first = DeclarativeLocker::new(&manager, 1, 0);
    let second = DeclarativeLocker::new(&manager, 2, ());
    let unused = DeclarativeLocker::new(&manager, 3, ());
    let declaration = manager.declare(&[1, 2, 3]).unwrap();
    let mut a = first.lock().unwrap();
    let b = second.lock().unwrap();

    drop(declaration);
    assert!(!manager.is_declared(&1));
    assert!(!manager.is_declared(&3));
    assert_eq!(first.lock().unwrap_err(), LockError::NotDeclared);
    assert_eq!(unused.lock().unwrap_err(), LockError::NotDeclared);
    *a += 1;
    drop(b);
    assert_eq!(
        manager.clone().declare(&[4]).unwrap_err(),
        DeclareError::AlreadyDeclared
    );

    drop(a);
    let _next = manager.declare(&[1]).unwrap();
    assert_eq!(*first.lock().unwrap(), 1);
}

#[test]
fn guard_remains_unwind_safe_for_ids_with_interior_mutability() {
    #[derive(Clone, Debug, Eq, PartialEq)]
    struct Id(std::cell::Cell<u32>);

    impl std::hash::Hash for Id {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.0.get().hash(state);
        }
    }

    fn assert_unwind_safe<T: std::panic::UnwindSafe>() {}
    assert_unwind_safe::<declarative_lock::LockGuard<'static, Id, ()>>();
}

#[test]
fn clone_panics_do_not_poison_the_manager() {
    thread_local! {
        static FAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    #[derive(Debug, Eq, Hash, PartialEq)]
    struct Id;

    impl Clone for Id {
        fn clone(&self) -> Self {
            assert!(!FAIL.get(), "ID clone failed");
            Id
        }
    }

    let manager = DeclarativeLock::new();
    let locker = DeclarativeLocker::new(&manager, Id, 42);
    let declaration = manager.declare(&[Id]).unwrap();
    FAIL.set(true);
    assert_eq!(*locker.lock().unwrap(), 42);
    assert_eq!(
        manager.declare(&[Id]).unwrap_err(),
        DeclareError::AlreadyDeclared
    );
    drop(declaration);

    assert!(std::panic::catch_unwind(|| manager.declare(&[Id])).is_err());
    FAIL.set(false);
    let _next = manager.declare(&[Id]).unwrap();
    assert_eq!(*locker.lock().unwrap(), 42);
}

#[test]
fn duplicate_ids_share_a_lock_without_affecting_other_ids() {
    let manager = DeclarativeLock::new();
    let first = DeclarativeLocker::new(&manager, 1, ());
    let second = DeclarativeLocker::new(&manager, 2, ());
    let _declaration = manager.declare(&[1, 1, 2]).unwrap();
    let _a = first.lock().unwrap();
    let _b = second.lock().unwrap();
    assert_eq!(first.lock().unwrap_err(), LockError::AlreadyLocked);
}
