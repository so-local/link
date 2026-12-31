//! Link Notepad's tests, one program: each file a module, so `cargo test`
//! links once, not once per file.

link_test_kit::program!(system);

#[cfg(unix)]
mod serve;
