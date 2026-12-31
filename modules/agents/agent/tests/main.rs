//! The harness module's tests, one program: each file a module, so
//! `cargo test` links once, not once per file. One file: `cargo test
//! --test harness moving::`.

link_test_kit::program!(system);

#[cfg(unix)]
mod chats;
mod common;
#[cfg(target_os = "linux")]
mod foreground_stop;
#[cfg(unix)]
mod logins;
mod model_selection;
mod owner_cli;
mod questions;
#[cfg(unix)]
mod scheduler_owner;
mod state_export;

#[cfg(target_os = "linux")]
mod agents;
#[cfg(unix)]
mod answering;
#[cfg(unix)]
mod archives;
#[cfg(unix)]
mod connect;
#[cfg(target_os = "linux")]
mod connection_cli;
#[cfg(target_os = "linux")]
mod egress;
#[cfg(target_os = "linux")]
mod grants;
#[cfg(unix)]
mod migrating;
#[cfg(unix)]
mod moving;
mod one_place;
#[cfg(unix)]
mod released;
#[cfg(unix)]
mod renamed;
#[cfg(unix)]
mod runtime;
#[cfg(unix)]
mod schedules;
#[cfg(unix)]
mod share;
#[cfg(target_os = "linux")]
mod skills;
#[cfg(target_os = "linux")]
mod stop;
mod storage;
mod switching;
#[cfg(target_os = "linux")]
mod taken_tools;
#[cfg(target_os = "linux")]
mod team_definitions;
#[cfg(target_os = "linux")]
mod teams;
#[cfg(target_os = "linux")]
mod terminal;
mod up;
#[cfg(unix)]
mod webhooks;
#[cfg(target_os = "linux")]
mod work_routes;
