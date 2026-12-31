//! A drive others write to too, where a folder Link keeps there has
//! become a link to one on this computer: nothing there is sent to,
//! deleted or taken for a copy, by the real rclone where one is on the
//! `PATH`.

use super::*;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

/// A drive, `disk`, whose bucket for your files is `local-link/personal`,
/// and `Documents`, which is on this computer and no part of it.
pub(super) struct Shared {
    pub(super) home: TempDir,
    pub(super) rclone: PathBuf,
}

impl Shared {
    /// None where no `rclone` is on the `PATH`, which nothing requires.
    pub(super) fn new(name: &str, encrypted: bool) -> Option<Self> {
        let home = TempDir::new(name);
        let on_path = std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|folder| folder.join("rclone"))
            .find(|program| program.is_file());
        let Some(rclone) = on_path else {
            link_test_kit::gate::lacks("rclone", "none is on the PATH", None);
            return None;
        };
        for folder in [
            ".lnk/safe/storage",
            "Link/Drive/a",
            "disk/local-link/personal",
            "Documents",
        ] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        std::fs::write(home.join("Link/Drive/a/IMG1"), "a picture").unwrap();
        std::fs::write(home.join("Documents/IMG1"), "of mine").unwrap();
        std::fs::write(home.join("Documents/taxes"), "of mine").unwrap();
        let drive = link_storage::drives::identify(&home.join("disk")).unwrap();
        let safe = home.join(".lnk/safe/storage");
        std::fs::write(
            safe.join("clouds.toml"),
            format!(
                "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}/disk\"\n\
                 drive = \"{drive}\"\n[cloud.buckets.personal]\nid = \"a1b2c3d4e5f6\"\n\
                 name = \"local-link/personal\"\nencrypted = {encrypted}\n",
                home.display()
            ),
        )
        .unwrap();
        let obscured = env::command(&rclone, &home)
            .args(["obscure", "synthetic"])
            .output()
            .unwrap();
        std::fs::write(
            safe.join("rclone.conf"),
            format!(
                "[disk]\ntype = alias\nremote = {}/disk\n\n[disk-personal-crypt]\ntype = crypt\n\
                 remote = disk:local-link/personal\npassword = {}\n\
                 filename_encryption = standard\ndirectory_name_encryption = true\n",
                home.display(),
                said(&obscured.stdout).trim()
            ),
        )
        .unwrap();
        Some(Self { home, rclone })
    }

    /// The real engine, which runs `first` before each run whose arguments
    /// hold `word`: another who writes on the drive, just then.
    fn just_before(&mut self, word: &str, first: &str) {
        let program = self.home.join("rclone");
        write_program(
            &program,
            format!(
                "#!/bin/sh\ncase \"$*\" in *' {word} '*)\ncd '{}'\n{first}\n;; esac\n\
                 exec '{}' \"$@\"\n",
                self.home.join("disk/local-link/personal").display(),
                self.rclone.display()
            ),
        )
        .unwrap();
        self.rclone = program;
    }

    /// The folder of the job [`shelf`] keeps, encrypted in a bucket of its
    /// own on the drive, with the `lnk` that names it.
    fn job(&self) -> (PathBuf, PathBuf) {
        let lnk = shelf(&self.home);
        std::fs::create_dir_all(self.home.join("disk/local-link/job-k3v9q2x7m1ab")).unwrap();
        let safe = self.home.join(".lnk/safe/storage");
        let (clouds, rclone) = (safe.join("clouds.toml"), safe.join("rclone.conf"));
        let buckets = std::fs::read_to_string(&clouds).unwrap()
            + "[cloud.buckets.\"job:k3v9q2x7m1ab\"]\nid = \"d4e5f6a1b2c3\"\n\
               name = \"local-link/job-k3v9q2x7m1ab\"\nencrypted = true\n";
        std::fs::write(clouds, buckets).unwrap();
        let sections = std::fs::read_to_string(&rclone).unwrap();
        let (_, its) = sections.split_once("\n[disk-personal-crypt]").unwrap();
        let its = its.replace("local-link/personal", "local-link/job-k3v9q2x7m1ab");
        std::fs::write(
            rclone,
            format!("{sections}\n[disk-job-k3v9q2x7m1ab-crypt]{its}"),
        )
        .unwrap();
        (self.home.join("Jobs/build"), lnk)
    }

    pub(super) fn run(&self, args: &[&str]) -> (bool, String) {
        self.run_with(args, None)
    }

    fn run_with(&self, args: &[&str], lnk: Option<&Path>) -> (bool, String) {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &self.home)
            .env("LNK_RCLONE", &self.rclone)
            .envs(lnk.map(|lnk| ("LNK_EXE", lnk)))
            .args(args)
            .output()
            .unwrap();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        (done.status.success(), says)
    }

    /// [`Self::run`] with at most `most` files open.
    fn run_with_few_files(&self, most: u32, args: &[&str]) -> (bool, String) {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command("/bin/sh", &self.home)
            .args(["-c", &format!("ulimit -n {most}; exec \"$0\" \"$@\"")])
            .arg(program)
            .env("LNK_RCLONE", &self.rclone)
            .args(args)
            .output()
            .unwrap();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        (done.status.success(), says)
    }

    /// Puts a link to `Documents` where `folder` of the drive is.
    fn link(&self, folder: &str) {
        let at = self.home.join("disk").join(folder);
        if at.exists() {
            std::fs::rename(&at, self.home.join("disk/aside")).unwrap();
        }
        symlink(self.home.join("Documents"), at).unwrap();
    }

    /// Whether `Documents` is as it was.
    fn untouched(&self) -> bool {
        let read = |name: &str| std::fs::read_to_string(self.home.join("Documents").join(name));
        let names = std::fs::read_dir(self.home.join("Documents")).unwrap();
        names.count() == 2
            && ["IMG1", "taxes"].map(|name| read(name).ok())
                == ["of mine"; 2].map(|s| Some(s.into()))
    }
}

