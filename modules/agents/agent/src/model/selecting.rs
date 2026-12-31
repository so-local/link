//! One service-first model chooser for every agent lifecycle entry point.

use super::*;
use link_model_contract::policy::{self, Level};
use link_model_contract::resolve::{self, Entry, Outcome, Pick, Request};
use link_model_contract::table;

fn usage(why: impl std::fmt::Display) -> Report {
    Report::error(Sentence::adopt(&why.to_string())).exit(Exit::Usage)
}

pub(super) fn level(name: &str) -> Option<Level> {
    resolve::level(name)
}

fn given(fields: Option<&link_spec::FieldFlags>, field: &str) -> bool {
    fields.is_some_and(|fields| fields.get(&["model", field]).is_some())
}

pub(super) fn changing(fields: Option<&link_spec::FieldFlags>) -> bool {
    ["level", "service", "maker"]
        .into_iter()
        .any(|field| given(fields, field))
}

/// Bind a handoff to an explicit route or service. Level and custom aliases
/// are resolved on the target, where its saved model and specification live.
pub(super) fn explicit_provider(
    wanted: Option<&str>,
    service: Option<&str>,
) -> Result<Option<Provider>, Report> {
    if let Some(service) = service {
        let provider = Provider::of_saved(service)
            .ok_or_else(|| usage(format!("No installed model service named {service}.")))?;
        if let Some(wanted) = wanted.filter(|name| level(name).is_none()) {
            within_service(service, wanted)?;
        }
        return Ok(Some(provider));
    }
    let Some(wanted) = wanted.filter(|name| level(name).is_none()) else {
        return Ok(None);
    };
    if !wanted.contains('/') && link_model_contract::roles::role(wanted).is_none() {
        return Ok(None);
    }
    routed(wanted).map(|route| Some(route.provider))
}

/// A native ID entered in a service's picker stays on that service.
pub(super) fn within_service(service: &str, name: &str) -> Result<Route, Report> {
    Route::on_provider(name, service).map_err(usage)
}

/// `services`, of which a harness reaches those in `reached`: all of them,
/// where it names none.
fn reachable(mut services: Vec<(String, String)>, reached: &[String]) -> Vec<(String, String)> {
    services.retain(|(service, _)| super::reach::may_reach(reached, service));
    services
}

fn service(out: &mut Out, reached: &[String]) -> Result<String, Report> {
    let mut services = vec![
        ("openai".to_string(), "OpenAI".to_string()),
        ("anthropic".to_string(), "Anthropic".to_string()),
        ("openrouter".to_string(), "OpenRouter".to_string()),
    ];
    services.extend(
        link_model_contract::providers::available()
            .into_iter()
            .map(|(name, declaration)| (name.to_string(), declaration.title.clone())),
    );
    services.push(("local".into(), "On this computer".into()));
    let services = reachable(services, reached);
    let options = services
        .iter()
        .map(|(_, title)| (Value::from(title.clone()), phrase!("model service")))
        .collect();
    let picked = out.ask(
        Question::choose(
            sentence!("Which model service would you like to use?"),
            options,
        )
        .flag("--model.service"),
    )?;
    Ok(services[picked].0.clone())
}

fn enter(out: &mut Out, service: &str, spec: &link_agent_spec::Resolved) -> Result<Route, Report> {
    let name = out.ask(
        Question::text(sentence!("What model ID would you like to use?")).flag("--model.default"),
    )?;
    let name = spec.spec.model_named(&name);
    if let Some(level) = level(&name) {
        let maker = spec
            .spec
            .model
            .as_ref()
            .and_then(|model| model.maker.clone());
        return recommended(out, service, maker, level, false, spec);
    }
    within_service(service, &name)
}

/// A question's options set as table rows: each its text, nothing said after.
fn rows(lines: &[String], extra: &[String]) -> Vec<(Value, Phrase)> {
    lines
        .iter()
        .chain(extra)
        .map(|line| (Value::from(line.clone()), Phrase::from("")))
        .collect()
}

