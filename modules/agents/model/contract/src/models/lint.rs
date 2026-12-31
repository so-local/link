//! The models lint: what Link writes itself (its code, docs, examples,
//! specifications and tests) names no retired or misspelled model, sets
//! a model by an ID [`Route::parse`] places or a role, and Link's own
//! model choices name a role ([`super::roles`]). The repository check
//! runs it on every file it reads, a file's lines in order ([`Lines`]);
//! a customer's own choice is never held to it.

use std::sync::LazyLock;

use regex::Regex;

use super::selection::Route;

/// A model ID as text names one: up to two parts before a model of a
/// family Link describes (`claude-...`, `gpt-...`), lowercase.
static ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|[^A-Za-z0-9_./-])((?:[a-z][a-z0-9-]*/){0,2}(?:claude|gpt)-[a-z0-9][a-z0-9.-]*[a-z0-9])",
    )
    .expect("the model ID pattern compiles")
});

/// A line that sets one of Link's own model choices: a specification's
/// `default` or `fallback_model`.
static CHOICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*(?:default|fallback_model)\s*=\s*["']([^"']+)["']"#)
        .expect("the choice pattern compiles")
});

/// A TOML table's header, `[model.openrouter]` or `[[agents]]`, alone on
/// its line: its path.
static TABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*\[\[?\s*([A-Za-z0-9_.\-"]+)\s*\]\]?\s*(?:#.*)?$"#)
        .expect("the table pattern compiles")
});

/// A model flag and its value: `--model.default`,
/// `--model.openrouter.default`, `--model.aliases.high`, with a space or
/// `=` before a value, quoted or not. A bare `--model` is another
/// command's own (`lnk model serve --model qwen3`), never read here.
static FLAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[\s"'\x60(\[,])--model((?:\.[a-z_]+){1,2})(?:\s+|=)["']?([^\s"'\x60,)\]]+)"#)
        .expect("the flag pattern compiles")
});

/// A field and its quoted value, or a list of quoted values.
static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*"?([A-Za-z0-9_-]+)"?\s*=\s*(.+)$"#).expect("the field pattern compiles")
});

/// A quoted string.
static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""([^"]*)"|'([^']*)'"#).expect("the quoted pattern compiles"));

/// A catalogue citation's source, immediately before its native ID.
static CATALOGUE_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"\bsource\s*=\s*["']{} \($"#,
        regex::escape(super::constants::ROUTER_MODELS)
    ))
    .expect("the catalogue source pattern compiles")
});

/// The tables of `[model]` a provider's models are named in, as that
/// provider names them.
const PROVIDER_TABLES: [&str; 5] = ["anthropic", "openai", "openrouter", "ollama", "local"];

/// The model IDs `line` names.
pub fn ids(line: &str) -> Vec<String> {
    ID.captures_iter(line)
        .map(|found| found[1].to_string())
        .collect()
}

/// One thing the lint refuses: the ID or setting it's about, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The ID as the line says it.
    pub id: String,
    pub why: String,
}

/// Where a model is set: `[model]` itself, which takes an ID or a role,
/// or a provider's table, which names the model as that provider does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place<'a> {
    Model,
    Provider(&'a str),
}

/// A file's lines linted in order, the TOML table each stands in
/// followed: a value set in `[model.openrouter]` is OpenRouter's.
#[derive(Debug, Default)]
pub struct Lines {
    table: Vec<String>,
}

impl Lines {
    /// Everything the lint refuses on `line`, the next: the retired or
    /// misspelled models it names and the models it
    /// sets that no reader takes ([`Lines::set`]).
    pub fn refused(&mut self, line: &str) -> Vec<Refusal> {
        self.follow(line);
        let mut found = self.named(line);
        for refusal in self.settings(line) {
            if !found.contains(&refusal) {
                found.push(refusal);
            }
        }
        found
    }

