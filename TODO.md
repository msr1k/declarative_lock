# TODO: Reservation conflict checks

- [x] Measure how the number of threads holding reservations and the number of requested IDs affect conflict checks.
- [x] Compare the current scan with a prototype that maps each reserved ID to its owning thread.
- [ ] Decide whether to adopt the owner index after measuring concurrent requests, time spent waiting for conflicting reservations, and memory use.

## Findings

The current scan was faster with zero or one thread holding reservations.
At four threads, the ranges overlapped for every request size. The owner
index was faster at 16 and 64 threads. With 64 threads and 32 requested IDs,
it reduced the median time to declare and release from 52.076 µs to 4.170 µs
(about 12.5× faster).

When no IDs overlap, [the current check](src/core.rs) searches every thread's
reservation for each requested ID. With 64 threads and 32 IDs, that takes
2,048 lookups. The prototype checks a shared `HashMap<ID, ThreadId>` up to
32 times, but must also update it when reserving and releasing IDs.

Isolated checks confirmed that the scan dominates at higher thread counts.
For eight nonconflicting IDs, the median check time rose from 0.273 µs at
one thread to 13.241 µs at 64 threads. The index took 0.183 µs and 0.211 µs,
respectively. With one overlapping ID, both checks stopped at the first match,
so the timing varied with iteration order. These checks ran separately with
the mutex already held and excluded waiting time.

## Declaration and release times

Each cell shows the median time per operation in microseconds, with the
minimum and maximum in parentheses. The timings include index updates.

| Threads holding reservations | Requested IDs | Current scan (µs) | Owner index (µs) |
|---:|---:|---:|---:|
| 0 | 1 | 0.379 (0.371–0.403) | 0.456 (0.439–0.481) |
| 0 | 8 | 0.657 (0.634–0.931) | 1.169 (1.159–1.257) |
| 0 | 32 | 1.342 (1.318–1.476) | 3.396 (3.372–3.720) |
| 1 | 1 | 0.432 (0.417–0.462) | 0.497 (0.478–0.519) |
| 1 | 8 | 0.927 (0.873–1.034) | 1.383 (1.333–1.446) |
| 1 | 32 | 2.209 (2.117–2.357) | 4.132 (4.075–4.419) |
| 4 | 1 | 0.497 (0.489–0.595) | 0.482 (0.475–0.515) |
| 4 | 8 | 1.477 (1.452–1.556) | 1.399 (1.371–1.577) |
| 4 | 32 | 4.391 (4.321–4.793) | 4.213 (4.054–4.831) |
| 16 | 1 | 0.787 (0.765–0.828) | 0.483 (0.474–0.488) |
| 16 | 8 | 3.703 (3.654–3.904) | 1.374 (1.336–1.543) |
| 16 | 32 | 13.965 (13.291–14.231) | 4.406 (4.169–4.614) |
| 64 | 1 | 1.977 (1.947–2.029) | 0.480 (0.473–0.508) |
| 64 | 8 | 13.255 (13.010–14.501) | 1.360 (1.334–1.500) |
| 64 | 32 | 52.076 (51.194–53.126) | 4.170 (4.038–4.444) |

## Benchmark conditions

- Baseline commit `8a6b471`, rustc 1.95.0, `-C opt-level=3`, Darwin x86_64, four logical CPUs.
- Each holder reserved eight distinct `u64` IDs and waited at a barrier. One other thread repeatedly called `Core::declare` with disjoint IDs and dropped the guard. Thread startup and barrier synchronization were outside the timed region.
- Nine runs per implementation, alternating which ran first. All benchmark checks passed. The prototype also passed all 36 tests.

The prototype duplicates IDs while holding the manager mutex. Before adopting
it for generic IDs, move user-defined `Clone` calls outside the mutex and
verify that the index retains every ID until the declaration and its last
lock have both been dropped.