/// What a request for `level` is answered with: the table, the person's
/// pick from it, and Enter taking the recommended row.
fn recommended(
    out: &mut Out,
    service: &str,
    maker_name: Option<String>,
    level: Level,
    explicit: bool,
    spec: &link_agent_spec::Resolved,
) -> Result<Route, Report> {
    let file = resolve::facts_file()?;
    let policy = policy::load()?;
    let rules = policy::rules();
    // A maker is named by its key or by the name the table prints.
    let maker_name = match maker_name {
        None => None,
        Some(named) => match resolve::maker_key(&resolve::entries(&file, service), &named) {
            Ok(key) => Some(key),
            Err(have) if have.is_empty() => Some(named),
            Err(have) => {
                return Err(usage(format!(
                    "No maker with key or name {named} has models through {service}."
                ))
                .why(Sentence::adopt(&format!(
                    "Its makers are {}.",
                    have.join(", ")
                ))));
            }
        },
    };
    let request = Request {
        service,
        level,
        maker: maker_name.as_deref(),
        rows: rules.rows,
        today: link_model_contract::today_day(),
    };
    match resolve::resolve(&file, rules, &policy, &request) {
        Outcome::Unserved => enter(out, service, spec),
        Outcome::Barred(why) => {
            if !out.can_ask() {
                return Err(usage(why).why(prose!(
                    "Set --model.default, or choose another --model.service."
                )));
            }
            out.block(Note(Sentence::adopt(&why)));
            enter(out, service, spec)
        }
        Outcome::Picked(pick) => {
            if pick.level != level {
                out.block(Note(Sentence::adopt(&resolve::stepped(
                    level,
                    pick.level,
                    service,
                    &policy,
                    maker_name.as_deref(),
                ))));
            }
            if explicit {
                return within_service(service, &pick.rows[pick.at(policy::pick(&policy))].id);
            }
            match table_pick(out, &file, &policy, service, maker_name.as_deref(), &pick)? {
                Some(id) => within_service(service, &id),
                None => enter(out, service, spec),
            }
        }
        Outcome::Short { .. } => {
            let (headline, options) = stuck(&file, rules, &policy, &request);
            if !out.can_ask() {
                // Only the flags this command has: never a listing flag.
                let loosen = resolve::effective(&policy, request.maker).narrows();
                return Err(usage(headline).why(if loosen {
                    prose!(
                        "Set --model.default, choose another --model.service, or loosen your filters (--model.maker or your policy file)."
                    )
                } else {
                    prose!("Choose a model with --model.default, or use another --model.service.")
                }));
            }
            out.block(Note(Sentence::adopt(&headline)));
            let picked = out.ask(
                Question::choose(
                    sentence!("What would you like to do?"),
                    rows(&[], &options.iter().map(|o| o.text()).collect::<Vec<_>>()),
                )
                .flag("--model.default"),
            )?;
            match options[picked] {
                Way::ShowEvery => {
                    let all = full_list(&file, &policy, service, request.maker);
                    match full_view(out, &file, &all, None, None, None)? {
                        Some(id) => within_service(service, &id),
                        None => enter(out, service, spec),
                    }
                }
                Way::EnterId => enter(out, service, spec),
            }
        }
    }
}

/// What a person may do where no model can be recommended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    ShowEvery,
    EnterId,
}

impl Way {
    fn text(self) -> String {
        match self {
            Self::ShowEvery => "Show every model",
            Self::EnterId => "Enter a model ID",
        }
        .to_string()
    }
}

/// What the picker says and offers when no model can be recommended: the
/// headline, and what the person may do, in order. A maker is one of the
/// filters, so it changes neither: the same filters give the same question,
/// whoever set them.
fn stuck(
    file: &link_model_contract::File,
    rules: &policy::Rules,
    policy: &policy::Policy,
    request: &Request<'_>,
) -> (String, Vec<Way>) {
    let why = resolve::blame(file, rules, policy, request).join("; ");
    let headline = match why.is_empty() {
        true => format!("No model can be recommended through {}.", request.service),
        false => format!(
            "No model can be recommended through {}: {why}.",
            request.service
        ),
    };
    // Every model the filters leave, where any is left.
    let left = !full_list(file, policy, request.service, request.maker).is_empty();
    let mut options = vec![Way::EnterId];
    if left {
        options.insert(0, Way::ShowEvery);
    }
    (headline, options)
}

