# declarative_lock

A thread-aware resource locking manager for Rust.

## Overview

`declarative_lock` enforces **declaration-before-locking** for resources.
By requiring threads to declare all the resources they intend to lock up front,
the crate prevents deadlocks caused by lock acquisition order within a single
manager and detects double-locking at runtime.

## Features

- **Deadlock Prevention by Design**
  - Threads must declare all resources they will lock before locking begins.
  - The manager blocks conflicting declarations so that no two threads can hold overlapping declarations simultaneously.
  - A waiting thread reserves none of the requested resources until all are available. This prevents circular waits even when threads lock resources in different orders.
  - Double-locking of the same resource in the same thread is detected and prevented.

- **Separation of Resource Identity and Instance**
  - The crate separates the resource's identifier (used for declaration and locking) from its actual instance.
  - Multiple resource instances can share the same identifier, even if they have different types.
  - For example, if a database client and a cache depend on the same underlying resource, you can assign them the same identifier.
    This lets you manage each instance independently while ensuring mutual exclusion across both lockers.

## Example

### Sharing an identifier across different types

```rust
use declarative_lock::{DeclarativeLock, DeclarativeLocker, LockError};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ResourceType {
    Database,
}

let lock = DeclarativeLock::<ResourceType>::new();
let db_instance = String::from("primary");
let cache_instance = vec![1, 2, 3];

let db_locker = DeclarativeLocker::new(&lock, ResourceType::Database, db_instance);
let cache_locker = DeclarativeLocker::new(&lock, ResourceType::Database, cache_instance);

let guard = lock.declare(&[ResourceType::Database]).unwrap();
let db_guard = db_locker.lock().unwrap();
assert_eq!(cache_locker.lock().unwrap_err(), LockError::AlreadyLocked);
drop(db_guard);

// The same declaration now allows access through the other locker.
let cache_guard = cache_locker.lock().unwrap();
assert_eq!(cache_guard.len(), 3);
drop(cache_guard);
drop(guard);
```

### Locking multiple resources in any order

The set of identifiers can depend on runtime input. Helpers on the same thread
can call `lock()` without receiving the declaration guard.

```rust
use declarative_lock::{DeclarativeLock, DeclarativeLocker};

let manager = DeclarativeLock::new();
let balance = DeclarativeLocker::new(&manager, "balance", 100);
let log = DeclarativeLocker::new(&manager, "log", Vec::new());

let _declaration = manager.declare(&["balance", "log"]).unwrap();
let mut entries = log.lock().unwrap();
let mut amount = balance.lock().unwrap();
*amount -= 10;
entries.push(*amount);
assert_eq!(entries.as_slice(), &[90]);
```

The guards drop in reverse order, so the declaration outlives both locks.

## Safety

- Each thread can hold one declaration per manager. Clones share the same manager.
- Resources cannot be locked unless declared by the current thread.
- Double-locking and conflicting declarations are prevented at runtime.
- Keep the declaration alive until you release all locks. The manager checks the declaration when you call `lock()`. Dropping it early lets another thread reserve the ID while the original lock is still held.
- Separate managers and external waits can still form cycles. The manager does not guarantee a fair waiting order.

## Changelog

- v0.1.0 (2025/11/27)

    Initial Version

## License

MIT
