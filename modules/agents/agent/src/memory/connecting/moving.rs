//! A session kept on its owner's current service ([`relay`]): a change
//! to the agents served starts another service beside the one a session
//! is on, and each session moves to it at its next message, or within
//! [`LOOKS`] if it says nothing, so the old one ends soon after.

use std::io::{BufRead, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// How often a session with nothing to say looks at which service is
/// current.
const LOOKS: Duration = Duration::from_secs(5);

/// A session's connection to one service, welcomed: where its messages
/// go, and its answers.
pub(super) struct Leg {
    pub(super) to: UnixStream,
    pub(super) from: std::io::BufReader<UnixStream>,
}

/// What a relay's threads tell the session.
enum Event {
    /// The leg numbered so is the one messages go to now.
    Moved(usize),
    /// The leg numbered so said its last answer.
    Ended(usize),
}

/// Each message of `input`, a line, written to the service of the
/// generation `now` says is current when it's sent, or was when it last
/// looked with nothing to send, and every answer of
/// every service it went to written to `output`, until the service
/// messages go to ends. `first` is the leg to generation `generation`;
/// `open` welcomes the session on another's. A generation `open` can't
/// reach keeps the session where it is, and isn't tried again. A leg
/// left is told no more comes, so its service answers what it was sent
/// and then may end.
pub(super) fn relay(
    input: impl BufRead + Send + 'static,
    output: impl Write + Send + 'static,
    generation: String,
    first: Leg,
    now: impl FnMut() -> anyhow::Result<String> + Send + 'static,
    open: impl FnMut(&str) -> anyhow::Result<Leg> + Send + 'static,
) -> anyhow::Result<()> {
    let output = Arc::new(Mutex::new(output));
    let (said, events) = mpsc::channel();
    answers(0, first.from, output.clone(), said.clone());
    {
        let output = output.clone();
        let said = said.clone();
        std::thread::spawn(move || {
            messages(input, generation, first.to, now, open, output, said);
        });
    }
    drop(said);
    let (mut current, mut open_legs, mut ended) = (0, 1usize, false);
    for event in events {
        match event {
            Event::Moved(leg) => {
                current = leg;
                open_legs += 1;
            }
            Event::Ended(leg) => {
                open_legs -= 1;
                ended |= leg == current;
            }
        }
        if ended && open_legs == 0 {
            break;
        }
    }
    Ok(())
}

/// [`relay`]'s messages, each to the current generation's service.
fn messages<O: Write + Send + 'static>(
    input: impl BufRead + Send + 'static,
    mut generation: String,
    mut to: UnixStream,
    mut now: impl FnMut() -> anyhow::Result<String>,
    mut open: impl FnMut(&str) -> anyhow::Result<Leg>,
    output: Arc<Mutex<O>>,
    said: mpsc::Sender<Event>,
) {
    let (mut legs, mut tried) = (0, None::<String>);
    let lines = lines(input);
    loop {
        let message = match lines.recv_timeout(LOOKS) {
            Ok(message) => Some(message),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Ok(current) = now()
            && current != generation
            && tried.as_ref() != Some(&current)
        {
            match open(&current) {
                Ok(leg) => {
                    legs += 1;
                    // Said before its answers can end it.
                    link_format::Reported::reported(
                        said.send(Event::Moved(legs)),
                        "say memory's session moved",
                    );
                    answers(legs, leg.from, output.clone(), said.clone());
                    let left = std::mem::replace(&mut to, leg.to);
                    link_format::Reported::reported(
                        left.shutdown(std::net::Shutdown::Write),
                        "close the session it left",
                    );
                    generation = current;
                }
                Err(_) => tried = Some(current),
            }
        }
        if let Some(message) = message
            && to.write_all(&message).and_then(|()| to.flush()).is_err()
        {
            break;
        }
    }
    link_format::Reported::reported(
        to.shutdown(std::net::Shutdown::Write),
        "close memory's session",
    );
}

/// Each line of `input`, one read ahead, until it ends.
fn lines(mut input: impl BufRead + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (read, lines) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        loop {
            let mut line = Vec::new();
            if !matches!(input.read_until(b'\n', &mut line), Ok(n) if n > 0)
                || read.send(line).is_err()
            {
                break;
            }
        }
    });
    lines
}

