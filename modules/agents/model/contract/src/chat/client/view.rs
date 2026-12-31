//! A request body as a view of its prompt: JSON whose text, arguments,
//! schemas and thinking blocks are borrowed from the prompt, never
//! copied, so a long conversation is written straight into the request's
//! bytes. Every object's keys are written sorted, a value the prompt
//! holds as JSON's too, in every build: serde_json keeps a [`Value`]'s
//! keys in the order they were set where a dependency turns on its
//! `preserve_order` (as the Agent Client Protocol's does), and a body
//! whose bytes hung on what was built beside it would fingerprint
//! otherwise in each program. [`Json::into_value`] gives the tree to a
//! caller that reads one.

use std::borrow::Cow;

use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;

/// JSON, borrowing what it can from the prompt it views.
#[derive(Clone, Debug, PartialEq)]
pub enum Json<'a> {
    Null,
    Bool(bool),
    Number(u64),
    Text(Cow<'a, str>),
    List(Vec<Json<'a>>),
    /// Its entries sorted by key, each key once.
    Object(Vec<(&'static str, Json<'a>)>),
    /// A value the prompt holds as JSON already.
    Value(Cow<'a, Value>),
}

/// Text borrowed from the prompt.
pub fn text(text: &str) -> Json<'_> {
    Json::Text(Cow::Borrowed(text))
}

/// Text made for the request.
pub fn owned<'a>(text: String) -> Json<'a> {
    Json::Text(Cow::Owned(text))
}

/// A value of the prompt's own, borrowed.
pub fn value(value: &Value) -> Json<'_> {
    Json::Value(Cow::Borrowed(value))
}

/// A whole number.
pub fn number<'a>(n: impl Into<u64>) -> Json<'a> {
    Json::Number(n.into())
}

/// A list of `items`.
pub fn list<'a>(items: impl IntoIterator<Item = Json<'a>>) -> Json<'a> {
    Json::List(items.into_iter().collect())
}

/// An object of `entries`, each key's last value kept.
pub fn object<'a>(entries: impl IntoIterator<Item = (&'static str, Json<'a>)>) -> Json<'a> {
    let mut object = Json::Object(Vec::new());
    for (key, value) in entries {
        object.set(key, value);
    }
    object
}

impl<'a> Json<'a> {
    /// Sets `key` to `value` in an object, in its sorted place: what
    /// `value[key] = ...` does to a [`Value`], a value the prompt holds
    /// copied first.
    pub fn set(&mut self, key: &'static str, value: Json<'a>) {
        match self {
            Json::Object(entries) => match entries.iter().position(|(k, _)| *k == key) {
                Some(at) => entries[at].1 = value,
                None => {
                    let at = entries.partition_point(|(k, _)| *k < key);
                    entries.insert(at, (key, value));
                }
            },
            Json::Value(held) => held.to_mut()[key] = value.into_value(),
            other => {
                let mut tree = std::mem::replace(other, Json::Null).into_value();
                tree[key] = value.into_value();
                *other = Json::Value(Cow::Owned(tree));
            }
        }
    }

    /// The value at `key` of an object.
    pub fn get(&self, key: &str) -> Option<&Json<'a>> {
        match self {
            Json::Object(entries) => entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The value at `key` of an object, to change.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Json<'a>> {
        match self {
            Json::Object(entries) => entries.iter_mut().find(|(k, _)| *k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Its text, when it's text.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Text(text) => Some(text),
            Json::Value(held) => held.as_str(),
            _ => None,
        }
    }

    /// It as a [`Value`], copying what it borrows: for a caller that
    /// reads the tree.
    pub fn into_value(self) -> Value {
        match self {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(b),
            Json::Number(n) => Value::from(n),
            Json::Text(text) => Value::String(text.into_owned()),
            Json::List(items) => Value::Array(items.into_iter().map(Json::into_value).collect()),
            Json::Object(entries) => Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.into_value()))
                    .collect(),
            ),
            Json::Value(held) => held.into_owned(),
        }
    }
}

impl Serialize for Json<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Null => serializer.serialize_unit(),
            Json::Bool(b) => serializer.serialize_bool(*b),
            Json::Number(n) => serializer.serialize_u64(*n),
            Json::Text(text) => serializer.serialize_str(text),
            Json::List(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Json::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
            Json::Value(held) => Sorted(held).serialize(serializer),
        }
    }
}

/// A [`Value`] written with each object's keys sorted, whatever order
/// its build keeps them in.
struct Sorted<'v>(&'v Value);

impl Serialize for Sorted<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(&Sorted(item))?;
                }
                seq.end()
            }
            Value::Object(entries) => {
                let mut sorted: Vec<(&String, &Value)> = entries.iter().collect();
                sorted.sort_unstable_by_key(|(key, _)| *key);
                let mut map = serializer.serialize_map(Some(sorted.len()))?;
                for (key, value) in sorted {
                    map.serialize_entry(key, &Sorted(value))?;
                }
                map.end()
            }
            other => other.serialize(serializer),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_its_keys_sorted_and_sets_as_a_tree_does() {
        let held = serde_json::json!({"z": 1, "a": [true, null]});
        let mut view = object([
            ("model", text("m")),
            ("count", number(3u32)),
            ("held", value(&held)),
            (
                "list",
                list([Json::Null, Json::Bool(false), owned("x\"y".into())]),
            ),
        ]);
        view.set("added", object([]));
        view.set("model", text("n"));
        let mut tree = serde_json::json!({"model": "m", "count": 3, "held": held,
            "list": [null, false, "x\"y"]});
        tree["added"] = serde_json::json!({});
        tree["model"] = serde_json::json!("n");
        // Sorted in every build, a held value's keys too.
        assert_eq!(
            serde_json::to_string(&view).unwrap(),
            r#"{"added":{},"count":3,"held":{"a":[true,null],"z":1},"list":[null,false,"x\"y"],"model":"n"}"#
        );
        assert_eq!(view.get("model").and_then(Json::as_str), Some("n"));
        // Set on a held value or on text: copied, then set, as a tree.
        let mut block = value(&held);
        block.set("mark", text("x"));
        assert_eq!(block.into_value()["mark"], "x");
        assert_eq!(held.get("mark"), None);
        assert_eq!(view.into_value(), tree);
    }
}