/// Every command says the bucket's folder is a link, and does nothing
/// there: the folder it leads to keeps all it holds.
#[test]
fn no_command_follows_a_link_put_where_the_bucket_is() {
    for encrypted in [false, true] {
        for args in [
            &["delete", "disk", "--yes"][..],
            &["delete", "disk", "--everywhere", "--yes"],
            &["push", "a", "--replace"],
            &["push", "a"],
            &["pull", "a"],
            &["list", "--tree", "--refresh"],
            &["clean", "a", "--yes"],
            &["remove", "a", "--everywhere", "--yes"],
        ] {
            let Some(shared) = Shared::new("storage-linked-bucket", encrypted) else {
                return;
            };
            let (pushed, says) = shared.run(&["push", "a"]);
            assert!(pushed, "{says}");
            shared.link("local-link/personal");
            let (worked, says) = shared.run(args);
            assert!(shared.untouched(), "{args:?} encrypted {encrypted}: {says}");
            assert!(!worked, "{args:?} encrypted {encrypted}: {says}");
            assert!(
                says.contains("local-link/personal is a link"),
                "{args:?}: {says}"
            );
            assert!(shared.home.join("Link/Drive/a/IMG1").exists(), "{args:?}");
        }
    }
}

/// The folder above every bucket a link: the same, and it can still be
/// forgotten.
#[test]
fn a_drive_whose_whole_folder_is_a_link_is_used_for_nothing() {
    let Some(shared) = Shared::new("storage-linked-all", false) else {
        return;
    };
    let elsewhere = shared.home.join("elsewhere");
    std::fs::rename(shared.home.join("disk/local-link"), &elsewhere).unwrap();
    std::fs::write(elsewhere.join("personal/kept"), "of mine").unwrap();
    symlink(&elsewhere, shared.home.join("disk/local-link")).unwrap();
    for args in [
        &["delete", "disk", "--everywhere", "--yes"][..],
        &["push", "a", "--replace"],
    ] {
        let (worked, says) = shared.run(args);
        assert!(!worked && says.contains("local-link is a link"), "{says}");
    }
    let held = std::fs::read_dir(elsewhere.join("personal")).unwrap();
    assert_eq!(held.count(), 1);
    let (worked, says) = shared.run(&["disconnect", "disk", "--yes"]);
    assert!(worked, "{says}");
}

