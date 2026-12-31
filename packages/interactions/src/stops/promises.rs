//! What every [`Home`] promises, for the tests of whoever writes one.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// What every home has to do. `open` opens the same one each time, as
/// another program would.
pub fn keeps_its_word(open: &dyn Fn() -> Box<dyn Home>) {
    let soon = || Instant::now() + LOCK_WAIT;
    let (one, other) = (open(), open());
    assert!(one.is_new().unwrap());
    let (chat, second) = (File::Of(key("telegram:1")), File::Of(key("telegram:2")));
    assert_eq!(one.read(&chat).unwrap(), None);
    let writes = one.writes(soon()).unwrap();
    for bytes in [&b"1"[..], b"22"] {
        for file in [&File::Number, &chat, &second] {
            writes.write(file, bytes).unwrap();
            assert_eq!(other.read(file).unwrap().unwrap(), bytes);
        }
    }
    let listed = other.conversations().unwrap();
    assert!(listed.len() == 2 && listed.contains(&chat) && listed.contains(&second));
    writes.remove(&second).unwrap();
    writes.set_aside(&chat).unwrap();
    writes.set_aside(&File::Number).unwrap();
    assert_eq!(other.conversations().unwrap(), []);
    assert_eq!(other.read(&File::Number).unwrap(), None);
    // What was set aside says that it isn't new.
    assert!(!other.is_new().unwrap());
    // One that's held is waited for only so long.
    let late = other.writes(Instant::now()).err().unwrap();
    assert_eq!(late.kind(), std::io::ErrorKind::TimedOut);
    // One writes at a time.
    let wrote = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            let writes = other.writes(soon()).unwrap();
            assert!(wrote.load(Ordering::SeqCst), "two write at once");
            drop(writes);
        });
        std::thread::yield_now();
        writes.write(&chat, b"3").unwrap();
        wrote.store(true, Ordering::SeqCst);
        drop(writes);
        waits.join().unwrap();
    });
    // Calls go out side by side, and are waited for.
    let now = Instant::now;
    let going = (
        one.goes_out(soon()).unwrap(),
        other.goes_out(soon()).unwrap(),
    );
    assert!(!one.none_going_out(now()).unwrap());
    drop(going.0);
    assert!(!other.none_going_out(now()).unwrap());
    drop(going.1);
    assert!(one.none_going_out(now()).unwrap());
}
