//! A request held to what's declared of it with a provider's own tools
//! off: `fields.toml` lists each API's fields, and `shapes.toml` what a
//! block, a tool or an address below them may be. What neither names is
//! dropped, and a file that isn't in the request itself is refused.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::dropped::Dropped;
use serde::Deserialize;
use serde_json::{Map, Value};

/// A field, by name, and what it may hold.
#[derive(Deserialize)]
#[serde(untagged)]
enum Field {
    /// A value, or a list of them.
    Bare(String),
    /// [`Holds`], by the field's name: one name each.
    Holding(BTreeMap<String, Holds>),
}

impl Field {
    /// What this field holds, if `name` is its name.
    fn holds(&self, name: &str) -> Option<&Holds> {
        match self {
            Self::Bare(bare) => (bare == name).then_some(&Holds::Value),
            Self::Holding(holding) => holding.get(name),
        }
    }
}

/// What a field may hold.
#[derive(Deserialize)]
#[serde(from = "String")]
enum Holds {
    /// A value, or a list of values, never an object.
    Value,
    /// Anything: the provider only reads it.
    Data,
    /// A file, never where it is ([`inline`]).
    Address,
    /// What the shape of this name says, or a list of them.
    Shape(String),
}

impl From<String> for Holds {
    fn from(name: String) -> Self {
        match name.as_str() {
            "data" => Self::Data,
            "address" => Self::Address,
            _ => Self::Shape(name),
        }
    }
}

/// What a bare value in a shape's place is.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Bare {
    Value,
    Address,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Shape {
    /// The field that names its type.
    #[serde(default = "tag")]
    tag: String,
    /// The type of one that names none.
    untyped: Option<String>,
    bare: Option<Bare>,
    /// The fields every type has, or all of them with no types.
    #[serde(default)]
    fields: Vec<Field>,
    #[serde(default)]
    types: BTreeMap<String, Type>,
}

fn tag() -> String {
    "type".into()
}

/// One type of a shape.
#[derive(Deserialize)]
#[serde(untagged)]
enum Type {
    Fields(Vec<Field>),
    Held(Held),
}

/// A type that's kept only as it says.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Held {
    #[serde(default)]
    fields: Vec<Field>,
    /// The fields it's dropped without.
    #[serde(default)]
    needs: Vec<String>,
    /// What its fields have to say.
    #[serde(default)]
    is: BTreeMap<String, String>,
    /// The providers that leave it to the program.
    only: Option<Vec<String>>,
}

impl Type {
    fn fields(&self) -> &[Field] {
        match self {
            Self::Fields(fields) => fields,
            Self::Held(held) => &held.fields,
        }
    }

    fn held(&self) -> Option<&Held> {
        match self {
            Self::Fields(_) => None,
            Self::Held(held) => Some(held),
        }
    }
}

/// What passes, by provider and by its API's path.
type ByPath<T> = BTreeMap<String, BTreeMap<String, Vec<T>>>;

/// `fields.toml`.
#[derive(Deserialize)]
struct Lists {
    /// The names a `?query` may have.
    query: ByPath<String>,
    /// The headers a request may have, by provider, and `all` of them's. One
    /// ending in `*` is every name that starts so.
    headers: BTreeMap<String, Vec<String>>,
    #[serde(flatten)]
    fields: ByPath<Field>,
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    toml::from_str(include_str!("fields.toml")).expect("fields.toml lists fields")
});

static SHAPES: LazyLock<BTreeMap<String, Shape>> =
    LazyLock::new(|| toml::from_str(include_str!("shapes.toml")).expect("shapes.toml says shapes"));

/// Whose rules a request is held to: the provider's it goes to, and the
/// owner's own server's fields beside them if it's `own`.
#[derive(Clone, Copy)]
pub(super) struct Rules<'a> {
    pub provider: &'a str,
    pub own: bool,
}