/// A folder in the bucket a link: what goes in it isn't sent, what's
/// there is no copy, and the files beside it still go.
#[test]
fn a_linked_folder_in_the_bucket_is_never_sent_to() {
    let Some(shared) = Shared::new("storage-linked-inside", false) else {
        return;
    };
    std::fs::write(shared.home.join("Link/Drive/beside"), "beside").unwrap();
    // As large as what it leads to, so that sizes say nothing.
    std::fs::write(shared.home.join("Link/Drive/a/taxes"), "of mine").unwrap();
    shared.link("local-link/personal/a");
    for args in [&["push", "a", "beside"][..], &["push", "a", "--replace"]] {
        let (worked, says) = shared.run(args);
        assert!(shared.untouched(), "{args:?}: {says}");
        assert!(!worked && says.contains("a is a link"), "{args:?}: {says}");
    }
    let sent = shared.home.join("disk/local-link/personal/beside");
    assert_eq!(std::fs::read_to_string(sent).unwrap(), "beside");
    let (worked, says) = shared.run(&["clean", "a", "--yes"]);
    assert!(!worked, "{says}");
    assert!(shared.home.join("Link/Drive/a/taxes").exists(), "{says}");
}

/// A folder that becomes a link after Link looked, as rclone starts, leads
/// it nowhere: the system holds the run to the bucket's own folder.
#[test]
fn a_folder_swapped_for_a_link_as_rclone_runs_leads_nowhere() {
    if cfg!(target_os = "linux") && !link_test_kit::gate::landlock() {
        return;
    }
    for (args, word) in [
        (&["push", "a", "--replace"][..], "copy"),
        (&["push", "a/IMG1", "--replace"], "copy"),
        (&["remove", "a", "--everywhere", "--yes"], "delete"),
    ] {
        let Some(mut shared) = Shared::new("storage-linked-during", false) else {
            return;
        };
        let (pushed, says) = shared.run(&["push", "a"]);
        assert!(pushed, "{says}");
        std::fs::write(shared.home.join("Link/Drive/a/IMG1"), "another picture").unwrap();
        shared.just_before(word, "mv a was; ln -s ../../../Documents a");
        let (worked, says) = shared.run(args);
        let link = shared.home.join("disk/local-link/personal/a");
        assert!(link.is_symlink(), "{args:?}: nothing was swapped: {says}");
        assert!(shared.untouched(), "{args:?}: {says}");
        // rclone counts a file it finds none of as deleted.
        assert_eq!(worked, word == "delete", "{args:?}: {says}");
    }
}

/// What a program goes on writing in its owner's folder can't lead a pull
/// out of it: a folder it swaps for a link as rclone runs is refused when
/// the file is put there, and the files beside it come back.
#[test]
fn a_pull_puts_nothing_through_a_link_its_owner_makes() {
    for flags in [&[][..], &["--replace"]] {
        let Some(mut shared) = Shared::new("storage-linked-pull", false) else {
            return;
        };
        let (root, lnk) = shared.job();
        std::fs::create_dir_all(root.join("notes/deep")).unwrap();
        for file in [
            "IMG1",
            "report",
            "notes/IMG1",
            "notes/new",
            "notes/deep/one",
        ] {
            std::fs::write(root.join(file), "the job's own").unwrap();
        }
        let folder = root.display().to_string();
        let (pushed, says) = shared.run_with(&["push", &folder], Some(&lnk));
        assert!(pushed, "{says}");
        for gone in ["report", "notes/IMG1", "notes/new", "notes/deep/one"] {
            std::fs::remove_file(root.join(gone)).unwrap();
        }
        let swap = format!(
            "cd '{folder}'; mv notes was; ln -s '{}' notes",
            shared.home.join("Documents").display()
        );
        shared.just_before("copy", &swap);
        let args: Vec<&str> = ["pull", &folder].iter().chain(flags).copied().collect();
        let (worked, says) = shared.run_with(&args, Some(&lnk));
        assert!(
            root.join("notes").is_symlink(),
            "nothing was swapped: {says}"
        );
        assert!(shared.untouched(), "{flags:?}: {says}");
        assert!(!worked, "{flags:?}: {says}");
        let report = std::fs::read_to_string(root.join("report"));
        assert_eq!(report.unwrap(), "the job's own", "{flags:?}: {says}");
    }
}

