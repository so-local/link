//! A daemon's log: a service with no person and no [`Out`](crate::Out),
//! whose stderr its service manager keeps as its log file. It logs with
//! `tracing`'s macros (`info!`, `warn!`, `error!`), and [`logs`] gives
//! every line one shape: its time in UTC, its level and its words,
//! plain, never colored.
//!
//! ```text
//! 2026-10-25T00:47:11.508Z  WARN giving the held messages: closed
//! ```

pub use tracing::{debug, error, info, warn};

/// What a layer beside a daemon's log ([`logs_beside`]) is built from:
/// a `Layer` is given every line logged, with its `Context`, over the
/// `Registry` that holds the log.
pub use tracing_subscriber::{Layer, Registry, layer::Context};

/// The crates a daemon serves or calls through, held at warnings
/// whatever `RUST_LOG` says: at `debug` they log a request's bytes,
/// credentials among them.
const HELD: &[&str] = &["hyper", "hyper_util", "h2", "reqwest", "axum"];

/// Logs this daemon's lines to stderr, from now on: at `info` and up,
/// or as `RUST_LOG` says, with [`HELD`] at warnings. Call once, at its
/// start.
pub fn logs() {
    logs_holding(&[]);
}

/// [`logs`], with the crates in `also` held at warnings too: a client a
/// daemon reaches its own services through that logs a request's bytes
/// below that, such as a database's. Call once, at its start.
pub fn logs_holding(also: &[&str]) {
    logs_beside(also, tracing_subscriber::layer::Identity::new());
}

/// [`logs_holding`], with `beside` given every line the log is: a layer
/// that does something more with them, such as counting its errors.
/// Call once, at its start.
pub fn logs_beside<L>(also: &[&str], beside: L)
where
    L: Layer<Registry> + Send + Sync + 'static,
{
    logging(also, beside);
    keeps_running();
}

/// This program keeps running, so where the map of Link's folders can't be
/// read it goes on with the last good one, said once in its log
/// ([`link_files::layout::map::go_on`]). [`logs`] calls it: a program that
/// keeps running and has no log calls it at its start.
pub fn keeps_running() {
    link_files::layout::map::go_on(|line| match tracing::dispatcher::has_been_set() {
        true => warn!("{line}"),
        false => crate::aside(crate::Note(crate::Sentence::adopt(&crate::clean(line)))),
    });
}

fn logging<L>(also: &[&str], beside: L)
where
    L: Layer<Registry> + Send + Sync + 'static,
{
    // A program whose log is set up already keeps it: its parts may each
    // ask, and the first, the program's own, is the one.
    if tracing::dispatcher::has_been_set() {
        return;
    }
    let asked = std::env::var("RUST_LOG").ok();
    let log = subscriber(std::io::stderr, asked, also, beside);
    if let Err(err) = tracing::subscriber::set_global_default(log) {
        // The log isn't set up, so the error goes where the log would.
        eprintln!("the daemon's log was set up already: {err}");
    }
}

/// The filter `asked` (`RUST_LOG`'s) makes: `info` when none or not one.
fn filter(asked: Option<String>) -> tracing_subscriber::EnvFilter {
    use tracing_subscriber::EnvFilter;
    asked
        .and_then(|asked| EnvFilter::try_new(asked).ok())
        .unwrap_or_else(|| EnvFilter::new("info"))
}

