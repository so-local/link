//! The release's refresh of Link's models file: OpenRouter's figures
//! taken into it within what was reviewed, and the file printed back as
//! Link includes it.

use anyhow::ensure;
use link_format::WithinExt;

use super::{
    Facts, File, Maker, Price, Score, Source, Thinks, Weights, check, day, parse, plain, retired,
    selection,
};

/// `current` (Link's file) with OpenRouter's figures (`models`, the body
/// of `GET https://openrouter.ai/api/v1/models`): each model it lists,
/// its window, longest answer and prices, matched to an entry by its
/// [`plain`] name or added by its own, except a [`retired`] one; how a
/// model thinks stays as `current` says, and a new one's is
/// OpenRouter's (reasoning at an effort, Anthropic's adaptive). An error for an answer with no models,
/// so a release never ships an emptied file. A figure of an entry
/// `current` has that moves past [`plausible_change`] is refused: the
/// entry keeps `current`'s, and the change is said, one line each, so
/// what's released stays near what was reviewed.
pub fn refresh(
    current: &File,
    models: &serde_json::Value,
    today: &str,
) -> anyhow::Result<(File, Vec<String>)> {
    ensure!(day(today).is_some(), "{today:?} isn't a day");
    let listed = models["data"]
        .as_array()
        .within("OpenRouter's answer has no models")?;
    ensure!(
        listed.len() >= 10,
        "OpenRouter listed {} models: too few to trust",
        listed.len()
    );
    let mut file = current.clone();
    // OpenRouter's own routing aliases are no model, held or listed.
    file.model.retain(|id, _| !id.starts_with("openrouter/"));
    let mut refused = Vec::new();
    let ids: Vec<&str> = listed.iter().filter_map(|m| m["id"].as_str()).collect();
    let mut ambiguous = std::collections::BTreeSet::new();
    let families = Families::of(listed);
    // Held models the catalogue gives an expiration.
    let mut expired = std::collections::BTreeSet::new();
    let per_million = |value: &serde_json::Value| -> Option<f64> {
        let per_token: f64 = match value {
            serde_json::Value::String(text) => text.parse().ok()?,
            other => other.as_f64()?,
        };
        (per_token.is_finite() && per_token >= 0.0).then(|| (per_token * 1e6 * 1e6).round() / 1e6)
    };
    for model in listed {
        let Some(id) = model["id"]
            .as_str()
            .filter(|id| check(id, &Facts::default()).is_ok())
        else {
            continue;
        };
        // OpenRouter's own routing aliases are no model.
        if id.starts_with("openrouter/") {
            continue;
        }
        // A retired model stays out, under any router's name for it.
        if retired().contains_key(&plain(id)) {
            continue;
        }
        let window = model["context_length"]
            .as_u64()
            .filter(|w| *w >= 1024)
            .map(|w| w.min(u32::MAX as u64) as u32);
        let Some(window) = window else {
            continue;
        };
        let answer = model["top_provider"]["max_completion_tokens"]
            .as_u64()
            .filter(|a| *a >= 256)
            .map(|a| a.min(u32::MAX as u64) as u32);
        let pricing = &model["pricing"];
        let price = match (
            per_million(&pricing["prompt"]),
            per_million(&pricing["completion"]),
        ) {
            (Some(input), Some(output)) => Some(Price {
                input,
                output,
                cached: per_million(&pricing["input_cache_read"]),
                // Reasoning priced apart, where it's priced unlike the answer.
                thinking: per_million(&pricing["internal_reasoning"])
                    .filter(|thinking| *thinking > 0.0 && *thinking != output),
            }),
            _ => None,
        };
        let reasons = model["supported_parameters"]
            .as_array()
            .is_some_and(|p| p.iter().any(|p| p == "reasoning"));
        let listing = Listing::read(model, id, today);
        // Matched to an entry of `current`'s, never one this answer
        // changed or added: each is bound by what was reviewed.
        let key = current
            .model
            .keys()
            .find(|known| *known == id || plain(known) == plain(id))
            .cloned();
        match key {
            // Its own id is listed too: that one alone is its figures.
            Some(key) if key != id && ids.contains(&key.as_str()) => {}
            // Several ids, none its own, would each set it: none does.
            Some(key)
                if key != id && ids.iter().filter(|i| plain(i) == plain(&key)).count() > 1 =>
            {
                if ambiguous.insert(key.clone()) {
                    refused.push(format!(
                        "{}: more than one model listed is it; kept as it was",
                        link_format::clean(&key)
                    ));
                }
            }
            Some(key) if expiring(model) => {
                expired.insert(key);
            }
            Some(key) => {
                let old = current.model.get(&key).cloned().unwrap_or_default();
                let new = Facts {
                    window: Some(window),
                    answer: answer.or(old.answer),
                    price: price.or(old.price),
                    superseded: families.replaced(model, id),
                    ..listing.apply(old.clone(), &key, id)
                };
                match plausible_change(&old, &new) {
                    Ok(()) => {
                        file.model.insert(key, new);
                    }
                    Err(why) => refused.push(format!(
                        "{}: {why:#} (from {id}); kept as it was",
                        link_format::clean(&key)
                    )),
                }
                listing.maker(&mut file, id, model);
            }
            // A model enters only by the inclusion rule ([`admitted`]).
            None if !admitted(model, id, today, &families) => {}
            None => {
                let thinking = match (reasons, id.starts_with("anthropic/")) {
                    (false, _) => Thinks::No,
                    (true, true) => Thinks::Adaptive,
                    (true, false) => Thinks::Effort,
                };
                let added = Facts {
                    window: Some(window),
                    answer,
                    thinking: Some(thinking),
                    price,
                    ..Facts::default()
                };
                // A first party's model is held under its own name, and
                // OpenRouter's id for it is `routed`.
                let (name, routed) = held_as(id);
                let added = Facts { routed, ..added };
                file.model
                    .insert(name.clone(), listing.apply(added, &name, id));
                listing.maker(&mut file, id, model);
            }
        }
    }
    // The one index every listed score is from, stamped with the listing's day.
    if file.model.values().any(|facts| facts.score.is_some()) {
        file.index = Some(super::Index {
            name: "Artificial Analysis Intelligence Index".to_string(),
            version: score_version(today),
            dated: today[..7].to_string(),
        });
    }
    for name in expired {
        if file.model.remove(&name).is_some() {
            refused.push(format!(
                "{}: has a declared expiration date; dropped",
                link_format::clean(&name)
            ));
        }
    }
    // A model past the window leaves the file, said one line each.
    let window = super::policy::window_days(super::policy::rules().recent_months);
    let now = day(today).unwrap_or_default();
    file.model.retain(|name, facts| {
        let left = facts
            .released
            .as_deref()
            .and_then(day)
            .is_some_and(|released| now - released > window);
        if left {
            refused.push(format!(
                "{}: released more than {} months ago; dropped",
                link_format::clean(name),
                super::policy::rules().recent_months
            ));
        }
        !left
    });
    for (name, facts) in &file.model {
        check(name, facts)?;
    }
    Ok((file, refused))
}

