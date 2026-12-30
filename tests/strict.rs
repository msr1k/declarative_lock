mod common;

use common::run_with_timeout;
use declarative_lock::{DeclareError, LockError, StrictDeclarativeLock, StrictDeclarativeLocker};

#[test]
fn cloned_manager_can_declare_multiple_ids_for_one_scope() {
    let manager = StrictDeclarativeLock::new();
    let balance = StrictDeclarativeLocker::new(&manager, "balance", 100);
    let log = StrictDeclarativeLocker::new(&manager, "log", Vec::new());

    let declaration = manager.clone().declare(&["balance", "log"]).unwrap();
    let mut entries = log.lock(&declaration).unwrap();
    let mut amount = balance.lock(&declaration).unwrap();
    *amount -= 10;
    entries.push(*amount);
    assert_eq!(*entries, [90]);
}

#[test]
fn matching_id_in_another_manager_does_not_authorize_access() {
    let manager = StrictDeclarativeLock::new();
    let other = StrictDeclarativeLock::new();
    let locker = StrictDeclarativeLocker::new(&manager, 1, ());
    let local = manager.declare(&[1]).unwrap();
    let foreign = other.declare(&[1]).unwrap();

    assert_eq!(locker.lock(&foreign).unwrap_err(), LockError::NotDeclared);
    drop(locker.lock(&local).unwrap());
}

#[test]
fn undeclared_id_is_rejected() {
    let manager = StrictDeclarativeLock::new();
    let locker = StrictDeclarativeLocker::new(&manager, 2, ());
    let declaration = manager.declare(&[1]).unwrap();

    assert_eq!(
        locker.lock(&declaration).unwrap_err(),
        LockError::NotDeclared
    );
}

#[test]
fn same_id_is_exclusive_across_types_until_release() {
    let manager = StrictDeclarativeLock::new();
    let first = StrictDeclarativeLocker::new(&manager, 1, 42);
    let second = StrictDeclarativeLocker::new(&manager, 1, "ready");
    let declaration = manager.declare(&[1]).unwrap();

    let guard = first.lock(&declaration).unwrap();
    assert_eq!(
        second.lock(&declaration).unwrap_err(),
        LockError::AlreadyLocked
    );
    drop(guard);
    assert_eq!(*second.lock(&declaration).unwrap(), "ready");
}

#[test]
fn declaration_membership_ends_on_drop() {
    let manager = StrictDeclarativeLock::new();
    let declaration = manager.declare(&[1]).unwrap();
    assert!(manager.is_declared(&1));
    assert!(declaration.is_declared(&1));
    assert!(!manager.is_declared(&2));
    assert!(!declaration.is_declared(&2));
    drop(declaration);
    assert!(!manager.is_declared(&1));
    let next = manager.declare(&[1]).unwrap();
    assert!(next.is_declared(&1));
}

#[test]
fn additional_declaration_fails_even_for_disjoint_ids() {
    let manager = StrictDeclarativeLock::new();
    let _first = manager.declare(&[1]).unwrap();
    assert_eq!(
        manager.clone().declare(&[2]).unwrap_err(),
        DeclareError::AlreadyDeclared
    );
}

#[test]
fn conflicting_declaration_sees_the_previous_owners_update() {
    run_with_timeout(|| {
        let manager = StrictDeclarativeLock::new();
        let locker = StrictDeclarativeLocker::new(&manager, 1, 0);
        let first = manager.declare(&[1]).unwrap();
        let (ready, started) = std::sync::mpsc::sync_channel(0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(!manager.is_declared(&1));
                ready.send(()).unwrap();
                let second = manager.declare(&[1]).unwrap();
                assert_eq!(*locker.lock(&second).unwrap(), 42);
            });
            started.recv().unwrap();
            *locker.lock(&first).unwrap() = 42;
            drop(first);
        });
    });
}