/// Whether a line may be logged at all, whatever is asked: one of
/// [`HELD`]'s or `also`'s, any module of theirs, only as a warning or
/// worse. A filter of its own, since one directive (`hyper::proto=trace`,
/// a span's) outranks another in the filter asked for.
fn holding(also: &[&str]) -> impl Fn(&tracing::Metadata<'_>) -> bool + Send + Sync + 'static {
    let held: Vec<String> = HELD.iter().chain(also).map(ToString::to_string).collect();
    move |line| {
        *line.level() <= tracing::Level::WARN
            || !held.iter().any(|name| line.target().starts_with(name))
    }
}

/// The subscriber [`logs_holding`] installs, writing to `to`, filtered as
/// `asked` says, with `also` held too.
fn subscriber<W, L>(
    to: W,
    asked: Option<String>,
    also: &[&str],
    beside: L,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
    L: Layer<Registry> + Send + Sync + 'static,
{
    use tracing_subscriber::layer::SubscriberExt;
    tracing_subscriber::registry()
        .with(beside)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(to)
                .with_ansi(false)
                .with_target(false),
        )
        .with(filter(asked))
        .with(tracing_subscriber::filter::filter_fn(holding(also)))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::layer::Identity;

    /// A daemon whose map of Link's folders is damaged goes on with the
    /// last it read, as a command never does.
    #[test]
    fn a_daemon_goes_on_with_the_last_good_map() {
        use link_files::layout::{Hidden, Home};
        let map = Hidden::Map.path();
        let moved = b"schema = 1\n[locations]\n'link.agents' = '/mnt/agents'\n";
        link_files::write_private(&map, moved).unwrap();
        super::logs();
        link_files::write_private(&map, b"{{{").unwrap();
        assert_eq!(Home::Agents.path(), std::path::Path::new("/mnt/agents"));
        Home::Agents.try_path().unwrap_err();
    }

    /// A log written to memory, to read back.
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

    #[test]
    fn a_log_line_is_its_time_level_and_words() {
        let kept = Kept::default();
        let to = kept.clone();
        tracing::subscriber::with_default(
            super::subscriber(move || to.clone(), None, &[], Identity::new()),
            || {
                super::warn!("giving the held messages: closed");
                super::debug!("not at info");
            },
        );
        let log = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        let line = log.lines().next().unwrap();
        let (time, rest) = line.split_once(' ').unwrap();
        assert!(time.ends_with('Z') && time.contains('T'), "{line}");
        assert_eq!(rest.trim_start(), "WARN giving the held messages: closed");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(!log.contains('\x1b'));
    }

    #[test]
    fn the_held_crates_log_warnings_alone_whatever_is_asked() {
        let kept = Kept::default();
        let to = kept.clone();
        let asked = Some("debug".to_string());
        let also = ["a_database_client"];
        tracing::subscriber::with_default(
            super::subscriber(move || to.clone(), asked, &also, Identity::new()),
            || {
                super::debug!("asked for");
                tracing::info!(target: "hyper::proto", "a request's bytes");
                tracing::debug!(target: "a_database_client", "a query's bytes");
                tracing::warn!(target: "a_database_client", "closed");
            },
        );
        let log = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert!(log.contains("asked for") && log.contains("closed"), "{log}");
        assert!(!log.contains("bytes"), "{log}");
    }

    /// A filter that names a part of a held crate, or a span its lines are
    /// in, opens it no further.
    #[test]
    fn a_narrower_filter_opens_no_held_crate() {
        for asked in [
            "hyper::proto=trace,h2::codec=trace,reqwest::connect=debug",
            "hyper_util::client::legacy=trace,axum::routing=trace",
            "[asking]=trace",
        ] {
            let kept = Kept::default();
            let to = kept.clone();
            let also = ["a_database_client"];
            tracing::subscriber::with_default(
                super::subscriber(
                    move || to.clone(),
                    Some(format!("info,a_database_client::wire=trace,{asked}")),
                    &also,
                    Identity::new(),
                ),
                || {
                    let span = tracing::info_span!("asking");
                    let _in = span.enter();
                    tracing::trace!(target: "hyper::proto", "bytes");
                    tracing::trace!(target: "hyper_util::client::legacy", "bytes");
                    tracing::trace!(target: "h2::codec", "bytes");
                    tracing::debug!(target: "reqwest::connect", "bytes");
                    tracing::trace!(target: "axum::routing", "bytes");
                    tracing::trace!(target: "a_database_client::wire", "bytes");
                    tracing::warn!(target: "hyper::proto", "closed");
                },
            );
            let log = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
            assert!(log.contains("closed"), "{asked}: {log}");
            assert!(!log.contains("bytes"), "{asked}: {log}");
        }
    }

    #[test]
    fn the_layer_beside_is_given_every_line_logged_and_none_filtered_out() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        /// Counts the events it's given.
        struct Counted(Arc<AtomicUsize>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Counted {
            fn on_event(
                &self,
                _: &tracing::Event<'_>,
                _: tracing_subscriber::layer::Context<'_, S>,
            ) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let (kept, counted) = (Kept::default(), Arc::new(AtomicUsize::new(0)));
        let to = kept.clone();
        let beside = Counted(counted.clone());
        tracing::subscriber::with_default(
            super::subscriber(move || to.clone(), None, &[], beside),
            || {
                super::error!("one");
                super::warn!("two");
                super::debug!("not at info");
            },
        );
        assert_eq!(counted.load(Ordering::SeqCst), 2);
        let log = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert_eq!(log.lines().count(), 2, "{log}");
    }
}
