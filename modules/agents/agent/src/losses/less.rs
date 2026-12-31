//! Whether what an agent would run with gives it less than it has.

use link_agent_spec::Spec;
use link_sandbox_contract::spec::Os;
use toml::{Table, Value};

use crate::sandbox_file::Sandbox;

/// The tables of an agent's specification that open nothing to it: how it
/// thinks and what it's told, never what it may use, reach or run. Any
/// other counts as one that may.
const OPENS_NOTHING: [&str; 14] = [
    "schema",
    "kind",
    "extends",
    "name",
    "version",
    "harness",
    "model",
    "window",
    "turns",
    "instructions",
    "goals",
    "schedules",
    "command_response",
    "storage",
];

/// The switches that have the agent ask before it does what it may: one
/// turned on takes, and one turned off gives.
const ASKS_FIRST: [&str; 1] = ["tool.scheduler.ask"];

/// Whether sandbox file `after` grants less here than `before`: what
/// `before` opens, a folder kept read only that wasn't, or a limit of calls
/// that wasn't.
pub fn sandbox_gives_less(before: &Sandbox, after: &Sandbox) -> anyhow::Result<bool> {
    let os = Os::here();
    if !after.spec.covers(&before.spec, os)? {
        return Ok(true);
    }
    let (before, after) = (before.spec.on(os)?, after.spec.on(os)?);
    let kept = |spec: &link_sandbox_contract::spec::Spec| {
        let files = spec.files.as_ref();
        files.and_then(|f| f.keep.clone()).unwrap_or_default()
    };
    let had = kept(&before);
    if kept(&after).iter().any(|folder| !had.contains(folder)) {
        return Ok(true);
    }
    let limit = |spec: &link_sandbox_contract::spec::Spec| {
        let internet = spec.internet.as_ref();
        internet.and_then(|i| i.per_minute)
    };
    Ok(match (limit(&before), limit(&after)) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(had), Some(has)) => has < had,
    })
}

/// Whether specification `after`, whole, may give an agent less than
/// `before`: in a table that opens something to it, anything but a switch
/// turned on ([`ASKS_FIRST`]'s off) or a list that only grew.
pub fn spec_gives_less(before: &Spec, after: &Spec) -> anyhow::Result<bool> {
    let table = |spec: &Spec| -> anyhow::Result<Table> { Ok(Table::try_from(spec)?) };
    let (before, after) = (table(before)?, table(after)?);
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    Ok(keys
        .into_iter()
        .filter(|key| !OPENS_NOTHING.contains(&key.as_str()))
        .any(|key| less(key, before.get(key), after.get(key))))
}

/// Whether what's at `path` gives less as `after` than as `before`.
fn less(path: &str, before: Option<&Value>, after: Option<&Value>) -> bool {
    let on = |value: Option<&Value>| value.and_then(Value::as_bool) == Some(true);
    let under = |key: &String| format!("{path}.{key}");
    match (before, after) {
        (before, after) if before == after => false,
        (before, after) if ASKS_FIRST.contains(&path) => on(after) && !on(before),
        (Some(Value::Table(before)), after) => {
            let none = Table::new();
            let after = after.and_then(Value::as_table).unwrap_or(&none);
            before
                .keys()
                .chain(after.keys())
                .any(|key| less(&under(key), before.get(key), after.get(key)))
        }
        (None, Some(Value::Table(after))) => after
            .iter()
            .any(|(key, value)| less(&under(key), None, Some(value))),
        (_, Some(Value::Boolean(on))) => !on && before.is_some(),
        (None | Some(Value::Boolean(false)), None) => false,
        (Some(Value::Array(before)), Some(Value::Array(after))) => {
            !before.iter().all(|value| after.contains(value))
        }
        // A limit, a list of all it may use, or what's read no other way.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str) -> Spec {
        link_agent_spec::parse(&format!("schema = 1\n{text}")).unwrap()
    }

    /// A tool turned off, a chat taken or a list that limits is less; a
    /// tool turned on, a chat added or another model isn't.
    #[test]
    fn a_specification_gives_less_where_it_takes_or_limits() {
        let on = spec("[tool.file]\nenabled = true\n[access]\nmessage = [\"chat:slack:C0TEAM\"]\n");
        let cases = [
            (
                "[tool.file]\nenabled = false\n[access]\nmessage = [\"chat:slack:C0TEAM\"]\n",
                true,
            ),
            ("[access]\nmessage = [\"chat:slack:C0TEAM\"]\n", true),
            ("[tool.file]\nenabled = true\n", true),
            (
                "[tool.file]\nenabled = true\n[tool.web]\nhosts = [\"docs.rs\"]\n[access]\nmessage = [\"chat:slack:C0TEAM\"]\n",
                true,
            ),
            (
                "[tool.file]\nenabled = true\n[tool.run]\nenabled = true\n[turns]\ncalls = 3\n[access]\nmessage = [\"chat:slack:C0TEAM\", \"chat:slack:C0MORE\"]\n",
                false,
            ),
        ];
        for (text, expected) in cases {
            let gives_less = spec_gives_less(&on, &spec(text)).unwrap();
            assert_eq!(gives_less, expected, "{text}");
        }
    }

    /// A switch that has the agent ask first is less turned on, and more
    /// turned off.
    #[test]
    fn a_switch_that_asks_first_takes_when_it_is_turned_on() {
        let asks = |ask: bool| spec(&format!("[tool.scheduler]\nenabled = true\nask = {ask}\n"));
        let unsaid = spec("[tool.scheduler]\nenabled = true\n");
        assert!(spec_gives_less(&asks(false), &asks(true)).unwrap());
        assert!(spec_gives_less(&unsaid, &asks(true)).unwrap());
        assert!(!spec_gives_less(&asks(true), &asks(false)).unwrap());
        assert!(!spec_gives_less(&asks(true), &unsaid).unwrap());
    }

    /// A folder kept read only that was written is less.
    #[test]
    fn a_folder_kept_read_only_is_less() {
        let file = |keep: &str| {
            let text = format!("schema = 1\n[files]\nwrite = [\"~/app\"]\n{keep}");
            Sandbox::parse(&text).unwrap()
        };
        let (whole, kept) = (file(""), file("keep = [\"~/app/bin\"]\n"));
        assert!(sandbox_gives_less(&whole, &kept).unwrap());
        assert!(!sandbox_gives_less(&kept, &kept).unwrap());
        assert!(!sandbox_gives_less(&kept, &whole).unwrap());
    }

    /// A grant gone or calls limited is less; a grant more isn't.
    #[test]
    fn a_sandbox_file_gives_less_where_it_takes_or_limits() {
        let file = |text: &str| Sandbox::parse(&format!("schema = 1\n{text}")).unwrap();
        let had = file("[internet]\nhosts = [\"docs.rs\"]\n");
        let cases = [
            ("", true),
            ("[internet]\nhosts = [\"docs.rs\"]\nper_minute = 5\n", true),
            ("[internet]\nhosts = [\"docs.rs\", \"crates.io\"]\n", false),
        ];
        for (text, expected) in cases {
            let gives_less = sandbox_gives_less(&had, &file(text)).unwrap();
            assert_eq!(gives_less, expected, "{text}");
        }
    }
}
