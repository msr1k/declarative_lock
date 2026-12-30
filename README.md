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

## Examples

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

### Implicit API with multiple resources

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

### Strict API with an explicit declaration

Use `StrictDeclarativeLock` when you want the compiler to check that the
declaration stays alive while you hold a lock. Pass the declaration to each
helper that locks a resource.

```rust
use declarative_lock::{StrictDeclarationGuard, StrictDeclarativeLock, StrictDeclarativeLocker};

fn increment(counter: &StrictDeclarativeLocker<u8, u32>, declaration: &StrictDeclarationGuard<u8>) {
    *counter.lock(declaration).unwrap() += 1;
}

let manager = StrictDeclarativeLock::new();
let counter = StrictDeclarativeLocker::new(&manager, 1, 0);
let declaration = manager.declare(&[1]).unwrap();
increment(&counter, &declaration);
let value = counter.lock(&declaration).unwrap();
assert_eq!(*value, 1);
```

A `StrictLockGuard` borrows both the locker and the declaration. Rust rejects
calls that omit the declaration or pass an implicit API guard. At runtime,
`lock(&declaration)` returns `LockError::NotDeclared` if the declaration comes
from another manager or omits the ID. A clone of the same manager is valid.
Both APIs check the declaration first. With a valid declaration for the ID,
a second lock attempt returns `LockError::AlreadyLocked`.

## Safety

- Each thread can hold one declaration per manager. Clones share the same manager.
- Resources cannot be locked unless declared by the current thread.
- Double-locking and conflicting declarations are prevented at runtime.
- Separate managers and external waits can still form cycles. The manager does not guarantee a fair waiting order.

### Dropping an implicit declaration before its locks

Dropping the declaration immediately ends permission to acquire new locks.
Existing locks remain usable. The manager keeps **all IDs in the declaration**
reserved until the last lock is released, including IDs you never locked.
Other threads can still declare disjoint IDs.

If `declare()` returns `DeclareError::AlreadyDeclared`, check for a declaration
or a lock guard still held by this thread on the same manager. Drop the remaining
guards before declaring again, even if the new IDs are disjoint.

```rust
use declarative_lock::{DeclarativeLock, DeclarativeLocker, DeclareError, LockError};

let manager = DeclarativeLock::new();
let counter = DeclarativeLocker::new(&manager, 1, 0);
let declaration = manager.declare(&[1, 2]).unwrap();
let mut guard = counter.lock().unwrap();
drop(declaration);

assert!(!manager.is_declared(&1));
assert_eq!(counter.lock().unwrap_err(), LockError::NotDeclared);
assert_eq!(manager.declare(&[3]).unwrap_err(), DeclareError::AlreadyDeclared);
*guard += 1;
drop(guard); // Releases the reservations for both 1 and 2.
let _next = manager.declare(&[3]).unwrap();
```

## Changelog

- v0.1.0 (2025/11/27)

    Initial Version

## License

MIT