/// The default table, or the full view it leads to, and the model chosen
/// from it; none when the person asks to name one.
fn table_pick(
    out: &mut Out,
    file: &link_model_contract::File,
    policy: &policy::Policy,
    service: &str,
    maker: Option<&str>,
    pick: &Pick,
) -> Result<Option<String>, Report> {
    let (header, lines) = table::short(&pick.rows, pick.cheapest, pick.recommended, pick.top);
    let more = match pick.hidden {
        0 => "Show every model".to_string(),
        hidden => format!("Show every model   {hidden} more"),
    };
    let mut prompt = "Which model would you like to use?".to_string();
    // A chosen maker is named as the policy's makers are.
    let mut set = policy
        .filter
        .as_ref()
        .filter(|f| f.is_set())
        .map_or_else(Vec::new, |filter| filter.describe());
    set.extend(maker.map(|maker| format!("makers: {maker}")));
    if !set.is_empty() {
        prompt = format!("Which model would you like to use? ({})", set.join(", "));
    }
    let mut question = Question::choose(Sentence::adopt(&prompt), rows(&lines, &[more]))
        .header(header)
        .flag("--model.default");
    let note = table::placed_note(&pick.rows, pick.at(policy::pick(policy)));
    if !note.is_empty() {
        question = question.footer(note.join("\n"));
    }
    question = question.default(pick.at(policy::pick(policy)));
    let picked = out.ask(question)?;
    if let Some(row) = pick.rows.get(picked) {
        return Ok(Some(row.id.clone()));
    }
    every(out, file, policy, service, maker, pick)
}

/// The models the full view offers: what `lnk model recommendations list
/// --all` lists, every model of the service that passes your policy's
/// filters and the maker, if one is chosen.
pub(super) fn full_list(
    file: &link_model_contract::File,
    policy: &policy::Policy,
    service: &str,
    maker: Option<&str>,
) -> Vec<Entry> {
    resolve::offered(
        file,
        policy,
        service,
        maker,
        link_model_contract::today_day(),
    )
}

/// Every model the service serves that passes the filters, with every fact
/// a filter uses.
fn every(
    out: &mut Out,
    file: &link_model_contract::File,
    policy: &policy::Policy,
    service: &str,
    maker: Option<&str>,
    pick: &Pick,
) -> Result<Option<String>, Report> {
    let all = full_list(file, policy, service, maker);
    let top = pick.top.map(|at| pick.rows[at].id.as_str());
    full_view(
        out,
        file,
        &all,
        Some(pick.rows[pick.cheapest].id.as_str()),
        Some(pick.rows[pick.recommended].id.as_str()),
        top,
    )
}

/// Every model in `all`, to choose from; none when the person asks to
/// name one. The scores line shows only where some row has a score.
fn full_view(
    out: &mut Out,
    file: &link_model_contract::File,
    all: &[Entry],
    cheapest: Option<&str>,
    recommended: Option<&str>,
    top: Option<&str>,
) -> Result<Option<String>, Report> {
    let (header, lines) = table::full(all, cheapest, recommended, top);
    let mut question = Question::choose(
        sentence!("Which model would you like to use?"),
        rows(&lines, &["Enter a model ID".to_string()]),
    )
    .header(header)
    .flag("--model.default");
    if let (Some(index), true) = (&file.index, all.iter().any(|e| e.score.is_some())) {
        question = question.footer(table::scores_line(index));
    }
    let picked = out.ask(question)?;
    Ok(all.get(picked).map(|row| row.id.clone()))
}

fn local(out: &mut Out) -> Result<Option<Model>, Report> {
    loop {
        let runtimes = local_runtimes().map_err(|why| {
            Report::error(sentence!("Couldn't discover models on this computer."))
                .why(Sentence::adopt(&why))
        })?;
        let models: Vec<_> = runtimes
            .iter()
            .flat_map(|runtime| runtime.models.iter().map(move |id| (runtime, id)))
            .collect();
        if !models.is_empty() {
            let mut options: Vec<_> = models
                .iter()
                .map(|(runtime, id)| {
                    (
                        Value::from((*id).clone()),
                        phrase!(
                            "in {} at {}",
                            Product::new(&runtime.name),
                            Address::new(&runtime.base_url)
                        ),
                    )
                })
                .collect();
            options.push((
                Value::from("Choose another service"),
                phrase!("return to service selection"),
            ));
            let picked = out.ask(
                Question::choose(
                    sentence!("Which model on this computer would you like to use?"),
                    options,
                )
                .flag("--model.default"),
            )?;
            return Ok(models
                .get(picked)
                .map(|(runtime, id)| local_model(runtime, id)));
        }
        out.block(Note(sentence!("No local models were found.")));
        let picked = out.ask(
            Question::choose(
                sentence!("What would you like to do?"),
                vec![
                    (
                        Value::from("Install a model with Ollama"),
                        phrase!("use this computer"),
                    ),
                    (
                        Value::from("Connect another model server"),
                        phrase!("a server on this computer"),
                    ),
                    (
                        Value::from("Choose a hosted service"),
                        phrase!("return to service selection"),
                    ),
                ],
            )
            .flag("--model.default"),
        )?;
        match picked {
            0 => {
                let question = Question::text(sentence!("Which model would you like to install?"));
                let question = match super::recommended() {
                    Some(model) => question.default(model),
                    None => question,
                };
                let tag = out.ask(question)?;
                return install_local(out, &tag).map(Some);
            }
            1 => {
                let address = out.ask(Question::text(sentence!(
                    "What is the model server's address on this computer?"
                )))?;
                out.hand_over();
                let status = link_core::lnk()
                    .args(["model", "runtime", "add", &address])
                    .status()
                    .within("adding a model runtime")?;
                if !status.success() {
                    return Err(Report::error(sentence!(
                        "The model server could not be added."
                    )));
                }
            }
            _ => return Ok(None),
        }
    }
}

