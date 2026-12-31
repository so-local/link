//! Model IDs: `[router/]maker/model`, lowercase and exact. The maker
//! trained the model (`anthropic/claude-haiku-5-5`); a router, when one
//! is named, serves another maker's model (`openrouter/deepseek/...`,
//! `link/...`, `local/...`). This is the one place an ID is read, and
//! where it's sent follows from it alone. Facts can suggest an ID but
//! cannot establish whether an account has access to it.

use super::providers::Declared;

/// A name accepted by the CLI. Reject a known misspelling without silently
/// changing it; IDs of models released after Link remain usable.
pub fn name(input: &str) -> Result<String, String> {
    if !super::show::plain_name(input) {
        return Err("give a plain model ID".into());
    }
    let corrected = input.replace('.', "-");
    let models = super::link();
    if corrected != input
        && !models.model.contains_key(input)
        && models.model.contains_key(&corrected)
    {
        return Err(format!(
            "{input} is not a model ID; did you mean {corrected}?"
        ));
    }
    Ok(input.into())
}

/// Refuse an unavailable ID before any selection is persisted. The offered
/// IDs come from the selected runtime or provider, not the numeric facts.
pub fn offered(input: &str, models: &[String]) -> Result<(), String> {
    name(input)?;
    if models.iter().any(|model| model == input) {
        return Ok(());
    }
    Err(format!(
        "{input} is not offered by this provider; choose an exact ID from its model list"
    ))
}

/// Who a request for a model goes to, as its ID says: the maker's own
/// API, or the router its ID names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// A model runtime on this machine (`local/qwen3:8b`).
    Local,
    /// Anthropic's API (`anthropic/claude-sonnet-5-6`).
    Anthropic,
    /// OpenAI's API (`openai/gpt-6.2-sol`).
    OpenAi,
    /// OpenRouter, a router for many makers (`openrouter/deepseek/deepseek-v4`).
    OpenRouter,
    /// A router an installed module adds (`<name>/<maker>/<model>`), at
    /// the address its declaration says ([`super::providers`]): by its
    /// name, and its title for what Link says.
    Declared {
        name: &'static str,
        title: &'static str,
    },
}

impl Provider {
    /// The first part of a full model name, and a hosted provider's id.
    pub const fn id(self) -> &'static str {
        match self {
            Provider::Local => "local",
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::OpenRouter => "openrouter",
            Provider::Declared { name, .. } => name,
        }
    }

    /// The variable a person sets its key in, read by `lnk agent start`,
    /// `create` and `model set`: none for this machine's runtime, or a
    /// provider a module adds, whose key its module keeps.
    pub const fn variable(self) -> Option<&'static str> {
        match self {
            Provider::Anthropic => Some("ANTHROPIC_API_KEY"),
            Provider::OpenAi => Some("OPENAI_API_KEY"),
            Provider::OpenRouter => Some("OPENROUTER_API_KEY"),
            Provider::Local | Provider::Declared { .. } => None,
        }
    }

    /// Its name, for what Link says.
    pub fn title(self) -> &'static str {
        match self {
            Provider::Local => "this machine",
            Provider::Anthropic => "Anthropic",
            Provider::OpenAi => "OpenAI",
            Provider::OpenRouter => "OpenRouter",
            Provider::Declared { title, .. } => title,
        }
    }

    /// The provider a saved model's `provider` is: `ollama` and `local`
    /// are both this machine's.
    pub fn of_saved(provider: &str) -> Option<Provider> {
        match provider {
            "local" | "ollama" => Some(Provider::Local),
            "anthropic" => Some(Provider::Anthropic),
            "openai" => Some(Provider::OpenAi),
            "openrouter" => Some(Provider::OpenRouter),
            other => super::providers::named(other).map(Provider::declared),
        }
    }

    /// A router a module adds, by its name and declaration.
    fn declared((name, declared): (&'static str, &'static Declared)) -> Provider {
        Provider::Declared {
            name,
            title: declared.title.as_str(),
        }
    }

    /// Whether it's a maker Link reaches directly, whose ID part after it
    /// is the model alone.
    fn is_maker(self) -> bool {
        matches!(self, Provider::Anthropic | Provider::OpenAi)
    }
}

