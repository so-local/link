//! What a person leaves out of an archive.

use super::*;

fn without(roots: &Roots, out: &Path, paths: &[&str]) -> anyhow::Result<Exported> {
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    export_without(
        roots,
        &[sel("agent.coder")],
        &Fake::default(),
        out,
        "An agent",
        &paths,
    )
}

/// A file or a folder left out goes nowhere, and stays where it is: named
/// from the thing's folder or from its files folder.
#[test]
fn what_is_left_out_stays_here_and_is_listed() {
    let dir = TempDir::new("archive-without");
    let here = machine(&dir, "here");
    agent(&here, "coder");
    let own = here.link.join(CODER);
    write(&own.join("home/private/plot.md"), "secret");
    write(&own.join("home/kept.md"), "kept");
    let out = dir.join("out.tar.gz");
    let exported = without(&here, &out, &["private/", "home/notes.txt"]).unwrap();
    let carried: Vec<String> = files_in(&out)
        .into_keys()
        .filter(|path| path != "archive.toml")
        .collect();
    assert_eq!(
        carried,
        [
            "Agents/coder/agent/skills/review/SKILL.md",
            "Agents/coder/home/kept.md",
            "Safe/Agents/coder/agent.toml",
        ]
    );
    assert_eq!(exported.files, carried);
    assert_eq!(
        exported.left_out,
        [
            (sel("agent.coder"), "home/private".to_string()),
            (sel("agent.coder"), "home/notes.txt".to_string()),
        ]
    );
    assert_eq!(
        std::fs::read_to_string(own.join("home/private/plot.md")).unwrap(),
        "secret"
    );
}

/// A path that names nothing is refused, so nothing thought left out ever
/// goes, as is one that steps out, or names a thing's whole folder.
#[test]
fn what_cannot_be_left_out_is_refused() {
    let dir = TempDir::new("archive-without-refused");
    let here = machine(&dir, "here");
    agent(&here, "coder");
    let out = dir.join("out.tar.gz");
    for path in ["notse.txt", "home/../home/notes.txt", "agent.toml", ".", ""] {
        let refused = without(&here, &out, &[path]).unwrap_err();
        assert!(format!("{refused:#}").contains("--without"), "{refused:#}");
        assert!(!out.exists(), "{path}");
    }
}

/// A path left out that the writer never comes to stops the export: on a
/// disk that finds `Private` where `private` is, it would go in while
/// listed as left out.
#[test]
fn a_path_the_writer_never_meets_stops_the_archive() {
    let dir = TempDir::new("archive-without-unmet");
    let own = dir.join("own");
    write(&own.join("private/plot.md"), "secret");
    let replaced = [Replaced {
        file: own.join("Private"),
        with: None,
    }];
    let mut writer = crate::writing::Writer::new(std::io::sink());
    writer.tree_replacing("own", &own, &replaced).unwrap();
    let refused = writer.ensure_left_out(&[own.join("Private")]).unwrap_err();
    assert!(refused.to_string().contains("Private"), "{refused}");

    let replaced = [Replaced {
        file: own.join("private"),
        with: None,
    }];
    let mut writer = crate::writing::Writer::new(std::io::sink());
    writer.tree_replacing("own", &own, &replaced).unwrap();
    let met = [own.join("private"), own.join("private/plot.md")];
    writer.ensure_left_out(&met).unwrap();
}

/// A name typed another way than the disk has it, which the disk still
/// finds, is taken as the disk spells it. The stand-in ignores case, as a
/// Mac's disk does.
#[test]
fn a_name_is_taken_as_the_disk_spells_it() {
    let dir = TempDir::new("archive-without-spelling");
    let own = dir.join("own");
    write(&own.join("private/Plot.md"), "secret");
    let folding = |path: &Path| {
        let name = path.file_name()?.to_str()?;
        std::fs::read_dir(path.parent()?)
            .ok()?
            .flatten()
            .find(|entry| entry.file_name().eq_ignore_ascii_case(name))
            .and_then(|entry| crate::export::identity(&entry.path()))
    };
    let spelled = |typed| crate::export::spelled(&own, Path::new(typed), folding);
    assert_eq!(spelled("Private/plot.md"), Some("private/Plot.md".into()));
    assert_eq!(spelled("private/Plot.md"), Some("private/Plot.md".into()));
    assert_eq!(spelled("private/notes.md"), None);
}