pub(super) fn permitted(
    spec: &link_agent_spec::Resolved,
    service: &str,
    id: &str,
) -> Result<(), Report> {
    if let Some(allow) = spec.model_for(service).allow
        && !link_model_contract::route::models::lists(&allow, service, id)
    {
        return Err(Report::error(sentence!(
            "The agent's specification does not allow {}.",
            Name::new("model", format!("{service}/{id}"))
        ))
        .why(prose!(
            "Choose an allowed model or change model.allow in its specification."
        ))
        .exit(Exit::Usage));
    }
    Ok(())
}

fn hosted_choice(
    out: &mut Out,
    saved: Option<&Model>,
    route: &Route,
    spec: &link_agent_spec::Resolved,
) -> Result<Model, Report> {
    permitted(spec, route.provider.id(), &route.id)?;
    if route.provider == Provider::Local {
        return here(out, route);
    }
    let key = answered::key(route.provider.id(), || {
        if let Some(key) = settings::key_for_provider(route.provider.id(), saved) {
            out.block(key_found(route.provider.id()));
            Ok(key)
        } else {
            ask_key(out, route.provider.id(), &route.to_string())
        }
    })?;
    hosted_at(route, &key)
}

/// What a model is chosen by.
pub(super) struct Choice<'a> {
    /// The one it has.
    pub saved: Option<&'a Model>,
    /// The one asked for by name.
    pub wanted: Option<&'a str>,
    pub spec: &'a link_agent_spec::Resolved,
    pub fields: Option<&'a link_spec::FieldFlags>,
    /// The services its harness reaches: any, where this is empty.
    pub reached: &'a [String],
}