/// How a name that only a module provides is looked up: its name and
/// declaration, when an installed module adds it.
type Lookup = fn(&str) -> Option<(&'static str, &'static Declared)>;

/// A model and where it's sent, as its ID says: to its maker's own API
/// (`anthropic/`, `openai/`), or to the router the ID names first
/// (`openrouter/`, `local/`, or one an installed module adds). Nothing
/// is inferred: an ID naming no maker, a maker Link can't reach
/// directly, or a part in other letters is refused, naming the spelling
/// that says where it goes. A role's name (`coding`) is read as the ID
/// Link's roles file gives it ([`super::roles`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub provider: Provider,
    /// The id its provider knows it by: `qwen3:8b`, `gpt-6.2-sol`, or
    /// OpenRouter's `deepseek/deepseek-v4`.
    pub id: String,
}

impl Route {
    /// `input`: a model ID, or a role's name.
    pub fn parse(input: &str) -> Result<Route, String> {
        Route::parse_with(input, super::providers::named)
    }

    /// A model entered after `provider` was selected: its native ID, a
    /// role, or a full ID on that service. OpenRouter's native IDs may
    /// start with a maker's name without changing the selected service.
    pub fn on_provider(input: &str, provider: &str) -> Result<Route, String> {
        let selected = Provider::of_saved(provider)
            .ok_or_else(|| format!("no installed model service named {provider}"))?;
        let input = input.trim();
        let route = if let Some(id) = super::roles::role(input) {
            Route::parse(id)?
        } else if selected == Provider::OpenRouter {
            if input
                .split_once('/')
                .is_some_and(|(first, _)| first == "local" || super::providers::is_provided(first))
            {
                return Err("choose a model served through OpenRouter".into());
            }
            let full = if input.starts_with("openrouter/") {
                input.to_string()
            } else {
                format!("openrouter/{input}")
            };
            Route::parse(&full)?
        } else if input
            .split_once('/')
            .is_some_and(|(first, _)| spoken().any(|known| known == first))
        {
            Route::parse(input)?
        } else {
            Route::parse(&format!("{}/{input}", selected.id()))?
        };
        if route.provider != selected {
            return Err(format!(
                "{input} changes model service; choose a model served by {}",
                selected.id()
            ));
        }
        Ok(route)
    }

    /// [`Route::parse`], with a name only a module provides looked up by
    /// `named`.
    fn parse_with(input: &str, named: Lookup) -> Result<Route, String> {
        let input = input.trim();
        let Some((first, rest)) = input.split_once('/') else {
            return match super::roles::role(input) {
                Some(id) => Route::parse_with(id, named),
                None => Err(bare(input)),
            };
        };
        lowercase(first, rest)?;
        let route = match first {
            "local" => Route::new(Provider::Local, rest),
            "anthropic" => Route::new(Provider::Anthropic, rest),
            "openai" => Route::new(Provider::OpenAi, rest),
            // A router's own models keep its name (`openrouter/auto`).
            "openrouter" if !rest.contains('/') => Route::new(Provider::OpenRouter, input),
            "openrouter" => Route::new(Provider::OpenRouter, rest),
            first if super::providers::is_provided(first) => match named(first) {
                Some(declared) => Route::new(Provider::declared(declared), rest),
                None => return Err(format!("no installed module provides {first} models")),
            },
            maker => return Err(unreached(maker, rest)),
        };
        if route.id.is_empty() {
            return Err(format!("{input} names no model after {first}"));
        }
        match route.provider {
            Provider::Local => {
                if !super::show::plain_name(&route.id) {
                    return Err("give a plain model ID".into());
                }
            }
            provider if provider.is_maker() => {
                if route.id.contains('/') {
                    return Err(format!(
                        "{} names its models without a slash: say openrouter/{} for OpenRouter's",
                        provider.title(),
                        route.id
                    ));
                }
                name(&route.id)?;
            }
            // A router names a maker's model, or one of its own.
            _ => {
                if let Some((maker, model)) = route.id.split_once('/')
                    && maker.bytes().any(|b| b.is_ascii_uppercase())
                {
                    let lower = maker.to_ascii_lowercase();
                    return Err(format!(
                        "{input} names {lower} in other letters: say {first}/{lower}/{model}"
                    ));
                }
                name(&route.id)?;
            }
        }
        Ok(route)
    }