    /// Takes `line` as the next, following the table it opens: a fence
    /// of a page's code block ends one.
    fn follow(&mut self, line: &str) {
        if line.trim_start().starts_with("\x60\x60\x60") {
            self.table.clear();
        } else if let Some(header) = TABLE.captures(line) {
            self.table = header[1]
                .split('.')
                .map(|part| part.trim().trim_matches('"').to_string())
                .collect();
        }
    }

    /// The retired or misspelled models `line` names. A router names
    /// models its own way, so a misspelling is a maker's alone: an ID is
    /// a router's by its own first part (`openrouter/`), the router's
    /// table it stands in (`[model.openrouter]`), or a router's key or
    /// flag it's the value of (`openrouter = "..."`,
    /// `--model.openrouter.default`). The catalogue's `routed` field
    /// and exact listing citations also declare OpenRouter's spelling.
    fn named(&self, line: &str) -> Vec<Refusal> {
        let in_router = self.place().is_some_and(|place| match place {
            Place::Provider(provider) => is_router(provider),
            Place::Model => false,
        });
        ID.captures_iter(line)
            .filter_map(|found| {
                let id = found.get(1)?;
                let before = &line[..id.start()];
                let keyed = router_keyed(before) || catalogue_keyed(before);
                refused_id(id.as_str(), in_router || keyed).map(|why| Refusal {
                    id: id.as_str().to_string(),
                    why,
                })
            })
            .collect()
    }

    /// The models `line`, the next, sets that no reader takes: a model
    /// flag's value or a model field's, refused where [`Route::parse`]
    /// refuses it in `[model]`, where its maker refuses it in a maker's
    /// table, or where it's a role of another provider's models. A value
    /// made at run time (`$model`) or a placeholder (`<model>`) is unread,
    /// and a line commented out with `#` sets nothing.
    pub fn set(&mut self, line: &str) -> Vec<Refusal> {
        self.follow(line);
        match line.trim_start().starts_with('#') {
            true => Vec::new(),
            false => self.settings(line),
        }
    }

    /// [`Lines::set`], of a line already followed.
    fn settings(&self, line: &str) -> Vec<Refusal> {
        let mut found = Vec::new();
        for flag in FLAG.captures_iter(line) {
            let path: Vec<&str> = flag[1].split('.').filter(|p| !p.is_empty()).collect();
            let place = match path.as_slice() {
                ["default" | "fallback_model" | "allow"] | ["aliases", _] => Place::Model,
                [provider, "default" | "allow"] if PROVIDER_TABLES.contains(provider) => {
                    Place::Provider(provider)
                }
                _ => continue,
            };
            found.extend(placed(place, &flag[2]));
        }
        let Some(place) = self.place() else {
            return found;
        };
        let Some(field) = FIELD.captures(line) else {
            return found;
        };
        let takes = match place {
            Place::Model => {
                self.table.last().is_some_and(|t| t == "aliases")
                    || ["default", "fallback_model", "allow"].contains(&&field[1])
            }
            Place::Provider(_) => ["default", "allow"].contains(&&field[1]),
        };
        if takes {
            let value = field[2].split(" #").next().unwrap_or_default();
            for quoted in QUOTED.captures_iter(value) {
                let text = quoted.get(1).or(quoted.get(2)).map_or("", |m| m.as_str());
                found.extend(placed(place, text));
            }
        }
        found
    }

    /// Where a field of the table this line stands in sets a model.
    fn place(&self) -> Option<Place<'_>> {
        let at = self.table.iter().rposition(|part| part == "model")?;
        match &self.table[at + 1..] {
            [] => Some(Place::Model),
            [aliases] if aliases == "aliases" => Some(Place::Model),
            [provider] if PROVIDER_TABLES.contains(&provider.as_str()) => {
                Some(Place::Provider(provider))
            }
            _ => None,
        }
    }
}

