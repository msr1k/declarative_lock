use std::{sync::mpsc, thread, time::Duration};

// Bound blocking declarations and joins without measuring scheduler latency.
pub fn run_with_timeout(test: impl FnOnce() + Send + 'static) {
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