/// A pull names what came that programs run without being asked to, since
/// whoever writes on the drive could have put it there.
#[test]
fn a_pull_names_the_files_that_run_on_their_own() {
    let Some(shared) = Shared::new("storage-pull-hooks", false) else {
        return;
    };
    let hook = shared.home.join("Link/Drive/a/.git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\n").unwrap();
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    std::fs::remove_file(shared.home.join("Link/Drive/a/IMG1")).unwrap();
    let (pulled, says) = shared.run(&["pull", "a"]);
    assert!(pulled && !says.contains("on its own"), "{says}");
    // Here, though no check has seen it as it is: it didn't come either.
    let times = std::time::SystemTime::UNIX_EPOCH;
    let here = std::fs::File::options().write(true).open(&hook).unwrap();
    here.set_modified(times).unwrap();
    let (pulled, says) = shared.run(&["pull", "a"]);
    assert!(pulled && !says.contains("on its own"), "{says}");
    std::fs::remove_file(&hook).unwrap();
    let (pulled, says) = shared.run(&["pull", "a"]);
    assert!(pulled && hook.exists(), "{says}");
    assert!(
        says.contains("a/.git/hooks/post-checkout") && says.contains("on its own"),
        "{says}"
    );
}

/// Files in more folders than a program may hold open are sent, checked,
/// brought back, cleaned and removed all the same.
#[test]
fn more_folders_than_files_may_be_open_all_work() {
    for encrypted in [false, true] {
        let Some(shared) = Shared::new("storage-many-folders", encrypted) else {
            return;
        };
        let a = shared.home.join("Link/Drive/a");
        for n in 0..300 {
            std::fs::create_dir_all(a.join(n.to_string())).unwrap();
            std::fs::write(a.join(format!("{n}/file")), n.to_string()).unwrap();
        }
        for args in [
            &["push", "a"][..],
            &["push", "a", "--recheck"],
            &["clean", "a", "--yes"],
            &["pull", "a"],
            &["remove", "a", "--everywhere", "--yes"],
        ] {
            let (worked, says) = shared.run_with_few_files(256, args);
            assert!(worked, "{args:?} encrypted {encrypted}: {says}");
        }
        assert_eq!(std::fs::read(a.join("299/file")).unwrap(), b"299");
    }
}

/// The drive's own folder swapped for a link to one of this computer's
/// after Link knew it for the drive: nothing there is written or deleted.
#[test]
fn a_drive_swapped_for_a_link_after_it_was_known_leads_nowhere() {
    if cfg!(target_os = "linux") && !link_test_kit::gate::landlock() {
        return;
    }
    for args in [
        &["push", "a", "--replace"][..],
        &["remove", "a", "--everywhere", "--yes"],
    ] {
        let Some(mut shared) = Shared::new("storage-swapped-drive", true) else {
            return;
        };
        let (pushed, says) = shared.run(&["push", "a"]);
        assert!(pushed, "{says}");
        let disk = shared.home.join("disk");
        let mine = shared.home.join("mine");
        // A folder just like it, of this computer's own.
        let copied = env::command("cp", &shared.home)
            .args([
                "-R",
                &disk.display().to_string(),
                &mine.display().to_string(),
            ])
            .status()
            .unwrap();
        assert!(copied.success());
        std::fs::remove_file(mine.join("local-link/.lnk/drive")).unwrap();
        let held = |home: &TempDir| {
            let listed = env::command("/bin/sh", home)
                .args([
                    "-c",
                    "cd \"$HOME\"; find mine -type f -exec cksum {} + | sort",
                ])
                .output()
                .unwrap();
            said(&listed.stdout)
        };
        let before = held(&shared.home);
        assert!(!before.is_empty());
        std::fs::write(shared.home.join("Link/Drive/a/IMG1"), "another picture").unwrap();
        // Names are encoded after the drive is known, before rclone writes.
        let home = shared.home.display().to_string();
        shared.just_before(
            "encode",
            &format!("cd '{home}'; [ -e was ] || {{ mv disk was; ln -s mine disk; }}"),
        );
        let (worked, says) = shared.run(args);
        assert!(disk.is_symlink(), "{args:?}: nothing was swapped: {says}");
        assert_eq!(held(&shared.home), before, "{args:?}: {says}");
        assert!(!worked, "{args:?}: {says}");
    }
}

