//! `lnk model bridge`: the bridge the model routes go to
//! ([`link_model_contract::route`]), one for this machine's user, which
//! the first proxy whose call needs it starts. A hosted model's call gets
//! its key added and goes to its provider over TLS ([`hosted`]); a local
//! runtime's goes to its port, for inference only ([`local`]). What each
//! answer counts is taken out of it ([`usage`]) and handed to the measure
//! module, as the calling agent's.

pub mod actions;
pub mod context;
pub mod hosted;
pub mod local;
mod refusals;
pub mod show;
pub mod usage;

use std::path::Path;
use std::time::Duration;

use anyhow::bail;
use link_model_contract::route::{Hosted, HostedKey, Local};
use link_sandbox_binding::Identity;
use link_sandbox_binding::Limits;
use link_sandbox_route::Call;
use link_sandbox_route::To;
use link_sandbox_route::Verdict;
use link_sandbox_route::Verdicts;
use link_sandbox_route::bridge::Started;
use link_sandbox_route::pool::Kept;
use link_sandbox_route::pool::{Pool, WayOut};
use link_secretive::Duplicate;

/// What the bridge takes at once: every running agent's model calls, a
/// turn of each streaming its answer.
pub const LIMITS: Limits = Limits {
    name: "the model bridge",
    calls: 256,
    per_agent: 32,
    per_owner: 128,
    action_max: 1 << 20,
    action_wait: Duration::from_secs(10),
    answer_wait: Duration::from_secs(10),
};

/// How long it runs with no call: then it's gone, and the next call
/// starts it again.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// The connections it keeps to providers, by host and upstream.
static KEPT: Pool<Kept> = Pool::new();

/// Serves the bridge as `started` says, until idle.
pub async fn serve(started: &Started) -> anyhow::Result<()> {
    let settings = &started.settings;
    link_sandbox_route::bridge::serve(started, &LIMITS, IDLE, |who, call, stream| {
        let settings = settings.clone();
        apart(async move { handle(&settings, who, call, stream).await })
    })
    .await
}

/// `call`, on a task of its own, so none waits for the work of another's:
/// it's ended with what this gives.
async fn apart(
    call: impl Future<Output = anyhow::Result<()>> + Send + 'static,
) -> anyhow::Result<()> {
    let mut one = tokio::task::JoinSet::new();
    one.spawn(call);
    match one.join_next().await {
        Some(served) => served?,
        None => bail!("a call that was never made"),
    }
}

/// The words for a key that couldn't be read, whose cause may name a file
/// or socket of this machine's: that's the log's alone.
const UNREAD_KEY: &str = "this agent's model key couldn't be read: its owner sees why in lnk agent \
                          log show, and lnk agent model set hands over another";

/// Refuses a call whose key couldn't be read, `why` for the log.
async fn unread_key<S>(stream: &mut S, why: anyhow::Error) -> anyhow::Result<()>
where
    S: tokio::io::AsyncWrite + Verdicts + Unpin,
{
    let told = local::refuse(stream, String::new(), UNREAD_KEY).await;
    told.map_err(|_| why.context("reading the agent's model key"))
}

/// `hosted`'s key: the model's or fallback's of the agent acting as
/// `service`, or the secret named for its address, as the store grants it
/// at this call. Inside, why one that could be read may not be sent.
fn granted_key(
    service: &str,
    hosted: &Hosted,
) -> anyhow::Result<Result<link_secretive::Secret, String>> {
    use link_agent_identity::own::OwnSecret;
    use link_secret_contract::{Which, for_service};
    if hosted.at.as_ref().is_some_and(|at| at.keyless) {
        return Ok(Ok(link_secretive::Secret::default()));
    }
    if let Some((at, name)) = hosted
        .at
        .as_ref()
        .and_then(|at| Some((at, at.secret.as_ref()?)))
    {
        let Some(given) = for_service(service, Which::Variable(name.clone()))?.pop() else {
            return Ok(Err(format!(
                "{name} isn't granted to this agent: lnk secret add {name} --to agent:<name> \
                 grants it"
            )));
        };
        return Ok(sendable(at, &hosted.provider, name, given));
    }
    let want = match &hosted.key {
        HostedKey::Model => OwnSecret::Model.to_use()?,
        HostedKey::Fallback => OwnSecret::Fallback.to_use()?,
        HostedKey::Handed(key) => return Ok(Ok(key.duplicate())),
    };
    for_service(service, Which::OwnFor(want))?
        .pop()
        .map(|given| Ok(given.value))
        .ok_or_else(|| anyhow::anyhow!("no model key is granted to this proxy's caller"))
}

