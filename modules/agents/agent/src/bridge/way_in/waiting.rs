//! Waiting on a harness that doesn't answer yet: how long, and since when.

use std::io::Write;
use std::time::{Duration, Instant};

/// The first and longest wait before asking a harness that didn't answer
/// again.
pub(in crate::bridge) const RETRY_FIRST: Duration = Duration::from_secs(2);

/// How long a harness may not answer before the bridge says so: a
/// harness starting (Link Harness in a second, DeepSeek's in several)
/// isn't an error, and a first start would otherwise print one.
const QUIET: Duration = Duration::from_secs(30);

/// Since when asking the harness has failed, without an answer between.
#[derive(Default)]
pub(in crate::bridge) struct Failing {
    since: Option<Instant>,
}

impl Failing {
    /// Another failure at `now`: how long it has failed, if that's long
    /// enough ([`QUIET`]) to say.
    pub(in crate::bridge) fn failed(&mut self, now: Instant) -> Option<Duration> {
        let since = *self.since.get_or_insert(now);
        let for_ = now.saturating_duration_since(since);
        (for_ >= QUIET).then_some(for_)
    }
}
pub(in crate::bridge) const RETRY_MOST: Duration = Duration::from_secs(60);

/// How long a connection to a harness is held before it's asked again
/// for what it finished that nobody took.
pub(in crate::bridge) const ASK_AGAIN: Duration = Duration::from_secs(30);

/// What came of holding a connection to a harness.
pub(super) enum Held {
    /// Nothing answers: it's down, or starting.
    Down,
    /// It answered, then ended the connection.
    Ended,
    /// It answered, and still held it after the while given.
    Up,
}

/// A connection to the harness on `port`, held until it ends it, it
/// stops, or `within` has passed.
pub(super) fn held(port: u16, within: Duration) -> Held {
    use std::io::Read;
    let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else {
        return Held::Down;
    };
    let host = format!("HEAD / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    if stream.write_all(host.as_bytes()).is_err() {
        return Held::Down;
    }
    let mut buffer = [0u8; 1024];
    // Its answer, then whatever ends: nothing, unless it's a harness.
    match stream.read(&mut buffer) {
        Ok(0) | Err(_) => Held::Down,
        Ok(_) => {
            let until = Instant::now() + within;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
                    return Held::Up;
                }
                match stream.read(&mut buffer) {
                    Ok(n) if n > 0 => {}
                    Ok(_) => return Held::Ended,
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        return Held::Up;
                    }
                    Err(_) => return Held::Ended,
                }
            }
        }
    }
}
