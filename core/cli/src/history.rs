//! The core's history: the modules renamed and removed, which no longer
//! exist to answer for themselves, and its own retired spellings, in the schema
//! every module's `history.toml` keeps ([`link_spec::history`]).

use std::sync::LazyLock;

pub use link_spec::history::*;

pub static HISTORY: LazyLock<History> = LazyLock::new(|| {
    History::parse(include_str!("../history.toml")).expect("the built-in command history is valid")
});

/// A module of the registry, by its history alone.
#[derive(serde::Deserialize)]
struct Told {
    #[serde(default)]
    history: History,
}

/// The release's history, as `--link-history` answers it: the core's,
/// with each module's retired spellings, as the registry holds them. The
/// rest of the registry, every module's commands, is passed over: a
/// module's first name read waits for this answer.
pub fn release() -> Wire {
    let told: std::collections::BTreeMap<String, Told> =
        serde_json::from_str(crate::REGISTRY_TEXT).expect("the build validated the registry");
    HISTORY.release_wire(
        told.iter()
            .map(|(module, told)| (module.as_str(), &told.history)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the short reading finds is what the registry holds, whatever
    /// else a module's entry has.
    #[test]
    fn each_modules_history_is_the_registrys() {
        let whole = HISTORY.release_wire(
            crate::registry()
                .iter()
                .map(|(module, resolved)| (module.as_str(), &resolved.history)),
        );
        assert_eq!(release(), whole);
        let told: Told = serde_json::from_value(serde_json::json!({
            "commands": {"example": {}},
            "history": {"gone": [{"was": "example old", "since": "1.0.0", "until": "2.0.0"}]},
        }))
        .unwrap();
        assert_eq!(told.history.gone[0].was, "example old");
    }

    #[test]
    fn the_shipped_history_holds_to_the_commands_and_modules_today() {
        HISTORY
            .validate(
                &crate::surface(),
                &crate::surface(),
                &crate::modules(),
                &link_version::version(),
            )
            .unwrap();
        assert_eq!(
            HISTORY.check_retirement(&link_version::version()),
            Vec::<String>::new()
        );
    }
}