impl Rules<'_> {
    /// The lists of fields a request at `path` may have; none for an API
    /// with none, whose requests don't pass.
    fn lists(&self, path: &str) -> Option<Vec<&'static [Field]>> {
        let of = |name: &str| LISTS.fields.get(name)?.get(path).map(Vec::as_slice);
        let mut lists = vec![of(self.provider)?];
        lists.extend(of("own").filter(|_| self.own));
        Some(lists)
    }

    /// Whether a request's header `name` passes, asked by the API of
    /// `spoken`, which may not be whose rules these are.
    pub(super) fn header(&self, spoken: &str, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        ["all", self.provider, spoken]
            .iter()
            .filter_map(|of| LISTS.headers.get(*of))
            .flatten()
            .any(|listed| match listed.strip_suffix('*') {
                Some(start) => name.starts_with(start),
                None => *listed == name,
            })
    }

    /// Of a request's `query` to `path`, what's listed for it, with its `?`;
    /// the names of the rest go in `dropped`. A name written any other way
    /// than plainly is no listed one, and a value that could end it early
    /// for some reader goes with its name.
    pub(super) fn query(&self, path: &str, query: &str, dropped: &mut Dropped) -> String {
        let path = match path.starts_with("/v1/models/") {
            true => "/v1/models",
            false => path,
        };
        let own = self.own.then_some("own");
        let lists: Vec<_> = [Some(self.provider), own]
            .into_iter()
            .flatten()
            .filter_map(|name| LISTS.query.get(name))
            .flat_map(|paths| [paths.get(path), paths.get("*")])
            .flatten()
            .collect();
        let plainly = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~:,+%".contains(&byte);
        let mut kept = String::new();
        for part in query.split('&').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            // `name[]` is one of a list's.
            let bare = ["[]", "%5B%5D"]
                .iter()
                .find_map(|end| name.strip_suffix(end));
            let bare = bare.unwrap_or(name);
            let listed = lists.iter().any(|list| list.iter().any(|own| own == bare));
            if listed && value.bytes().all(plainly) {
                kept.push(if kept.is_empty() { '?' } else { '&' });
                kept.push_str(part);
            } else {
                dropped.add(format!("query.{}", plain(bare)));
            }
        }
        kept
    }

    /// Whether a form's field `name` passes at `path`, and if it does,
    /// whether it's a file rather than a value.
    pub(super) fn part(&self, path: &str, name: &str) -> Option<bool> {
        let lists = self.lists(path)?;
        let mut fields = lists.into_iter().flatten();
        let holds = fields.find_map(|field| field.holds(name))?;
        Some(matches!(holds, Holds::Address))
    }

    /// What `request` says of who asks, held to what's declared of it: the
    /// names of what was dropped, or none if it says nothing of that. It's
    /// all of a request that's held with the provider's own tools on.
    pub(super) fn hold_told(&self, request: &mut Value) -> Option<Dropped> {
        let request = request.as_object_mut()?;
        let mut walk = Walk::of(self.provider);
        let mut says = self.hold_device(request, &mut walk.dropped);
        if let Some(told) = request.get_mut(TOLD) {
            says = true;
            walk.at.push(TOLD.into());
            if !walk.shape(shape("client-metadata"), told) {
                request.remove(TOLD);
            }
        }
        says.then_some(walk.dropped)
    }

    /// Takes the installation of Claude Code that asks out of the `user_id`
    /// it writes as JSON, unless `request` goes to Anthropic, its maker.
    /// Whether there was one to read.
    fn hold_device(&self, request: &mut Map<String, Value>, dropped: &mut Dropped) -> bool {
        if self.provider == "anthropic" && !self.own {
            return false;
        }
        let user = request
            .get_mut("metadata")
            .and_then(|metadata| metadata.get_mut("user_id"));
        let Some(Value::String(user)) = user else {
            return false;
        };
        // Any other program's name for its user isn't JSON, and stays.
        if let Ok(mut said) = serde_json::from_str::<Map<String, Value>>(user)
            && said.remove("device_id").is_some()
        {
            *user = Value::Object(said).to_string();
            dropped.add("metadata.user_id.device_id".into());
        }
        true
    }

    /// `request` held to what its API at `path` declares: the names of
    /// what was dropped, or why it can't be taken.
    pub(super) fn hold(&self, path: &str, request: &mut Value) -> Result<Dropped, String> {
        let Some(lists) = self.lists(path) else {
            return Err(format!("{} has no {path} here", self.provider));
        };
        let Some(request) = request.as_object_mut() else {
            return Err("a request body that isn't a JSON object".into());
        };
        let mut walk = Walk::of(self.provider);
        walk.fields(request, None, &lists);
        self.hold_device(request, &mut walk.dropped);
        match walk.fetched {
            Some(address) => Err(format!(
                "the provider would fetch {address} for the sandbox (server-side tools are off)"
            )),
            None => Ok(walk.dropped),
        }
    }
}

/// The field a program says who asks in.
const TOLD: &str = "client_metadata";

/// The most of a name the program chose that's shown.
const NAME: usize = 60;

/// `name`, which the program chose, as the log shows it: `other` unless
/// it's a plain one.
pub(super) fn plain(name: &str) -> &str {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-.:".contains(&byte);
    match !name.is_empty() && name.len() <= NAME && name.bytes().all(plain) {
        true => name,
        false => "other",
    }
}

