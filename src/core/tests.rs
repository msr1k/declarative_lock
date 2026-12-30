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
    }
    assert!(manager.locked.lock().unwrap().is_empty());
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
