# declarative_lock

Reserve a set of resource IDs in one call, then lock the resources in any order.
The set can depend on runtime input. Helpers on the same thread can call
`lock()` without receiving the declaration guard.

## Example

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

## Guarantees and limits

Within one manager and its clones, each thread can hold one declaration.
A conflicting request waits without reserving any of the requested IDs.
This prevents circular waits caused by acquiring those resources in different
orders. Disjoint declarations can proceed concurrently.

Keep the declaration alive until you release all locks. The manager checks
the declaration when you call `lock()`. Dropping it early lets another thread
reserve the ID while the original lock is still held.

Lockers of different types can share a logical ID. Within the same manager,
only one locker for that ID can hold a lock at a time. A second acquisition
under a valid declaration returns `LockError::AlreadyLocked`.

Separate managers and external waits can still form cycles. The manager
does not guarantee a fair waiting order.

## Changelog

- v0.1.0 (2025/11/27)

    Initial Version

## License

MIT