/// A request on its way through its shapes.
struct Walk<'a> {
    provider: &'a str,
    /// The declared names above what's being read.
    at: Vec<String>,
    dropped: Dropped,
    /// The first address the provider would fetch, cut to what's shown.
    fetched: Option<String>,
}

impl<'a> Walk<'a> {
    fn of(provider: &'a str) -> Self {
        Self {
            provider,
            at: Vec::new(),
            dropped: Dropped::default(),
            fetched: None,
        }
    }

    fn drop(&mut self, name: &str) {
        if self.dropped.full() {
            return;
        }
        let mut at = self.at.join(".");
        if !at.is_empty() {
            at.push('.');
        }
        at.push_str(plain(name));
        self.dropped.add(at);
    }

    /// Keeps in `object` its `tag` and the fields `lists` name, as each
    /// says.
    fn fields(&mut self, object: &mut Map<String, Value>, tag: Option<&str>, lists: &[&[Field]]) {
        object.retain(|name, value| {
            if tag == Some(name) && !value.is_object() && !value.is_array() {
                return true;
            }
            let holds = lists
                .iter()
                .flat_map(|list| list.iter())
                .find_map(|field| field.holds(name));
            let kept = match holds {
                Some(holds) => {
                    self.at.push(name.clone());
                    let kept = self.holds(holds, value);
                    self.at.pop();
                    kept
                }
                None => false,
            };
            // What says nothing is no loss.
            if !kept && !value.is_null() {
                self.drop(name);
            }
            kept
        });
    }

    fn holds(&mut self, holds: &Holds, value: &mut Value) -> bool {
        match holds {
            Holds::Value => bare(value),
            Holds::Data => true,
            Holds::Address => self.address(value),
            Holds::Shape(name) => self.shape(shape(name), value),
        }
    }

    /// Whether `value`, a file or a list of them, holds no object; one
    /// that's an address is told ([`Walk::fetched`]).
    fn address(&mut self, value: &Value) -> bool {
        match value {
            Value::String(file) => {
                if self.fetched.is_none() && !inline(file) {
                    self.fetched = Some(file.chars().take(200).collect());
                }
                true
            }
            Value::Array(files) => files.iter().all(|file| self.address(file)),
            Value::Object(_) => false,
            Value::Null | Value::Bool(_) | Value::Number(_) => true,
        }
    }

    /// `value` as `shape` says, or whether to drop it: a list keeps what
    /// may stay in it.
    fn shape(&mut self, shape: &'static Shape, value: &mut Value) -> bool {
        match value {
            Value::Null => true,
            Value::Array(list) => {
                list.retain_mut(|value| self.shape(shape, value));
                true
            }
            Value::Object(object) => self.object(shape, object),
            Value::String(_) | Value::Bool(_) | Value::Number(_) => match shape.bare {
                Some(Bare::Value) => true,
                Some(Bare::Address) => self.address(value),
                None => {
                    self.drop("a bare value");
                    false
                }
            },
        }
    }

    fn object(&mut self, shape: &'static Shape, object: &mut Map<String, Value>) -> bool {
        let mut lists = vec![shape.fields.as_slice()];
        let mut held = None;
        let depth = self.at.len();
        if !shape.types.is_empty() {
            let name = match object.get(&shape.tag) {
                None | Some(Value::Null) => shape.untyped.as_deref(),
                Some(name) => name.as_str(),
            };
            let Some((name, found)) = name.map(|name| (name, shape.of(name, self.provider))) else {
                self.drop("untyped");
                return false;
            };
            let Some(found) = found else {
                self.drop(name);
                return false;
            };
            self.at.push(name.to_string());
            lists.push(found.fields());
            held = found.held();
        }
        let before = object.len();
        // A list that came empty says so; one emptied here says nothing.
        let full = |object: &Map<String, Value>, name: &str| match object.get(name) {
            None | Some(Value::Null) => None,
            Some(Value::Array(list)) => Some(!list.is_empty()),
            Some(_) => Some(true),
        };
        let needs = held.map_or(&[][..], |held| &held.needs);
        let came: Vec<_> = needs.iter().map(|name| full(object, name)).collect();
        let tag = (!shape.types.is_empty()).then_some(shape.tag.as_str());
        self.fields(object, tag, &lists);
        self.at.truncate(depth);
        let whole = needs.iter().zip(came).all(|(name, came)| {
            let now = full(object, name);
            now.is_some() && now == came
        });
        let is = held.is_none_or(|held| {
            let says = |(name, says): (&String, &String)| {
                object.get(name).and_then(Value::as_str) == Some(says)
            };
            held.is.iter().all(says)
        });
        let kept = whole && is && (before == 0 || !object.is_empty());
        if !kept {
            let name = object.get(&shape.tag).and_then(Value::as_str);
            let name = name.or(shape.untyped.as_deref()).unwrap_or("emptied");
            self.drop(name);
        }
        kept
    }
}

