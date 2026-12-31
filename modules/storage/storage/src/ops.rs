//! What each command does, above the engine: which files, which clouds,
//! what the manifest records, and when to refuse. Each command that
//! deletes is split in two, a plan (checked, nothing changed yet) and
//! applying it, so the command can ask in between.

use std::path::Path;

use anyhow::bail;
use serde::Serialize;

use crate::clouds::{Cloud, is_archive, needs_restore};
use crate::engine::{Download, Engine, Found, Proof, Sending, Upload, Written};
use crate::files::{self, Local, matches};
use crate::manifest::{Copy, Entry, Manifest, Proven, Version};

mod cleaning;
mod listing;
mod pulling;
mod pushing;
mod removing;
pub use cleaning::{CleanPlan, apply_clean, plan_clean};
pub use listing::{Here, Mark, Row, only_in, only_in_now, refresh, tree};
use listing::{is_here, seen_now};
pub use pulling::{PullPlan, apply_pull, check_beside, look_beside, plan_pull, would_come};
pub use pushing::{Checked, Push, locals, push};
use pushing::{record, stamp};
pub use removing::{RemovePlan, apply_remove, plan_remove};

#[cfg(test)]
mod tests {
    use super::pushing::{locals, record};
    use super::*;
    use crate::clouds::Kind;
    use crate::engine::fake::Fake;
    use crate::gathered::Gathered;

    mod arriving;
    mod linked;
    mod runs;
    mod versions;

    struct Setup {
        root: link_test_kit::TempDir,
        engine: Fake,
        manifest: Manifest,
        clouds: Vec<Cloud>,
    }

    fn cloud(name: &str, kind: Kind) -> Cloud {
        Cloud {
            name: name.into(),
            kind,
            folder: "personal".into(),
            bucket: "b".into(),
            region: None,
            path: None,
            drive: None,
            backend: None,
            encrypted: false,
        }
    }

    fn setup(name: &str) -> Setup {
        let root = link_test_kit::TempDir::new(&format!("ops-{name}"));
        std::fs::create_dir_all(root.join("photos/2019")).unwrap();
        std::fs::write(root.join("photos/2019/a.jpg"), "aaa").unwrap();
        std::fs::write(root.join("photos/2019/b.jpg"), "bbbb").unwrap();
        std::fs::write(root.join("notes.txt"), "n").unwrap();
        Setup {
            root,
            engine: Fake::default(),
            manifest: Manifest::default(),
            clouds: vec![cloud("aws", Kind::Aws), cloud("drive", Kind::Drive)],
        }
    }

    fn paths(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    impl Setup {
        fn push(&mut self, p: &[&str]) -> Vec<Checked> {
            push(
                &self.engine,
                &self.root,
                &mut self.manifest,
                &self.clouds,
                &paths(p),
                &Push::default(),
                &|_| Ok(()),
            )
            .unwrap()
        }

        fn clean(&mut self, p: &[&str]) -> CleanPlan {
            plan_clean(
                &self.engine,
                &self.root,
                &mut self.manifest,
                &self.clouds,
                &paths(p),
            )
            .unwrap()
        }

        /// Cleans `p`, which must be safe.
        fn offload(&mut self, p: &[&str]) {
            let plan = self.clean(p);
            assert!(apply_clean(&self.root, &plan).unwrap().is_empty());
        }
    }

    /// A copy a clean proved isn't checked (read back, on S3) again by the
    /// next while it and the file here are as they were; written again,
    /// or written while it's checked, it is.
    #[test]
    fn clean_proves_a_copy_once() {
        let mut s = setup("proven");
        s.engine.uploader.borrow_mut().push("aws".into());
        s.push(&["photos"]);
        let checked = |s: &Setup| -> Vec<Vec<String>> {
            s.engine
                .to_delete
                .borrow()
                .iter()
                .filter(|(cloud, _)| cloud == "aws")
                .map(|(_, files)| files.clone())
                .collect()
        };
        // A dry run, then the clean: checked once, and listed again after
        // only when something was checked.
        assert!(s.clean(&["photos"]).safe());
        assert_eq!(s.engine.listed.borrow().len(), 2);
        assert!(s.clean(&["photos"]).safe());
        assert_eq!(s.engine.listed.borrow().len(), 3);
        let both = paths(&["photos/2019/a.jpg", "photos/2019/b.jpg"]);
        assert_eq!(checked(&s), [both.clone(), Vec::new()]);
        // Written again in the cloud: checked again.
        s.engine.put("aws", "photos/2019/a.jpg", b"aaa");
        assert!(s.clean(&["photos"]).safe());
        assert_eq!(checked(&s)[2], paths(&["photos/2019/a.jpg"]));
        // Changed here: checked again.
        std::fs::write(s.root.join("photos/2019/b.jpg"), "bbbb").unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(s.root.join("photos/2019/b.jpg"))
            .unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(7))
            .unwrap();
        assert!(s.clean(&["photos"]).safe());
        assert_eq!(checked(&s)[3], paths(&["photos/2019/b.jpg"]));
        // Written while it was checked: not taken, and not kept as proved.
        s.engine.put("aws", "photos/2019/a.jpg", b"aaa");
        *s.engine.written_while_checked.borrow_mut() =
            Some(("aws".into(), "photos/2019/a.jpg".into()));
        let plan = s.clean(&["photos"]);
        assert!(!plan.safe());
        let aws = plan.checks.iter().find(|c| c.cloud == "aws").unwrap();
        assert_eq!(aws.errors.len(), 1, "{:?}", aws.errors);
        assert!(aws.errors[0].1.contains("written while it was checked"));
        assert!(
            s.manifest.files["photos/2019/a.jpg"].clouds["aws"]
                .proven
                .is_none()
        );
        assert!(s.clean(&["photos"]).safe());
        // A cloud whose checksums are the storage's keeps no proof.
        assert!(
            s.manifest.files["photos/2019/a.jpg"].clouds["drive"]
                .proven
                .is_none()
        );
    }