/// Whether Link's file holds a catalogue model: every model released
/// within the window that answers in text, takes tools and is priced,
/// except a variant (batch, tee, free, a tilde alias) and one for images,
/// audio, code, search or embedding. No maker is preferred: the rule reads
/// the listing alone.
pub fn admitted(model: &serde_json::Value, id: &str, today: &str, families: &Families) -> bool {
    if expiring(model) || families.replaced(model, id) {
        return false;
    }
    const KINDS: [&str; 8] = [
        "image",
        "audio",
        "code",
        "coder",
        "codex",
        "search",
        "embed",
        "embedding",
    ];
    if id.starts_with('~') || id.contains(':') {
        return false;
    }
    let tokens = id.split(|c: char| !c.is_ascii_alphanumeric());
    if tokens
        .into_iter()
        .any(|t| KINDS.contains(&t.to_ascii_lowercase().as_str()))
    {
        return false;
    }
    let text_out = model["architecture"]["output_modalities"]
        .as_array()
        .is_some_and(|m| m.len() == 1 && m[0] == "text");
    let tools = model["supported_parameters"]
        .as_array()
        .is_some_and(|p| p.iter().any(|p| p == "tools"));
    let priced = ["prompt", "completion"].iter().all(|k| {
        model["pricing"][k]
            .as_str()
            .and_then(|v| v.parse::<f64>().ok())
            .is_some_and(|v| v.is_finite() && v > 0.0)
    });
    let recent = model["created"]
        .as_i64()
        .filter(|c| *c > 0)
        .map(|c| {
            link_format::time::date(
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(c as u64),
            )
        })
        .and_then(|released| day(&released))
        .zip(day(today))
        .is_some_and(|(released, now)| {
            now - released <= super::policy::window_days(super::policy::rules().recent_months)
                && released <= now
        });
    text_out && tools && priced && recent
}

