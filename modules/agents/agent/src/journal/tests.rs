use super::*;

fn plan(agent: &str) -> Journal {
    let rel = |p: &str| Relative::new(p).unwrap();
    Journal::plan(
        agent,
        "openclaw",
        vec![
            Step::Agent,
            Step::Copy {
                from: rel(".openclaw"),
                to: rel(".openclaw"),
                leaving: vec![rel(".openclaw/agents/work")],
            },
            Step::Secret {
                name: "TELEGRAM_BOT_TOKEN".into(),
                kept: false,
            },
            Step::Service {
                at: rel(".config/systemd/user/openclaw-gateway.service"),
            },
        ],
    )
}

/// Stopped at any step, the journal holds the plan with the steps done,
/// a run again does only the rest, and clearing undoes what was done,
/// last first, and nothing else.
#[test]
fn a_migration_stopped_at_any_step_resumes_there_or_clears_what_it_did() {
    let _own = crate::settings::tests::own_config();
    for stop in 0..4 {
        let agent = format!("journaled{stop}");
        let mut journal = plan(&agent);
        let mut ran = Vec::new();
        let stopped = journal.run(|step| {
            anyhow::ensure!(ran.len() < stop, "stopped");
            ran.push(step.clone());
            Ok(())
        });
        assert!(stopped.is_err());
        let kept = Journal::load(&agent).unwrap().unwrap();
        assert_eq!(kept.entries.iter().filter(|e| e.done).count(), stop);
        assert!(!kept.finished());
        // Resumed: only what wasn't done.
        let mut resumed = kept.clone();
        let mut again = Vec::new();
        resumed
            .run(|step| {
                again.push(step.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(again.len(), 4 - stop);
        assert_eq!(again.first(), Some(&kept.entries[stop].step));
        // Known until what follows its steps is done.
        assert!(Journal::load(&agent).unwrap().unwrap().finished());
        resumed.forget().unwrap();
        assert!(Journal::load(&agent).unwrap().is_none());
        // Cleared instead: what was done, last first.
        let mut cleared = kept.clone();
        cleared.save().unwrap();
        let mut undone = Vec::new();
        cleared
            .clear(|step| {
                undone.push(step.clone());
                Ok(())
            })
            .unwrap();
        let mut done: Vec<Step> = ran.clone();
        done.reverse();
        assert_eq!(undone, done);
        assert!(Journal::load(&agent).unwrap().is_none());
    }
}

/// A move out carried on stops the agent and writes every folder again,
/// those written before it failed too, and never switches it again. One
/// that finished has nothing left to do.
#[test]
fn a_move_out_carried_on_writes_every_folder_again() {
    let rel = |p: &str| Relative::new(p).unwrap();
    let write = |at: &str| Step::Write {
        from: rel(at),
        to: rel(at),
    };
    let steps = vec![
        Step::Switch { to: "otter".into() },
        Step::Stop,
        write(".otter/one"),
        write(".otter/two"),
        Step::Native {
            home: rel(".otter"),
            profile: None,
        },
    ];
    for done in 0..=steps.len() {
        let mut journal = Journal::plan("leaving", "otter", steps.clone());
        for entry in &mut journal.entries[..done] {
            entry.done = true;
        }
        journal.write_again();
        let left = journal.entries.iter().filter(|e| !e.done).count();
        assert_eq!(left, [5, 4, 4, 4, 4, 0][done], "{done}");
    }
}

/// A folder a move out began to write is undone when it's cleared, however
/// that try ended: failed midway, or killed as it was written again.
#[test]
fn a_folder_a_move_out_began_to_write_is_undone() {
    let _own = crate::settings::tests::own_config();
    let rel = |p: &str| Relative::new(p).unwrap();
    let write = Step::Write {
        from: rel(".otter"),
        to: rel(".otter"),
    };
    let native = Step::Native {
        home: rel(".otter"),
        profile: None,
    };
    for fails in [&write, &native] {
        for again in [false, true] {
            let steps = vec![Step::Stop, write.clone(), native.clone()];
            let mut journal = Journal::plan("begun", "otter", steps);
            let ran = journal.run(|step| {
                anyhow::ensure!(step != fails, "failed");
                Ok(())
            });
            assert!(ran.is_err());
            let mut journal = Journal::load("begun").unwrap().unwrap();
            if again {
                // Carried on, and its stop fails.
                journal.write_again();
                assert!(journal.run(|_| anyhow::bail!("stuck")).is_err());
                journal = Journal::load("begun").unwrap().unwrap();
            }
            assert!(journal.wrote(&rel(".otter")));
            let mut undone = Vec::new();
            journal
                .clear(|step| {
                    undone.push(step.clone());
                    Ok(())
                })
                .unwrap();
            assert!(undone.contains(&write), "{fails:?} {again}");
        }
    }
}

/// What someone put where a move out writes, since it was planned, stays
/// whole: the move stops before its write, naming it, and clearing the
/// move leaves it there too.
#[test]
fn a_home_made_since_the_plan_is_never_written_over() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let to = Relative::new(".otter-made-since").unwrap();
    let at = to.under(&link_files::try_home_dir().unwrap());
    std::fs::create_dir_all(&at).unwrap();
    std::fs::write(at.join("mine"), "mine").unwrap();
    let write = Step::Write {
        from: to.clone(),
        to: to.clone(),
    };
    let mut journal = Journal::plan("made-since", "otter", vec![Step::Stop, write.clone()]);
    let mut ran = Vec::new();
    let err = journal
        .run(|step| {
            ran.push(step.clone());
            Ok(())
        })
        .unwrap_err();
    assert!(format!("{err:#}").contains(".otter-made-since"), "{err:#}");
    assert_eq!(ran, [Step::Stop]);
    let mut journal = Journal::load("made-since").unwrap().unwrap();
    assert!(!journal.wrote(&to));
    journal
        .clear(|step| {
            assert_ne!(*step, write, "another's folder undone");
            Ok(())
        })
        .unwrap();
    assert_eq!(std::fs::read(at.join("mine")).unwrap(), b"mine");
}

/// A rename that began is undone when it's cleared, done or not: killed
/// before that was saved, or set to run again by a move carried on. One whose
/// name was taken since the plan never begins.
#[test]
fn a_rename_that_began_is_undone() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let beside = Step::Beside {
        from: Relative::new(".otter-renamed").unwrap(),
        to: Relative::new(".otter-renamed.before-link").unwrap(),
    };
    let mut journal = Journal::plan("renamed", "otter", vec![beside.clone()]);
    assert!(journal.run(|_| anyhow::bail!("killed")).is_err());
    let mut undone = Vec::new();
    Journal::load("renamed")
        .unwrap()
        .unwrap()
        .clear(|step| {
            undone.push(step.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(undone, std::slice::from_ref(&beside));

    let at = link_files::try_home_dir().unwrap();
    std::fs::create_dir_all(at.join(".otter-renamed.before-link")).unwrap();
    let mut journal = Journal::plan("taken", "otter", vec![beside]);
    assert!(journal.run(|_| panic!("its name is taken")).is_err());
    Journal::load("taken")
        .unwrap()
        .unwrap()
        .clear(|_| panic!("nothing was renamed"))
        .unwrap();
}

/// A move out whose every step was done, its journal left behind, sets the
/// harness up again once the agent started since.
#[test]
fn an_agent_started_since_is_written_out_again() {
    let rel = |p: &str| Relative::new(p).unwrap();
    let steps = vec![
        Step::Stop,
        Step::Write {
            from: rel(".otter"),
            to: rel(".otter"),
        },
        Step::Native {
            home: rel(".otter"),
            profile: None,
        },
    ];
    let mut journal = Journal::plan("since", "otter", steps);
    journal.entries.iter_mut().for_each(|e| e.done = true);
    journal.started_since();
    journal.write_again();
    assert!(journal.entries.iter().all(|e| !e.done));
}

#[test]
fn a_journal_stores_no_absolute_path() {
    let _own = crate::settings::tests::own_config();
    let journal = plan("written");
    journal.save().unwrap();
    let text = std::fs::read_to_string(Journal::path_of("written").unwrap()).unwrap();
    assert!(
        !text.contains(&*link_files::home_dir().to_string_lossy()),
        "{text}"
    );
    assert!(text.contains("from = \".openclaw\""), "{text}");
    let bad = text.replace("from = \".openclaw\"", "from = \"/home/me/.openclaw\"");
    assert!(toml::from_str::<Journal>(&bad).is_err());
}
