//! The agent's model: chosen on its first run, its fallback, and
//! whether it can be reached from here.

use link_agent::settings::{self, KEY_VARS_TEXT, Settings};
use link_format::{
    Address, Done, Exit, Foreign, Name, Note, Out, Path, Phrase, Product, Question, Report,
    Sentence, Value, WithinExt, cmd, phrase, prose, sentence,
};
use link_harness_contract::harness::{Model, Runtime};
use link_model_contract::selection::{Provider, Route};
use link_secretive::Secret;

use crate::permissions::YES;
use crate::status::port_answers;
use crate::{absolute, expand};
pub(crate) mod answered;
mod keyed;
pub(crate) mod reach;
mod selecting;
mod validation;

/// Persist an exact provider ID, then apply it to a running agent.
pub(crate) async fn set(
    out: &mut Out,
    named: Option<&str>,
    args: &link_agent::cli::ModelSetArgs,
) -> Result<Done, Report> {
    let mut agent = Settings::resolve(named)?;
    if !agent.path().exists() {
        return Err(Report::error(sentence!("There is no agent yet."))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk agent start --model.default <model>"),
                "set one up",
            ));
    }
    let spec = agent.spec()?;
    reach::check_wanted(
        &agent,
        &spec,
        agent.harness(),
        args.model.trim(),
        reach::Asked::ModelSet(args.model.trim()),
    )?;
    if let Some(address) = &args.base_url {
        return set_at(out, agent, &spec, args, address).await;
    }
    if args.key_on_stdin {
        let name = spec.spec.model_named(args.model.trim());
        let provider = selecting::explicit_provider(Some(&name), None)?
            .or_else(|| {
                agent
                    .model
                    .as_ref()
                    .and_then(|model| Provider::of_saved(&model.provider))
            })
            .within("an alias credential needs an existing model service")?;
        answered::hand(provider.id(), keyed::handed_key()?);
        // A handed credential answers this provider before an older saved credential.
    }
    // The key its proxy adds while it runs in a terminal, when it adds
    // its model's.
    let key = |agent: &Settings| agent.model.as_ref().map(|model| model.api_key.duplicate());
    let added =
        match link_agent::service::foreground_running(&agent.name) && agent.adds_model_key()? {
            true => key(&agent),
            false => None,
        };
    let harness = agent.harness().to_string();
    first_run(
        out,
        &mut agent,
        &harness,
        Some(args.model.trim().to_string()),
        Some(&spec),
        None,
    )
    .await?;
    // Which runtime serves a model here is known by now.
    if let Some(model) = &agent.model {
        let asked = reach::Asked::ModelSet(args.model.trim());
        reach::check(&agent, &spec, &harness, &model.provider, asked)?;
    }
    // The model or the key it had is one it loses.
    agent.losing(|agent| agent.save_held())?;
    let took = crate::restarting::Change::Took;
    let refused = added.is_some() && added != key(&agent);
    crate::granting::restart_agent_modelled(out, &mut agent, took, refused).await?;
    let route = agent
        .model
        .as_ref()
        .and_then(|model| Route::of_saved(&model.provider, model.name.as_deref()?));
    Ok(Done::success(match route {
        Some(route) => sentence!(
            "The agent's model is now {}, from {}.",
            Name::new("model", route.to_string()),
            Product::new(route.provider.title())
        ),
        None => sentence!(
            "The agent's model is now {}.",
            Name::new("model", args.model.trim())
        ),
    }))
}