/// A folder on the drive swapped for a link as a pull reads it: a file of
/// this computer's never comes to your files, where a push would send it.
#[test]
fn a_pull_brings_nothing_a_link_on_the_drive_leads_to() {
    let Some(mut shared) = Shared::new("storage-pull-private", false) else {
        return;
    };
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let here = shared.home.join("Link/Drive/a/IMG1");
    std::fs::remove_file(&here).unwrap();
    shared.just_before("copy", "mv a was; ln -s ../../../Documents a");
    // So that rclone, if it were asked, would open each by its path.
    let (_, says) = shared.run(&["pull", "a", "--", "--no-traverse"]);
    let came = std::fs::read_to_string(&here).unwrap_or_default();
    assert_ne!(came, "of mine", "{says}");
}

/// A copy whose place a link has taken is named, with where the link is,
/// by a pull and a remove, which leave it, and what's recorded of it, for
/// the same command once the link is gone. Copies beside it are deleted.
#[test]
fn a_copy_behind_a_link_is_named_and_stays() {
    for encrypted in [false, true] {
        for folder in [false, true] {
            let Some(shared) = Shared::new("storage-behind-link", encrypted) else {
                return;
            };
            let here = shared.home.join("Link/Drive/a");
            std::fs::create_dir_all(here.join("b")).unwrap();
            std::fs::write(here.join("b/IMG2"), "another").unwrap();
            let (pushed, says) = shared.run(&["push", "a"]);
            assert!(pushed, "{says}");
            let bucket = shared.home.join("disk/local-link/personal");
            let inside = |at: &Path| -> Vec<PathBuf> {
                let listed = std::fs::read_dir(at).unwrap();
                listed.map(|entry| entry.unwrap().path()).collect()
            };
            let top = inside(&bucket)
                .into_iter()
                .find(|at| !at.ends_with(".link"))
                .unwrap();
            let mut copies = inside(&top).into_iter();
            let link = copies.find(|at| at.is_dir() == folder).unwrap();
            let was = shared.home.join("was");
            std::fs::rename(&link, &was).unwrap();
            symlink(shared.home.join("Documents"), &link).unwrap();
            let gone = if folder { "b/IMG2" } else { "IMG1" };
            std::fs::remove_file(here.join(gone)).unwrap();
            let named = link.display().to_string();
            for args in [
                &["pull", "a"][..],
                &["remove", "a", "--everywhere", "--yes"],
                &["remove", "a", "--everywhere", "--yes"],
            ] {
                let (worked, says) = shared.run(args);
                assert!(!worked && says.contains(&named), "{args:?}: {says}");
                assert!(link.is_symlink() && shared.untouched(), "{args:?}: {says}");
            }
            std::fs::remove_file(&link).unwrap();
            std::fs::rename(&was, &link).unwrap();
            let (worked, says) = shared.run(&["remove", "a", "--everywhere", "--yes"]);
            assert!(worked && says.contains("Deleted."), "{says}");
        }
    }
}

/// A copy deleted on the drive by hand is said to be gone already, and is
/// forgotten: a pull after brings the file from the cloud that has it.
#[test]
fn a_copy_gone_already_is_said_and_forgotten() {
    let Some(shared) = Shared::new("storage-gone-already", false) else {
        return;
    };
    let second = shared.home.join("second");
    std::fs::create_dir_all(&second).unwrap();
    let (made, says) = shared.run(&[
        "create",
        "drive",
        "--path",
        &second.display().to_string(),
        "--name",
        "second",
        "--yes",
    ]);
    assert!(made, "{says}");
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed && says.contains("second"), "{says}");
    std::fs::remove_file(shared.home.join("disk/local-link/personal/a/IMG1")).unwrap();
    let here = shared.home.join("Link/Drive/a/IMG1");
    std::fs::remove_file(&here).unwrap();
    let (worked, says) = shared.run(&["remove", "a/IMG1", "--remote", "disk", "--yes"]);
    assert!(worked && says.contains("gone already"), "{says}");
    let (worked, says) = shared.run(&["remove", "a/IMG1", "--remote", "disk", "--yes"]);
    assert!(!worked && says.contains("no copies"), "{says}");
    let (worked, says) = shared.run(&["pull", "a"]);
    assert!(worked && here.exists(), "{says}");
}

