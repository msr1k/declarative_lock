# declarative_lock

Declare the resource IDs you need together, then lock them in any order.
If any ID is unavailable, the thread waits without reserving any of the IDs.
This prevents deadlocks caused by lock acquisition order within one manager.

- **Implicit API** lets you call `locker.lock()` from any helper on the declaring thread.
- **Strict API** requires `locker.lock(&declaration)` so Rust checks that
  the declaration outlives the lock.

## Examples

### Sharing an identifier across different types

Give two lockers the same ID to prevent simultaneous access. For example,
a database client and a cache can share an ID even though their types differ.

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

The order of the calls to `lock()` can differ from the order of the declared IDs.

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

Pass the declaration to each helper that locks a resource.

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

### v0.2.0

- Added an opt-in Strict API. A lock guard borrows both the locker and the
  declaration, so Rust rejects dropping either while the guard is live.
- Changed implicit declarations to keep all IDs reserved until the last lock
  is released. Dropping the declaration still prevents new locks immediately.
  If you previously redeclared while holding a lock, release it first to avoid
  `DeclareError::AlreadyDeclared`.
- Fixed a leaked ID when locking a poisoned resource. Other lockers sharing
  the ID can now acquire it. The poisoned locker still returns `LockFailed`.

### v0.1.0 (2025/11/27)

Initial release.

## License

MIT