/// `lnk agent model set --base-url`: `agent`'s model or fallback at
/// `address`, never sent its provider's key, and sent the secret named for
/// it, which is checked before anything is saved.
async fn set_at(
    out: &mut Out,
    mut agent: Settings,
    spec: &link_agent_spec::Resolved,
    args: &link_agent::cli::ModelSetArgs,
    address: &str,
) -> Result<Done, Report> {
    let usage = |why: String| {
        Report::error(sentence!("Can't use that address."))
            .why(Sentence::adopt(&why))
            .exit(Exit::Usage)
    };
    let wanted = spec.spec.model_named(args.model.trim());
    let route = routed(&wanted)?;
    let provider = route.provider.id();
    if !link_model_contract::route::PROVIDERS.contains(&provider) {
        return Err(usage(format!(
            "--base-url is for a model that speaks Anthropic's, OpenAI's or OpenRouter's API, \
             named as openai/<model>, not {wanted}"
        )));
    }
    selecting::permitted(spec, provider, &route.id)?;
    let current = match args.fallback {
        true => agent.fallback.take(),
        false => agent.model.take(),
    };
    // Its provider's key stays its own, for when it's back at its address.
    let current = current.filter(|model| model.provider == provider);
    let model = Model {
        provider: provider.into(),
        name: Some(route.id.clone()),
        base_url: Some(address.trim_end_matches('/').into()),
        secret: args.secret.clone(),
        account_url: current
            .as_ref()
            .filter(|model| {
                let was = model
                    .base_url
                    .as_deref()
                    .map(|was| was.trim_end_matches('/'));
                was == Some(address.trim_end_matches('/'))
            })
            .and_then(|model| model.account_url.clone()),
        api_key: current.map(|model| model.api_key).unwrap_or_default(),
        ..Model::default()
    };
    if !settings::unkeyed(&model) {
        return Err(usage(format!(
            "{address} is on this machine: name a model there local/<model>, once lnk model \
             runtime list shows it"
        )));
    }
    if args.secret.is_some() {
        let at = link_model_contract::route::At::new(provider, address)
            .map_err(|why| usage(format!("{why:#}")))?;
        agent.address_secret(provider, &at, args.secret.as_deref().unwrap_or_default())?;
    } else if !address.starts_with("https://") && !address.starts_with("http://") {
        return Err(usage(format!("{address} isn't an http or https address")));
    }
    let what = match args.fallback {
        true => "fallback",
        false => "model",
    };
    let slot = match args.fallback {
        true => &mut agent.fallback,
        false => &mut agent.model,
    };
    *slot = Some(model);
    agent.save()?;
    if let Some(secret) = &args.secret {
        out.block(Note(sentence!(
            "{} now goes with this model's requests alone: what the agent runs can't use it.",
            Name::new("secret", secret)
        )));
    }
    let gave = crate::restarting::Change::Gave;
    crate::granting::restart_agent_now(out, &mut agent, gave).await?;
    let done = Done::success(sentence!(
        "The agent's {} is now {}, at {}.",
        what,
        Name::new("model", route.to_string()),
        Address::new(address)
    ));
    Ok(
        match validation::behind_the_wall(&agent.name, address).map_err(Report::from)? {
            Some(host) => done.next(
                cmd!("lnk agent permission add --lan.hosts {}", host),
                "let it reach that machine of your network, which it can't yet",
            ),
            None => done,
        },
    )
}