/// Files of a folder cleaned or pulled by name: the folder others stay in
/// isn't said to have failed to go, and a name that matches nothing is
/// said, beside those that came.
#[test]
fn files_named_one_by_one_are_each_answered_for() {
    let Some(shared) = Shared::new("storage-by-name", false) else {
        return;
    };
    let here = shared.home.join("Link/Drive/a");
    std::fs::write(here.join("IMG2"), "another").unwrap();
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let (cleaned, says) = shared.run(&["clean", "a/IMG2", "--yes"]);
    assert!(cleaned && !says.contains("not empty"), "{says}");
    let (whole, says) = shared.run(&["pull", "a/IMG2", "a/IMG3"]);
    assert!(here.join("IMG2").exists(), "{says}");
    assert!(!whole && says.contains("matches a/IMG3"), "{says}");
    assert!(says.contains("--refresh"), "{says}");
}

/// A disk copied from the drive says it's the same one: a push to it sends
/// what it lacks, and looks again at what is another there.
#[test]
fn a_push_to_a_disk_copied_from_the_drive_sends_what_it_lacks() {
    for encrypted in [false, true] {
        let Some(shared) = Shared::new("storage-copied-disk", encrypted) else {
            return;
        };
        let (disk, first) = (shared.home.join("disk"), shared.home.join("first"));
        let copied = env::command("cp", &shared.home)
            .args(["-R", "-p"])
            .args([&disk, &first])
            .status()
            .unwrap();
        assert!(copied.success());
        for sent in [true, false, true, false] {
            let (pushed, says) = shared.run(&["push", "a"]);
            let checked = says.contains("1 checked");
            assert_eq!((pushed, checked), (true, sent), "{says}");
            if !sent {
                // The one it was copied from is mounted in its place.
                std::fs::rename(&disk, shared.home.join("aside")).unwrap();
                std::fs::rename(&first, &disk).unwrap();
                std::fs::rename(shared.home.join("aside"), &first).unwrap();
            }
        }
    }
}

/// rclone's flags about the files already here do what they say, whether
/// Link or rclone reads the copies; those that can't be met are refused by
/// name, and nothing here changes.
#[test]
fn a_pull_keeps_the_files_here_as_rclones_flags_say() {
    for encrypted in [false, true] {
        let Some(shared) = Shared::new("storage-pull-flags", encrypted) else {
            return;
        };
        let (here, old) = (
            shared.home.join("Link/Drive/a/IMG1"),
            shared.home.join("old"),
        );
        let (pushed, says) = shared.run(&["push", "a"]);
        assert!(pushed, "{says}");
        let old_path = old.display().to_string();
        let read = |at: &Path| std::fs::read_to_string(at).unwrap_or_default();
        let pull = |flags: &[&str]| {
            std::fs::write(&here, "an edit").unwrap();
            let args = ["pull", "a", "--replace", "--yes", "--"];
            shared.run(&args.iter().chain(flags).copied().collect::<Vec<_>>())
        };
        for flags in [
            &["--update"][..],
            &["-u"],
            &["--ignore-existing"],
            &["--immutable"],
        ] {
            let (worked, says) = pull(flags);
            assert_eq!(read(&here), "an edit", "{flags:?}: {says}");
            assert!(!worked, "{flags:?}: {says}");
        }
        for flag in ["--dry-run", "-n=true"] {
            let (worked, says) = pull(&[flag]);
            assert!(worked && says.contains("dry run"), "{flag}: {says}");
            assert_eq!(read(&here), "an edit", "{flag}: {says}");
        }
        // The same cloud, named by other settings, is another place.
        let (other, settings) = (shared.home.join("other"), shared.home.join("other.conf"));
        let kind = if encrypted {
            "disk-bucket-personal"
        } else {
            "disk"
        };
        let text = format!("[{kind}]\ntype = alias\nremote = {}\n", other.display());
        std::fs::write(&settings, text).unwrap();
        let config = format!("--config={}", settings.display());
        for flag in [&config, "--crypt-no-data-encryption"] {
            let (worked, says) = pull(&[flag]);
            assert!(!worked && says.contains("leave it out"), "{flag}: {says}");
            let (worked, says) = shared.run(&["push", "a", "--replace", "--", flag]);
            assert!(!worked && says.contains("leave it out"), "{flag}: {says}");
            assert!(!other.exists(), "{flag}: {says}");
        }
        // rclone's to do, and Link copies a plain drive's files itself.
        let (worked, says) = pull(&["--max-transfer=1M"]);
        let refused = says.contains("--max-transfer asks");
        assert_eq!((worked, refused), (encrypted, !encrypted), "{says}");
        let (worked, says) = pull(&["--backup-dir", &old_path]);
        assert!(worked, "{says}");
        assert_eq!(read(&here), "a picture");
        assert_eq!(read(&old.join("a/IMG1")), "an edit");
        let (worked, says) = pull(&["--suffix=.bak"]);
        assert!(worked, "{says}");
        assert_eq!(read(&here), "a picture");
        assert_eq!(read(&here.with_extension("bak")), "an edit");
        // One written before its copy is replaced.
        std::fs::write(&here, "an old edit").unwrap();
        let edited = std::fs::File::options().write(true).open(&here).unwrap();
        edited
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let (worked, says) = shared.run(&["pull", "a", "--replace", "--yes", "--", "--update"]);
        assert!(worked && read(&here) == "a picture", "{says}");
        for flag in ["--size-only", "--compare-dest=/tmp", "--copy-dest=/tmp"] {
            let (worked, says) = pull(&[flag]);
            assert!(!worked && read(&here) == "an edit", "{flag}: {says}");
            let name = flag.split('=').next().unwrap();
            assert!(says.contains(name), "{flag}: {says}");
        }
        std::fs::remove_file(&here).unwrap();
        let (worked, says) = shared.run(&["pull", "a", "--", "--existing"]);
        assert!(!worked && !here.exists(), "{says}");
    }
}

