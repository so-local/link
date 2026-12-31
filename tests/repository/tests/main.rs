//! The repository's checks, one program: each file a module, so `cargo
//! test` links once. One check: `cargo test -p link-repository-check
//! dependencies::`.

link_test_kit::program!(system);

mod architecture;
mod commands;
mod credentials;
mod dependencies;
mod flags;
mod flakes;
mod ignored;
mod legacy;
mod licenses;
mod lints;
mod locks;
mod manifest_order;
mod model_headers;
mod model_ids;
mod nexts;
mod paid_tests;
mod placed;
mod program_names;
mod readymades;
mod refusals;
mod release;
mod released;
mod saved;
mod shapes;
mod sizes;
mod state_roots;
mod test_kit;
mod tool_names;
mod tool_texts;
mod versions;