/// `lnk agent model set` for agent `name`, which moved to box `on`: run
/// there as typed (`arguments`, the agent named apart), with a hosted
/// model's key handed on its input (`--key-on-stdin`), never its command line.
pub(crate) async fn set_there(
    out: &mut Out,
    name: &str,
    on: &str,
    args: &link_agent::cli::ModelSetArgs,
    arguments: &[std::ffi::OsString],
) -> Result<Done, Report> {
    use std::io::Write;
    let provider = selecting::explicit_provider(Some(args.model.trim()), None)?;
    let key = match provider {
        // An address of its own takes a secret kept there, never this key.
        _ if args.base_url.is_some() => None,
        None | Some(Provider::Local) => None,
        Some(provider) => Some(keyed::there(out, provider.id(), args.model.trim()).await?),
    };
    let mut there = link_core::lnk();
    there
        .args(["box", "run", on, "--", "agent"])
        .args(crate::moving::naming(name))
        .args(arguments);
    if key.is_some() {
        there
            .arg("--key-on-stdin")
            .stdin(std::process::Stdio::piped());
    }
    out.hand_over();
    let mut child = there.spawn().within("running lnk box run")?;
    if let (Some(key), Some(mut stdin)) = (&key, child.stdin.take()) {
        stdin
            .write_all(key.expose().as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            // Not a refusal: writing to a program Link just started failed.
            .within("handing the key to lnk box run")?;
    }
    let status = child.wait().within("running lnk box run")?;
    Ok(Done::passed(status.code().unwrap_or(1)))
}

/// Asks for what's missing: the model (one running here, or a key for a
/// hosted one), and the files folder. Only the services `harness` reaches
/// are offered.
pub(crate) async fn first_run(
    out: &mut Out,
    settings: &mut Settings,
    harness: &str,
    model: Option<String>,
    spec: Option<&link_agent_spec::Resolved>,
    fields: Option<&link_spec::FieldFlags>,
) -> Result<(), Report> {
    let selecting = selecting::changing(fields)
        || model.is_some()
        || settings
            .model
            .as_ref()
            .is_none_or(|model| model.name.is_none());
    if selecting {
        let spec = spec.within("the effective specification is needed to choose a model")?;
        let choice = selecting::Choice {
            saved: settings.model.as_ref(),
            wanted: model.as_deref(),
            spec,
            fields,
            reached: &reach::providers(harness)?,
        };
        let mut chosen = selecting::choose(out, &choice).map_err(|report| {
            if out.can_ask() || model.is_some() {
                report
            } else {
                let made = settings.path().exists();
                recovery(report, &out.typed(), &settings.name, made)
            }
        })?;
        if let Some(name) = &chosen.name {
            selecting::permitted(spec, &chosen.provider, name)?;
        }
        keyed::accepted(out, &mut chosen).await?;
        validation::selected(&chosen, Some(spec)).await?;
        settings.model = Some(chosen);
    } else if let Some(model) = settings
        .model
        .as_mut()
        .filter(|model| !model.is_local() && !settings::unkeyed(model))
        && let Some(key) = settings::key_from_env(model)
    {
        model.api_key = key;
    }
    for keyless in keyless(settings)? {
        out.block(keyless);
    }
    if let Some(refused) = small_models(settings)? {
        out.block(refused);
    }
    if settings.files.is_none() {
        let default = settings.files();
        let keep = keep_files(&default, YES.load(std::sync::atomic::Ordering::Relaxed));
        settings.files = Some(match out.ask(keep)? {
            true => default,
            false => {
                let dir = out.ask(
                    Question::text(sentence!("Which folder does your agent work in?"))
                        .flag("--run.files"),
                )?;
                absolute(expand(&dir))?
            }
        });
    }
    Ok(())
}

/// That the agent's list of models leaves out one its harness asks for by
/// itself, and the command that lists it: none when it leaves out none.
fn small_models(settings: &Settings) -> Result<Option<Report>, Report> {
    let spec = settings.spec()?;
    let provider = settings.model.as_ref().map(|model| model.provider.as_str());
    let allow = provider.and_then(|provider| spec.model_for(provider).allow);
    let (Some(provider), Some(allow)) = (provider, allow) else {
        return Ok(None);
    };
    // A harness that isn't here yet is the start's to refuse.
    let Ok(adapter) = link_agent::adapter::Adapter::find(settings.harness()) else {
        return Ok(None);
    };
    let small = settings.small_refused(&spec, &adapter.contract()?.small_models);
    if small.is_empty() {
        return Ok(None);
    }
    let mut lists = format!("lnk agent start --agent {}", settings.name);
    for name in allow.iter().chain(&small) {
        let name = match name.contains('/') {
            true => name.clone(),
            false => format!("{provider}/{name}"),
        };
        lists.push_str(&format!(" --model.allow {name}"));
    }
    Ok(Some(
        Report::warning(sentence!(
            "{} also asks for {}, which your agent may not run.",
            Name::new("harness", settings.harness()),
            Name::new("model", small.join(", "))
        ))
        .why(prose!(
            "It uses a smaller model for some helpers, and model.allow leaves it out. Those \
             helpers fail, and the answer goes on without them."
        ))
        .next(link_format::Command::fill(&lists, vec![]), "list it too"),
    ))
}

/// That each of its models at an address its settings give it, with no
/// secret named, is sent no key.
pub(crate) fn keyless(settings: &Settings) -> Result<Vec<Report>, Report> {
    use link_agent::transfer::Role;
    use link_secretive::Duplicate as _;
    let mut said = Vec::new();
    for (model, role) in [
        (&settings.model, Role::Model),
        (&settings.fallback, Role::Fallback),
    ] {
        let Some(model) = model else { continue };
        if !settings::unkeyed(model) || settings::named_secret(model).is_some() {
            continue;
        }
        let mut model = model.duplicate();
        model.name = Settings::model_name(&model, &settings.spec()?);
        if let Some(address) = settings::address_of(&model) {
            said.push(no_key(&settings.name, &model, role, address));
        }
    }
    Ok(said)
}

/// That `agent`'s `model`, at the `address` its settings give it, is sent
/// no key, and the commands that give it one.
fn no_key(agent: &str, model: &Model, role: link_agent::transfer::Role, address: &str) -> Report {
    let provider = Product::new(provider_name(&model.provider));
    let warning = Report::warning(sentence!(
        "Your {} key isn't sent to {}.",
        provider.clone(),
        Address::new(address)
    ));
    let at = link_model_contract::route::At::new(&model.provider, address);
    let (Ok(at), Some(set)) = (at, link_agent::transfer::address_again(agent, model, role)) else {
        return warning.why(prose!(
            "The key is for {}'s own address, and this model is at another. A model there \
             answers only if it needs no key: Link adds one only to an address over HTTPS, \
             where the provider's clients look.",
            provider
        ));
    };
    // Named for its host, since keeping a secret again replaces it.
    let named = |c: char| match c.is_ascii_alphanumeric() {
        true => c.to_ascii_uppercase(),
        false => '_',
    };
    let secret: String = at.host.chars().map(named).chain("_KEY".chars()).collect();
    let run = |command: &str| link_format::Command::fill(command, vec![]);
    warning
        .why(prose!(
            "The key is for {}'s own address, and this model is at another. A model there \
             answers only if it needs no key. If it takes one, keep it as a secret, let the \
             agent use it and name it for the address.",
            provider
        ))
        .next(
            run(&at.seals(&model.provider, &secret)),
            "keep the key it takes",
        )
        .next(
            run(&format!("lnk secret add {secret} --to agent:{agent}")),
            "let the agent use it",
        )
        .next(run(&format!("{set} --secret {secret}")), "send it there")
}

/// Whether the agent keeps its folder, `default`: `--yes` keeps it
/// unasked, as a start with no terminal does.
fn keep_files(default: &std::path::Path, yes: bool) -> Question<bool> {
    Question::confirm(
        sentence!(
            "Your agent works in {}. Keep that folder?",
            Path::new(default)
        ),
        true,
    )
    .why(prose!("The field flag --run.files picks another folder."))
    .unasked(sentence!(
        "Your agent works in {}, and --run.files picks another.",
        Path::new(default)
    ))
    .yes(yes)
}

/// Its fallback, as its spec's `[model] fallback_model` and `fallback`
/// say: a hosted model named as `model.default` names one, its key
/// [`FALLBACK_CREDENTIAL`], else as the model's is found. Refused where its
/// harness couldn't be handed it ([`Settings::fallback_unwired`]).
pub(crate) async fn set_fallback(out: &mut Out, settings: &mut Settings) -> Result<(), Report> {
    let spec = settings.spec()?.spec;
    let model = spec.model.clone().unwrap_or_default();
    // `[model] fallback = false`: none, whatever it had.
    let falls_back = model.fallback != Some(false);
    if !falls_back {
        settings.fallback = None;
    }
    // An alias of `[model.aliases]` names the model it stands for.
    let wanted = model
        .fallback_model
        .filter(|_| falls_back)
        .map(|name| spec.model_named(&name));
    if let Some(wanted) = wanted.as_ref() {
        let route = if let Some(level) = selecting::level(wanted) {
            let primary = settings
                .model
                .as_ref()
                .within("a level fallback needs a selected model service")?;
            let service = primary.provider.as_str();
            let maker = if service == "openrouter" {
                primary
                    .name
                    .as_deref()
                    .and_then(|name| name.split_once('/').map(|(maker, _)| maker))
            } else {
                Some(service)
            };
            let candidate = link_model_contract::resolve::recommend(
                &link_model_contract::resolve::facts_file()?,
                link_model_contract::policy::rules(),
                &link_model_contract::policy::load()?,
                &link_model_contract::resolve::Request {
                    service,
                    level,
                    maker,
                    rows: 1,
                    today: link_model_contract::today_day(),
                },
            )
            .ok_or_else(|| {
                Report::error(sentence!(
                    "Link has no {}-level recommendation through {}.",
                    level.to_string(),
                    service.to_string()
                ))
                .why(prose!("Name an exact fallback model."))
                .exit(Exit::Usage)
            })?;
            selecting::within_service(service, &candidate.id)?
        } else {
            routed(wanted)?
        };
        if route.provider == Provider::Local {
            return Err(Report::error(sentence!(
                "{} runs on this machine.",
                Name::new("model", route.to_string())
            ))
            .why(prose!(
                "A fallback is a hosted model, for when this machine's can't answer."
            ))
            .exit(Exit::Usage));
        }
        // One at an address set by hand stays there while its model is named.
        let kept = settings.fallback.as_ref().filter(|fallback| {
            settings::unkeyed(fallback)
                && fallback.provider == route.provider.id()
                && fallback.name.as_deref() == Some(route.id.as_str())
        });
        if kept.is_some() {
            return Ok(());
        }
        let given = fallback_key(|var| Secret::from_env(var).map(Secret::into_exposed));
        let key = match given {
            Some(key) => key,
            None => {
                match settings::key_for_provider(route.provider.id(), settings.fallback.as_ref()) {
                    Some(key) => key,
                    None => ask_key(out, route.provider.id(), &route.to_string())?,
                }
            }
        };
        let mut fallback = hosted_at(&route, &key)?;
        keyed::accepted(out, &mut fallback).await?;
        settings.fallback = Some(fallback);
    }
    if let Some(why) = settings.fallback_unwired()? {
        return Err(Report::error(sentence!("The fallback can't be used."))
            .why(Sentence::adopt(&why))
            .exit(Exit::Usage));
    }
    Ok(())
}

/// The variable a fallback's key is read from: off the command line,
/// which other users can see.
pub(crate) const FALLBACK_CREDENTIAL: &str = "LNK_FALLBACK_CREDENTIAL";

/// The fallback's key as given: [`FALLBACK_CREDENTIAL`] (from `get`) when it
/// holds one.
pub(crate) fn fallback_key(get: impl Fn(&str) -> Option<String>) -> Option<Secret> {
    get(FALLBACK_CREDENTIAL)
        .map(|key| Secret::from(key.trim().to_string()))
        .filter(|key| !key.is_empty())
}

/// A hosted provider's model, from its key.
pub(crate) fn hosted(key: &Secret, name: Option<String>) -> anyhow::Result<Model> {
    let key = key.expose_map(|k| k.trim().to_string());
    if key.is_empty() {
        anyhow::bail!("no key given: your agent needs a model (set {KEY_VARS_TEXT})");
    }
    let Some(provider) = settings::provider_of(key.expose()) else {
        anyhow::bail!("that doesn't look like an Anthropic, OpenAI or OpenRouter key (sk-...)");
    };
    Ok(Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: provider.into(),
        api_key: key,
        name,
        base_url: None,
    })
}