/// The current model of each family: where the catalogue names an alias
/// (`~openai/gpt-sol-latest` points at the current Sol), its target; where
/// it names none, the newest released model of the family.
pub struct Families {
    aliased: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    newest: std::collections::BTreeMap<String, (i64, String)>,
}

/// Whether `token` is a model's size (`27b`, `a3b`, `600m`, `1.5t`), which
/// tells two models of one line apart.
fn is_size(token: &str) -> bool {
    let digits = token.strip_prefix('a').unwrap_or(token);
    digits
        .strip_suffix(['b', 'm', 't'])
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
}

/// A model's family key: its maker and the tokens of its name, a size kept
/// and a version dropped (`5.6`, `v4`, `k3.1`, a date), so
/// `openai/gpt-5.6-sol` and `openai/gpt-6.2-sol` are both
/// `openai/gpt-sol`, and `qwen/qwen3.8-27b` is `qwen/qwen-27b`.
fn family(id: &str) -> String {
    let (maker, name) = id.split_once('/').unwrap_or(("", id));
    let kept: Vec<String> = name
        .split('-')
        .filter_map(|token| {
            if is_size(token) {
                return Some(token.to_string());
            }
            let word: String = token
                .chars()
                .filter(|c| !c.is_ascii_digit() && *c != '.')
                .collect();
            (word.len() > 1).then_some(word)
        })
        .collect();
    format!("{maker}/{}", kept.join("-"))
}

/// How many tokens a family key holds after its maker.
fn tokens(family: &str) -> usize {
    family.split_once('/').map_or(0, |(_, name)| {
        name.split('-').filter(|t| !t.is_empty()).count()
    })
}

/// Whether the catalogue gives a model a day it leaves.
fn expiring(model: &serde_json::Value) -> bool {
    model["expiration_date"].as_str().is_some()
}

impl Families {
    pub fn of(listed: &[serde_json::Value]) -> Self {
        let mut aliased = std::collections::BTreeMap::new();
        let mut newest: std::collections::BTreeMap<String, (i64, String)> = Default::default();
        for model in listed {
            let Some(id) = model["id"].as_str() else {
                continue;
            };
            if let Some(id) = id.strip_prefix('~') {
                // `:free` and the like are variants of an alias, not families.
                if let (Some(base), Some(target), false) = (
                    id.strip_suffix("-latest"),
                    model["alias_target"]["slug"].as_str(),
                    id.contains(':'),
                ) {
                    aliased
                        .entry(family(base))
                        .or_insert_with(std::collections::BTreeSet::new)
                        .insert(target.to_string());
                }
                continue;
            }
            if id.contains(':') {
                continue;
            }
            let created = model["created"].as_i64().unwrap_or_default();
            let key = family(id);
            if newest.get(&key).is_none_or(|(at, _)| created > *at) {
                newest.insert(key, (created, id.to_string()));
            }
        }
        Families { aliased, newest }
    }

    /// Whether a newer model of its family replaces a catalogue model, the
    /// alias's target or else the family's newest: one Link doesn't hold
    /// never enters, and one it holds is kept as superseded. A family of a
    /// single token after its maker has no such rule without an alias: it
    /// could join unlike models.
    pub fn replaced(&self, model: &serde_json::Value, id: &str) -> bool {
        let slug = model["canonical_slug"].as_str().unwrap_or(id);
        let key = family(id);
        match self.aliased.get(&key) {
            Some(targets) => !targets.contains(id) && !targets.contains(slug),
            None => {
                let created = model["created"].as_i64().unwrap_or_default();
                tokens(&key) >= 2
                    && self
                        .newest
                        .get(&key)
                        .is_some_and(|(at, newest)| created < *at && newest != id)
            }
        }
    }
}