    /// The route of a model Link saved: its provider, and its id there.
    pub fn of_saved(provider: &str, id: &str) -> Option<Route> {
        Some(Route::new(Provider::of_saved(provider)?, id))
    }

    fn new(provider: Provider, id: &str) -> Route {
        Route {
            provider,
            id: id.to_string(),
        }
    }

    /// Whether it's served by `provider`, a saved model's (`ollama` and
    /// `local` are both here).
    pub fn may_be(&self, provider: &str) -> bool {
        Provider::of_saved(provider) == Some(self.provider)
    }
}

/// Its full name: `local/qwen3:8b`, `openrouter/deepseek/deepseek-v4`.
impl std::fmt::Display for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.provider == Provider::OpenRouter && self.id.starts_with("openrouter/") {
            return f.write_str(&self.id);
        }
        write!(f, "{}/{}", self.provider.id(), self.id)
    }
}

/// Every maker and router Link includes, as an ID's first part says it.
const PROVIDERS: [Provider; 4] = [
    Provider::Local,
    Provider::Anthropic,
    Provider::OpenAi,
    Provider::OpenRouter,
];

/// The most letters a part may differ from a maker's or router's name
/// and still be taken for a misspelling of it.
const MISSPELLED: usize = 2;

/// Refuses a first part in other letters than lowercase, naming the
/// spelling: a maker or router is named in lowercase alone.
fn lowercase(first: &str, rest: &str) -> Result<(), String> {
    if first.bytes().any(|b| b.is_ascii_uppercase()) {
        let lower = first.to_ascii_lowercase();
        return Err(format!(
            "{first}/{rest} names {lower} in other letters: say {lower}/{rest}"
        ));
    }
    Ok(())
}

/// The names an ID's first part may say: Link's own, and those only a
/// module provides.
fn spoken() -> impl Iterator<Item = &'static str> {
    PROVIDERS
        .iter()
        .map(|p| p.id())
        .chain(super::providers::provided().iter().map(String::as_str))
}

/// Why `maker/rest` is refused: a misspelling of a name Link knows, or a
/// maker Link can't reach directly, naming the routers that serve it.
fn unreached(maker: &str, rest: &str) -> String {
    if let Some(meant) = spoken().find(|known| distance(known, maker) <= MISSPELLED) {
        return format!(
            "{maker}/{rest} is not a maker or router Link knows: did you mean {meant}/{rest}?"
        );
    }
    let routers: Vec<String> = std::iter::once("openrouter")
        .chain(super::providers::provided().iter().map(String::as_str))
        .map(|router| format!("{router}/{maker}/{rest}"))
        .collect();
    format!(
        "Link doesn't reach {maker} directly: say {}",
        routers.join(" or ")
    )
}

/// Why a name with no maker is refused: its maker's spelling where its
/// name says it, else the two places it could be.
fn bare(name: &str) -> String {
    match owner(name) {
        Some(maker) => format!("{name} names no maker: say {}/{name}", maker.id()),
        None => format!(
            "{name} is not a role and names no maker: say local/{name} for a model here, or <maker>/{name}"
        ),
    }
}

/// How many letters to change, add or remove to make `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (last + usize::from(x != *y)).min(row[j] + 1).min(here + 1);
            last = here;
        }
    }
    row[b.len()]
}

/// The maker a model's own name says it's of: `claude-...` Anthropic's,
/// `gpt-...`, `chatgpt-...` and `o3`-like names OpenAI's.
pub fn owner(name: &str) -> Option<Provider> {
    let name = name.to_ascii_lowercase();
    let o_series = name.strip_prefix('o').is_some_and(|rest| {
        rest.split('-')
            .next()
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    });
    if name.starts_with("claude-") {
        Some(Provider::Anthropic)
    } else if name.starts_with("gpt-") || name.starts_with("chatgpt-") || o_series {
        Some(Provider::OpenAi)
    } else {
        None
    }
}

/// A name `--model` takes: one [`Route::parse`] places.
pub fn routed(input: &str) -> Result<String, String> {
    Route::parse(input).map(|_| input.trim().to_string())
}

#[cfg(test)]
mod tests;