/// `wanted` placed: who serves it, as its ID says, a retired model read
/// as its successor, or why it can't be.
fn routed(wanted: &str) -> Result<Route, Report> {
    link_model_contract::retiring::follow(wanted.trim())
        .map_err(|why| format!("{why:#}"))
        .and_then(|wanted| Route::parse(&wanted))
        .map_err(|why| {
            Report::error(sentence!(
                "Can't tell where {} runs.",
                Name::typed("model", wanted)
            ))
            .why(Sentence::adopt(&why))
            .exit(Exit::Usage)
        })
}

/// Hosted model `route`, with `key`: refused when the key is another
/// provider's, so the name always says where the model is sent.
fn hosted_at(route: &Route, key: &Secret) -> Result<Model, Report> {
    if let Some(declared) = link_model_contract::providers::declared(route.provider.id()) {
        return declared_at(route, declared, key);
    }
    let model = hosted(key, Some(route.id.clone()))?;
    if model.provider != route.provider.id() {
        let theirs =
            Provider::of_saved(&model.provider).map_or("another provider", Provider::title);
        return Err(Report::error(sentence!(
            "{} is {}'s, and that key is {}'s.",
            Name::new("model", route.to_string()),
            Product::new(route.provider.title()),
            Product::new(theirs)
        ))
        .why(prose!(
            "A model goes only where its name says. Set {}, or name the model with {}'s prefix.",
            settings::key_var(route.provider.id())
                .unwrap_or("its key")
                .to_string(),
            Product::new(theirs)
        ))
        .exit(Exit::Usage));
    }
    Ok(model)
}