pub(super) fn choose(out: &mut Out, choice: &Choice) -> Result<Model, Report> {
    let Choice {
        saved,
        wanted,
        spec,
        fields,
        reached,
    } = *choice;
    let reselect = changing(fields);
    let mut opinions = spec.spec.model.clone().unwrap_or_default();
    let mut explicit_alias = false;
    if let Some(wanted) = wanted {
        let name = spec.spec.model_named(wanted);
        if let Some(level) = level(&name) {
            opinions.level = Some(level);
            explicit_alias = true;
        } else {
            let service = if given(fields, "service") {
                opinions.service.as_deref()
            } else if name != wanted {
                saved
                    .map(|model| {
                        if model.is_local() {
                            "local"
                        } else {
                            model.provider.as_str()
                        }
                    })
                    .or(opinions.service.as_deref())
            } else {
                None
            };
            let route = if let Some(service) = service {
                within_service(service, &name)?
            } else {
                routed(&name)?
            };
            if given(fields, "maker")
                && let Some(maker) = &opinions.maker
            {
                let file = resolve::facts_file()?;
                let held = resolve::entries(&file, route.provider.id());
                let wanted = resolve::maker_key(&held, maker).unwrap_or_else(|_| maker.clone());
                let actual = if route.provider == Provider::OpenRouter {
                    route.id.split_once('/').map(|(maker, _)| maker.to_string())
                } else {
                    Some(route.provider.id().to_string())
                };
                if !actual.is_some_and(|actual| actual.eq_ignore_ascii_case(&wanted)) {
                    return Err(usage("The model ID conflicts with --model.maker."));
                }
            }
            return hosted_choice(out, saved, &route, spec);
        }
    }
    let intelligence = opinions.level.unwrap_or(Level::Low);
    let saved_service = || {
        (reselect || explicit_alias || saved.is_some_and(|model| model.name.is_none()))
            .then(|| {
                saved.map(|model| {
                    if model.is_local() {
                        "local".into()
                    } else {
                        model.provider.clone()
                    }
                })
            })
            .flatten()
    };
    let mut selected = if given(fields, "service") {
        opinions.service.clone()
    } else {
        saved_service().or_else(|| opinions.service.clone())
    };
    if selected.is_none() {
        selected = Some(answered::service(|| service(out, reached))?);
    }
    let mut selected = selected.expect("the service question supplied a service");
    loop {
        if Provider::of_saved(&selected).is_none() {
            return Err(usage(format!(
                "No installed model service named {selected}."
            )));
        }
        if selected == "local" || selected == "ollama" {
            if let Some(model) = local(out)? {
                answered::remember_service("local");
                return Ok(model);
            }
            selected = service(out, reached)?;
            continue;
        }
        // Only a maker the person sets, by flag, in a specification or in the
        // policy file, is a filter: never the saved model's, an earlier
        // answer's or the service's own. It is refused by name where the
        // service has none such, whichever way it was set. A maker beside a
        // service the person has since left goes with that service.
        let maker_name = opinions.maker.clone().filter(|_| {
            given(fields, "maker")
                || opinions
                    .service
                    .as_deref()
                    .is_none_or(|own| own == selected)
        });
        let provider_default = match selected.as_str() {
            "openai" => opinions.openai.as_ref(),
            "anthropic" => opinions.anthropic.as_ref(),
            "openrouter" => opinions.openrouter.as_ref(),
            _ => None,
        }
        .and_then(|provider| provider.default.as_ref())
        .or_else(|| opinions.aliases.get(intelligence.as_str()));
        let key = serde_json::to_string(&(
            &selected,
            intelligence,
            &maker_name,
            &opinions.aliases,
            &provider_default,
            &spec.model_for(&selected).allow,
        ))
        .within("naming this model selection request")?;
        let model = answered::chosen(&key, || {
            let explicit = opinions.service.is_some()
                || !out.can_ask()
                || explicit_alias
                || reselect
                || saved.is_some_and(|model| model.name.is_none());
            let route = if let Some(default) = provider_default {
                within_service(&selected, default)?
            } else {
                recommended(out, &selected, maker_name, intelligence, explicit, spec)?
            };
            hosted_choice(out, saved, &route, spec)
        })?;
        answered::remember_service(&selected);
        return Ok(model);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_ids_stay_with_the_selected_service() {
        assert_eq!(
            within_service("openrouter", "anthropic/claude-sonnet-5.6")
                .unwrap()
                .to_string(),
            "openrouter/anthropic/claude-sonnet-5.6"
        );
        assert_eq!(
            within_service("openai", "gpt-6.1-terra").unwrap().provider,
            Provider::OpenAi
        );
        assert!(within_service("openai", "anthropic/claude-sonnet-5-6").is_err());
        assert!(within_service("openrouter", "local/qwen3:8b").is_err());
        assert!(within_service("openai", "../secret").is_err());
    }

    /// Codex was offered Anthropic, asked everything and installed, and
    /// only then refused it.
    #[test]
    fn only_the_services_a_harness_reaches_are_offered() {
        let all = ["openai", "anthropic", "local"].map(|s| (s.to_string(), s.to_string()));
        let left = |reached: &[&str]| {
            let reached: Vec<String> = reached.iter().map(|s| s.to_string()).collect();
            let kept = reachable(all.to_vec(), &reached).into_iter();
            kept.map(|(service, _)| service).collect::<Vec<_>>()
        };
        assert_eq!(left(&["openai", "local"]), ["openai", "local"]);
        // Ollama's models are among those on this computer.
        assert_eq!(left(&["anthropic", "ollama"]), ["anthropic", "local"]);
        assert_eq!(left(&[]).len(), 3);
    }

    #[test]
    fn intelligence_level_is_a_closed_set_separate_from_model_ids() {
        assert_eq!(level("medium"), Some(Level::Medium));
        assert_eq!(level("max"), Some(Level::Max));
        assert_eq!(level("min"), Some(Level::Min));
        assert_eq!(level("minimum"), None);
        assert_eq!(level("highest"), None);
        assert_eq!(level("gpt-6.1-terra"), None);
    }

    #[test]
    fn remote_credentials_require_an_independent_service_selection() {
        assert_eq!(explicit_provider(Some("medium"), None).unwrap(), None);
        assert_eq!(explicit_provider(Some("custom-alias"), None).unwrap(), None);
        assert_eq!(
            explicit_provider(Some("medium"), Some("openai")).unwrap(),
            Some(Provider::OpenAi)
        );
        assert_eq!(
            explicit_provider(Some("openrouter/amazon/ergo-1.0"), None).unwrap(),
            Some(Provider::OpenRouter)
        );
        assert!(explicit_provider(None, Some("missing-service")).is_err());
        assert!(explicit_provider(Some("anthropic/claude-haiku-5-5"), Some("openai")).is_err());
    }

    #[test]
    fn the_full_view_lists_only_models_that_pass_the_filters() {
        use link_model_contract::Weights;
        let file = link_model_contract::link();
        let held = resolve::entries(&file, "openrouter");
        let open = policy::parse("schema = 1\n[filter]\nweights = \"open\"\n").unwrap();
        let listed = full_list(&file, &open, "openrouter", None);
        assert!(
            !listed.is_empty() && listed.len() < held.len(),
            "{} of {} models",
            listed.len(),
            held.len()
        );
        for model in &listed {
            assert_eq!(model.weights, Some(Weights::Open), "{}", model.id);
        }
        // It is the list `lnk model recommendations list --all` prints.
        let today = link_model_contract::today_day();
        let ids = |rows: &[Entry]| rows.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&listed),
            ids(&resolve::offered(&file, &open, "openrouter", None, today))
        );
        // A chosen maker narrows it as a policy does.
        let maker = held.iter().find_map(|e| e.maker_key.clone()).unwrap();
        let by_flag = full_list(&file, &policy::shipped(), "openrouter", Some(&maker));
        let by_policy =
            policy::parse(&format!("schema = 1\n[filter]\nmakers = [\"{maker}\"]\n")).unwrap();
        assert!(!by_flag.is_empty() && by_flag.len() < held.len());
        assert_eq!(
            ids(&by_flag),
            ids(&full_list(&file, &by_policy, "openrouter", None))
        );
    }

    /// Hand-made OpenRouter models: four with listed scores at nearby
    /// prices, and two of `acme` with none, both placed in one level.
    fn two_guesses() -> link_model_contract::File {
        let today = link_model_contract::today();
        let mut text = String::from(
            "schema = 1\n[index]\nname = \"Index\"\nversion = \"v1\"\ndated = \"2026-12\"\n",
        );
        for maker in ["liquid", "one", "two", "three", "four"] {
            text.push_str(&format!("[maker.{maker}]\nname = \"{maker}\"\n"));
        }
        for (id, maker, price, score) in [
            ("one/m", "one", 1.0, 10),
            ("two/m", "two", 1.1, 20),
            ("three/m", "three", 1.2, 60),
            ("four/m", "four", 1.3, 70),
            ("liquid/a", "liquid", 1.15, 0),
            ("liquid/b", "liquid", 1.16, 0),
        ] {
            text.push_str(&format!(
                "[model.\"{id}\"]\ntitle = \"{id}\"\nmaker = \"{maker}\"\nwindow = 200000\n\
                 price = {{ input = {price}, output = 0.0 }}\ntools = true\nreleased = \"{today}\"\n\
                 listed = {{ source = \"c\", checked = \"{today}\" }}\n"
            ));
            if score > 0 {
                text.push_str(&format!(
                    "score = {{ value = {score}.0, version = \"v1\", source = \"i\", checked = \"{today}\" }}\n"
                ));
            }
        }
        link_model_contract::parse(&text).unwrap()
    }

    #[test]
    fn a_maker_chosen_and_the_same_maker_in_the_policy_leave_the_same_question() {
        let file = two_guesses();
        let rules = policy::rules();
        let ask = |maker| Request {
            service: "openrouter",
            level: Level::Low,
            maker,
            rows: rules.rows,
            today: link_model_contract::today_day(),
        };
        // Both of this maker's models are guesses in one level.
        let chosen = stuck(&file, rules, &policy::shipped(), &ask(Some("liquid")));
        let named = policy::parse("schema = 1\n[filter]\nmakers = [\"liquid\"]\n").unwrap();
        let by_policy = stuck(&file, rules, &named, &ask(None));
        assert_eq!(chosen, by_policy);
        assert_eq!(
            chosen.0,
            "No model can be recommended through openrouter: 2 models qualify, but every score is a guess and no level holds just one, so none can be chosen."
        );
        assert_eq!(chosen.1, [Way::ShowEvery, Way::EnterId]);
    }
}
