//! The harness module: `lnk agent start`, `use`, `stop`, `log show`, `connect`
//! (telegram, slack, discord), `disconnect`, `permissions`, `allow`,
//! `deny`, and each harness's own, `lnk agent harness-permission list`,
//! `allow`, `deny`, `reset`, `check`, `run`, `show` and `remove`.
//!
//! It owns what stays the same when the harness changes: the settings
//! (model key, files folder, connections), the background service, what each
//! harness may do in its sandbox, and switching. The sandbox itself is the
//! sandbox module's (`lnk sandbox`, through `link_sandbox_client`). Everything specific to one harness is in its
//! adapter module (`lnk-harness`, or one from outside Link), run through the commands
//! in `link_harness_contract::harness`.

/// The files this library writes that an upgrade converts, each by its
/// format.
pub const SAVED: [fn() -> link_files::upgrade::Saved; 32] = [
    grants::saved,
    box_teams::saved,
    settings::saved,
    machine_settings::saved,
    journal::saved,
    migrated::saved,
    hosted::saved,
    moved::saved,
    moved::models::saved_file,
    settings::ports::saved,
    settings::paths::saved,
    settings::records::saved_identity,
    settings::records::saved_here,
    adapter::saved_sandboxed,
    settings::ids::saved,
    pushed::saved,
    pushed::questions::saved,
    bridges::saved,
    bridge::saved,
    bridge::way_in::saved,
    bridge::way_in::saved_received,
    bridge::saved_held,
    bridge::outbox::saved,
    chat::saved,
    carried::saved,
    transfer::known::saved,
    transfer::landing::saved,
    service::saved,
    losses::saved,
    schedules::saved_record,
    schedules::saved_handoff,
    link_sandbox_binding::saved,
];

pub mod adapter;
pub(crate) mod answered;
pub mod archives;
pub mod background;
pub mod box_teams;
pub mod bridge;
pub mod bridges;
pub mod carried;
pub mod chat;
pub mod checks;
pub mod cli;
pub mod connections;
pub mod constants;
pub mod databases;
pub mod deleted;
mod ending;
pub mod first_agent;
pub mod grants;
pub mod home;
pub mod hosted;
pub mod hosted_files;
pub mod identity;
pub mod idle;
pub mod journal;
pub mod kept;
pub mod layout;
pub mod losses;
pub mod machine_settings;
pub mod migrated;
pub mod migrating;
pub mod moved;
pub mod owners;
mod picture;
pub mod programs;
pub mod pushed;
pub mod released;
pub mod sandbox_file;
pub mod schedules;
pub mod service;
pub mod settings;
pub mod skills;
pub mod team_members;
pub mod times;
pub mod traces;
pub mod transfer;
pub mod unstarted;
pub mod waits;
pub mod webhooks;

#[cfg(test)]
link_test_kit::program!(system);