/// Model `route` of a provider at an address of its own (`link`): the
/// provider is the route's, never told by the key, and a key of another
/// kind is refused, so another provider's never goes to its address.
fn declared_at(
    route: &Route,
    declared: &link_model_contract::providers::Declared,
    key: &Secret,
) -> Result<Model, Report> {
    let key = key.expose_map(|k| k.trim().to_string());
    if !key.expose().starts_with(&declared.key_prefix) {
        return Err(Report::error(sentence!(
            "That isn't a {} key.",
            Product::new(declared.title.as_str())
        ))
        .why(prose!(
            "{} is {}'s, whose keys start with {}.",
            Name::new("model", route.to_string()),
            Product::new(declared.title.as_str()),
            declared.key_prefix.clone()
        ))
        .exit(Exit::Usage));
    }
    Ok(Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: route.provider.id().into(),
        api_key: key,
        name: Some(route.id.clone()),
        base_url: None,
    })
}

/// Local model `route`, found running here.
fn here(out: &mut Out, route: &Route) -> Result<Model, Report> {
    let runtimes = local_runtimes().map_err(|why| {
        Report::error(sentence!(
            "Can't look for {} on this machine.",
            Name::typed("model", route.to_string())
        ))
        .why(Sentence::adopt(&why))
    })?;
    if let Some(local) = find_local(&runtimes, &route.id) {
        chosen_among(out, &runtimes, &local)?;
        return Ok(local);
    }
    let found: Vec<_> = runtimes.iter().flat_map(|r| r.models.clone()).collect();
    let found = match found.is_empty() {
        true => "No models run here".to_string(),
        false => format!("Running here: {}", found.join(", ")),
    };
    Err(Report::error(sentence!(
        "No model named {} runs on this machine.",
        Name::typed("model", &route.id)
    ))
    .why(Sentence::adopt(&format!("{found}.")))
    .exit(Exit::Usage))
}

