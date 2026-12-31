//! A stop that fails before it has asked anything to end leaves the agent
//! as it was: running, its key for its calls still good.

use super::*;

/// A process session whose leader has ended and which another process is
/// in still, by its number: what an agent's own process looks like to a
/// user `/proc` hides it from. Ended with the test.
struct Leaderless(i32);

impl Leaderless {
    fn new(world: &World) -> Self {
        let made = link_test_kit::env::command("/usr/bin/python3", &world.home)
            .args([
                "-Ic",
                r#"
import os, sys, time
if os.fork() == 0:
    os.setsid()
    print(os.getpid(), flush=True)
    if os.fork() == 0:
        os.closerange(0, 3)
        time.sleep(120)
    os._exit(0)
os.wait()
"#,
            ])
            .output()
            .unwrap();
        Self(
            String::from_utf8(made.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap(),
        )
    }
}

impl Drop for Leaderless {
    fn drop(&mut self) {
        // SAFETY: a signal to the group this test made, which its one
        // process keeps from being another's.
        unsafe { libc::kill(-self.0, libc::SIGKILL) };
    }
}

/// A start of a running agent whose stop can't tell its process, and so
/// asks nothing to end, fails; the agent goes on, and so does its key.
#[test]
fn a_start_that_could_not_stop_its_agent_leaves_it_its_key() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("stop-unseen");
    let _reap = Reap(&world);
    let _reaper = made_in_background(&world, SERVING);
    let agent = detached(&world, "agent").expect("its service's process");
    let keys = link_sandbox_binding::Keyring::at(
        &link_files::layout::Hidden::AgentCredentials.at(&world.home.join(".lnk")),
    );
    assert!(!keys.binds_no_one(), "it runs with no key");
    let services = link_files::layout::Hidden::Services.at(&world.home.join(".lnk"));
    let record = std::fs::read_dir(services)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("lnk-agent-")
        })
        .unwrap()
        .join("detached.json");
    let kept = std::fs::read(&record).unwrap();
    let unseen = Leaderless::new(&world);
    let mut other: serde_json::Value = serde_json::from_slice(&kept).unwrap();
    other["main"]["pid"] = unseen.0.into();
    std::fs::write(&record, other.to_string()).unwrap();
    let started = background(&world, &["start", "--agent", "main"]);
    std::fs::write(&record, kept).unwrap();
    let told = said(&started);
    assert!(!started.status.success(), "{told}");
    assert!(told.contains("still has others"), "{told}");
    assert!(alive(agent), "{told}");
    assert!(!keys.binds_no_one(), "it runs on with no key: {told}");
}
