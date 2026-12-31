use super::*;

fn read(text: &str) -> Read {
    let text = format!("schema = 1\n{text}");
    Read {
        file: file::parse(&text).unwrap(),
        text,
        path: "/nowhere/app.toml".into(),
        dir: "/nowhere".into(),
    }
}

const OWN: &str = r#"name = "app"
version = 1

[[stage]]
name = "deps"
run = "brew bundle"
sandbox = "deps.toml"

[[stage]]
name = "builder-only"
run = "make"
user = "builder"

[[service]]
name = "web"
run = "python3 -m http.server 8000"
sandbox = "web.toml"
ready = { port = 8000 }
"#;

/// What a report says: its headline and why, as plain words.
fn words(report: link_format::Report) -> String {
    match &report.why {
        Some(why) => format!("{} {}", report.headline, why),
        None => report.headline.to_string(),
    }
}

#[test]
fn an_ordinary_guest_runs_steps_as_its_own_user_alone() {
    let own = read(OWN);
    check_login(&own.file, GuestLogin::Ordinary("builder")).unwrap();
    check_login(&own.file, GuestLogin::Root).unwrap();
    let said = words(check_login(&own.file, GuestLogin::Ordinary("ann")).unwrap_err());
    assert!(said.contains("builder-only runs as builder"), "{said}");
    let root_stage = read(&format!(
        "{OWN}\n[[stage]]\nname = \"system\"\nrun = \"softwareupdate -i -a\"\nuser = \"root\"\n"
    ));
    let said = words(check_login(&root_stage.file, GuestLogin::Ordinary("builder")).unwrap_err());
    assert!(said.contains("system runs as root"), "{said}");
    assert!(said.contains("no root"), "{said}");
    check_login(&root_stage.file, GuestLogin::Root).unwrap();
}

#[test]
fn a_root_service_is_refused_before_the_guest_is_touched() {
    let root_service = read(&format!(
        "{}[[service]]\nname = \"db\"\nrun = \"postgres\"\nuser = \"root\"\nready = {{ port = 5432 }}\n",
        OWN
    ));
    // No box named here exists: reaching it would fail differently.
    let said = words(
        prepare_private(
            "no-such-box",
            &root_service,
            GuestLogin::Ordinary("builder"),
            true,
            true,
            false,
        )
        .unwrap_err(),
    );
    assert!(said.contains("db runs as root"), "{said}");
    assert!(said.contains("nothing was copied or run"), "{said}");
}

#[test]
fn an_account_that_is_one_machine_is_on_and_another_is_cloud() {
    let accounts = [("mac".to_string(), true), ("aws".to_string(), false)];
    assert_eq!(slot_of(&accounts, "mac"), "--on");
    assert_eq!(slot_of(&accounts, "aws"), "--cloud");
    assert_eq!(slot_of(&accounts, "unknown"), "--cloud");
}

/// A copy keeps its input's mode, and a later one still takes its place:
/// a read-only one is replaced whole, never written through.
#[test]
fn a_read_only_input_is_copied_again() {
    use std::os::unix::fs::PermissionsExt as _;
    let from = link_test_kit::TempDir::new("copy-read-only");
    let to = link_test_kit::TempDir::new("copy-read-only-to");
    let text = "schema = 1\nname = \"app\"\nversion = 1\n[[stage]]\nname = \"s\"\nrun = \"true\"\nsandbox = \"s.toml\"\ninputs = [\"lock.txt\"]\n";
    let mut own = read("name = \"app\"\nversion = 1\n");
    own.file = file::parse(text).unwrap();
    own.text = text.into();
    own.dir = from.to_path_buf();
    own.path = from.join("app.toml");
    std::fs::write(from.join("s.toml"), "schema = 1\n").unwrap();
    let input = from.join("lock.txt");
    let mode = |mode| std::fs::set_permissions(&input, std::fs::Permissions::from_mode(mode));
    std::fs::write(&input, "one").unwrap();
    mode(0o444).unwrap();
    copy_into(&own, &to).unwrap();
    // The first copy's own file: root, which a mode never stops, would
    // write the second into it.
    let first = to.join("first");
    std::fs::hard_link(to.join("lock.txt"), &first).unwrap();
    mode(0o644).unwrap();
    std::fs::write(&input, "two").unwrap();
    mode(0o444).unwrap();
    copy_into(&own, &to).unwrap();
    let copied = to.join("lock.txt");
    assert_eq!(std::fs::read_to_string(&copied).unwrap(), "two");
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "one");
    let kept = std::fs::metadata(&copied).unwrap().permissions().mode();
    assert_eq!(kept & 0o777, 0o444);
    let names = std::fs::read_dir(&*to).unwrap().count();
    assert_eq!(names, 4, "nothing is left beside them");
}

/// A file the environment names, or the folder it's in, swapped for a link
/// after the environment was read: what the link names is never copied.
#[test]
fn a_named_file_swapped_for_a_link_is_never_copied() {
    for swapped in ["specs/deps.toml", "specs"] {
        let dir = link_test_kit::TempDir::new("env-copy-swapped");
        let name = format!("swapped-{}", swapped.len());
        std::fs::create_dir_all(dir.join("specs")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        let spec = "name = \"deps\"\nversion = 1\n";
        std::fs::write(dir.join("specs/deps.toml"), spec).unwrap();
        std::fs::write(dir.join("outside/deps.toml"), "OUTSIDE").unwrap();
        let text = format!(
            "schema = 1\nname = \"{name}\"\nversion = 1\n\n[[stage]]\nname = \"deps\"\n\
             run = \"make\"\nsandbox = \"specs/deps.toml\"\n"
        );
        std::fs::write(dir.join("env.toml"), text).unwrap();
        let read = file::read(&dir.join("env.toml")).unwrap();
        copy_here(&read).unwrap();
        let copied = here::files_dir(&name).join("specs/deps.toml");
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), spec);
        std::fs::rename(dir.join(swapped), dir.join("was")).unwrap();
        let outside = match swapped {
            "specs" => dir.join("outside"),
            _ => dir.join("outside/deps.toml"),
        };
        std::os::unix::fs::symlink(outside, dir.join(swapped)).unwrap();
        assert!(copy_here(&read).is_err());
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), spec);
    }
}