/// The value of `given`, the secret `name`, where the store seals it for
/// `at` as `provider` takes a key.
fn sendable(
    at: &link_model_contract::route::At,
    provider: &str,
    name: &str,
    given: link_secret_contract::ForService,
) -> Result<link_secretive::Secret, String> {
    let rule = given
        .sealed
        .as_ref()
        .map(link_secret_contract::Sealing::rule);
    let header = rule.as_ref().and_then(|rule| rule.header.as_ref());
    let (Some(rule), Some(header)) = (&rule, header) else {
        return Err(format!("{name} isn't sealed for {}", at.host));
    };
    if header.basic.is_some() {
        return Err(format!("{name} is sealed for a user's sign-in, not a key"));
    }
    let sealed = link_model_contract::route::Sealed {
        name,
        provider,
        host: &rule.host,
        header: &header.name,
        value: &header.value,
    };
    at.takes(&sealed, &given.value)?;
    Ok(given.value)
}

/// One call, from `who`: its route's, its tokens added to `who`'s count
/// in Link's `settings`.
async fn handle(
    settings: &Path,
    who: Identity,
    call: Call,
    mut stream: link_sandbox_binding::stream::Stream,
) -> anyhow::Result<()> {
    let counter = usage::Counter::new();
    let served = match call.route.as_str() {
        name if name == "model-action" || name.starts_with("model-action-") => {
            let grant = call.read_given(&who.agent)?;
            let To::Request { head } = &call.to else {
                bail!("model actions take requests");
            };
            return actions::serve(
                stream,
                head.as_bytes(),
                Vec::new(),
                &grant,
                settings,
                &who,
                &call.upstream,
            )
            .await;
        }
        link_model_contract::route::refusal::NAME => {
            let To::Request { head } = &call.to else {
                bail!("a refusal is asked for with a request");
            };
            return refusals::answer(stream, head.as_bytes(), &who.agent).await;
        }
        "model" | "model-at" | "model-at-fallback" => {
            let hosted: Hosted = call.read_given(&who.agent)?;
            let To::Request { head } = &call.to else {
                bail!("a hosted model's call is a request");
            };
            // A provider stood in for answers here, with no key.
            if link_model_contract::stand_in::stood_in(&hosted.provider)? {
                hosted::stand_in(stream, head.as_bytes(), Vec::new(), &hosted, &counter).await
            } else {
                // The caller's key, read at this call from what the store
                // grants it, off the runtime's threads: a file, the Keychain
                // or the keeper.
                let read = match &hosted.key {
                    HostedKey::Handed(key) => Ok(Ok(key.duplicate())),
                    _ => {
                        let (service, of) = (who.service.clone(), hosted.duplicate());
                        tokio::task::spawn_blocking(move || granted_key(&service, &of)).await?
                    }
                };
                let key = match read {
                    Ok(Ok(key)) => hosted.with_key(key),
                    Ok(Err(why)) => {
                        return local::refuse(&mut stream, String::new(), &why).await;
                    }
                    Err(why) => return unread_key(&mut stream, why).await,
                };
                // Not granted its caller (any more), or not the key its
                // route was made for: refused, saying why.
                let key = match key {
                    Ok(key) => key,
                    Err(err) => {
                        return local::refuse(&mut stream, String::new(), &format!("{err:#}"))
                            .await;
                    }
                };
                let upstream = link_sandbox_route::dial::upstream(&call.upstream)?;
                let (head, rest) = (head.as_bytes(), Vec::new());
                hosted::relay_built(
                    stream,
                    head,
                    rest,
                    None,
                    &hosted::Whose(who.agent.clone()),
                    &key,
                    call.listed,
                    &KEPT,
                    WayOut::new(&who, &call.upstream),
                    &counter,
                    |host| async move { link_sandbox_route::tls::connect(&host, upstream).await },
                )
                .await
            }
        }
        "local-model" => {
            let local: Local = call.read_given(&who.agent)?;
            let only = |port: u16| local.only.get(&port).map(Vec::as_slice);
            match &call.to {
                To::Request { head } => {
                    let port = local::unprefixed(head.as_bytes());
                    match port {
                        Ok((port, head)) if local.ports.contains(&port) => {
                            local::relay_request(
                                stream,
                                &head,
                                Vec::new(),
                                port,
                                &who,
                                only(port),
                                &counter,
                            )
                            .await
                        }
                        _ => {
                            let why = format!(
                                "{} isn't a model runtime of this sandbox's",
                                head.split(' ').nth(1).unwrap_or_default()
                            );
                            local::refuse(&mut stream, String::new(), &why).await
                        }
                    }
                }
                To::Port { port } if local.ports.contains(port) => {
                    local::relay(stream, *port, &who, only(*port), &counter).await
                }
                To::Port { port } => {
                    let verdict = Verdict::refused(format!("127.0.0.1:{port}"));
                    stream.say(&verdict).await?;
                    bail!("refused: port {port} isn't a model runtime of this sandbox's")
                }
            }
        }
        other => bail!("the model bridge serves no route {other:?}"),
    };
    // Kept off the runtime's threads: each is a file behind a lock.
    let settings = settings.to_owned();
    tokio::task::spawn_blocking(move || keep(&settings, &who.agent, &counter)).await??;
    served
}

