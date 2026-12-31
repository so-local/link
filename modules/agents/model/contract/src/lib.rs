//! Model facts and model-route client protocol.

pub use link_core::*;
mod models;
pub use models::*;

/// The model namespace's actions, as `lnk model` and an agent's commands
/// offer them: its module's `actions.toml`.
pub fn actions() -> link_component::actions::Actions {
    registry().clone()
}

/// The same, read once a process: a route is looked up at every request.
fn registry() -> &'static link_component::actions::Actions {
    static ACTIONS: std::sync::LazyLock<link_component::actions::Actions> =
        std::sync::LazyLock::new(|| {
            link_component::actions::parse(include_str!("../../actions.toml"))
                .expect("the model module's actions.toml parses")
        });
    &ACTIONS
}

/// A namespace route granted to a sandboxed program, as the shared
/// action registry describes it. The proxy authenticates the program.
pub fn program_route(path: &str) -> Option<link_component::actions::Action> {
    link_component::actions::route(registry(), path, link_component::actions::Caller::Program)
        .map(|(_, action)| action.clone())
}

/// The model module's shapes, generated from its `types.toml`: what
/// `lnk model` answers, named by every program that reads it.
pub mod declared {
    include!(concat!(env!("OUT_DIR"), "/declared.rs"));
}

pub mod chat;

pub mod api;

pub mod context;

pub mod caching;

/// Checks named by the module's declarations, at every read boundary.
mod checks {
    pub(crate) fn recommendations(policy: &crate::declared::Recommendations) -> Result<(), String> {
        crate::policy::check(policy).map_err(|why| format!("{why:#}"))
    }
}

#[cfg(test)]
link_test_kit::program!(system);