/// The name Link holds a catalogue model under, and OpenRouter's id for it
/// where that differs: a first party's own name (Anthropic's with `-` for
/// `.`), else the id.
fn held_as(id: &str) -> (String, Option<String>) {
    let own = id.rsplit('/').next().unwrap_or(id);
    match selection::owner(own) {
        Some(selection::Provider::Anthropic) => (plain(id), Some(id.to_string())),
        Some(_) => (own.to_string(), Some(id.to_string())),
        None => (id.to_string(), None),
    }
}

/// What a catalogue listing says of a model besides its figures, read
/// whole or not at all: a listing missing one of them is not a source for
/// any.
struct Listing {
    weights: Option<Weights>,
    tools: Option<bool>,
    released: Option<String>,
    title: Option<String>,
    /// Its Artificial Analysis intelligence index, as the listing gives it.
    score: Option<f64>,
    source: Source,
}

impl Listing {
    fn read(model: &serde_json::Value, id: &str, today: &str) -> Option<Self> {
        let weights = match model["is_open_weight"].as_bool()? {
            true => Weights::Open,
            false => Weights::Closed,
        };
        let tools = model["supported_parameters"]
            .as_array()?
            .iter()
            .any(|p| p == "tools");
        let created = model["created"].as_i64().filter(|c| *c > 0)?;
        let released = link_format::time::date(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(created as u64),
        );
        let title = model["name"]
            .as_str()
            .map(|name| {
                name.split_once(": ")
                    .map_or(name, |(_, title)| title)
                    .trim()
            })
            .filter(|title| !title.is_empty() && !title.chars().any(char::is_control))
            .map(str::to_string);
        let score = model["benchmarks"]["artificial_analysis"]["intelligence_index"]
            .as_f64()
            .filter(|score| score.is_finite() && (0.0..=100.0).contains(score));
        Some(Self {
            score,
            title,
            weights: Some(weights),
            tools: Some(tools),
            released: Some(released),
            source: Source {
                source: format!("{} ({id})", super::constants::ROUTER_MODELS),
                checked: today.to_string(),
            },
        })
    }
}

/// The version a listed score is from: the listing does not give one, so
/// its day, and a release stamps every score alike.
fn score_version(checked: &str) -> String {
    format!("listed {checked}")
}

trait Applies {
    fn apply(&self, facts: Facts, key: &str, id: &str) -> Facts;
    fn maker(&self, file: &mut File, id: &str, model: &serde_json::Value);
}

impl Applies for Option<Listing> {
    /// `facts` with the listing's, and the id it is listed under where
    /// that is not its own name here.
    fn apply(&self, mut facts: Facts, key: &str, id: &str) -> Facts {
        let Some(listing) = self else {
            return facts;
        };
        // A flag read elsewhere stands only while the listing agrees with it.
        if facts.weights != listing.weights {
            facts.weights_read = None;
        }
        facts.weights = listing.weights;
        facts.tools = listing.tools;
        facts.released = listing.released.clone();
        facts.listed = Some(listing.source.clone());
        facts.title = listing.title.clone();
        // Only the listing's own score; a model it gives none keeps none.
        facts.score = listing.score.map(|value| Score {
            value,
            version: score_version(&listing.source.checked),
            from: Source {
                source: format!(
                    "{} ({id}) benchmarks.artificial_analysis.intelligence_index",
                    super::constants::ROUTER_MODELS
                ),
                checked: listing.source.checked.clone(),
            },
        });
        facts.maker = id.split_once('/').map(|(maker, _)| maker.to_string());
        if key != id {
            facts.routed = Some(id.to_string());
        }
        facts
    }