/// That `provider`'s key was found rather than asked for, and the flag
/// that picks the service it's for.
fn key_found(provider: &str) -> Note {
    Note(sentence!(
        "Using an available API credential for {}, and --model.service picks another service.",
        Product::new(provider_name(provider))
    ))
}

/// `provider`'s key for model `wanted`: the one this process was
/// answered already ([`answered`]), else an available matching credential,
/// else asked for. A credential never chooses the provider.
pub(crate) fn ask_key(out: &mut Out, provider: &str, wanted: &str) -> Result<Secret, Report> {
    answered::key(provider, || {
        if let Some(key) = settings::key_for_provider(provider, None)
            .or_else(|| settings::kept_key_for_provider(provider))
        {
            out.block(key_found(provider));
            return Ok(key);
        }
        asked_key(out, provider, wanted)
    })
}

/// Asks for provider `provider`'s key for model `wanted`, in a terminal;
/// without one, its variable answers.
fn asked_key(out: &mut Out, provider: &str, wanted: &str) -> Result<Secret, Report> {
    let who = provider_name(provider);
    let mut ask =
        Question::hidden(sentence!("What is your {} API key?", Product::new(who))).why(prose!(
            "{} is {}'s, so your agent needs a key for it, kept with its settings.",
            Name::new("model", wanted),
            Product::new(who)
        ));
    if let Some(var) = settings::key_var(provider) {
        ask = ask.variable(var);
    }
    out.ask(ask)
}

/// The model runtimes on this machine, from the models module (`lnk model list
/// --json`), or why it couldn't say (not installed, ...).
pub(crate) fn local_runtimes() -> Result<Vec<Runtime>, String> {
    let output = link_core::lnk()
        // An installed Ollama that's stopped starts, so its models are
        // offered rather than a download of one.
        .args(["model", "runtime", "list", "--json", "--start"])
        .output()
        .map_err(|err| format!("running lnk model list: {err}"))?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        return Err(link_format::clean(why.trim().trim_start_matches("Error: ")));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|err| format!("lnk model runtime list --json: {err}"))
}