/// Why `value`, set at `place`, is taken by no reader: none when it is,
/// or when it's no model's name: made at run time (`$model`), a
/// placeholder (`<model>`) or another flag. A router a module adds is
/// taken by its name, installed here or not.
fn placed(place: Place<'_>, value: &str) -> Option<Refusal> {
    let named = value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:/@-".contains(c));
    if !named {
        return None;
    }
    let provided = value
        .split_once('/')
        .is_some_and(|(first, _)| super::providers::is_provided(first));
    let why = match place {
        Place::Model if provided => None,
        Place::Model => Route::parse(value).err(),
        Place::Provider(provider) => match super::roles::misplaced(provider, value) {
            Some(why) => Some(why),
            None if super::roles::role(value).is_some() => None,
            None if is_maker(provider) => Route::parse(&format!("{provider}/{value}")).err(),
            None => None,
        },
    }?;
    Some(Refusal {
        id: value.to_string(),
        why: format!("{value}: {why}"),
    })
}

/// Whether a provider's table is a maker's, whose models Link sends to
/// its own API.
fn is_maker(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai")
}

/// Whether a provider is a router: OpenRouter, or one a module adds.
fn is_router(provider: &str) -> bool {
    provider == "openrouter" || super::providers::is_provided(provider)
}

/// Whether what comes `before` a value ends in a router's key or flag:
/// `openrouter = "`, `'openrouter': '`, `("openrouter", "`,
/// `--model.openrouter.default `.
fn router_keyed(before: &str) -> bool {
    let key = before.trim_end_matches([' ', '\t', '"', '\'', '=', ':', ',']);
    let word = key
        .rsplit(|c: char| c.is_whitespace() || "[{(,".contains(c))
        .next()
        .unwrap_or_default();
    word.trim_start_matches('-')
        .split('.')
        .any(|part| is_router(part.trim_matches(['"', '\''])))
}

/// The facts contract declares `routed` as OpenRouter's native ID.
/// Only its listing/score source fields can cite a native catalogue ID.
fn catalogue_keyed(before: &str) -> bool {
    let Some(field) = FIELD.captures(before) else {
        return false;
    };
    match &field[1] {
        "routed" => matches!(field[2].trim(), "\"" | "'"),
        "listed" | "score" => CATALOGUE_SOURCE.is_match(before),
        _ => false,
    }
}

/// Why Link's own text may not name `id`: a retired model, or a
/// misspelled one sent to its maker. None when it may. `routed`, a
/// router's spelling is its own, so only retirement is checked.
fn refused_id(id: &str, routed: bool) -> Option<String> {
    if let Some(retired) = super::retiring::of(id) {
        return Some(format!(
            "{id} names {}, retired since {}: name {}",
            retired.model, retired.since, retired.now
        ));
    }
    let routed = routed
        || id
            .split_once('/')
            .is_some_and(|(first, _)| is_router(first));
    let model = id.rsplit('/').next().unwrap_or(id);
    match routed {
        true => None,
        false => super::selection::name(model)
            .err()
            .map(|why| format!("{id}: {why}")),
    }
}

/// Why a model ID found on its own, outside a line the lint reads, may
/// not be named: a retired one, or a misspelling sent to its
/// maker, a router known by the ID's own first part alone.
pub fn refused(id: &str) -> Option<String> {
    refused_id(id, false)
}

/// Why a line of Link's own specification may not set a model this way:
/// it types a model ID where a role belongs. None for a role, or a line
/// setting no model.
pub fn typed(line: &str) -> Option<String> {
    let chosen = CHOICE.captures(line)?.get(1)?.as_str();
    if super::roles::role(chosen).is_some() {
        return None;
    }
    (!ids(chosen).is_empty()).then(|| {
        let roles: Vec<&str> = super::roles::roles().keys().map(String::as_str).collect();
        format!(
            "{chosen} is typed where a role belongs: name one of models.toml's ({})",
            roles.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
