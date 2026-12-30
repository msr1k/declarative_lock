use declarative_lock::{LockError, StrictDeclarativeLock, StrictDeclarativeLocker};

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