/// `wanted` among the local models: its exact id, its name without a tag
/// (`qwen3` finds `qwen3:8b`), or else the only id starting with it
/// (`qwen` finds `qwen3.5:9b`). An id two runtimes serve is the one on a
/// runtime the owner added, if one is ([`served_by`] says which serve it).
pub(crate) fn find_local(runtimes: &[Runtime], wanted: &str) -> Option<Model> {
    let all = || {
        let (added, found): (Vec<_>, Vec<_>) = runtimes.iter().partition(|r| r.added);
        added
            .into_iter()
            .chain(found)
            .flat_map(|r| r.models.iter().map(move |m| (r, m)))
    };
    let prefixed: Vec<_> = all().filter(|(_, m)| m.starts_with(wanted)).collect();
    let (runtime, id) = all()
        .find(|(_, m)| *m == wanted)
        .or_else(|| all().find(|(_, m)| m.split_once(':').is_some_and(|(base, _)| base == wanted)))
        .or(match prefixed.as_slice() {
            [only] => Some(*only),
            _ => None,
        })?;
    Some(local_model(runtime, id))
}

/// The runtimes here that serve `id`.
pub(crate) fn served_by<'a>(runtimes: &'a [Runtime], id: &str) -> Vec<&'a Runtime> {
    runtimes
        .iter()
        .filter(|r| r.models.iter().any(|m| m == id))
        .collect()
}

/// Whether `model`, found among `runtimes` for `wanted`, is one of
/// several runtimes' of that id: taken from the one the owner added, and
/// said; refused, naming each, where none or several of them were.
fn chosen_among(out: &mut Out, runtimes: &[Runtime], model: &Model) -> Result<(), Report> {
    let id = model.name.as_deref().unwrap_or_default();
    let serving = served_by(runtimes, id);
    if serving.len() < 2 {
        return Ok(());
    }
    let each = Value::List(
        serving
            .iter()
            .map(|r| Value::from(format!("{} at {}", r.name, r.base_url)))
            .collect(),
    );
    match serving.iter().filter(|r| r.added).count() {
        1 => {
            out.block(Note(sentence!(
                "{} runs on {} here, so Link takes the one you added, at {}.",
                Name::new("model", id),
                each,
                Address::new(model.base_url.as_deref().unwrap_or_default())
            )));
            Ok(())
        }
        _ => Err(Report::error(sentence!(
            "{} runs on {} here, and Link can't tell which you mean.",
            Name::new("model", id),
            each
        ))
        .next(cmd!("lnk model runtime add <url>"), "add the one you want")
        .exit(Exit::Usage)),
    }
}

pub(crate) fn local_model(runtime: &Runtime, id: &str) -> Model {
    Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: if runtime.name == "Ollama" {
            "ollama"
        } else {
            "local"
        }
        .into(),
        api_key: Secret::default(),
        name: Some(id.to_string()),
        base_url: Some(runtime.base_url.clone()),
    }
}

/// Which of several keys set the agent thinks with: asked, each by its
/// provider and the variable it's set in, as any model is.
pub(crate) fn pick_key(
    out: &mut Out,
    named: &str,
    keys: &[settings::SetKey],
) -> Result<Secret, Report> {
    let options = keys
        .iter()
        .map(|set| {
            (
                Value::from(provider_name(set.provider).to_string()),
                phrase!("with the key in {}", Foreign::new(set.var)),
            )
        })
        .collect();
    let picked = ask_model(out, named, options)?;
    Ok(keys[picked].key.duplicate())
}

/// Model selection also runs inside team lifecycle commands, which have
/// no model flag. Recovery always names the individual agent's command.
fn ask_model(out: &mut Out, named: &str, options: Vec<(Value, Phrase)>) -> Result<usize, Report> {
    let made = Settings::path_of(named).exists();
    ask_model_of(out, named, made, options)
}

/// [`ask_model`] for an agent that `made` says exists, or doesn't yet.
fn ask_model_of(
    out: &mut Out,
    named: &str,
    made: bool,
    options: Vec<(Value, Phrase)>,
) -> Result<usize, Report> {
    let typed = out.typed();
    let question = Question::choose(
        sentence!("Which model should your agent think with?"),
        options,
    )
    .default(0);
    match made {
        true => out
            .ask(question)
            .map_err(|report| recovery(report, &typed, named, true)),
        // A refused create made no agent: its flag answers it, said in
        // the refusal's headline, and the create again is what to type,
        // whichever command asked (a team's start has no such flag).
        false => out
            .ask(question.flag("--model.default"))
            .map_err(|report| recovery(report, &typed, named, false)),
    }
}