impl Shape {
    /// The type `name` says, its date whatever it is, if `provider`
    /// leaves it to the program.
    fn of(&self, name: &str, provider: &str) -> Option<&Type> {
        let dated = || {
            let (start, date) = name.rsplit_once('_')?;
            let date = date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit());
            date.then(|| self.types.get(&format!("{start}_*")))?
        };
        // A `*` is the list's own, never a request's.
        let found = self.types.get(name).filter(|_| !name.contains('*'));
        found.or_else(dated).filter(|found| {
            let only = found.held().and_then(|held| held.only.as_ref());
            only.is_none_or(|only| only.iter().any(|name| name == provider))
        })
    }
}

fn shape(name: &str) -> &'static Shape {
    SHAPES
        .get(name)
        .unwrap_or_else(|| panic!("shapes.toml has no {name}"))
}

/// Whether `value` is one, or a list of them, with no object in it.
fn bare(value: &Value) -> bool {
    match value {
        Value::Object(_) => false,
        Value::Array(list) => list.iter().all(bare),
        _ => true,
    }
}

/// The least a file's bytes take, written plainly: one that starts as an
/// address with no scheme does (`//host`) is told from it by its length.
const SOUND: usize = 1024;

/// Whether `file` is the file itself: a `data:` address or plain base64,
/// and nothing a reader of addresses could take for another.
pub(super) fn inline(file: &str) -> bool {
    let bytes = file.as_bytes();
    if bytes
        .get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case(b"data:"))
    {
        return true;
    }
    let plain = |byte: &u8| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b'+' | b'/' | b'=' | b'-' | b'_' | b'\r' | b'\n')
    };
    bytes
        .first()
        .is_none_or(|first| !first.is_ascii_whitespace())
        && bytes.iter().all(plain)
        && (!bytes.starts_with(b"//") || bytes.len() > SOUND)
}

#[cfg(test)]
mod tests {
    use super::super::dropped::{COMPARED, MOST};
    use super::*;

    /// Every shape a field names is there, and every field names one thing.
    #[test]
    fn every_shape_named_is_said() {
        let lists = LISTS.fields.values().flat_map(BTreeMap::values);
        let types = SHAPES.values().flat_map(|shape| {
            assert!(
                shape
                    .untyped
                    .iter()
                    .all(|name| shape.types.contains_key(name)),
                "{:?}",
                shape.untyped
            );
            let types = shape.types.values().map(Type::fields);
            types.chain([shape.fields.as_slice()])
        });
        for field in lists.map(Vec::as_slice).chain(types).flatten() {
            let Field::Holding(holding) = field else {
                continue;
            };
            assert_eq!(holding.len(), 1);
            for holds in holding.values() {
                if let Holds::Shape(name) = holds {
                    assert!(SHAPES.contains_key(name), "{name}");
                }
            }
        }
    }

    /// What's dropped is told once, by where it was and its plain name.
    #[test]
    fn what_is_dropped_is_named_and_never_shown() {
        let rules = Rules {
            provider: "openai",
            own: false,
        };
        let mut request = serde_json::json!({
            "model": "m",
            "tomorrow": "a secret",
            "a secret\nof many words": 1,
            "tools": [{"type": "web_search"}, {"type": "web_search"}],
            "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi", "x": "y"}]}],
        });
        let dropped = rules.hold("/v1/responses", &mut request).unwrap();
        assert_eq!(
            dropped.names(),
            [
                "input.message.content.input_text.x",
                "other",
                "tomorrow",
                "tools.web_search"
            ]
        );
    }

    /// Twice as many made-up names take no more than twice the comparisons,
    /// and only as many are kept as the log would say.
    #[test]
    fn many_made_up_names_cost_little() {
        let rules = Rules {
            provider: "openai",
            own: false,
        };
        for names in [10_000, 20_000] {
            let made_up = (0..names).map(|name| (format!("n{name}"), true.into()));
            let mut request = Value::Object(made_up.collect());
            COMPARED.set(0);
            let dropped = rules.hold("/v1/responses", &mut request).unwrap();
            let compared = COMPARED.get();
            assert!(compared <= names, "{names} names: {compared} comparisons");
            assert_eq!(dropped.names().len(), MOST, "{names} names");
        }
    }
}
