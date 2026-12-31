//! `lnk sandbox bridge`: the bridge the sandbox's own routes go to
//! ([`link_sandbox_client::routes`]), one for this machine's user, which
//! the first proxy whose call needs it starts: tools that run outside
//! ([`tools`], and a shared tool's hub, [`shared`]; one at a URL,
//! [`remote`]) and a page opened in your browser ([`open`]), each asking
//! you as it must ([`asks`]). It shares no code with the wall but the
//! contract: each call comes, proved, from a sandbox's proxy.

pub mod asks;
pub mod open;
pub mod reach;
pub mod remote;
pub mod shared;
pub mod stop;
pub mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::bail;
use link_interactions::questions::Questions;
use link_sandbox_binding::Identity;
use link_sandbox_binding::Limits;
use link_sandbox_client::grants::Authority;
use link_sandbox_route::Call;
use link_sandbox_route::To;
use link_sandbox_route::bridge::Started;
use reach::Reach;

/// What the bridge takes at once: every running sandbox's tool calls and
/// pages, each waiting its answer, or yours.
pub const LIMITS: Limits = Limits {
    name: "the sandbox's bridge",
    calls: 256,
    per_agent: 32,
    per_owner: 128,
    action_max: 1 << 20,
    action_wait: Duration::from_secs(10),
    answer_wait: Duration::from_secs(10),
};

/// How long it runs with no call: then it's gone, its tools' sessions
/// with it, and the next call starts it again.
pub const IDLE: Duration = Duration::from_secs(30 * 60);

/// How long ago a call was given up at the least for a bridge that starts to
/// be sure it isn't one of those it's started for: a proxy waits
/// [`link_sandbox_route::bridge::START_WAIT`] for it to listen.
const ON_ITS_WAY: Duration = Duration::from_secs(60);

/// What the bridge holds for its calls: each sandbox's tools and their
/// sessions, by the name it asks by ([`link_sandbox_route::asks_as`]).
struct Held {
    /// Link's `sandbox/` folder: the tools' definitions, the questions
    /// waiting, and each sandbox's wire.
    dir: PathBuf,
    runtime: PathBuf,
    /// The keyring its calls are proved against: who is bound now.
    keys: link_sandbox_binding::Keyring,
    tools: Mutex<HashMap<String, Arc<tools::Tools>>>,
    /// Whose each sandbox's tool calls are, by the same.
    callers: Mutex<HashMap<String, Caller>>,
    /// The calls whose callers left, which outlast their sandbox's tools here.
    left: Arc<tools::Left>,
    /// What its tool calls hold in memory, each caller's its own part.
    room: Arc<tools::room::Room>,
    /// Whether its first call came, which it lets go of others' for.
    begun: std::sync::Once,
}

/// Who calls a sandbox's tools.
struct Caller {
    /// The ID its calls were proved as.
    id: String,
    /// The proxy its last call came from, where the system says.
    proxy: Option<u32>,
}

impl Caller {
    /// Whether its proxy ended. A number another process took since is
    /// taken for it, and its sessions then end for being idle.
    fn gone(&self) -> bool {
        let Some(pid) = self.proxy.and_then(|pid| i32::try_from(pid).ok()) else {
            return false;
        };
        // SAFETY: signal 0 only asks whether the process is there.
        let answered = unsafe { libc::kill(pid, 0) };
        answered != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
}

impl Held {
    /// Ends every sandbox's idle tool sessions, and forgets the sandboxes
    /// with none left and no call on them: a call starting its first
    /// session holds its tools, and keeps the session it starts there.
    /// A sandbox whose caller is bound no more (it stopped, its key gone)
    /// has its sessions ended at once, as has one whose proxy ended (it's
    /// asleep for being idle, or its run is over): none is left to call
    /// them, and a tool kept running for it (memory's session among them)
    /// would keep what it reaches running too.
    fn sweep(&self) {
        let mut callers = self.callers.lock().unwrap_or_else(|e| e.into_inner());
        callers.retain(|_, caller| self.keys.bound(&caller.id).is_some() && !caller.gone());
        let mut held = self.tools.lock().unwrap_or_else(|e| e.into_inner());
        held.retain(|sandbox, tools| {
            callers.contains_key(sandbox) && (tools.sweep() || Arc::strong_count(tools) > 1)
        });
    }