/// `report` with what answers it: the model set for an agent `made`
/// already, or `typed`, where that's its create, again with a model.
fn recovery(mut report: Report, typed: &link_format::Command, named: &str, made: bool) -> Report {
    report.next = link_format::Next::default();
    if made {
        report.next(
            cmd!(
                "lnk agent model set <model> --agent {}",
                Name::new("agent", named)
            ),
            "choose this agent's model",
        )
    } else {
        report.next(
            crate::creating::with_a_model(typed, named),
            "make it again with its model",
        )
    }
}

/// The local model that suits this machine, the one the models module
/// installs (`lnk model list --fit --json`, a list of it alone), if any.
pub(crate) fn recommended() -> Option<String> {
    crate::answered::json_of::<Vec<String>>(
        link_core::lnk().args(["model", "list", "--fit", "--json"]),
        "lnk model list --fit --json",
    )?
    .into_iter()
    .next()
}

/// What installs `model`: the models module's own command, which asks
/// before it installs Ollama, never answered for the person.
fn install_args(model: &str) -> [&str; 3] {
    ["model", "install", model]
}

/// Installs `model` with the models module (and Ollama with it, once
/// the module has asked), then finds it running.
pub(crate) fn install_local(out: &mut Out, model: &str) -> Result<Model, Report> {
    let shown = Name::new("model", model);
    out.hand_over();
    let status = link_core::lnk()
        .args(install_args(model))
        .status()
        .within("running lnk model install")?;
    if !status.success() {
        return Err(
            Report::error(sentence!("Installing {} didn't finish.", &shown))
                .next(cmd!("lnk model install {}", &shown), "try again"),
        );
    }
    let runtimes = local_runtimes().map_err(|why| {
        Report::error(sentence!("Can't look for models.")).why(Sentence::adopt(&why))
    })?;
    find_local(&runtimes, model).ok_or_else(|| {
        Report::error(sentence!(
            "{} is installed, but Ollama doesn't list it.",
            &shown
        ))
    })
}

/// Whether `model` runs here with fewer than 30 billion parameters, as
/// its name says (`qwen3:8b`, `llama3.2-3b-instruct`): too few, as a
/// rule, to call tools reliably. A name with no size isn't judged.
pub(crate) fn small_model(model: &Model) -> bool {
    let Some(name) = model.name.as_deref().filter(|_| model.is_local()) else {
        return false;
    };
    name.to_ascii_lowercase()
        .split([':', '-', '_', '/'])
        .filter_map(|part| part.strip_suffix('b'))
        .filter_map(|size| size.parse::<f64>().ok())
        .any(|billions| billions < 30.0)
}

/// Why `model` can't be used from here, if it can't: a local one whose
/// runtime doesn't answer.
pub(crate) fn model_ready(model: &Model) -> Result<(), Report> {
    if model_answers(model) {
        return Ok(());
    }
    let (runtime, start) = match model.provider.as_str() {
        "ollama" => ("Ollama", Some(cmd!("ollama serve"))),
        _ => ("its runtime", None),
    };
    let mut report = Report::error(sentence!(
        "{} is on {} at {}, which isn't answering.",
        Name::new("model", model.name.as_deref().unwrap_or("the model")),
        Product::new(runtime),
        Address::new(model.base_url.as_deref().unwrap_or_default())
    ));
    if let Some(start) = start {
        report = report.next(start, "start Ollama, then run this again");
    }
    Err(report.next(
        cmd!("lnk agent start --model.default <another>"),
        "or use another model",
    ))
}

/// Whether `model` can be reached from here: a hosted one always is, a
/// local one when its runtime answers.
pub(crate) fn model_answers(model: &Model) -> bool {
    if !model.is_local() {
        return true;
    }
    model
        .base_url
        .as_deref()
        .and_then(settings::local_port)
        .is_some_and(port_answers)
}

pub(crate) fn provider_name(provider: &str) -> &str {
    match Provider::of_saved(provider).filter(|known| *known != Provider::Local) {
        Some(known) => known.title(),
        None => provider,
    }
}

#[cfg(test)]
mod examples;
#[cfg(test)]
pub(crate) use examples::example_models;

#[cfg(test)]
mod tests;