/// Keeps for `agent` what `counter` holds of one call: the fields left out
/// of it, the tokens it took, in Link's `settings`, and what it asked.
fn keep(settings: &Path, agent: &str, counter: &usage::Counter) -> anyhow::Result<()> {
    hosted::dropped::keep(agent, counter.take_left_out());
    let counted = counter.now();
    if counted != link_measure_contract::client::Tokens::default() {
        link_measure_contract::client::tokens::add(settings, agent, &counted)?;
    }
    // What it asked, kept once it was answered, with what the answer
    // measured if it said.
    if let Some(asked) = counter.take_asked()
        && counted.requests > 0
    {
        let tokens = (counted.unmetered == 0).then(|| usage::metered(&counted));
        asked.keep(settings, agent, tokens)?;
    }
    Ok(())
}

#[cfg(test)]
mod turns;

#[cfg(test)]
mod tests {
    use super::*;

    /// A call that works on its thread holds up no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_busy_call_holds_up_no_other() {
        let (done, waits) = std::sync::mpsc::channel();
        let busy = apart(async move {
            // Its thread is taken until the other call is served.
            Ok(waits.recv_timeout(Duration::from_secs(5))?)
        });
        let other = apart(async move { Ok(done.send(())?) });
        let (busy, other) = tokio::join!(busy, other);
        busy.expect("the other call waited for it");
        other.unwrap();
    }

    /// Why a key couldn't be read can name this machine's files, so it's
    /// the log's, and the sandbox is told what its owner can do.
    #[tokio::test]
    async fn a_key_that_cant_be_read_names_no_file() {
        let (mut program, wire) = tokio::io::duplex(4096);
        let mut wire = link_sandbox_route::Unsaid(wire);
        let why = anyhow::anyhow!("opening /home/sam/secrets: denied");
        let logged = unread_key(&mut wire, why).await.unwrap_err();
        assert!(format!("{logged:#}").contains("/home/sam/secrets"));
        drop(wire);
        let mut told = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut program, &mut told)
            .await
            .unwrap();
        assert!(told.starts_with("HTTP/1.1 403 "), "{told}");
        assert!(told.contains("lnk agent model set"), "{told}");
        assert!(!told.contains("/home/sam"), "{told}");
    }

    /// A secret named for a model's address is read at each call and sent
    /// only where the store seals it: one set again is the next call's, one
    /// sealed for another host isn't sent, and one taken back is refused.
    #[test]
    fn a_named_secret_is_the_stores_to_say_at_each_call() {
        use link_model_contract::route::At;
        use link_secret_contract::{Called, Grantee, Sealing, add, grant};
        const NAME: &str = "bridge::tests::a_named_secret_is_the_stores_to_say_at_each_call";
        const FIXTURE: &str = "LNK_TEST_NAMED_SECRET_FIXTURE";
        if std::env::var_os(FIXTURE).is_none() {
            let home = link_test_kit::TempDir::short_out_of_tmp("secret");
            let log = home.join("fixture.log");
            let mut fixture = link_test_kit::process::rerun(NAME, &home, &log).unwrap();
            let fixture = link_test_kit::ChildGroup::spawn(fixture.env(FIXTURE, "1")).unwrap();
            let ended = link_test_kit::wait::eventually(
                "the named secret's calls",
                std::time::Duration::from_secs(30),
                || fixture.try_status().unwrap(),
            );
            let said = link_test_kit::process::rerun_said(&log);
            assert!(ended.success(), "{said}");
            return;
        }
        let (agent, service) = ("agent:1pek3y000001", "1pek3y000002");
        let to = Grantee::new(agent, "main", service).unwrap();
        let keep = |value: &str, host: &str| {
            let sealed = Sealing::new(host, None, None, None).unwrap();
            let value = value.to_string().into();
            add("GATEWAY_KEY", &value, Some(sealed), vec![to.clone()]).unwrap();
        };
        let mut at = At::new("openai", "https://gw.example/v1").unwrap();
        at.secret = Some("GATEWAY_KEY".into());
        let made = link_sandbox_route::Placeholders::new().unwrap();
        let first = "first".to_string().into();
        let hosted = Hosted::new(&made, "openai", HostedKey::Model, &first, false).at(at);
        let called = || {
            let key = granted_key(service, &hosted).unwrap()?;
            Ok::<_, String>(hosted.with_key(key).unwrap().key.expose().to_string())
        };
        assert!(called().unwrap_err().contains("isn't granted"));
        keep("first", "gw.example");
        assert_eq!(called().unwrap(), "first");
        keep("second", "gw.example");
        assert_eq!(called().unwrap(), "second");
        keep("third", "other.example");
        let refused = called().unwrap_err();
        assert!(
            refused.contains("other.example") && !refused.contains("third"),
            "{refused}"
        );
        keep("fourth", "gw.example");
        grant(
            &Called::Name("GATEWAY_KEY".into()),
            Vec::new(),
            vec![to.clone()],
        )
        .unwrap();
        assert!(called().unwrap_err().contains("isn't granted"));
    }

    /// A model route that doesn't say which key it was made for, as one
    /// made before an upgrade doesn't: its call is refused with the
    /// command that makes the agent's routes again, and nothing it held.
    #[tokio::test]
    async fn a_route_it_cant_read_says_what_makes_it_again() {
        let dir = link_test_kit::TempDir::short("unread-route");
        let caller = |agent: &str| link_sandbox_binding::Binding {
            identity: Identity {
                agent: agent.into(),
                service: String::new(),
                owner: "acct-1".into(),
                teams: Vec::new(),
            },
            key: "k".repeat(32).into(),
        };
        let call = Call {
            route: "model".into(),
            sandbox: "main-link".into(),
            upstream: "direct".into(),
            listed: false,
            given: r#"{"provider": "anthropic", "key": "model", "placeholder": "sk-ant-held"}"#
                .to_string()
                .into(),
            to: To::Request {
                head: "GET /_link/model/v1/models HTTP/1.1\r\n\r\n".into(),
            },
            inbound: None,
        };
        for (agent, next) in [
            (
                "hc85it9vr8dy",
                "lnk agent restart --agent agent:hc85it9vr8dy ",
            ),
            ("run-notes", "run its command again"),
        ] {
            let caller = caller(agent);
            let (keys, settings) = (
                std::sync::Arc::new(caller.duplicate()),
                dir.join("settings"),
            );
            let socket = dir.join(format!("{agent}.sock"));
            let stop = std::sync::atomic::AtomicBool::new(false);
            let served = link_sandbox_binding::serve_streams(
                tokio::net::UnixListener::bind(&socket).unwrap(),
                keys,
                &LIMITS,
                &stop,
                |who, call, stream| handle(&settings, who, call, stream),
            );
            let asked = async {
                let mut stream = tokio::net::UnixStream::connect(&socket).await.unwrap();
                link_sandbox_binding::stream::open(&mut stream, &caller, &call)
                    .await
                    .unwrap();
                link_sandbox_binding::stream::verdict::<Verdict, _>(&mut stream)
                    .await
                    .unwrap_err()
            };
            let asked = tokio::time::timeout(Duration::from_secs(10), asked);
            let refused = tokio::select! {
                () = served => unreachable!("it serves until it's told to stop"),
                refused = asked => refused.expect("the call is answered"),
            };
            let said = format!("{refused:#}");
            assert!(said.contains(next), "{said}");
            assert!(!said.contains("sk-ant-held"), "{said}");
        }
    }
}