    /// The listed maker, entered in the maker table by the name the
    /// catalogue gives it, without a country: a country is read from the
    /// maker's own filing, never from a listing.
    fn maker(&self, file: &mut File, id: &str, model: &serde_json::Value) {
        if self.is_none() {
            return;
        }
        let Some((key, _)) = id.split_once('/') else {
            return;
        };
        let name = model["name"]
            .as_str()
            .and_then(|name| name.split_once(':'))
            .map(|(maker, _)| maker.trim())
            .filter(|maker| !maker.is_empty() && !maker.chars().any(char::is_control));
        if let Some(name) = name {
            file.maker.entry(key.to_string()).or_insert_with(|| Maker {
                name: name.to_string(),
                country: None,
            });
        }
    }
}

/// Whether `new` figures for a model are a change its provider could
/// make to `old`, or why not: a window or longest answer more than
/// halved, or a price moved more than tenfold (a price of nothing or of
/// anything from nothing included). Facts a release takes from outside
/// are bound by what was reviewed, so a wrong answer can't shrink every
/// agent's window or zero its costs.
pub fn plausible_change(old: &Facts, new: &Facts) -> anyhow::Result<()> {
    if let (Some(old), Some(new)) = (old.window, new.window) {
        ensure!(
            new >= old / 2,
            "its window would go from {old} to {new} tokens"
        );
    }
    if let (Some(old), Some(new)) = (old.answer, new.answer) {
        ensure!(
            new >= old / 2,
            "its longest answer would go from {old} to {new} tokens"
        );
    }
    if let (Some(old), Some(new)) = (&old.price, &new.price) {
        for (key, old, new) in [
            ("input", Some(old.input), Some(new.input)),
            ("output", Some(old.output), Some(new.output)),
            ("cached", old.cached, new.cached),
            ("thinking", old.thinking, new.thinking),
        ] {
            if let (Some(old), Some(new)) = (old, new) {
                ensure!(
                    new <= old * 10.0 && new * 10.0 >= old && (old > 0.0) == (new > 0.0),
                    "its {key} price would go from ${old} to ${new} a million tokens"
                );
            }
        }
    }
    Ok(())
}