/// Chats and memory are each kept more than once: a copy to read, the
/// record, and exports of a chat. Leaving out any of them leaves out every
/// copy, so what was said never goes while the answer says it was left out.
#[test]
fn leaving_out_chats_or_memory_leaves_out_every_copy() {
    let dir = TempDir::new("archive-without-copies");
    let here = machine(&dir, "here");
    agent(&here, "coder");
    let own = here.link.join(CODER);
    let data = here.hidden.join("data/agents/coder");
    for (file, said) in [
        (own.join("agent/chats/a/conversation.md"), "said"),
        (own.join("agent/exports/a.md"), "said"),
        (
            own.join("agent/unread-from-sqlite/chats/b/events.jsonl"),
            "said",
        ),
        (data.join("chats/a/events.jsonl"), "said"),
        (own.join("agent/memory/notes.md"), "kept in mind"),
        (data.join("memory/engine/index"), "kept in mind"),
        (own.join("home/memory/more.md"), "kept in mind"),
    ] {
        write(&file, said);
    }
    for (asked, gone) in [
        ("chats", "said"),
        ("agent/chats", "said"),
        ("agent/chats/a", "said"),
        ("memory", "kept in mind"),
        ("agent/memory/notes.md", "kept in mind"),
    ] {
        let out = dir.join(format!("{}.tar.gz", asked.replace('/', "-")));
        without(&here, &out, &[asked]).unwrap();
        for (file, text) in files_in(&out) {
            // One chat left out leaves the others.
            let another = asked == "agent/chats/a" && file.contains("unread-from");
            assert!(another || !text.contains(gone), "{asked}: {file} went");
        }
    }
    // With no chats or memory yet, there's nothing to go: not a mistake.
    let fresh = machine(&dir, "fresh");
    agent(&fresh, "coder");
    without(&fresh, &dir.join("fresh.tar.gz"), &["chats", "memory"]).unwrap();
}

/// A kept job holds what was said, and memory's index holds the words of
/// what it read; a path's spelling leaves out no less, and a chat that
/// isn't there is a mistake.
#[test]
fn what_was_said_goes_in_no_job_index_or_spelling() {
    let dir = TempDir::new("archive-without-kept");
    let here = machine(&dir, "here");
    agent(&here, "coder");
    let own = here.link.join(CODER);
    let data = here.hidden.join("data/agents/coder");
    for (file, said) in [
        (own.join("agent/chats/a/conversation.md"), "said"),
        (own.join("home/chats/mine.md"), "said"),
        (own.join("agent/instructions/more.md"), "kept"),
        (data.join("schedule/ended/1.json"), "said"),
        (data.join("memory/engine/index.sqlite"), "said"),
        (data.join("memory/engine/index.sqlite.words/a"), "said"),
    ] {
        write(&file, said);
    }
    for (i, asked) in ["chats", "./Chats", "agent/./chats", "agent"]
        .iter()
        .enumerate()
    {
        let out = dir.join(format!("{i}.tar.gz"));
        without(&here, &out, &[asked]).unwrap();
        for (file, text) in files_in(&out) {
            assert!(!text.contains("said"), "{asked}: {file} went");
            assert!(*asked != "agent" || !text.contains("kept"), "{file} went");
        }
    }
    let out = dir.join("file.tar.gz");
    without(&here, &out, &["notes.txt"]).unwrap();
    assert!(
        !files_in(&out)
            .keys()
            .any(|file| file.contains("index.sqlite"))
    );
    let out = dir.join("typo.tar.gz");
    without(&here, &out, &["chats/b"]).unwrap_err();
}