    /// An upload in parts begun on a copy's name and still open, or one
    /// that can't be told, keeps the copy from being proved: it's checked
    /// again next time.
    #[test]
    fn an_open_upload_keeps_a_copy_from_being_proved() {
        let mut s = setup("pending");
        s.engine.uploader.borrow_mut().push("aws".into());
        s.push(&["photos"]);
        s.engine
            .pending
            .borrow_mut()
            .push(("aws".into(), "photos/2019/a.jpg".into()));
        assert!(s.clean(&["photos"]).safe());
        let proven = |s: &Setup, path: &str| s.manifest.files[path].clouds["aws"].proven.is_some();
        assert!(!proven(&s, "photos/2019/a.jpg"));
        assert!(proven(&s, "photos/2019/b.jpg"));
        s.engine.pending.borrow_mut().clear();
        *s.engine.pending_unknown.borrow_mut() = true;
        assert!(s.clean(&["photos"]).safe());
        assert!(!proven(&s, "photos/2019/a.jpg"));
        *s.engine.pending_unknown.borrow_mut() = false;
        assert!(s.clean(&["photos"]).safe());
        assert!(proven(&s, "photos/2019/a.jpg"));
    }

    #[test]
    fn push_records_checked_copies() {
        let mut s = setup("push");
        let reports = s.push(&["photos"]);
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|r| r.all_same() && r.same.len() == 2));
        assert!(s.engine.has("aws", "photos/2019/a.jpg"));
        assert!(!s.engine.has("aws", "notes.txt"));
        let copy = &s.manifest.files["photos/2019/a.jpg"].clouds["drive"];
        assert!(copy.checked.is_some());
        let rows = tree(&s.root, &s.manifest, &s.clouds, "").unwrap();
        let notes = rows.iter().find(|r| r.path == "notes.txt").unwrap();
        assert_eq!(notes.here, Here::New);
        assert_eq!(notes.clouds[0].1, Mark::Missing);
        let a = rows.iter().find(|r| r.path == "photos/2019/a.jpg").unwrap();
        assert_eq!(a.here, Here::Here);
        assert_eq!(
            a.clouds,
            [
                ("aws".into(), Mark::Checked),
                ("drive".into(), Mark::Checked)
            ]
        );
    }

    #[test]
    fn push_skips_files_unchanged_since_checked() {
        let mut s = setup("skip");
        s.push(&["photos"]);
        let reports = s.push(&["photos"]);
        assert!(
            reports
                .iter()
                .all(|r| r.unchanged == 2 && r.same.is_empty() && r.all_same())
        );
        // A copy gone behind Link's back is sent again, there alone, and
        // one written again is checked, and named.
        s.engine.remove("aws", "photos/2019/a.jpg");
        let reports = s.push(&["photos"]);
        assert_eq!(reports[0].same, ["photos/2019/a.jpg"]);
        assert_eq!((reports[0].unchanged, reports[1].unchanged), (1, 2));
        s.engine.put("aws", "photos/2019/a.jpg", b"xxx");
        let reports = s.push(&["photos"]);
        assert_eq!(reports[0].differs, ["photos/2019/a.jpg"]);
        s.engine.put("aws", "photos/2019/a.jpg", b"aaa");
        let reports = push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &s.clouds,
            &paths(&["photos"]),
            &Push {
                all: true,
                ..Push::default()
            },
            &|_| Ok(()),
        )
        .unwrap();
        assert!(
            reports
                .iter()
                .all(|r| r.unchanged == 0 && r.same.len() == 2)
        );
        assert!(s.engine.has("aws", "photos/2019/a.jpg"));

        // A changed file is checked again (and differs); the rest aren't.
        std::fs::write(s.root.join("photos/2019/b.jpg"), "bbbbb").unwrap();
        let reports = s.push(&["photos"]);
        assert!(
            reports
                .iter()
                .all(|r| r.unchanged == 1 && r.differs == ["photos/2019/b.jpg"])
        );
    }

    /// `file` of `s` written again as long as it was, a moment later.
    fn rewritten(s: &Setup, file: &str, text: &str) {
        let at = s.root.join(file);
        assert_eq!(std::fs::metadata(&at).unwrap().len(), text.len() as u64);
        std::fs::write(&at, text).unwrap();
        let later = std::time::UNIX_EPOCH + std::time::Duration::from_secs(7);
        std::fs::File::options()
            .write(true)
            .open(&at)
            .and_then(|file| file.set_modified(later))
            .unwrap();
    }

    /// A file changed since it was checked, as long as before, whose push
    /// failed, or that was left out of one, was never checked as it is:
    /// the next push sends it, and nothing calls it checked until then.
    #[test]
    fn a_changed_file_whose_push_failed_is_sent_by_the_next() {
        for case in ["failed", "left out"] {
            let mut s = setup("push-failed");
            s.push(&["notes.txt"]);
            rewritten(&s, "notes.txt", "N");
            let names = paths(&["notes.txt"]);
            match case {
                "failed" => {
                    s.engine.failing.borrow_mut().push("notes.txt".into());
                    let reports = s.push(&["notes.txt"]);
                    assert!(reports.iter().all(|r| !r.all_same()), "{reports:?}");
                    s.engine.failing.borrow_mut().clear();
                }
                _ => {
                    // Looked at, then out of reach as it was gathered.
                    let next = link_format::cmd!("lnk storage push <folder>");
                    let seen = locals(&s.root, &names, next).unwrap();
                    std::fs::rename(s.root.join("notes.txt"), s.root.join("aside")).unwrap();
                    let runs = link_test_kit::TempDir::new("ops-left-out-runs");
                    let gathered = Gathered::new(runs.join("files"), &s.root).unwrap();
                    let sending = [Sending {
                        cloud: &s.clouds[0],
                        files: names.clone(),
                        upload: Upload::default(),
                    }];
                    let sent = runs::sent(&s.engine, gathered, &sending, &seen);
                    let report = record(&mut s.manifest, "aws", &seen, &sent[0], None);
                    assert_eq!(report.errors.len(), 1, "{report:?}");
                    std::fs::rename(s.root.join("aside"), s.root.join("notes.txt")).unwrap();
                }
            }
            let rows = tree(&s.root, &s.manifest, &s.clouds, "notes.txt").unwrap();
            let marks: Vec<Mark> = rows[0].clouds.iter().map(|(_, mark)| *mark).collect();
            assert_eq!(marks, [Mark::Unchecked; 2], "{case}");
            assert_eq!(
                only_in(None, &s.manifest, "aws", &["drive"]),
                ["notes.txt"],
                "{case}"
            );
            let options = Push {
                replace: true,
                ..Push::default()
            };
            let reports = push(
                &s.engine,
                &s.root,
                &mut s.manifest,
                &s.clouds,
                &names,
                &options,
                &|_| Ok(()),
            )
            .unwrap();
            for report in reports {
                assert_eq!(report.unchanged, 0, "{case}: {report:?}");
                let held = &s.engine.clouds.borrow()[&report.cloud]["notes.txt"].0;
                assert_eq!(held, b"N", "{case}");
            }
        }
    }

    /// A file its owner writes again between a push's look at it and its
    /// sending isn't recorded as checked as it was: what the cloud holds is
    /// neither that nor, for certain, what's here now.
    #[test]
    fn a_file_written_as_it_is_sent_is_not_checked() {
        let names = paths(&["notes.txt"]);
        // Sent from its own folder.
        let mut s = setup("written-as-sent");
        *s.engine.written_while_sent.borrow_mut() = Some("notes.txt".into());
        let reports = s.push(&["notes.txt"]);
        assert_eq!(reports[0].errors.len(), 1, "{reports:?}");
        assert!(reports[0].errors[0].1.contains("changed"), "{reports:?}");
        let next = s.push(&["notes.txt"]);
        assert!(next.iter().all(|r| r.all_same() && r.unchanged == 0));
        // And from a copy, made after it was written.
        let mut s = setup("written-before-gathered");
        s.push(&["notes.txt"]);
        let next = link_format::cmd!("lnk storage push <folder>");
        let seen = locals(&s.root, &names, next).unwrap();
        rewritten(&s, "notes.txt", "N");
        let runs = link_test_kit::TempDir::new("ops-written-runs");
        let gathered = Gathered::new(runs.join("files"), &s.root).unwrap();
        let sending = [Sending {
            cloud: &s.clouds[0],
            files: names,
            upload: Upload {
                replace: true,
                ..Upload::default()
            },
        }];
        let sent = runs::sent(&s.engine, gathered, &sending, &seen);
        let results = &sent[0];
        let report = record(&mut s.manifest, "aws", &seen, results, None);
        assert_eq!(report.errors.len(), 1, "{report:?}");
        let copy = &s.manifest.files["notes.txt"].clouds["aws"];
        assert_eq!(copy.checked, None);
    }

    /// A copy whose listing failed after its check has nothing to tell a
    /// later change by: it's kept as not checked, and the next push checks
    /// it, so a change in the cloud is then seen.
    #[test]
    fn a_copy_that_could_not_be_listed_is_checked_again_by_the_next_push() {
        let mut s = setup("unstamped");
        *s.engine.stamps_fail.borrow_mut() = true;
        s.push(&["notes.txt"]);
        let rows = tree(&s.root, &s.manifest, &s.clouds, "notes.txt").unwrap();
        assert_eq!(rows[0].clouds[0].1, Mark::Unchecked);
        *s.engine.stamps_fail.borrow_mut() = false;
        s.engine.put("aws", "notes.txt", b"x");
        let reports = s.push(&["notes.txt"]);
        assert_eq!(reports[0].differs, ["notes.txt"]);
        assert_eq!(reports[1].same, ["notes.txt"]);
    }

    #[test]
    fn a_change_pushed_to_one_cloud_unchecks_the_others() {
        let mut s = setup("uncheck");
        s.push(&["notes.txt"]);
        std::fs::write(s.root.join("notes.txt"), "new").unwrap();
        let aws = vec![s.clouds[0].clone()];
        push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &aws,
            &paths(&["notes.txt"]),
            &Push {
                replace: true,
                ..Push::default()
            },
            &|_| Ok(()),
        )
        .unwrap();
        let entry = &s.manifest.files["notes.txt"];
        assert!(entry.clouds["aws"].checked.is_some());
        assert!(entry.clouds["drive"].checked.is_none());
        // So the next push to every cloud sends it to drive.
        let reports = s.push(&["notes.txt"]);
        assert_eq!(reports[0].unchanged, 1);
        assert_eq!(reports[1].differs, ["notes.txt"]);
    }

    #[test]
    fn push_never_replaces_a_differing_copy_unless_asked() {
        let mut s = setup("replace");
        s.push(&["notes.txt"]);
        std::fs::write(s.root.join("notes.txt"), "encrypted by ransomware").unwrap();
        let reports = s.push(&["notes.txt"]);
        assert!(
            reports
                .iter()
                .all(|r| r.differs == ["notes.txt"] && r.failed.is_some())
        );
        assert_eq!(s.engine.clouds.borrow()["aws"]["notes.txt"].0, b"n");
        let reports = push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &s.clouds,
            &paths(&["notes.txt"]),
            &Push {
                replace: true,
                ..Push::default()
            },
            &|_| Ok(()),
        )
        .unwrap();
        assert!(reports.iter().all(Checked::all_same));
    }

    #[test]
    fn clean_deletes_only_when_every_cloud_has_it() {
        let mut s = setup("clean");
        s.push(&["photos"]);
        let plan = s.clean(&["photos"]);
        assert!(plan.safe());
        assert_eq!(plan.bytes(), 7);
        let kept = apply_clean(&s.root, &plan).unwrap();
        assert!(kept.is_empty());
        assert!(!s.root.join("photos").exists());
        assert!(s.root.join("notes.txt").exists());
        let rows = tree(&s.root, &s.manifest, &s.clouds, "photos").unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.here == Here::Offloaded));
    }

    #[test]
    fn clean_refuses_a_missing_copy() {
        let mut s = setup("missing");
        s.push(&["photos"]);
        s.engine.remove("drive", "photos/2019/b.jpg");
        let plan = s.clean(&["photos"]);
        assert!(!plan.safe());
        assert_eq!(plan.checks[1].missing, ["photos/2019/b.jpg"]);
        assert!(apply_clean(&s.root, &plan).is_err());
        assert!(s.root.join("photos/2019/a.jpg").exists());
        assert!(s.root.join("photos/2019/b.jpg").exists());
    }

    #[test]
    fn clean_refuses_a_corrupt_copy() {
        let mut s = setup("corrupt");
        s.push(&["photos"]);
        s.engine.put("aws", "photos/2019/a.jpg", b"bitrot");
        let plan = s.clean(&["photos"]);
        assert!(!plan.safe());
        assert_eq!(plan.checks[0].differs, ["photos/2019/a.jpg"]);
        assert!(s.manifest.files["photos/2019/a.jpg"].clouds["aws"].differs);
    }

    #[test]
    fn clean_checks_a_newly_connected_cloud_too() {
        let mut s = setup("newcloud");
        s.push(&["photos"]);
        s.clouds.push(cloud("gcp", Kind::Gcp));
        let plan = s.clean(&["photos"]);
        assert!(!plan.safe());
        assert_eq!(plan.checks[2].missing.len(), 2);
    }

    #[test]
    fn clean_refuses_without_clouds() {
        let mut s = setup("noclouds");
        s.clouds.clear();
        assert!(
            plan_clean(
                &s.engine,
                &s.root,
                &mut s.manifest,
                &s.clouds,
                &paths(&["photos"])
            )
            .is_err()
        );
    }

    #[test]
    fn clean_keeps_a_file_changed_after_the_check() {
        let mut s = setup("changed");
        s.push(&["notes.txt"]);
        let plan = s.clean(&["notes.txt"]);
        std::fs::write(s.root.join("notes.txt"), "new words").unwrap();
        let kept = apply_clean(&s.root, &plan).unwrap();
        assert_eq!(kept, ["notes.txt"]);
        assert!(s.root.join("notes.txt").exists());
    }

    #[test]
    fn pull_reads_from_the_cheapest_cloud_and_restores_archives() {
        let mut s = setup("pull");
        s.push(&["photos"]);
        s.offload(&["photos"]);
        let plan = plan_pull(
            &s.root,
            &s.manifest,
            &s.clouds,
            &paths(&["photos/**/*.jpg"]),
            false,
        )
        .unwrap();
        assert_eq!(plan.download.len(), 1);
        assert_eq!(plan.download[0].0.name, "drive");
        let reports = apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &plan,
            &Download::default(),
        )
        .unwrap();
        assert!(reports[0].all_same());
        assert_eq!(
            std::fs::read(s.root.join("photos/2019/a.jpg")).unwrap(),
            b"aaa"
        );
        // Everything is here again: nothing to pull.
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &paths(&["photos"]), false).unwrap();
        assert!(plan.download.is_empty());
        assert_eq!(plan.here.len(), 2);

        // Only an archived copy: restore it first.
        s.clouds.remove(1);
        s.offload(&["photos"]);
        s.manifest
            .files
            .get_mut("photos/2019/a.jpg")
            .unwrap()
            .clouds
            .get_mut("aws")
            .unwrap()
            .class = Some("DEEP_ARCHIVE".into());
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &paths(&["photos"]), false).unwrap();
        assert_eq!(plan.restore[0].1, ["photos/2019/a.jpg"]);
        assert_eq!(plan.download[0].1, ["photos/2019/b.jpg"]);
        s.engine
            .archived
            .borrow_mut()
            .push("photos/2019/a.jpg".into());
        let reports = apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &plan,
            &Download::default(),
        )
        .unwrap();
        assert_eq!(*s.engine.restored.borrow(), ["photos/2019/a.jpg"]);
        assert_eq!(reports[0].waiting, ["photos/2019/a.jpg"]);
        assert!(reports.iter().all(Checked::all_same));
        assert!(!s.root.join("photos/2019/a.jpg").exists());
        assert!(s.root.join("photos/2019/b.jpg").exists());
        // Once the restore is done, the same pull gets it.
        s.engine.archived.borrow_mut().clear();
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &paths(&["photos"]), false).unwrap();
        let reports = apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &plan,
            &Download::default(),
        )
        .unwrap();
        assert_eq!(reports[0].same, ["photos/2019/a.jpg"]);
        assert!(reports[0].waiting.is_empty());
        assert_eq!(
            std::fs::read(s.root.join("photos/2019/a.jpg")).unwrap(),
            b"aaa"
        );
    }

    #[test]
    fn pull_never_overwrites_a_changed_file() {
        let mut s = setup("overwrite");
        s.push(&["notes.txt"]);
        std::fs::write(s.root.join("notes.txt"), "mine").unwrap();
        let plan = plan_pull(
            &s.root,
            &s.manifest,
            &s.clouds,
            &paths(&["notes.txt"]),
            false,
        )
        .unwrap();
        let reports = apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &plan,
            &Download::default(),
        )
        .unwrap();
        assert!(reports[0].failed.is_some());
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"mine");
    }

    /// A file here whose push was refused: every copy differs from it.
    fn refused_push(s: &mut Setup, path: &str) {
        s.push(&[path]);
        std::fs::write(s.root.join(path), "changed here").unwrap();
        let reports = s.push(&[path]);
        assert!(reports.iter().all(|r| r.differs == [path]));
    }

    fn pull(s: &mut Setup, p: &[&str], replace: bool) -> Vec<Checked> {
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &paths(p), false).unwrap();
        let options = Download {
            replace,
            ..Download::default()
        };
        apply_pull(&s.engine, &s.root, &mut s.manifest, &plan, &options).unwrap()
    }

    #[test]
    fn pull_replace_takes_the_cloud_copy_of_a_file_that_differs() {
        let mut s = setup("replace-pull");
        refused_push(&mut s, "notes.txt");
        // Without --replace, the file here is kept and the pull says so.
        let reports = pull(&mut s, &["notes.txt"], false);
        assert!(!reports.is_empty() && reports.iter().all(|r| !r.all_same()));
        assert_eq!(
            std::fs::read(s.root.join("notes.txt")).unwrap(),
            b"changed here"
        );
        let reports = pull(&mut s, &["notes.txt"], true);
        assert!(!reports.is_empty() && reports.iter().all(Checked::all_same));
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"n");
    }

    #[test]
    fn a_folder_pull_brings_back_every_file_missing_here() {
        let mut s = setup("missing-pull");
        refused_push(&mut s, "photos/2019/a.jpg");
        s.push(&["photos"]);
        std::fs::remove_file(s.root.join("photos/2019/a.jpg")).unwrap();
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &paths(&["photos"]), false).unwrap();
        assert_eq!(plan.here, ["photos/2019/b.jpg"]);
        let reports = apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &plan,
            &Download::default(),
        )
        .unwrap();
        assert!(!reports.is_empty() && reports.iter().all(Checked::all_same));
        assert_eq!(
            std::fs::read(s.root.join("photos/2019/a.jpg")).unwrap(),
            b"aaa"
        );
    }

    /// A file changed here since its push: each copy differs from it,
    /// before any push says so.
    #[test]
    fn a_file_changed_here_differs_from_its_copies() {
        let mut s = setup("changed-tree");
        s.push(&["notes.txt"]);
        std::fs::write(s.root.join("notes.txt"), "changed here").unwrap();
        let rows = tree(&s.root, &s.manifest, &s.clouds, "").unwrap();
        let notes = rows.iter().find(|r| r.path == "notes.txt").unwrap();
        assert_eq!(notes.here, Here::Changed);
        assert!(notes.clouds.iter().all(|(_, m)| *m == Mark::Differs));
    }

    /// A copy written again in the cloud behind Link's back, the file
    /// here gone: a pull never lands it as good, whether a clean saw it
    /// differ first or not, and `--replace` takes it as it is.
    #[test]
    fn pull_never_lands_a_copy_changed_since_it_was_checked() {
        let mut s = setup("changed-copy");
        // Only the changed cloud, as `--cloud` picks it.
        s.clouds.truncate(1);
        s.push(&["notes.txt", "photos"]);
        s.engine.put("aws", "notes.txt", b"X");
        s.engine.put("aws", "photos/2019/a.jpg", b"XXX");
        // A clean sees notes.txt's copy differ; a.jpg's goes unseen.
        assert!(!s.clean(&["notes.txt"]).safe());
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        std::fs::remove_file(s.root.join("photos/2019/a.jpg")).unwrap();
        let reports = pull(&mut s, &["notes.txt", "photos/2019/a.jpg"], false);
        assert!(reports.iter().all(|r| !r.all_same()), "{reports:?}");
        let differs: Vec<&String> = reports.iter().flat_map(|r| &r.differs).collect();
        assert_eq!(differs, ["notes.txt", "photos/2019/a.jpg"], "{reports:?}");
        assert!(!s.root.join("notes.txt").exists());
        assert!(!s.root.join("photos/2019/a.jpg").exists());
        assert!(s.manifest.files["notes.txt"].clouds["aws"].differs);
        // Taken as it is only when asked.
        let reports = pull(&mut s, &["notes.txt"], true);
        assert!(reports.iter().all(Checked::all_same), "{reports:?}");
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"X");
    }

    /// `list --tree --refresh` shows a copy written again behind Link's
    /// back, its size the same, as differing, never as checked.
    #[test]
    fn refresh_shows_a_copy_changed_since_it_was_checked() {
        let mut s = setup("refresh-changed");
        s.push(&["notes.txt"]);
        s.engine.put("aws", "notes.txt", b"X");
        refresh(&s.engine, &mut s.manifest, &s.clouds[0]).unwrap();
        refresh(&s.engine, &mut s.manifest, &s.clouds[1]).unwrap();
        let rows = tree(&s.root, &s.manifest, &s.clouds, "").unwrap();
        let notes = rows.iter().find(|r| r.path == "notes.txt").unwrap();
        assert_eq!(
            notes.clouds,
            [
                ("aws".into(), Mark::Differs),
                ("drive".into(), Mark::Checked)
            ]
        );
    }

    #[test]
    fn remove_refuses_the_last_copy() {
        let mut s = setup("remove");
        s.push(&["photos"]);
        s.offload(&["photos"]);
        let from = vec![s.clouds[0].clone()];
        let plan = plan_remove(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &s.clouds,
            &from,
            &paths(&["photos"]),
        )
        .unwrap();
        assert!(plan.last_copies.is_empty());
        apply_remove(&s.engine, &mut s.manifest, &plan).unwrap();
        assert!(!s.engine.has("aws", "photos/2019/a.jpg"));
        let plan = plan_remove(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &s.clouds,
            &s.clouds,
            &paths(&["photos"]),
        )
        .unwrap();
        assert_eq!(plan.last_copies.len(), 2);
        assert_eq!(only_in(Some(&s.root), &s.manifest, "drive", &[]).len(), 2);
        // Where the folder is unknown, a file here counts as well.
        let back = paths(&["photos/2019/a.jpg"]);
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &back, false).unwrap();
        let options = Download::default();
        apply_pull(&s.engine, &s.root, &mut s.manifest, &plan, &options).unwrap();
        assert_eq!(only_in(Some(&s.root), &s.manifest, "drive", &[]).len(), 1);
        assert_eq!(only_in(None, &s.manifest, "drive", &[]).len(), 2);
    }

    /// Removing a copy leaves the file only where what's left is what it
    /// held: another cloud's older copy, one written again there, and a
    /// file here that changed since are none, though they're as long.
    #[test]
    fn a_copy_is_removed_only_where_the_same_is_left() {
        let lost = |s: &mut Setup| {
            let from = [s.clouds[0].clone()];
            let names = paths(&["notes.txt"]);
            let (engine, root) = (&s.engine, &s.root);
            plan_remove(engine, root, &mut s.manifest, &s.clouds, &from, &names)
                .unwrap()
                .last_copies
        };
        let mut s = setup("remove-older");
        s.push(&["notes.txt"]);
        assert!(lost(&mut s).is_empty());
        // Changed, and sent only to the first: the other's is the older.
        rewritten(&s, "notes.txt", "N");
        let to = [s.clouds[0].clone()];
        let names = paths(&["notes.txt"]);
        let options = Push {
            replace: true,
            ..Push::default()
        };
        push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &to,
            &names,
            &options,
            &|_| Ok(()),
        )
        .unwrap();
        assert!(lost(&mut s).is_empty(), "it's here");
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        assert_eq!(lost(&mut s), ["notes.txt"]);
        // Changed once more, and sent to neither: each is of a version of
        // its own, both written before the file here was.
        let mut s = setup("remove-both-older");
        s.push(&["notes.txt"]);
        rewritten(&s, "notes.txt", "N");
        push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &to,
            &names,
            &options,
            &|_| Ok(()),
        )
        .unwrap();
        rewritten(&s, "notes.txt", "M");
        let later = std::time::UNIX_EPOCH + std::time::Duration::from_secs(9);
        let at = std::fs::File::options()
            .write(true)
            .open(s.root.join("notes.txt"));
        at.unwrap().set_modified(later).unwrap();
        s.engine.failing.borrow_mut().push("notes.txt".into());
        s.push(&["notes.txt"]);
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        assert_eq!(lost(&mut s), ["notes.txt"]);
        // Written again there by another machine, as long as this one's.
        let mut s = setup("remove-written-again");
        s.push(&["notes.txt"]);
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        assert!(lost(&mut s).is_empty());
        s.engine.put("drive", "notes.txt", b"X");
        assert_eq!(lost(&mut s), ["notes.txt"]);
        // And the one to remove, which nothing else holds as it is now.
        let mut s = setup("remove-newer");
        s.push(&["notes.txt"]);
        s.engine.put("aws", "notes.txt", b"X");
        assert_eq!(lost(&mut s), ["notes.txt"]);
    }

    /// A copy written again since it was checked is one of its own: neither
    /// the file here nor another cloud's copy, which hold what it held, is
    /// a copy of it, though they're as long.
    #[test]
    fn a_copy_written_again_is_the_only_one() {
        let only = |s: &mut Setup| {
            refresh(&s.engine, &mut s.manifest, &s.clouds[0]).unwrap();
            refresh(&s.engine, &mut s.manifest, &s.clouds[1]).unwrap();
            only_in(Some(&s.root), &s.manifest, "aws", &[])
        };
        let mut s = setup("only-written-again");
        s.push(&["notes.txt"]);
        assert!(only(&mut s).is_empty());
        s.engine.put("aws", "notes.txt", b"X");
        assert_eq!(only(&mut s), ["notes.txt"]);
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        assert_eq!(only(&mut s), ["notes.txt"]);
    }

    /// A file here that changed since its copies were checked, or that was
    /// only ever as long as another, holds something else than they do.
    #[test]
    fn a_file_changed_here_is_no_copy_of_what_a_cloud_holds() {
        let mut s = setup("only-changed-here");
        s.push(&["notes.txt"]);
        s.engine.remove("drive", "notes.txt");
        refresh(&s.engine, &mut s.manifest, &s.clouds[1]).unwrap();
        let only = |s: &Setup| only_in(Some(&s.root), &s.manifest, "aws", &[]);
        assert!(only(&s).is_empty());
        let later = std::time::UNIX_EPOCH + std::time::Duration::from_secs(7);
        std::fs::write(s.root.join("notes.txt"), b"Y").unwrap();
        std::fs::File::options()
            .write(true)
            .open(s.root.join("notes.txt"))
            .and_then(|file| file.set_modified(later))
            .unwrap();
        assert_eq!(only(&s), ["notes.txt"]);
        // Sent to the other cloud as it is now, it's still not what this
        // one holds.
        let to = [s.clouds[1].clone()];
        let names = paths(&["notes.txt"]);
        push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &to,
            &names,
            &Push::default(),
            &|_| Ok(()),
        )
        .unwrap();
        assert_eq!(only(&s), ["notes.txt"]);
        // One only seen in a listing, of another size.
        s.engine.put("aws", "photos/2019/a.jpg", b"longer than it");
        refresh(&s.engine, &mut s.manifest, &s.clouds[0]).unwrap();
        assert!(only(&s).contains(&"photos/2019/a.jpg".to_string()));
    }

    #[test]
    fn refresh_rebuilds_from_listings() {
        let mut s = setup("refresh");
        s.push(&["notes.txt"]);
        s.engine
            .put("aws", "elsewhere.txt", b"from another machine");
        s.engine.remove("aws", "notes.txt");
        refresh(&s.engine, &mut s.manifest, &s.clouds[0]).unwrap();
        assert!(!s.manifest.files["notes.txt"].clouds.contains_key("aws"));
        let copy = &s.manifest.files["elsewhere.txt"].clouds["aws"];
        assert_eq!(copy.checked, None);
        let rows = tree(&s.root, &s.manifest, &s.clouds, "").unwrap();
        let other = rows.iter().find(|r| r.path == "elsewhere.txt").unwrap();
        assert_eq!(other.here, Here::Offloaded);
        assert_eq!(other.clouds[0].1, Mark::Unchecked);
    }

    #[test]
    fn a_listed_copy_of_a_file_here_is_not_a_change() {
        let mut s = setup("listed");
        s.engine.put("aws", "notes.txt", b"n");
        s.engine.put("aws", "photos/2019/a.jpg", b"other");
        refresh(&s.engine, &mut s.manifest, &s.clouds[0]).unwrap();
        let rows = tree(&s.root, &s.manifest, &s.clouds, "").unwrap();
        let notes = rows.iter().find(|r| r.path == "notes.txt").unwrap();
        assert_eq!(notes.here, Here::Here);
        assert_eq!(notes.clouds[0].1, Mark::Unchecked);
        let a = rows.iter().find(|r| r.path == "photos/2019/a.jpg").unwrap();
        assert_eq!(a.here, Here::Changed);
    }
}
