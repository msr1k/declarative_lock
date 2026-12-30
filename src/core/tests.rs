use super::{Core, Resource};
use crate::common::run_with_timeout;
use std::{sync::mpsc, thread};

#[test]
fn released_ids_are_removed() {
    let manager = Core::new();
    for id in 0..32 {
        let _declaration = manager.declare(&[id]).unwrap();
        let locker = Resource::new(&manager, id, ());
        drop(locker.lock().unwrap());
        let entries = manager.declared.lock().unwrap();
        assert!(entries[&thread::current().id()].locked.is_empty());
    }
    assert!(manager.declared.lock().unwrap().is_empty());
}

#[test]
fn waiting_declaration_does_not_reserve_partial_set() {
    run_with_timeout(|| {
        let lock = Core::new();
        let (notify, waiting) = mpsc::channel();
        lock.waiting.set(notify).unwrap();
        let first = lock.declare(&[1]).unwrap();

        thread::scope(|scope| {
            let both = scope.spawn(|| {
                let guard = lock.declare(&[2, 1]).unwrap();
                assert!(guard.is_declared(&2));
                assert!(guard.is_declared(&1));
            });
            assert_eq!(waiting.recv().unwrap(), both.thread().id());

            // ID 2 must remain available while the first thread still holds ID 1.
            scope
                .spawn(|| {
                    let second = lock.declare(&[2]).unwrap();
                    assert!(second.is_declared(&2));
                })
                .join()
                .unwrap();

            drop(first);
            both.join().unwrap();
        });
    });
}

#[test]
fn conflicting_declaration_waits_for_release() {
    run_with_timeout(|| {
        let lock = Core::new();
        let (notify, waiting) = mpsc::channel();
        lock.waiting.set(notify).unwrap();
        let first = lock.declare(&[1]).unwrap();

        thread::scope(|scope| {
            let second = scope.spawn(|| {
                let guard = lock.declare(&[1]).unwrap();
                assert!(guard.is_declared(&1));
            });
            let waiter = waiting.recv().unwrap();
            assert_eq!(waiter, second.thread().id());
            assert!(!lock.declared.lock().unwrap().contains_key(&waiter));
            drop(first);
            second.join().unwrap();
        });
    });
}

#[test]
fn early_drop_keeps_even_unused_ids_reserved_until_the_last_unlock() {
    run_with_timeout(|| {
        let manager = Core::new();
        let first = Resource::new(&manager, 1, ());
        let second = Resource::new(&manager, 2, ());
        let declaration = manager.declare(&[1, 2, 3]).unwrap();
        let a = first.lock().unwrap();
        let b = second.lock().unwrap();
        drop(declaration);
        drop(a);

        let (notify, waiting) = mpsc::channel();
        manager.waiting.set(notify).unwrap();
        thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _unrelated = manager.declare(&[4]).unwrap();
                })
                .join()
                .unwrap();
            let waiter = scope.spawn(|| {
                let next = manager.declare(&[3]).unwrap();
                assert!(next.is_declared(&3));
            });
            assert_eq!(waiting.recv().unwrap(), waiter.thread().id());
            drop(b);
            waiter.join().unwrap();
        });
    });
}

#[test]
fn guards_can_release_a_reservation_after_mutex_poisoning() {
    let manager = Core::new();
    let resource = Resource::new(&manager, 1, ());
    let declaration = manager.declare(&[1]).unwrap();
    let guard = resource.lock().unwrap();
    let panic = std::panic::catch_unwind(|| {
        let _entries = manager.declared.lock().unwrap();
        panic!("lookup failed");
    });
    assert!(panic.is_err());

    drop(declaration);
    drop(guard);
    assert!(manager.declared.lock().unwrap_err().into_inner().is_empty());
}