/// Leg `leg`'s answers, each a line, written to `output` whole, so no
/// two services' answers interleave, until its service closes it.
fn answers<O: Write + Send + 'static>(
    leg: usize,
    mut from: impl BufRead + Send + 'static,
    output: Arc<Mutex<O>>,
    said: mpsc::Sender<Event>,
) {
    std::thread::spawn(move || {
        loop {
            let mut answer = Vec::new();
            if !matches!(from.read_until(b'\n', &mut answer), Ok(n) if n > 0) {
                break;
            }
            let Ok(mut output) = output.lock() else {
                break;
            };
            if output
                .write_all(&answer)
                .and_then(|()| output.flush())
                .is_err()
            {
                break;
            }
        }
        link_format::Reported::reported(said.send(Event::Ended(leg)), "say memory's session ended");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Read};

    /// How long a quiet session may take to leave a service.
    const LEFT: Duration = Duration::from_secs(20);

    /// A stand-in service of `generation`: each message it reads is
    /// answered `<generation> <message>`, until its session says no more
    /// comes; then it closes the session, and tells how many it answered.
    fn service(generation: &'static str) -> (Leg, std::thread::JoinHandle<usize>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let answered = std::thread::spawn(move || {
            let mut answering = theirs.try_clone().unwrap();
            let mut answered = 0;
            for message in BufReader::new(theirs).lines() {
                let message = message.unwrap();
                writeln!(answering, "{generation} {message}").unwrap();
                answered += 1;
            }
            answered
        });
        let leg = Leg {
            to: ours.try_clone().unwrap(),
            from: BufReader::new(ours),
        };
        (leg, answered)
    }

    /// What a relay wrote, kept for the test to read once it ends.
    #[derive(Clone, Default)]
    struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A session on generation g1 whose agents change after its first
    /// message moves to g2's service for the rest, and leaves g1's, which
    /// answered what it was sent and so may end: one service, not one
    /// per change, once every session has spoken again.
    #[test]
    fn a_session_moves_to_the_service_of_the_agents_served_now() {
        let (first, g1) = service("g1");
        let (next, g2) = service("g2");
        let mut next = Some(next);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut generations = ["g1", "g2", "g2"].into_iter();
        let kept = Kept::default();
        relay(
            "one\ntwo\nthree\n".as_bytes(),
            kept.clone(),
            "g1".into(),
            first,
            move || Ok(generations.next().unwrap_or("g2").to_string()),
            {
                let asked = asked.clone();
                move |generation| {
                    asked.lock().unwrap().push(generation.to_string());
                    next.take().ok_or_else(|| anyhow::anyhow!("opened twice"))
                }
            },
        )
        .unwrap();
        assert_eq!(*asked.lock().unwrap(), ["g2"]);
        assert_eq!(g1.join().unwrap(), 1, "g1's service wasn't left");
        assert_eq!(g2.join().unwrap(), 2);
        let mut said = String::new();
        kept.0
            .lock()
            .unwrap()
            .as_slice()
            .read_to_string(&mut said)
            .unwrap();
        let mut said: Vec<&str> = said.lines().collect();
        said.sort_unstable();
        assert_eq!(said, ["g1 one", "g2 three", "g2 two"]);
    }

    /// A session that says nothing more moves too, and once: the service it
    /// left ends without waiting for its next message.
    #[test]
    fn a_quiet_session_moves_to_the_service_of_the_agents_served_now() {
        let (first, g1) = service("g1");
        let (next, g2) = service("g2");
        let mut next = Some(next);
        let (input, mut typed) = std::io::pipe().unwrap();
        let kept = Kept::default();
        let mut generations = ["g1"].into_iter();
        let session = {
            let kept = kept.clone();
            std::thread::spawn(move || {
                relay(
                    BufReader::new(input),
                    kept,
                    "g1".into(),
                    first,
                    move || Ok(generations.next().unwrap_or("g2").to_string()),
                    move |_: &str| next.take().ok_or_else(|| anyhow::anyhow!("opened twice")),
                )
            })
        };
        typed.write_all(b"one\n").unwrap();
        link_test_kit::eventually("the first service to be left", LEFT, || g1.is_finished());
        assert_eq!(g1.join().unwrap(), 1);
        typed.write_all(b"two\n").unwrap();
        drop(typed);
        session.join().unwrap().unwrap();
        assert_eq!(g2.join().unwrap(), 1);
        let said = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert_eq!(said, "g1 one\ng2 two\n");
    }

    /// A generation whose service can't be reached keeps the session on
    /// the one it's on, and isn't tried again at each message.
    #[test]
    fn a_session_stays_where_it_is_when_the_next_service_cant_be_reached() {
        let (first, g1) = service("g1");
        let tries = Arc::new(Mutex::new(0));
        let kept = Kept::default();
        relay(
            "one\ntwo\n".as_bytes(),
            kept.clone(),
            "g1".into(),
            first,
            || Ok("g2".to_string()),
            {
                let tries = tries.clone();
                move |_: &str| {
                    *tries.lock().unwrap() += 1;
                    Err(anyhow::anyhow!("not reached"))
                }
            },
        )
        .unwrap();
        assert_eq!(*tries.lock().unwrap(), 1);
        assert_eq!(g1.join().unwrap(), 2);
        let said = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert_eq!(said, "g1 one\ng1 two\n");
    }
}
