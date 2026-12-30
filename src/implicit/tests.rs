use crate::{DeclarativeLock, DeclarativeLocker, DeclareError, LockError};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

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
fn released_ids_are_removed() {
    let manager = DeclarativeLock::new();
    for id in 0..32 {
        let _declaration = manager.declare(&[id]).unwrap();
        let locker = DeclarativeLocker::new(&manager, id, ());
        drop(locker.lock().unwrap());
    }
    assert!(manager.core.is_idle());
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
    let guard1 = lock
        .declare(&[ResourceType::Foo])
        .expect("First declaration should succeed");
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
        lock.core.notify_on_wait(notify);
        let first = lock.declare(&[Foo]).unwrap();

        thread::scope(|scope| {
            let both = scope.spawn(|| {
                let guard = lock.declare(&[Bar, Foo]).unwrap();
                assert!(guard.is_declared(&Bar));
                assert!(guard.is_declared(&Foo));
            });
            assert_eq!(waiting.recv().unwrap(), both.thread().id());

            // Bar must remain available while the first thread still holds Foo.
            scope
                .spawn(|| {
                    let bar = lock.declare(&[Bar]).unwrap();
                    assert!(bar.is_declared(&Bar));
                })
                .join()
                .unwrap();

            drop(first);
            both.join().unwrap();
        });
    });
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
fn conflicting_declaration_waits_for_release() {
    run_with_timeout(|| {
        let lock = DeclarativeLock::new();
        let (notify, waiting) = mpsc::channel();
        lock.core.notify_on_wait(notify);
        let first = lock.declare(&[ResourceType::Foo]).unwrap();

        thread::scope(|scope| {
            let second = scope.spawn(|| {
                let guard = lock.declare(&[ResourceType::Foo]).unwrap();
                assert!(guard.is_declared(&ResourceType::Foo));
            });
            let waiter = waiting.recv().unwrap();
            assert_eq!(waiter, second.thread().id());
            assert!(!lock.core.has_declaration(waiter));
            drop(first);
            second.join().unwrap();
        });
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