/// A pull killed outright leaves none of what had arrived.
#[test]
fn a_pull_killed_outright_leaves_nothing_that_arrived() {
    let Some(mut shared) = Shared::new("storage-killed-pull", true) else {
        return;
    };
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    std::fs::remove_file(shared.home.join("Link/Drive/a/IMG1")).unwrap();
    let runs = shared.home.join(".lnk/safe/storage/runs");
    let bringing = shared.home.join("bringing");
    shared.just_before(
        "copy",
        &format!(
            "for at in '{}'/*.files/part; do echo half > \"$at/half\"; done; : > '{}'; \
             exec sleep 600",
            runs.display(),
            bringing.display()
        ),
    );
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let mut command = env::command(program, &shared.home);
    command
        .env("LNK_RCLONE", &shared.rclone)
        .args(["pull", "a"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let pull = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let limit = std::time::Duration::from_secs(20);
    link_test_kit::wait::appears("the engine bringing", &bringing, limit);
    let left = || {
        let names = std::fs::read_dir(&runs).unwrap();
        names
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "files"))
            .count()
    };
    assert_eq!(left(), 1);
    // SAFETY: a plain signal to the one process the guard owns.
    unsafe { libc::kill(pull.id() as libc::pid_t, libc::SIGKILL) };
    link_test_kit::wait::eventually("what arrived going", limit, || left() == 0);
}

/// What another program reads, an owner's encryption password or a key to
/// its buckets, is never shown on a terminal, which keeps it; no key is
/// made for one either.
#[test]
fn a_credential_for_a_program_never_shows_on_a_terminal() {
    let home = TempDir::new("storage-private");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let owner = "agent:k3v9q2x7m1ab";
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"aws\"\nkind = \"aws\"\naccount = \"aws\"\n\
             [cloud.buckets.\"{owner}\"]\nid = \"b1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\n\
             encrypted = true\n"
        ),
    )
    .unwrap();
    let crypt = "[aws-agent-k3v9q2x7m1ab-crypt]\ntype = crypt\npassword = made-up-password\n";
    std::fs::write(safe.join("rclone.conf"), crypt).unwrap();
    let asked = home.join("asked");
    link_test_kit::write_core(
        &home.join("lnk"),
        format!("#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n", asked.display()),
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let command = |action: &str| {
        let mut command = env::command(&program, &home);
        command
            .env("LNK_EXE", home.join("lnk"))
            .args([action, "--owner", owner]);
        command
    };
    let piped = command("export").output().unwrap();
    let says = said(&piped.stdout);
    assert!(says.contains("made-up-password"), "{piped:?}");
    for action in ["export", "keys"] {
        let _ = std::fs::remove_file(&asked);
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        let status = command(action)
            .stdout(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap())
            .status()
            .unwrap();
        let says = terminal.said(std::time::Duration::from_secs(20));
        assert!(!says.contains("made-up-password"), "{action}: {says}");
        assert!(says.contains("only to another program"), "{action}: {says}");
        assert_eq!(status.code(), Some(3), "{action}: {says}");
        assert!(!asked.exists(), "{action} asked a cloud: {says}");
    }
}
