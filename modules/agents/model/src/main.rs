//! `lnk-model`: the models module's commands. `lnk` runs it for `lnk
//! model ...`.

use link_actions::answer;
use link_format::clean;
use link_format::{
    Address, Done, Exit, Fields, Foreign, Name, Note, Out, Path, Product, Question, Refuser,
    Report, Sentence, Table, Text, Value, WithinExt, cmd, phrase, prose, sentence, states,
};
use link_model::cli::{self, Command};
use link_model::{added, constants, discover, install};

mod reading;

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::saved::own(&[
        link_model::added::saved,
        link_model_contract::facts_saved,
        link_model_contract::policy::saved,
    ]);
    link_core::describe_component!(link_model_contract::policy::Policy);
    link_settings::output::run(|out| {
        // Its runtime after it, so the guard took its secrets on one thread.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .within("starting its runtime")?;
        runtime.block_on(try_main(out))
    })
}

async fn try_main(out: &mut Out) -> Result<Done, Report> {
    let parsed = cli::parse();
    if let Command::RecommendationsSpecShow(given) = &parsed.command.command {
        let shown = if given.thing.is_none() && given.spec.is_none() && parsed.fields.is_empty() {
            let policy = link_model_contract::policy::load()?;
            if given.output.json {
                let format =
                    <link_model_contract::policy::Policy as link_spec::Specification>::format();
                String::from_utf8(format.print_json(&policy)?)
                    .within("encoding the model recommendations")?
            } else {
                link_spec::print_spec(&policy)?
            }
        } else {
            link_spec::show::<link_model_contract::policy::Policy>(given, &parsed.fields, None)?
        };
        if given.output.json {
            out.reply(
                &serde_json::from_str::<serde_json::Value>(&shown).map_err(anyhow::Error::from)?,
            );
        } else {
            out.data(shown.as_bytes());
        }
        return Ok(Done::shown());
    }
    let command = parsed.command.command;
    if matches!(
        &command,
        Command::ModelUsage(_)
            | Command::ModelContext(_)
            | Command::ModelChat(_)
            | Command::ModelEmbed(_)
            | Command::ModelTranscribe(_)
            | Command::ModelCount(_)
    ) && std::env::var("LNK_MODEL_URL")
        .ok()
        .is_none_or(|url| url.trim().is_empty())
    {
        return Err(link_model::cli_api::missing_context());
    }
    match command {
        Command::RecommendationsSpecShow(_) => unreachable!("handled before model commands"),
        Command::RecommendationsList(args) => return recommendations(out, &args, &parsed.fields),
        // A chat's model commands are its harness's to run, never parsed
        // here: their surfaces leave out the command line.
        Command::ModelGet(_) | Command::ModelHelp(_) | Command::ModelSet(_) => {
            return Err(Report::error(sentence!(
                "An agent's harness runs this command in its chat."
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent model set <model>"), "set an agent's model"));
        }
        Command::ModelUsage(_) => {
            let answer = link_model::cli_api::read("usage").await?;
            answer::answer::<cli::Usage>(out, &answer)?;
        }
        Command::ModelContext(args) => {
            let answer = link_model::cli_api::context(args.chat).await?;
            answer::answer::<cli::Context>(out, &answer)?;
        }
        Command::ModelChat(args) => {
            let answer = link_model::cli_api::request(out, "chat", args.request.as_deref()).await?;
            match out.is_json() {
                // The last line of its stream, after its text's.
                true => answer::line::<cli::Stream>(out, &answer)?,
                // Its text came as it streamed; the rest of the answer
                // after it.
                false => {
                    let mut rest = answer["answer"].clone();
                    if let Some(members) = rest.as_object_mut() {
                        members.remove("text");
                    }
                    out.answer(&rest);
                }
            }
        }
        Command::ModelEmbed(args) => {
            let answer =
                link_model::cli_api::request(out, "embed", args.request.as_deref()).await?;
            answer::answer::<cli::Embedded>(out, &answer)?;
        }
        Command::ModelTranscribe(args) => {
            let answer =
                link_model::cli_api::request(out, "transcribe", args.request.as_deref()).await?;
            answer::answer::<cli::Heard>(out, &answer)?;
        }
        Command::ModelCount(args) => {
            let answer =
                link_model::cli_api::request(out, "count", args.request.as_deref()).await?;
            answer::answer::<cli::Counted>(out, &answer)?;
        }
        Command::ModelList(cli::ModelListArgs { fit: true, .. }) => return fit(out),
        Command::ModelList(args) => return list(out, args.start).await,
        Command::RuntimeList(args) => {
            if args.start {
                install::start_installed(out).await;
            }
            // Every runtime: each found, and each the owner added
            // (`lnk model runtime add`), answering or not, so a name two
            // serve goes to theirs.
            let found = discover::discover().await;
            let runtimes: Vec<_> = discover::inventory(found, &added::load())
                .into_iter()
                .map(|listed| cli::Runtime {
                    added: listed.added.then_some(true),
                    state: match (listed.answering, listed.runtime.models.is_empty()) {
                        (false, _) => cli::RuntimeState::NotAnswering,
                        (true, true) => cli::RuntimeState::NoModels,
                        (true, false) => cli::RuntimeState::Running,
                    },
                    name: listed.runtime.name,
                    base_url: listed.runtime.base_url,
                    models: listed.runtime.models,
                })
                .collect();
            answer::reply::<cli::Runtimes>(out, &runtimes)?;
            return models(out).await;
        }
        Command::RuntimeAdd(args) => {
            return add(out, &args.url, &args.name).await;
        }
        Command::RuntimeRemove(args) => return remove(&args.name).await,
        Command::ProviderSet(args) => return provider_set(args.provider, args.kind),
        Command::Uninstall(given) => {
            let kept = install::kept();
            link_core::uninstall::run(&given, &kept, || Ok(()), |_| Ok(()))
                .within("removing what the models module installed")?;
            return Ok(Done::shown());
        }
        Command::ModelServe(args) => return serve(out, args).await,
        Command::ModelInstall(args) => {
            return install_model(out, args.model, args.yes).await;
        }
        Command::ModelDelete(args) => {
            return delete(out, &args.model, args.yes).await;
        }
        Command::ModelShow(args) => {
            let model = args.model;
            if model
                .as_deref()
                .is_some_and(|name| !link_model_contract::show::plain_name(name))
            {
                return Err(Report::error(sentence!("Invalid model name."))
                    .exit(Exit::Usage)
                    .next(cmd!("lnk model list"), "find model names running here"));
            }
            if model.is_none() && std::env::var_os("LNK_MODEL_URL").is_none() {
                return Err(
                    Report::error(sentence!("Name a model to inspect its details."))
                        .exit(Exit::Usage)
                        .next(cmd!("lnk model list"), "find model names running here"),
                );
            }
            let shown = link_model::cli_api::show(model).await?;
            // Granted a runtime (in an agent), its answer is the route's
            // `Shown` with whether its endpoint is ready; asked by its
            // owner, the model's state as blocks, which `lnk issue create`
            // puts in an issue.
            if std::env::var_os("LNK_MODEL_URL").is_some() {
                answer::answer::<cli::Shown>(out, &shown)?;
            } else {
                return show(out, &shown);
            }
        }
        Command::ModelBridge(args) => {
            let started = link_sandbox_route::bridge::Started {
                socket: args.socket,
                keys: args.keys,
                runtime: args.runtime,
                settings: args.settings,
            };
            link_model::bridge::serve(&started).await?
        }
    }
    Ok(Done::shown())
}

/// `lnk model list`: the names of the models running here.
async fn list(out: &mut Out, start: bool) -> Result<Done, Report> {
    let nothing = sentence!("No model runtime is running on this machine.");
    // What to say of none listed, and of a program that wasn't asked.
    let (mut none, mut others) = (nothing, None);
    let listed: Vec<String> = if let Ok(url) = std::env::var("LNK_MODEL_URL") {
        link_model_contract::chat::client::canonical::get(
            &link_model_contract::chat::client::canonical::client()?,
            &url,
            "list",
        )
        .await?
    } else {
        if start {
            install::start_installed(out).await;
        }
        let runtimes = discover::discover().await;
        if !runtimes.is_empty() {
            let named: Vec<String> = runtimes
                .iter()
                .map(|runtime| format!("{} at {}", clean(&runtime.name), runtime.base_url))
                .collect();
            none = Sentence::adopt(&format!("No models yet. Running: {}", named.join(", ")));
        }
        others = discover::others_said();
        let mut names: Vec<String> = runtimes
            .into_iter()
            .flat_map(|runtime| runtime.models)
            .filter(|name| link_model_contract::show::plain_name(name))
            .collect();
        names.sort();
        names.dedup();
        names
    };
    answer::reply::<cli::Names>(out, &listed)?;
    let mut table = Table::new(["Model"], none);
    for name in &listed {
        table.row([Name::new("model", clean(name))]);
    }
    out.block(table);
    if let Some(said) = others {
        out.block(Note(Sentence::adopt(&said)));
    }
    Ok(match listed.first() {
        Some(first) => Done::shown().next(
            cmd!(
                "lnk model serve --model {}",
                Name::new("model", clean(first))
            ),
            "serve it here",
        ),
        None => Done::shown()
            .next(cmd!("lnk model install"), "install a model with Ollama")
            .next(
                cmd!("lnk model runtime add <url>"),
                "add a runtime of yours",
            ),
    })
}

states! {
    /// A model runtime as `lnk model list` finds it.
    enum RuntimeState {
        Running("running") => Good,
        NoModels("no models") => Quiet,
        NotAnswering("not answering") => Bad,
    }
}

/// `lnk model serve`: a model's API on this machine, until stopped.
async fn serve(out: &mut Out, args: cli::ModelServeArgs) -> Result<Done, Report> {
    link_format::daemon::keeps_running();
    let cli::ModelServeArgs {
        upstream,
        model,
        port,
        json: _,
    } = args;
    // The runtimes asked once, and again only after starting Ollama.
    let mut found = None;
    if upstream.is_none() {
        let runtimes = discover::discover().await;
        // Never with LNK_SERVICES=off, which tests set.
        let ollama = install::ollama_installed().filter(|_| link_service::managed());
        match (runtimes.is_empty(), ollama) {
            // Installed but not running: start it rather than fail.
            (true, Some(ollama)) => {
                let _wait = out.activity(phrase!("Starting Ollama"));
                install::start_ollama(&ollama).await;
            }
            _ => found = Some(runtimes),
        }
    }
    let resolved = match (&upstream, found) {
        (None, Some(runtimes)) => link_model::choose(&runtimes, model.as_deref()),
        _ => link_model::resolve(upstream.as_deref(), model.as_deref()).await,
    };
    let target = match resolved {
        Ok(target) => target,
        Err(err) => {
            let missing = upstream.is_none()
                && model.as_deref().is_some_and(|model| {
                    err.to_string()
                        .starts_with(&format!("no model named {model:?}"))
                });
            let report = Report::error(Sentence::adopt(&err.to_string()));
            return Err(match (missing, &model) {
                // The code `lnk model serve` offers to install on.
                (true, Some(model)) => report
                    .next(cmd!("lnk model list"), "see what runs here")
                    .next(
                        cmd!("lnk model install {}", Name::new("model", clean(model))),
                        "install it with Ollama",
                    )
                    .exit(Exit::Usage),
                _ => report.next(cmd!("lnk model list"), "see what runs here"),
            });
        }
    };
    let runtime = target.runtime.map(|r| format!("{r}, ")).unwrap_or_default();
    let model = target
        .model
        .map_or("all models".into(), |m| format!("model {m}"));
    let description = format!("{}/v1 ({runtime}{model})", target.upstream);

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .within("opening its port")?;
    let url = format!(
        "http://{}",
        listener.local_addr().within("reading its port")?
    );
    // Kept while the server runs: `--json` ends it by closing stdin.
    let closed = if out.is_json() {
        answer::line::<cli::Serving>(
            out,
            &cli::Serving {
                url: url.clone(),
                description: description.clone(),
            },
        )?;
        Some(tokio::spawn(async {
            link_format::Reported::reported(
                tokio::io::copy(&mut tokio::io::stdin(), &mut tokio::io::sink()).await,
                "drain the model server's input",
            );
        }))
    } else {
        None
    };
    out.now(
        Fields::new()
            .key("Serving", Address::new(format!("{url}/v1")))
            .row("Using", Foreign::new(&description)),
    );
    match closed {
        // Its owner gone, the port closes at once, and what it already
        // took is answered for a while.
        Some(closed) => {
            let (gone, owner_gone) = tokio::sync::oneshot::channel();
            let serving = link_model::serve(listener, target.service, async move {
                let _ = closed.await;
                if gone.send(()).is_err() {
                    link_format::aside_failed("send to a listener", &"nothing is listening");
                }
            });
            tokio::pin!(serving);
            tokio::select! {
                served = &mut serving => served.within("serving")?,
                Ok(()) = owner_gone => {
                    if let Ok(served) =
                        tokio::time::timeout(constants::ANSWERING_AFTER_OWNER, serving).await
                    {
                        served.within("serving")?;
                    }
                }
            }
        }
        None => link_model::serve(listener, target.service, std::future::pending())
            .await
            .within("serving")?,
    }
    Ok(Done::shown())
}

async fn models(out: &mut Out) -> Result<Done, Report> {
    let listed = discover::inventory(discover::discover().await, &added::load());
    // Added addresses list even while nothing answers there.
    let (runtimes, silent): (Vec<_>, Vec<_>) = listed.into_iter().partition(|l| l.answering);
    let runtimes: Vec<_> = runtimes.into_iter().map(|l| l.runtime).collect();
    let silent: Vec<_> = silent.into_iter().map(|l| l.runtime).collect();
    let stopped = install::yours().is_ok()
        && !install::ollama_running().await
        && install::ollama_installed().is_some();
    let mut table = Table::new(
        ["Model", "Runtime", "Address", "State"],
        sentence!("No model runtime is running on this machine."),
    );
    for runtime in &runtimes {
        let at = || {
            (
                Product::new(runtime.name.as_str()),
                Address::new(runtime.base_url.as_str()),
            )
        };
        if runtime.models.is_empty() {
            let (name, address) = at();
            table.row([
                Value::from(String::new()),
                name.into(),
                address.into(),
                RuntimeState::NoModels.into(),
            ]);
        }
        for model in &runtime.models {
            let (name, address) = at();
            table.row([
                Value::from(Name::new("model", clean(model))),
                name.into(),
                address.into(),
                RuntimeState::Running.into(),
            ]);
        }
    }
    for runtime in &silent {
        table.row([
            Value::from(String::new()),
            Product::new(runtime.name.as_str()).into(),
            Address::new(runtime.base_url.as_str()).into(),
            RuntimeState::NotAnswering.into(),
        ]);
    }
    let empty = table.is_empty();
    out.block(table);
    if let Some(said) = discover::others_said() {
        out.block(Note(Sentence::adopt(&said)));
    }
    let first = runtimes.iter().flat_map(|r| r.models.first()).next();
    Ok(match (first, empty, stopped) {
        (Some(model), _, _) => Done::shown()
            .next(
                cmd!(
                    "lnk model serve --model {}",
                    Name::new("model", clean(model))
                ),
                "serve it here",
            )
            .next(cmd!("lnk model serve"), "serve a runtime here"),
        (None, true, true) => Done::shown().next(
            cmd!("lnk model list --start"),
            "start Ollama, which is installed",
        ),
        (None, _, _) => Done::shown()
            .next(cmd!("lnk model install"), "install a model with Ollama")
            .next(
                cmd!("lnk model runtime add <url>"),
                "add a runtime of yours",
            ),
    })
}

/// `lnk model runtime add`.
async fn add(out: &mut Out, url: &str, name: &str) -> Result<Done, Report> {
    let (base_url, outcome) = added::add(url, name).map_err(|why| {
        Report::error(Sentence::adopt(&why.to_string()))
            .next(
                cmd!("lnk model runtime add <url>"),
                "give an address like http://localhost:5000",
            )
            .exit(Exit::Usage)
    })?;
    let name = clean(name.trim());
    let address = Address::new(base_url.as_str());
    let done = match outcome {
        added::Outcome::Known(known) => sentence!(
            "Added {}, the default port of {}, which counts as yours.",
            address,
            Product::new(known)
        ),
        added::Outcome::Added => sentence!("Added {} at {}.", Product::new(name.as_str()), address),
        added::Outcome::Renamed => sentence!(
            "{} was added already; it's {} now.",
            address,
            Product::new(name.as_str())
        ),
    };
    let mut next = Done::success(done).changed("Kept in", Path::new(added::path()));
    match discover::probe_one(&name, &base_url).await {
        Some(runtime) if runtime.models.is_empty() => {
            out.block(Note(sentence!("It answers, and serves no models yet.")));
            next = next.next(cmd!("lnk model install"), "install a model with Ollama");
        }
        Some(runtime) => {
            let models: Vec<_> = runtime.models.iter().map(|m| clean(m)).collect();
            out.block(Note(sentence!(
                "It serves {}.",
                Foreign::new(&models.join(", "))
            )));
            next = next.next(
                cmd!(
                    "lnk agent start --model.default {}",
                    Name::new("model", format!("local/{}", models[0]))
                ),
                "your agent can use it",
            );
        }
        None => {
            out.block(Note(sentence!(
                "Nothing answers {} now.",
                Address::new(format!("{base_url}/v1/models"))
            )));
            next = next.next(cmd!("lnk model list"), "list its models while it runs");
        }
    }
    Ok(next)
}

/// `lnk model runtime remove`: a runtime `lnk model runtime add` added, removed.
async fn remove(name: &str) -> Result<Done, Report> {
    let gone = added::forget(name).map_err(|why| {
        Report::error(Sentence::adopt(&why.to_string()))
            .next(cmd!("lnk model runtime list"), "list the runtimes it knows")
    })?;
    let names: Vec<String> = gone
        .iter()
        .map(|g| format!("{} at {}", clean(&g.name), g.base_url))
        .collect();
    Ok(
        Done::success(sentence!("Removed {}.", Foreign::new(&names.join(", ")))).next(
            cmd!("lnk model runtime add <url>"),
            "add a runtime of yours",
        ),
    )
}

/// `lnk model provider set`.
fn provider_set(
    provider: link_model_contract::stand_in::HostedProvider,
    kind: link_model_contract::stand_in::ProviderKind,
) -> Result<Done, Report> {
    use link_actions::value::Words;
    use link_model_contract::stand_in::ProviderKind;
    added::set_provider(provider, kind).map_err(|why| {
        Report::error(Sentence::adopt(&format!("{why:#}"))).next(
            cmd!(
                "lnk model provider set {} --kind {}",
                provider.word(),
                kind.word()
            ),
            "try again",
        )
    })?;
    let said = match kind {
        ProviderKind::StandIn => sentence!(
            "{}'s models answer from the stand-in on this machine, with no key and nothing spent.",
            Foreign::new(provider.word())
        ),
        ProviderKind::Hosted => sentence!(
            "{}'s models go to {} again, with your key.",
            Foreign::new(provider.word()),
            Foreign::new(provider.word())
        ),
    };
    Ok(Done::success(said).next(cmd!("lnk model list"), "list the models"))
}

/// `lnk model install`.
async fn install_model(out: &mut Out, model: Option<String>, yes: bool) -> Result<Done, Report> {
    let model = match model {
        Some(model) => model,
        None => {
            let pick = install::recommend().map_err(|why| {
                Report::error(Sentence::adopt(&why.to_string())).next(
                    cmd!("lnk model install <model>"),
                    "name a model to install one anyway",
                )
            })?;
            out.block(Note(Sentence::adopt(&format!(
                "Installing {} (about {}): {}",
                pick.model, pick.size, pick.why
            ))));
            pick.model
        }
    };
    install::ensure_ollama(out, yes).await?;
    let ollama = discover::probe_one("Ollama", install::OLLAMA)
        .await
        .within("Ollama stopped answering")?;
    let shown = Name::new("model", clean(&model));
    let done = if let Ok((_, id)) = discover::find_model(std::slice::from_ref(&ollama), &model) {
        sentence!("{} is installed already.", Name::new("model", clean(&id)))
    } else {
        install::pull(out, install::OLLAMA, &model).await?;
        sentence!("Installed {}.", &shown)
    };
    let readers = link_model_contract::readers::QUESTION
        .ask(&link_model_contract::readers::ReadersAsk {
            model: model.clone(),
        })
        .into_iter()
        .map(|answer| answer.reply);
    for note in reading::still_reading(readers) {
        out.block(note);
    }
    Ok(Done::success(done)
        .next(
            cmd!(
                "lnk agent start --model.default {}",
                Name::new("model", format!("local/{}", clean(&model)))
            ),
            "an agent thinks with it",
        )
        .next(cmd!("lnk model serve --model {}", &shown), "serve it here"))
}

/// The refusal for `model` when a runtime other than Ollama serves it.
async fn served_elsewhere(model: &str) -> Result<(), Report> {
    match discover::held_elsewhere(&discover::discover().await, model) {
        Some(why) => Err(Report::error(Sentence::adopt(&why))
            .exit(Exit::Usage)
            .next(cmd!("lnk model runtime list"), "see each runtime")),
        None => Ok(()),
    }
}

/// `lnk model delete`: a model deleted from Ollama.
async fn delete(out: &mut Out, model: &str, yes: bool) -> Result<Done, Report> {
    if let Err(theirs) = install::yours() {
        served_elsewhere(model).await?;
        return Err(theirs);
    }
    let Some(ollama) = discover::probe_one("Ollama", install::OLLAMA).await else {
        served_elsewhere(model).await?;
        return Err(Report::error(sentence!(
            "Ollama isn't running here, and Link removes only Ollama's models."
        ))
        .next(
            cmd!("lnk model list --start"),
            "start Ollama, if it is installed",
        ));
    };
    let found = discover::find_model(std::slice::from_ref(&ollama), model);
    if found.is_err() {
        served_elsewhere(model).await?;
    }
    let (_, id) = found.map_err(|why| {
        Report::error(Sentence::adopt(&why.to_string()))
            .next(cmd!("lnk model list"), "see the models that run here")
    })?;
    let id = Name::new("model", clean(&id));
    let sure =
        out.ask(Question::confirm(sentence!("Delete {} from Ollama?", &id), true).yes(yes))?;
    if !sure {
        return Err(Report::refusal(
            Refuser::Person,
            sentence!("Not deleting {}.", &id),
        ));
    }
    install::delete(install::OLLAMA, id.as_str()).await?;
    Ok(
        Done::success(sentence!("Deleted {}.", &id))
            .next(cmd!("lnk model list"), "see what's left"),
    )
}

/// `lnk model list --fit`: the model that suits this machine, and why.
fn fit(out: &mut Out) -> Result<Done, Report> {
    let pick = install::recommend();
    // Nothing fits: no name.
    let names: Vec<String> = pick.iter().map(|pick| pick.model.clone()).collect();
    answer::reply::<cli::Names>(out, &names)?;
    Ok(match pick {
        Ok(pick) => {
            let model = Name::new("model", clean(&pick.model));
            out.block(Text(prose!(
                "{} (about {}): {}.",
                &model,
                Foreign::new(&pick.size),
                Foreign::new(pick.why.trim_end_matches('.'))
            )));
            Done::shown().next(cmd!("lnk model install"), "install it")
        }
        Err(why) => {
            out.block(Text(prose!(
                "None: {}.",
                Foreign::new(why.trim_end_matches('.'))
            )));
            Done::shown().next(
                cmd!("lnk model install <model>"),
                "name a model to install one anyway",
            )
        }
    })
}

/// `lnk model show <model>`: what Link knows of it, and what its runtime
/// says of it.
fn show(out: &mut Out, shown: &link_model_contract::show::Shown) -> Result<Done, Report> {
    answer::reply::<cli::Shown>(out, shown)?;
    let tokens = |n: Option<u32>| n.map_or("?".to_string(), |n| n.to_string());
    let mut fields = Fields::new().key("Model", Name::new("model", clean(&shown.name)));
    match &shown.facts {
        Some(facts) => {
            let thinks = facts
                .thinking
                .map(|t| serde_json::to_value(t).unwrap_or_default())
                .and_then(|t| t.as_str().map(str::to_string))
                .unwrap_or_else(|| "?".into());
            let price = facts
                .price
                .map_or("?".to_string(), |p| format!("{}, {}", p.input, p.output));
            fields = fields
                .row("Window", Foreign::new(&tokens(facts.window)))
                .row("Answer", Foreign::new(&tokens(facts.answer)))
                .row("Thinks", Foreign::new(&thinks))
                .row("$/M in, out", Foreign::new(&price));
        }
        None => fields = fields.row("Facts", Foreign::new("none known")),
    }
    out.block(fields);
    Ok(Done::shown().next(cmd!("lnk model list"), "see the models that run here"))
}

/// `lnk model recommendations list`: the rows the picker shows for a
/// service and level, cheapest first, from the facts alone. With `--all`,
/// every model your filters and `--maker` leave, with every column, those
/// restricted or outside Link's own window among them.
fn recommendations(
    out: &mut Out,
    args: &link_model::cli::RecommendationsListArgs,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    use link_model::cli::RecommendationsListArgsLevel as Asked;
    use link_model_contract::policy::{self, Level};
    use link_model_contract::resolve::{self, Outcome, Request};
    let level = match args.level {
        Asked::Min => Level::Min,
        Asked::Low => Level::Low,
        Asked::Medium => Level::Medium,
        Asked::High => Level::High,
        Asked::Max => Level::Max,
    };
    let file = resolve::facts_file()?;
    let owner = match args.spec.as_deref() {
        Some(path) => link_spec::fields::read_with::<policy::Policy>(Some(path), fields)?.spec,
        None => link_spec::fields::over(&policy::load()?, fields)?,
    };
    let rules = policy::rules();
    let held = resolve::entries(&file, &args.service);
    if held.is_empty() {
        return Err(Report::error(sentence!(
            "Link holds no models served through {}.",
            clean(&args.service)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk model list"), "list the models it knows"));
    }
    // A maker is named by its key or by the name the table prints.
    let maker_key = match &args.maker {
        None => None,
        Some(maker) => match resolve::maker_key(&held, maker) {
            Ok(key) => Some(key),
            Err(have) => {
                return Err(Report::error(sentence!(
                    "No maker with key or name {} has models through {}.",
                    clean(maker),
                    clean(&args.service)
                ))
                .why(link_format::Prose::from(Sentence::adopt(&format!(
                    "Its makers are {}.",
                    clean(&have.join(", "))
                ))))
                .exit(Exit::Usage));
            }
        },
    };
    let asked = args.rows.map_or(rules.rows, |n| n as usize).max(1);
    let request = Request {
        service: &args.service,
        level,
        maker: maker_key.as_deref(),
        rows: asked,
        today: link_model_contract::today_day(),
    };
    let outcome = resolve::resolve(&file, rules, &owner, &request);
    // One line, only where you changed Link's data rule.
    match policy::data(&owner) {
        _ if out.is_json() => {}
        policy::Data::ZeroRetention => out.data(b"Data rule: only hosts that keep nothing.\n"),
        policy::Data::TrainingAllowed => out.data(b"Data rule: hosts may train on prompts.\n"),
        policy::Data::NoTraining => {}
    }
    if let Outcome::Barred(why) = &outcome {
        return Err(Report::error(Sentence::adopt(why))
            .why(prose!("Choose another service."))
            .exit(Exit::Usage));
    }
    // The full list is every model your filters and the maker leave.
    let everything = args.all.then(|| {
        resolve::offered(
            &file,
            &owner,
            &args.service,
            maker_key.as_deref(),
            request.today,
        )
    });
    let nothing = match (&everything, &outcome) {
        (Some(everything), _) => everything.is_empty(),
        (None, outcome) => !matches!(outcome, Outcome::Picked(_)),
    };
    if nothing {
        let who = clean(&args.service);
        let why = resolve::blame(&file, rules, &owner, &request).join("; ");
        let headline = match why.is_empty() {
            true => sentence!("No model can be recommended through {}.", who),
            false => sentence!(
                "No model can be recommended through {}: {}.",
                who,
                clean(&why)
            ),
        };
        // Where models qualify and none can be chosen, `--all` lists them.
        let listable = !args.all
            && !resolve::offered(&file, &owner, &args.service, request.maker, request.today)
                .is_empty();
        let advice = Sentence::adopt(&resolve::advice(&owner, request.maker, listable));
        return Err(Report::error(headline).why(advice).exit(Exit::Usage));
    }
    let Some(everything) = everything else {
        let Outcome::Picked(pick) = &outcome else {
            unreachable!("a refusal above leaves a pick");
        };
        return recommended_table(out, args, pick, level, &owner, rules);
    };
    let (cheapest, best, top) = match &outcome {
        Outcome::Picked(pick) => (
            Some(pick.rows[pick.cheapest].id.clone()),
            Some(pick.rows[pick.recommended].id.clone()),
            pick.top.map(|at| pick.rows[at].id.clone()),
        ),
        _ => (None, None, None),
    };
    if out.is_json() {
        let rows = everything
            .iter()
            .map(|row| {
                row_of(
                    row,
                    cheapest.as_deref(),
                    best.as_deref(),
                    top.as_deref(),
                    rules,
                )
            })
            .collect();
        out.reply(&link_model_contract::declared::Recommended(rows));
        return Ok(Done::shown());
    }
    let (header, lines) = link_model_contract::table::full(
        &everything,
        cheapest.as_deref(),
        best.as_deref(),
        top.as_deref(),
    );
    out.data(format!("{header}\n{}\n", lines.join("\n")).as_bytes());
    if everything.iter().any(|e| e.placed.is_some()) {
        out.data(format!("{}\n", link_model_contract::table::PLACED_LINE).as_bytes());
    }
    if let (Some(index), true) = (&file.index, everything.iter().any(|e| e.score.is_some())) {
        out.data(format!("{}\n", link_model_contract::table::scores_line(index)).as_bytes());
    }
    Ok(Done::shown())
}

/// One row of the answer, as JSON gives it.
fn row_of(
    row: &link_model_contract::resolve::Entry,
    cheapest: Option<&str>,
    recommended: Option<&str>,
    top: Option<&str>,
    rules: &link_model_contract::policy::Rules,
) -> link_model_contract::declared::RecommendedRow {
    use link_model_contract::declared::{RecommendedRowLevel as L, RecommendedRowScoreHow as H};
    link_model_contract::declared::RecommendedRow {
        id: row.id.clone(),
        name: row.name.clone(),
        maker: row.maker.clone(),
        price: row.price,
        score: row.level_score(),
        score_how: match row.how() {
            "listed" => Some(H::Listed),
            "estimated" => Some(H::Estimated),
            "guessed" => Some(H::Guessed),
            _ => None,
        },
        level: Some(match rules.level_of(row.level_score().unwrap_or(-1.0)) {
            link_model_contract::policy::Level::Min => L::Min,
            link_model_contract::policy::Level::Low => L::Low,
            link_model_contract::policy::Level::Medium => L::Medium,
            link_model_contract::policy::Level::High => L::High,
            link_model_contract::policy::Level::Max => L::Max,
        }),
        cheapest: (cheapest == Some(row.id.as_str())).then_some(true),
        license: row.license.clone(),
        license_class: row.class.map(|class| match class {
            link_model_contract::License::Permissive => {
                link_model_contract::declared::RecommendedRowLicenseClass::Permissive
            }
            link_model_contract::License::Restricted => {
                link_model_contract::declared::RecommendedRowLicenseClass::Restricted
            }
        }),
        country: row.country.clone(),
        weights: row.weights.map(|w| match w {
            link_model_contract::Weights::Open => {
                link_model_contract::declared::RecommendedRowWeights::Open
            }
            link_model_contract::Weights::Closed => {
                link_model_contract::declared::RecommendedRowWeights::Closed
            }
        }),
        recommended: (recommended == Some(row.id.as_str())).then_some(true),
        top_score: (top == Some(row.id.as_str())).then_some(true),
    }
}

/// The default table: the level's rows, three of them labeled.
fn recommended_table(
    out: &mut Out,
    args: &link_model::cli::RecommendationsListArgs,
    pick: &link_model_contract::resolve::Pick,
    level: link_model_contract::policy::Level,
    owner: &link_model_contract::policy::Policy,
    rules: &link_model_contract::policy::Rules,
) -> Result<Done, Report> {
    if out.is_json() {
        let cheapest = pick.rows[pick.cheapest].id.as_str();
        let best = pick.rows[pick.recommended].id.as_str();
        let top = pick.top.map(|at| pick.rows[at].id.as_str());
        let rows = pick
            .rows
            .iter()
            .map(|row| row_of(row, Some(cheapest), Some(best), top, rules))
            .collect();
        out.reply(&link_model_contract::declared::Recommended(rows));
        return Ok(Done::shown());
    }
    if pick.level != level {
        let line = link_model_contract::resolve::stepped(
            level,
            pick.level,
            &args.service,
            owner,
            args.maker.as_deref(),
        );
        out.data(format!("{line}\n").as_bytes());
    }
    let (header, lines) =
        link_model_contract::table::short(&pick.rows, pick.cheapest, pick.recommended, pick.top);
    out.data(format!("{header}\n{}\n", lines.join("\n")).as_bytes());
    for line in link_model_contract::table::placed_note(
        &pick.rows,
        pick.at(link_model_contract::policy::pick(owner)),
    ) {
        out.data(format!("{line}\n").as_bytes());
    }
    // The models your policy and maker leave, not shown here.
    if pick.hidden > 0 {
        out.data(
            format!(
                "{} more models pass your filters, in any level, with --all.\n",
                pick.hidden
            )
            .as_bytes(),
        );
    }
    Ok(Done::shown())
}
