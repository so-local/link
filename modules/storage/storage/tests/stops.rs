//! A push stopped while its engine sends: Ctrl-C says where it stopped and
//! what to type to start again, and a push killed outright leaves no
//! engine running. Of a stand-in rclone whose `copy` waits.

link_test_kit::program!(system);

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use link_test_kit::process::{ChildGroup, left_under};
    use link_test_kit::{TempDir, env, wait, write_program};

    /// In the bucket, where alone what sends to it can write.
    const PID: &str = "disk/local-link/personal/engine.pid";

    /// Link Drive with one file, a drive cloud for it, and a stand-in
    /// rclone whose `copy` writes its process number to [`PID`] and waits: `lnk-storage push` of that file, started in a group of its
    /// own, once its engine is sending.
    fn sending(home: &TempDir) -> ChildGroup {
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
        std::fs::create_dir_all(home.join("disk/local-link/personal")).unwrap();
        std::fs::write(home.join("Link/Drive/a.txt"), "a\n").unwrap();
        std::fs::write(
            safe.join("clouds.toml"),
            format!(
                "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}/disk\"\n\
                 drive = \"{}\"\n\
                 [cloud.buckets.personal]\nid = \"a1b2c3d4e5f6\"\nname = \"local-link/personal\"\n",
                home.display(),
                link_storage::drives::identify(&home.join("disk")).unwrap()
            ),
        )
        .unwrap();
        let rclone = home.join("rclone");
        write_program(
            &rclone,
            format!(
                "#!/bin/sh\ncase \"$*\" in\n  \
                 *\"backend features\"*) echo '{{\"Hashes\": [\"md5\"], \"Features\": {{}}}}' ;;\n  \
                 *\" copy \"*) echo $$ > \"{pid}.tmp\"; mv \"{pid}.tmp\" \"{pid}\"; exec sleep 600 ;;\n\
                 esac\n",
                pid = home.join(PID).display()
            ),
        )
        .unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let file = home.join("Link/Drive/a.txt").display().to_string();
        let mut command = env::command(program, home);
        command
            .env("LNK_RCLONE", &rclone)
            .args(["push", &file, "--yes"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        let push = ChildGroup::spawn(&mut command).unwrap();
        wait::appears(
            "the engine sending",
            &home.join(PID),
            Duration::from_secs(30),
        );
        push
    }

    fn engine(home: &TempDir) -> String {
        std::fs::read_to_string(home.join(PID))
            .unwrap()
            .trim()
            .to_string()
    }

    /// The engine's process, while it runs: gone, or ended and not yet
    /// reaped, it isn't.
    fn running(pid: &str) -> bool {
        left_under(std::path::Path::new("/"))
            .iter()
            .any(|line| line.split(' ').next() == Some(pid))
            || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
                stat.rsplit_once(')')
                    .is_some_and(|(_, rest)| !rest.trim_start().starts_with(['Z', 'X']))
            })
    }

    /// `kill -9` of a push leaves no rclone sending on: the engine ends
    /// with the push that started it.
    #[test]
    fn a_push_killed_outright_leaves_no_engine_running() {
        let home = TempDir::new("storage-killed-push");
        let push = sending(&home);
        let pid = engine(&home);
        // SAFETY: a plain signal to the one process the guard owns.
        unsafe { libc::kill(push.id() as libc::pid_t, libc::SIGKILL) };
        wait::eventually("the engine ending", Duration::from_secs(10), || {
            !running(&pid)
        });
    }

    /// Ctrl-C of a push, sent to its terminal's group, says the push
    /// stopped and names the command that starts it again, and exits 130.
    #[test]
    fn ctrl_c_of_a_push_says_how_to_start_it_again() {
        let home = TempDir::new("storage-interrupted-push");
        let mut push = sending(&home);
        let mut stderr = push.take_stderr().unwrap();
        // SAFETY: Ctrl-C, as a terminal sends it, to the group the guard
        // owns.
        unsafe { libc::kill(-(push.id() as libc::pid_t), libc::SIGINT) };
        let status = wait::eventually("the push ending", Duration::from_secs(10), || {
            push.try_status().ok().flatten()
        });
        let mut said = String::new();
        std::io::Read::read_to_string(&mut stderr, &mut said).unwrap();
        assert_eq!(status.code(), Some(130), "{said}");
        assert!(said.contains("Stopped"), "{said}");
        assert!(said.contains("lnk storage push"), "{said}");
        let pid = engine(&home);
        wait::eventually("the engine ending", Duration::from_secs(10), || {
            !running(&pid)
        });
    }
}