/// `file` as Link includes it: `head` (its comments) and each model, one
/// table each, in order.
pub fn print(head: &str, file: &File) -> anyhow::Result<String> {
    let mut out = String::new();
    out.push_str(head.trim_end());
    out.push_str("\n\n");
    let schema = <File as link_files::schema::Specification>::format().current;
    out.push_str(&format!("schema = {schema}\n"));
    if let Some(version) = file.version {
        out.push_str(&format!("version = {version}\n"));
    }
    if let Some(index) = &file.index {
        out.push_str(&format!(
            "\n[index]\nname = {}\nversion = {}\ndated = {}\n",
            toml::Value::String(index.name.clone()),
            toml::Value::String(index.version.clone()),
            toml::Value::String(index.dated.clone())
        ));
    }
    if !file.handling.is_empty() {
        out.push_str(
            "\n# What each direct service's own terms say of your prompts, read from the\n\
             # terms themselves and the day: trains is whether they let it train on\n\
             # prompts, and keeps whether they let it keep them. A service with no\n\
             # entry is one Link has not read, and it recommends none of its models.\n",
        );
    }
    for (service, handling) in &file.handling {
        out.push_str(&format!(
            "\n[handling.{}]\ntrains = {}\nkeeps = {}\nreading = {}\n{}\n",
            toml::Value::String(service.clone()),
            handling.trains,
            handling.keeps,
            toml::Value::String(handling.reading.clone()),
            sourced(&handling.from).replace(", checked", "\nchecked")
        ));
    }
    for (key, maker) in &file.maker {
        out.push_str(&format!(
            "\n[maker.{}]\nname = {}\n",
            toml::Value::String(key.clone()),
            toml::Value::String(maker.name.clone())
        ));
        if let Some(country) = &maker.country {
            out.push_str(&format!(
                "country = {{ value = {}, {} }}\n",
                toml::Value::String(country.value.clone()),
                sourced(&country.from)
            ));
        }
    }
    for (name, facts) in &file.model {
        out.push_str(&format!(
            "\n[model.{}]\n",
            toml::Value::String(name.clone())
        ));
        if let Some(window) = facts.window {
            out.push_str(&format!("window = {window}\n"));
        }
        if let Some(answer) = facts.answer {
            out.push_str(&format!("answer = {answer}\n"));
        }
        if let Some(thinking) = facts.thinking {
            out.push_str(&format!(
                "thinking = {}\n",
                toml::Value::try_from(thinking)?
            ));
        }
        if let Some(price) = &facts.price {
            out.push_str(&format!("price = {}\n", inline(price)));
        }
        if !facts.above.is_empty() {
            let jumps = facts
                .above
                .iter()
                .map(|jump| {
                    format!(
                        "{{ tokens = {}, price = {} }}",
                        jump.tokens,
                        inline(&jump.price)
                    )
                })
                .collect::<Vec<_>>();
            out.push_str(&format!("above = [{}]\n", jumps.join(", ")));
        }
        if !facts.cache.is_empty() {
            let offers = facts
                .cache
                .iter()
                .map(|offer| {
                    format!(
                        "{{ lasts = {}, write = {} }}",
                        toml::Value::String(offer.lasts.clone()),
                        toml::Value::Float(offer.write)
                    )
                })
                .collect::<Vec<_>>();
            out.push_str(&format!("cache = [{}]\n", offers.join(", ")));
        }
        if let Some(read) = &facts.weights_read {
            out.push_str(&format!("weights_read = {{ {} }}\n", sourced(read)));
        }
        if let Some(listed) = &facts.listed {
            out.push_str(&format!("listed = {{ {} }}\n", sourced(listed)));
        }
        if let Some(title) = &facts.title {
            out.push_str(&format!("title = {}\n", toml::Value::String(title.clone())));
        }
        if let Some(maker) = &facts.maker {
            out.push_str(&format!("maker = {}\n", toml::Value::String(maker.clone())));
        }
        if let Some(weights) = facts.weights {
            out.push_str(&format!("weights = \"{}\"\n", weights.as_str()));
        }
        if let Some(tools) = facts.tools {
            out.push_str(&format!("tools = {tools}\n"));
        }
        if let Some(released) = &facts.released {
            out.push_str(&format!(
                "released = {}\n",
                toml::Value::String(released.clone())
            ));
        }
        if let Some(routed) = &facts.routed {
            out.push_str(&format!(
                "routed = {}\n",
                toml::Value::String(routed.clone())
            ));
        }
        if let Some(expires) = &facts.expires {
            out.push_str(&format!(
                "expires = {}\n",
                toml::Value::String(expires.clone())
            ));
        }
        if facts.superseded {
            out.push_str("superseded = true\n");
        }
        if let Some(license) = &facts.license {
            out.push_str(&format!(
                "license = {{ name = {}, {} }}\n",
                toml::Value::String(license.name.clone()),
                sourced(&license.from)
            ));
        }
        if let Some(score) = &facts.score {
            out.push_str(&format!(
                "score = {{ value = {}, version = {}, {} }}\n",
                toml::Value::Float(score.value),
                toml::Value::String(score.version.clone()),
                sourced(&score.from)
            ));
        }
    }
    // What it prints, Link reads back the same.
    ensure!(
        parse(&out)? == *file,
        "the models file didn't read back as written"
    );
    Ok(out)
}

/// `source = "...", checked = "..."`, for an inline table.
fn sourced(from: &Source) -> String {
    format!(
        "source = {}, checked = {}",
        toml::Value::String(from.source.clone()),
        toml::Value::String(from.checked.clone())
    )
}

/// `price` as an inline table: `{ input = 3.0, output = 15.0 }`.
fn inline(price: &Price) -> String {
    let mut parts = vec![
        format!("input = {}", toml::Value::Float(price.input)),
        format!("output = {}", toml::Value::Float(price.output)),
    ];
    if let Some(cached) = price.cached {
        parts.push(format!("cached = {}", toml::Value::Float(cached)));
    }
    if let Some(thinking) = price.thinking {
        parts.push(format!("thinking = {}", toml::Value::Float(thinking)));
    }
    format!("{{ {} }}", parts.join(", "))
}

/// The comments at the top of a models file: its lines before the first
/// that isn't one.
pub fn head(text: &str) -> String {
    text.lines()
        .take_while(|line| line.starts_with('#') || line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
