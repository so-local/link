//! What a typed action's request spent, counted once however it ends.

use crate::bridge::{
    context::Asked,
    usage::{Counter, metered},
};
use link_format::Reported;
use link_measure_contract::client::Tokens;
use link_model_contract::chat::client as model;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::watch;

/// Where a call's count goes.
#[derive(Clone, Copy)]
pub(in crate::bridge) enum Count<'a> {
    /// The calling agent's, in Link's settings.
    Agent { settings: &'a Path, agent: &'a str },
    /// A route's own, which it adds to its caller's.
    Route(&'a Counter),
}

/// A request on its way to its provider. Dropped with nothing said of
/// it, its caller gone, its time up or its answer unreadable, it's counted
/// as one whose usage never came.
pub(super) struct Spend<'a> {
    to: Count<'a>,
    asked: Option<Asked>,
    open: bool,
}

impl<'a> Spend<'a> {
    pub fn open(to: Count<'a>, asked: Option<Asked>) -> Self {
        Self {
            to,
            asked,
            open: true,
        }
    }

    /// Counted with what its answer measured: a gap if that's nothing.
    /// The answer waits for none of it and fails for none of it: it was
    /// paid for, so a count that can't be kept is said and the answer
    /// given.
    pub fn measured(mut self, tokens: Tokens) {
        self.open = false;
        let gap = tokens.counts()[1..].iter().all(|n| *n == 0);
        self.count(tokens, gap);
    }

    /// Counted with what it used before it failed: a gap too, since its
    /// usage never came whole.
    pub fn stopped(mut self, tokens: Tokens) {
        self.open = false;
        self.count(tokens, true);
    }

    /// `result` of the request, which spent nothing when it was refused or
    /// never reached its provider.
    pub fn check<T>(&mut self, result: anyhow::Result<T>) -> anyhow::Result<T> {
        if let Err(error) = &result
            && unspent(error)
        {
            self.open = false;
        }
        result
    }

    fn count(&mut self, tokens: Tokens, gap: bool) {
        let counted = Tokens {
            requests: 1,
            unmetered: u64::from(gap),
            ..tokens
        };
        let asked = self.asked.take();
        match self.to {
            Count::Route(counter) => {
                counter.add(counted);
                if let Some(asked) = asked {
                    counter.asked(asked);
                }
            }
            // A call of no agent's is nobody's to count.
            Count::Agent { agent: "", .. } => {}
            Count::Agent { settings, agent } => {
                let measured = (!gap).then(|| metered(&tokens));
                let owed = Owed::new(
                    settings,
                    agent,
                    counted,
                    asked.map(|asked| (asked, measured)),
                );
                // Off the runtime, since it waits for a lock and the disk.
                match tokio::runtime::Handle::try_current() {
                    Ok(runtime) => drop(runtime.spawn_blocking(move || drop(owed))),
                    Err(_no_runtime) => drop(owed),
                }
            }
        }
    }
}

impl Drop for Spend<'_> {
    fn drop(&mut self) {
        if self.open {
            self.count(Tokens::default(), true);
        }
    }
}

/// The counts begun and not yet kept, each by its number: whose it is.
static OWING: LazyLock<watch::Sender<BTreeMap<u64, (PathBuf, String)>>> =
    LazyLock::new(Default::default);

/// Waits for each count of `agent`'s begun by now, so what's read next
/// holds every answer given before it.
pub(super) async fn settled(settings: &Path, agent: &str) {
    let mut owing = OWING.subscribe();
    let begun: Vec<u64> = owing
        .borrow()
        .iter()
        .filter(|(_, (at, whose))| at == settings && whose == agent)
        .map(|(number, _)| *number)
        .collect();
    let settled = owing
        .wait_for(|owing| begun.iter().all(|number| !owing.contains_key(number)))
        .await;
    link_format::Reported::reported(settled, "wait for a model request's count");
}

/// A count to keep, kept as it's dropped: a runtime that's stopping drops
/// the work it won't start, and the count is kept all the same.
struct Owed {
    number: u64,
    settings: PathBuf,
    agent: String,
    counted: Tokens,
    asked: Option<(Asked, Option<link_model_contract::chat::Tokens>)>,
}

impl Owed {
    fn new(
        settings: &Path,
        agent: &str,
        counted: Tokens,
        asked: Option<(Asked, Option<link_model_contract::chat::Tokens>)>,
    ) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        OWING.send_modify(|owing| {
            owing.insert(number, (settings.to_owned(), agent.to_owned()));
        });
        Self {
            number,
            settings: settings.to_owned(),
            agent: agent.to_owned(),
            counted,
            asked,
        }
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        let (settings, agent) = (&self.settings, &self.agent);
        link_measure_contract::client::tokens::add(settings, agent, &self.counted)
            .reported("count a model request");
        if let Some((asked, measured)) = self.asked.take() {
            asked
                .keep(settings, agent, measured)
                .reported("keep what a model request asked");
        }
        OWING.send_modify(|owing| {
            owing.remove(&self.number);
        });
    }
}

/// Whether a request that failed as `error` spent nothing: its provider
/// answered with a refusal, or wasn't reached.
fn unspent(error: &anyhow::Error) -> bool {
    if model::used(error).is_some() {
        return false;
    }
    error.is::<super::Said>()
        || error.is::<model::Unreached>()
        || error.is::<model::TooLong>()
        || error.is::<model::NoHost>()
        || error.is::<model::NoCredit>()
        || error.is::<model::Overloaded>()
        || error.is::<model::Unauthorized>()
        || error.is::<model::ModelGone>()
        || error.is::<model::Declined>()
        || error
            .downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_connect)
}