    /// Notes that `sandbox`'s tool calls are `who`'s, from its `proxy`.
    fn called_by(&self, sandbox: &str, who: &Identity, proxy: Option<u32>) {
        let mut callers = self.callers.lock().unwrap_or_else(|e| e.into_inner());
        let id = caller_of(who);
        let asks_as = link_sandbox_route::asks_as(&id, sandbox).to_string();
        callers.insert(asks_as, Caller { id, proxy });
    }

    /// Sandbox `sandbox`'s tools, as its route's `given` names them: the
    /// ones held, or new ones (their sessions gone) when they, or whose
    /// (`caller`, by its `start`) they are, changed.
    fn tools(
        &self,
        sandbox: &str,
        caller: &str,
        start: &str,
        given: link_sandbox_client::routes::Tools,
    ) -> Arc<tools::Tools> {
        let mut held = self.tools.lock().unwrap_or_else(|e| e.into_inner());
        let desktop = link_sandbox_route::desktop::only_desktop(&given.desktop);
        let network = link_sandbox_contract::owner_network::OwnerNetwork::of(given.network);
        let asks_as = link_sandbox_route::asks_as(caller, sandbox);
        if let Some(tools) = held.get(asks_as)
            && tools.caller.as_deref() == Some(caller)
            && tools.start.as_deref() == Some(start)
            && tools.named == given.tools
            && tools.ids == given.ids
            && tools.desktop == desktop
            && tools.asking == given.asking
            && tools.network == network
        {
            return tools.clone();
        }
        let mut tools = tools::Tools::new(sandbox, self.dir.clone(), given.tools);
        tools.ids = given.ids;
        // Its caller's, whichever of its sandboxes calls.
        tools.room = self.room.part(caller);
        tools.runtime = self.runtime.clone();
        tools.caller = Some(caller.to_string());
        tools.start = Some(start.to_string());
        tools.asks_as = asks_as.to_string();
        tools.desktop = desktop;
        tools.asking = given.asking;
        tools.network = network;
        tools.left = self.left.clone();
        tools.keys = self.keys.clone();
        let tools = Arc::new(tools);
        held.insert(asks_as.to_string(), tools.clone());
        tools
    }
}

/// Serves the bridge as `started` says, until idle.
#[expect(clippy::disallowed_methods, reason = "the sweep's own period")]
pub async fn serve(started: &Started) -> anyhow::Result<()> {
    let dir = link_files::layout::Hidden::Sandboxes.at(&started.settings);
    link_files::create_private_dir(&dir)?;
    // What a tool's server leaves is the bridge's, never the run's whose
    // call started the bridge.
    link_secretive::process::adopt_children()?;
    // And reaped: nothing else waits for one that ends.
    let _reaper = link_secretive::process::reap_adopted(
        0,
        link_sandbox_contract::constants::BRIDGE_REAP_INTERVAL,
        |error| link_format::aside_failed("reap abandoned child processes", &error),
    )?;
    // Its own settings (how long a question waits, how many tools start
    // at once), from Link's settings as it's handed them.
    crate::settings::read_from(&dir)?;
    let held = Held {
        dir,
        runtime: started.runtime.clone(),
        keys: link_sandbox_binding::Keyring::at(&started.keys),
        tools: Mutex::default(),
        callers: Mutex::default(),
        left: Arc::default(),
        room: Arc::default(),
        begun: std::sync::Once::new(),
    };
    let held = &held;
    let served = link_sandbox_route::bridge::serve(started, &LIMITS, IDLE, |who, call, stream| {
        handle(held, who, call, stream)
    });
    // Sessions no call came for end, and sandboxes with none left.
    let swept = async {
        loop {
            tokio::time::sleep(crate::constants::TOOL_SWEEP).await;
            held.sweep();
        }
    };
    let served = tokio::select! {
        served = served => served,
        () = swept => Ok(()),
    };
    // Its sessions still open end whole before it does.
    held.tools.lock().unwrap_or_else(|e| e.into_inner()).clear();
    stop::finish();
    served
}

/// One call, on its route.
async fn handle(
    held: &Held,
    who: Identity,
    call: Call,
    stream: link_sandbox_binding::stream::Stream,
) -> anyhow::Result<()> {
    let To::Request { head } = &call.to else {
        bail!("the {} route's calls are requests", call.route);
    };
    let head = head.as_bytes();
    held.begun.call_once(|| let_go(&held.dir));
    // What the caller may reach is asked at each call, never taken from
    // the route alone: a grant taken back since its proxy started is gone.
    let reach = Reach::of(&caller_of(&who), &call.sandbox);
    let asked = reach.now().await;
    match call.route.as_str() {
        // A tool refused for want of an answer says why, not "not granted".
        "mcp" => match asked {
            Ok(authority) => {
                let given = call.read_given(&who.agent)?;
                held.called_by(&call.sandbox, &who, stream.peer());
                let start = link_interactions::turns::name_of_start(stream.proved_with());
                let tools = held.tools(&call.sandbox, &caller_of(&who), &start, given);
                tools::serve(stream, head, Vec::new(), &tools, &authority, &reach).await
            }
            Err(why) => tools::unanswered(stream, head, &why).await,
        },
        "open" => {
            let given = call.read_given(&who.agent)?;
            let caller = caller_of(&who);
            let of = (call.sandbox.as_str(), caller.as_str());
            let opener = open::Opener::here(of, held.dir.clone(), call.inbound, given);
            // Its login's callback is logged on the sandbox's own wire.
            let wire = link_sandbox_proxy::wire::Wire::new(&call.sandbox, held.dir.clone());
            let authority = asked.unwrap_or_else(|_| Authority::Agent(Default::default()));
            let wire = Some(wire);
            open::serve(stream, head, Vec::new(), &opener, wire, &authority, &reach).await
        }
        other => bail!("the sandbox's bridge serves no route {other:?}"),
    }
}

/// Lets go of the calls given up before this bridge started, which none of
/// its own calls is.
fn let_go(dir: &Path) {
    const WHAT: &str = "let go of the calls given up before";
    let everyones = asks::approvals(dir).and_then(|dir| Questions::everyones(&dir));
    match everyones {
        Err(err) => link_format::aside_failed(WHAT, &format!("{err:#}")),
        Ok(everyones) => {
            for questions in everyones {
                let gone = questions.let_go_of_all(ON_ITS_WAY.as_secs());
                link_format::Reported::reported(gone, WHAT);
            }
        }
    }
}

/// The ID `who`'s calls were proved as.
fn caller_of(who: &Identity) -> String {
    who.agent.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bridge's hold on `dir`, its keyring in `dir/keys`.
    fn held(dir: &std::path::Path) -> Held {
        Held {
            dir: dir.to_path_buf(),
            runtime: dir.join("runtime"),
            keys: link_sandbox_binding::Keyring::at(&dir.join("keys")),
            tools: Mutex::default(),
            callers: Mutex::default(),
            left: Arc::default(),
            room: Arc::default(),
            begun: std::sync::Once::new(),
        }
    }

    fn given() -> link_sandbox_client::routes::Tools {
        link_sandbox_client::routes::Tools {
            tools: vec!["task".into()],
            ids: Default::default(),
            desktop: Vec::new(),
            asking: None,
            network: Default::default(),
        }
    }

    /// Caller `id` of `held`'s keyring, bound.
    fn bound(held: &Held, id: &str) -> Identity {
        let identity = Identity {
            agent: id.into(),
            service: "s1t2u3v4w5x6".into(),
            owner: "me@box".into(),
            ..Identity::default()
        };
        held.keys
            .bind(&identity, &link_secretive::Secret::from("k".repeat(32)))
            .unwrap();
        identity
    }

    /// A sandbox's first call can take longer than a sweep's period to
    /// start its tool: the tools it holds stay held, so the session it
    /// starts is the one its next call finds.
    #[test]
    fn a_sweep_keeps_the_tools_a_call_holds() {
        let dir = link_test_kit::TempDir::new("bridge-sweep");
        let held = held(&dir);
        let who = bound(&held, "a1b2c3d4e5f6");
        held.called_by("main", &who, None);
        let calling = held.tools("main", "a1b2c3d4e5f6", "one", given());
        held.sweep();
        assert!(Arc::ptr_eq(
            &calling,
            &held.tools("main", "a1b2c3d4e5f6", "one", given())
        ));
        drop(calling);
        held.sweep();
        assert!(held.tools.lock().unwrap().is_empty());
    }

    /// The calls an agent's callers left are counted together, whichever of
    /// its sandboxes made them.
    #[test]
    fn every_sandboxs_calls_left_are_counted_together() {
        let dir = link_test_kit::TempDir::new("bridge-left");
        let held = held(&dir);
        for sandbox in ["main", "other"] {
            let tools = held.tools(sandbox, "a1b2c3d4e5f6", "one", given());
            assert!(Arc::ptr_eq(&tools.left, &held.left), "{sandbox}");
        }
    }

    /// A caller stopped, its key gone, has its sandbox's tools let go at
    /// the next sweep, their sessions with them; another caller's stay.
    #[test]
    fn a_sweep_lets_go_of_the_tools_of_a_caller_bound_no_more() {
        let dir = link_test_kit::TempDir::new("bridge-unbound");
        let held = held(&dir);
        let gone = bound(&held, "a1b2c3d4e5f6");
        let staying = bound(&held, "b1c2d3e4f5a6");
        held.called_by("main", &gone, None);
        held.called_by("other", &staying, None);
        let main = held.tools("main", "a1b2c3d4e5f6", "one", given());
        let other = held.tools("other", "b1c2d3e4f5a6", "one", given());
        struct Unrevoked;
        impl link_sandbox_binding::Revoker for Unrevoked {
            fn unbind(&self, _: &str, _: Option<&link_secretive::Secret>) {}
        }
        held.keys.unbind(&caller_of(&gone), &Unrevoked);
        held.sweep();
        let tools = held.tools.lock().unwrap();
        assert!(!tools.contains_key("main"));
        assert!(tools.contains_key("other"));
        drop((main, other));
    }

    /// A caller still bound whose proxy ended, asleep for being idle, has
    /// its tools let go at the next sweep; one whose proxy runs keeps
    /// them, and so does one called again from its next proxy.
    #[test]
    fn a_sweep_lets_go_of_the_tools_of_a_caller_whose_proxy_ended() {
        let dir = link_test_kit::TempDir::new("bridge-asleep");
        let held = held(&dir);
        let who = bound(&held, "a1b2c3d4e5f6");
        let mut command = link_test_kit::env::command("sleep", dir.path());
        let mut proxy = link_test_kit::ChildGroup::spawn(command.arg("60")).unwrap();
        held.called_by("main", &who, Some(proxy.id()));
        let holds = || held.tools.lock().unwrap().contains_key("main");
        let calling = held.tools("main", "a1b2c3d4e5f6", "one", given());
        held.sweep();
        assert!(holds(), "its proxy runs");
        proxy.stop();
        held.sweep();
        assert!(!holds(), "its proxy ended");
        held.called_by("main", &who, Some(std::process::id()));
        let again = held.tools("main", "a1b2c3d4e5f6", "one", given());
        held.sweep();
        assert!(holds(), "it's called again");
        drop((calling, again));
    }

    /// A sandbox started again behind another proxy (its route's owner
    /// network) gets tools of its own, whose servers leave through the
    /// new proxy; the same network keeps the tools held.
    #[test]
    fn a_sandbox_started_behind_another_proxy_gets_new_tools() {
        let dir = link_test_kit::TempDir::new("bridge-network");
        let held = held(&dir);
        let behind = |port: u16| link_sandbox_client::routes::Tools {
            network: [(
                "HTTPS_PROXY".to_string(),
                format!("http://127.0.0.1:{port}"),
            )]
            .into(),
            ..given()
        };
        let first = held.tools("main", "a1b2c3d4e5f6", "one", behind(18080));
        assert!(Arc::ptr_eq(
            &first,
            &held.tools("main", "a1b2c3d4e5f6", "one", behind(18080))
        ));
        let moved = held.tools("main", "a1b2c3d4e5f6", "one", behind(18081));
        assert!(!Arc::ptr_eq(&first, &moved));
        assert_eq!(
            moved.network.proxy_for("https", "example.com"),
            Some("http://127.0.0.1:18081")
        );
    }

    /// A bridge that starts lets go of the calls given up before it, and of
    /// none that may be on its way to it.
    #[test]
    fn a_bridge_that_starts_lets_go_of_calls_given_up_before() {
        use link_interactions::questions::Call;
        let root = link_test_kit::TempDir::new("bridge-lets-go");
        let dir = link_files::layout::Hidden::Sandboxes.at(&root);
        let approvals = asks::approvals(&dir).unwrap();
        let questions = Questions::of(&approvals, "aaaaaaaaaaa1").unwrap();
        let call = |id: &str| Call::named("chat:mainmainmain", id);
        let give_up = |id: &str| {
            let now = std::time::Instant::now();
            questions.give_up(&call(id), now).unwrap();
        };
        give_up("before");
        let left = approvals.join("aaaaaaaaaaa1").join("left");
        for mark in std::fs::read_dir(left).unwrap() {
            let mark = std::fs::File::open(mark.unwrap().path()).unwrap();
            let before = std::time::SystemTime::now() - 2 * ON_ITS_WAY;
            mark.set_modified(before).unwrap();
        }
        give_up("on its way");
        let_go(&dir);
        assert!(!questions.is_given_up(&call("before")).unwrap());
        assert!(questions.is_given_up(&call("on its way")).unwrap());
    }
}
