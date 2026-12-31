use link_actions::value::Words;

/// The shell toolchain holds what an installer script runs for its
/// scratch folder (`mktemp`), a random name (`od` on `/dev/urandom`)
/// a download's checksum (`sha256sum`) and a folder it emptied
/// (`rmdir`).
#[test]
fn the_shell_runs_what_an_installer_script_runs() {
    let shell = super::named(super::Toolchain::Shell);
    for program in ["mktemp", "od", "sha256sum", "rmdir"] {
        assert!(shell.programs.iter().any(|p| p == program), "{program}");
    }
}

/// The shell toolchain holds the everyday programs a script reaches for
/// beyond an installer's: downloads (`curl`, `wget`), archives (`unzip`,
/// `zip`, `xz`), data (`jq`, `base64`), checksums and text.
#[test]
fn the_shell_holds_the_everyday_programs() {
    let shell = super::named(super::Toolchain::Shell);
    for program in [
        "curl", "wget", "jq", "unzip", "zip", "xz", "which", "base64", "md5sum", "timeout", "du",
        "comm", "tree",
    ] {
        assert!(shell.programs.iter().any(|p| p == program), "{program}");
    }
}

/// A toolchain that compiles to machine code, one that runs `ar`, runs
/// binutils whole, as its builds do: `ranlib` after `ar`, as make and
/// CMake run it, and the programs that read or trim what a build made.
#[test]
fn a_native_toolchain_runs_binutils_whole() {
    let binutils = [
        "as",
        "ld",
        "ar",
        "ranlib",
        "gcc-ar",
        "gcc-nm",
        "gcc-ranlib",
        "nm",
        "strip",
        "objcopy",
        "objdump",
        "readelf",
        "size",
    ];
    let native: Vec<_> = super::all()
        .iter()
        .filter(|(_, declared)| declared.programs.iter().any(|p| p == "ar"))
        .collect();
    assert!(native.len() >= 2, "rust and c run ar");
    for (toolchain, declared) in native {
        for program in binutils {
            assert!(
                declared.programs.iter().any(|p| p == program),
                "{}: {program}",
                toolchain.word()
            );
        }
    }
}

/// `toolchains.toml` has a table for each toolchain `types.toml`
/// declares, and none for a name it doesn't, so the two never drift;
/// and each declared toolchain says what it is.
#[test]
fn every_toolchain_has_one_table() {
    let tables: toml::Table = toml::from_str(super::TOOLCHAINS).unwrap();
    let declared: Vec<&str> = super::Toolchain::WORDS.iter().map(|(_, w)| *w).collect();
    for key in tables.keys() {
        assert!(declared.contains(&key.as_str()), "{key}: not in types.toml");
    }
    for word in &declared {
        assert!(
            tables.contains_key(*word),
            "{word}: no table in toolchains.toml"
        );
    }
    for toolchain in super::Toolchain::all() {
        assert!(
            toolchain.meaning().is_some_and(|m| !m.is_empty()),
            "{}: what it is",
            toolchain.word()
        );
    }
    assert_eq!(super::all().len(), declared.len());
}

/// Each toolchain names programs by their plain names, folders as
/// absolute or home paths ending `/`, and builds as relative folders.
#[test]
fn every_toolchain_is_well_formed() {
    assert!(!super::all().is_empty());
    for (toolchain, declared) in super::all() {
        let name = toolchain.word();
        let toolchain = declared;
        assert!(!toolchain.programs.is_empty(), "{name} names programs");
        for program in &toolchain.programs {
            assert!(
                !program.contains('/') && program != "*",
                "{name}: {program} is a name on PATH"
            );
        }
        for folder in &toolchain.folders {
            assert!(
                (folder.starts_with('/') || folder.starts_with("~/")) && folder.ends_with('/'),
                "{name}: {folder} is an absolute or home folder ending /"
            );
        }
        for folder in &toolchain.installs {
            assert!(
                folder.starts_with('/') && folder.ends_with('/'),
                "{name}: {folder} is an absolute folder ending /"
            );
        }
        for build in &toolchain.builds {
            let (folder, beside) = (&build.folder, &build.beside);
            assert!(
                !folder.starts_with('/') && !folder.contains("..") && folder.ends_with('/'),
                "{name}: {folder} is a relative folder ending /"
            );
            assert!(
                !beside.is_empty() && !beside.contains('/'),
                "{name}: {beside} is a file's name"
            );
            for (variable, inside) in &build.variables {
                assert!(
                    !variable.is_empty()
                        && variable
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
                    "{name}: {variable} is a variable's name"
                );
                assert!(
                    !inside.starts_with('/') && !inside.contains("..") && inside.ends_with('/'),
                    "{name}: {inside} is a relative folder ending /"
                );
            }
        }
    }
}

/// Git's identity, and only it, comes from the owner's own files: the
/// home folder's winning over `$XDG_CONFIG_HOME`'s, as git reads
/// them, and a credential helper beside it never read.
#[test]
fn git_carries_the_owners_identity_and_nothing_else() {
    let home = link_test_kit::TempDir::new("git-identity");
    let config = home.join("elsewhere");
    std::fs::create_dir_all(config.join("git")).unwrap();
    std::fs::write(
        config.join("git/config"),
        "[user]\n\tname = Old Name\n\temail = old@example.com\n",
    )
    .unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[credential]\n\thelper = store\n[user \"x\"]\n\tname = Other\n\
         [User]\n\tName = \"Sam Owner\" # who\n[core]\n\teditor = vi\n",
    )
    .unwrap();
    let git = super::named(super::Toolchain::Git)
        .identity
        .as_ref()
        .unwrap();
    let mut keys: Vec<&str> = git.keys.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["user.email", "user.name"]);
    let values = git.values(&home, Some(config.as_os_str()));
    assert_eq!(values["GIT_AUTHOR_NAME"], "Sam Owner");
    assert_eq!(values["GIT_COMMITTER_NAME"], "Sam Owner");
    assert_eq!(values["GIT_AUTHOR_EMAIL"], "old@example.com");
    assert_eq!(values.len(), 4, "{values:?}");
    assert!(git.values(&home.join("none"), None).is_empty());
}

/// Git and npm read none of the owner's settings files: each is pointed
/// at none, so a Mac's Seatbelt refusing `~/.gitconfig` or `~/.npmrc`
/// with EPERM, which git takes for a fatal "unable to access", as Linux
/// leaves them out, never fails them.
#[test]
fn git_and_npm_read_no_settings_file_of_the_owners() {
    let home = link_test_kit::TempDir::new("settings-files");
    let writes = [home.join("work")];
    for (toolchain, name) in [
        (super::Toolchain::Git, "GIT_CONFIG_GLOBAL"),
        (super::Toolchain::Node, "NPM_CONFIG_USERCONFIG"),
    ] {
        let here = super::named(toolchain).here(&[&home], None, &writes);
        assert_eq!(
            here.values.get(name).map(String::as_str),
            Some("/dev/null"),
            "{toolchain:?}: {here:?}"
        );
    }
}

/// A toolchain the sandbox doesn't declare is refused as the spec is
/// read, by its name, with those there are.
#[test]
fn an_unknown_toolchain_names_those_there_are() {
    let error = toml::from_str::<crate::spec::Commands>("toolchains = [\"cobol\"]")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cobol") && error.contains("rust") && error.contains("node"),
        "{error}"
    );
}

/// A build folder is in each folder written that holds its project
/// file, and nowhere else; a program this machine lacks is left out.
#[test]
fn a_toolchain_here_is_what_this_machine_has() {
    let root = link_test_kit::TempDir::new("toolchain");
    let (project, other) = (root.join("project"), root.join("other"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(project.join("Cargo.toml"), "").unwrap();
    let toolchain = super::Declared {
        runs_written: false,
        identity: None,
        developer_tools: false,
        homes: Default::default(),
        settings: Default::default(),
        installs: vec![],
        programs: vec!["sh".into(), "no-such-program-here".into()],
        folders: vec!["/".into(), "/no/such/folder/".into()],
        builds: vec![super::Build {
            folder: "target/".into(),
            beside: "Cargo.toml".into(),
            variables: Default::default(),
        }],
    };
    let here = toolchain.here(
        &[std::path::Path::new("/home/x")],
        Some(std::ffi::OsStr::new("/usr/bin:/bin")),
        &[project.clone(), other],
    );
    assert_eq!(here.programs.len(), 2, "{here:?}");
    assert_eq!(here.programs[1], std::path::PathBuf::from("/"));
    assert_eq!(here.builds, [project.join("target/")]);
    assert!(here.read.is_empty(), "nothing here is in /home/x: {here:?}");
}

/// A toolchain installed in the home folder, as rustup installs Rust,
/// is read where it is: the folder `PATH` finds its proxy in, which
/// runs the toolchain by the name it's linked as, and its toolchains'
/// folder. Only the resolved program runs.
#[cfg(unix)]
#[test]
fn a_toolchain_in_the_home_folder_is_read_where_it_is() {
    let home = link_test_kit::TempDir::new("toolchain-home");
    let bin = home.join(".cargo/bin");
    let toolchains = home.join(".rustup/toolchains");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&toolchains).unwrap();
    link_test_kit::write_program(&bin.join("rustup"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("rustup", bin.join("cargo")).unwrap();
    let toolchain = super::Declared {
        runs_written: false,
        identity: None,
        developer_tools: false,
        installs: vec![],
        programs: vec!["cargo".into(), "sh".into()],
        folders: vec!["~/.rustup/toolchains/".into()],
        builds: vec![],
        homes: Default::default(),
        settings: Default::default(),
    };
    let path = std::env::join_paths([bin.clone(), "/usr/bin".into(), "/bin".into()]).unwrap();
    let here = toolchain.here(&[&home], Some(&path), &[]);
    assert_eq!(here.read, [bin.clone(), toolchains.clone()], "{here:?}");
    assert_eq!(
        here.programs[0],
        bin.join("rustup").canonicalize().unwrap(),
        "{here:?}"
    );
    assert!(here.programs.contains(&toolchains), "{here:?}");
}

/// A program in a macOS framework, as Homebrew links `python3` into
/// its Cellar's `Python.framework`, runs its whole version, which
/// holds the `Python.app` it runs, read and run. On a Mac, Personal
/// Finance, Vibe Coder and Hacker were once refused Homebrew's Python.
#[cfg(unix)]
#[test]
fn a_framework_s_program_runs_its_whole_version() {
    let root = link_test_kit::TempDir::new("toolchain-framework");
    let version = root.join("Cellar/python@3.13/3.13.1/Frameworks/Python.framework/Versions/3.13");
    let bin = root.join("bin");
    std::fs::create_dir_all(version.join("bin")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    link_test_kit::write_program(&version.join("bin/python3.13"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink(version.join("bin/python3.13"), bin.join("python3")).unwrap();
    let path = std::env::join_paths([bin]).unwrap();
    let here = super::named(super::Toolchain::Python).here(&[&root.join("home")], Some(&path), &[]);
    let version = version.canonicalize().unwrap();
    assert!(here.programs.contains(&version), "{here:?}");
    assert!(here.read.contains(&version), "{here:?}");
    // Outside a framework, only the program runs.
    assert_eq!(
        super::framework_version(std::path::Path::new("/usr/bin/python3")),
        None
    );
}

/// An agent, or a test, runs with a home of its own, while the
/// owner's uv Python stays in the account's home: `python3` on its
/// PATH, a link in `~/.local/bin` through uv's link to its version,
/// is found and read there, and uv's Pythons are its folder. Once
/// agents said "Python won't run in my sandbox", and a
/// Mac's default Seatbelt profile refused executing `python3`.
#[cfg(unix)]
#[test]
fn a_python_in_the_account_s_home_runs_from_another_home() {
    let root = link_test_kit::TempDir::new("toolchain-account-home");
    let account = root.join("account");
    let uv = account.join(".local/share/uv/python");
    let version = uv.join("cpython-3.12.16-macos-aarch64-none");
    let bin = account.join(".local/bin");
    std::fs::create_dir_all(version.join("bin")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    link_test_kit::write_program(&version.join("bin/python3.12"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink(&version, uv.join("cpython-3.12-macos-aarch64-none")).unwrap();
    std::os::unix::fs::symlink(
        uv.join("cpython-3.12-macos-aarch64-none/bin/python3.12"),
        bin.join("python3"),
    )
    .unwrap();
    let path = std::env::join_paths([&bin]).unwrap();
    let python = super::named(super::Toolchain::Python);
    let own = root.join("own-home");
    let alone = python.here(&[&own], Some(&path), &[]);
    assert!(!alone.read.contains(&bin), "{alone:?}");
    let both = python.here(&[&own, &account], Some(&path), &[]);
    assert!(both.read.contains(&bin), "{both:?}");
    assert!(both.read.contains(&uv), "{both:?}");
    assert!(both.programs.contains(&uv), "{both:?}");
}

/// rustup in the account's home, while the run has a home of its own:
/// its proxy finds its settings and toolchains through `RUSTUP_HOME`
/// and `CARGO_HOME`, set to the account's, each read whole, never
/// written; one found nowhere in a home sets neither. On a
/// Mac, rust-analyzer's proxy once couldn't make `.rustup` in a run's
/// own home.
#[cfg(unix)]
#[test]
fn rustup_in_the_account_s_home_is_pointed_at_its_homes() {
    let root = link_test_kit::TempDir::new("toolchain-rustup-homes");
    let account = root.join("account");
    let bin = account.join(".cargo/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(account.join(".rustup/toolchains")).unwrap();
    link_test_kit::write_program(&bin.join("rustup"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("rustup", bin.join("rust-analyzer")).unwrap();
    let path = std::env::join_paths([&bin]).unwrap();
    let rust = super::named(super::Toolchain::Rust);
    let own = root.join("own-home");
    let here = rust.here(&[&own, &account], Some(&path), &[]);
    let (rustup, cargo) = (account.join(".rustup/"), account.join(".cargo/"));
    assert_eq!(
        here.values.get("RUSTUP_HOME").map(std::path::PathBuf::from),
        Some(rustup.clone()),
        "{here:?}"
    );
    assert_eq!(
        here.values.get("CARGO_HOME").map(std::path::PathBuf::from),
        Some(cargo.clone()),
        "{here:?}"
    );
    assert!(here.read.contains(&rustup), "{here:?}");
    let elsewhere = rust.here(
        &[&own, &account],
        Some(&root.join("none").into_os_string()),
        &[],
    );
    assert!(
        !elsewhere.values.contains_key("RUSTUP_HOME"),
        "{elsewhere:?}"
    );
    assert!(
        !elsewhere.values.contains_key("CARGO_HOME"),
        "{elsewhere:?}"
    );
}

/// A Rust installed outside every home, as its standalone installer
/// puts it in `/usr/local`, finds Cargo's home in `HOME`, as it does
/// outside a sandbox, so a crate's dependencies `cargo fetch`
/// downloaded there build in the sandbox, its proc macros and build
/// scripts with them. On a Google Cloud box, rust-analyzer once
/// couldn't build serde's derive.
#[cfg(unix)]
#[test]
fn a_rust_outside_every_home_finds_cargo_s_home_in_home() {
    let root = link_test_kit::TempDir::new("toolchain-system-rust");
    let bin = root.join("usr/local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    link_test_kit::write_program(&bin.join("cargo"), "#!/bin/sh\n").unwrap();
    let own = root.join("own-home");
    let account = root.join("account");
    let cargo = own.join(".cargo");
    std::fs::create_dir_all(cargo.join("registry")).unwrap();
    std::fs::create_dir_all(account.join(".cargo/registry")).unwrap();
    let path = std::env::join_paths([&bin]).unwrap();
    let here = super::named(super::Toolchain::Rust).here(&[&own, &account], Some(&path), &[]);
    assert_eq!(
        here.values.get("CARGO_HOME").map(std::path::PathBuf::from),
        Some(cargo.clone()),
        "{here:?}"
    );
    assert!(here.read.contains(&cargo.join("registry")), "{here:?}");
    assert!(
        !here.read.iter().any(|read| read.starts_with(&account)),
        "{here:?}"
    );
    // No ~/.rustup there: rustup's variable stays unset.
    assert!(!here.values.contains_key("RUSTUP_HOME"), "{here:?}");
}

/// Of Cargo's home, a sandbox reads what builds and rust-analyzer
/// read (its programs, downloaded crates and settings), never the
/// registry token `cargo login` saved there, in either file Cargo
/// keeps it in: an owner's secret no run is given.
#[cfg(unix)]
#[test]
fn cargo_s_credentials_are_never_read() {
    let root = link_test_kit::TempDir::new("toolchain-cargo-credentials");
    let cargo = root.join("account/.cargo");
    let bin = cargo.join("bin");
    for folder in [&bin, &cargo.join("registry"), &cargo.join("git")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    for file in ["config.toml", "credentials.toml", "credentials"] {
        std::fs::write(cargo.join(file), "").unwrap();
    }
    link_test_kit::write_program(&bin.join("rustup"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("rustup", bin.join("cargo")).unwrap();
    let path = std::env::join_paths([&bin]).unwrap();
    let here = super::named(super::Toolchain::Rust).here(
        &[&root.join("own-home"), &root.join("account")],
        Some(&path),
        &[],
    );
    for secret in ["credentials.toml", "credentials"] {
        let secret = cargo.join(secret);
        assert!(
            !here.read.iter().any(|read| secret.starts_with(read)),
            "{secret:?} is read: {here:?}"
        );
    }
    for needed in ["bin", "registry", "git", "config.toml"] {
        assert!(
            here.read.contains(&cargo.join(needed)),
            "{needed}: {here:?}"
        );
    }
}

/// The toolchains whose programs on a Mac are the developer tools'
/// grant them: `/usr/bin/git` runs the Command Line Tools' git, as
/// Vibe Coder's and Hacker's git on a Mac does, stepping into Xcode.
#[test]
fn git_and_python_grant_the_developer_tools() {
    for toolchain in [
        super::Toolchain::Git,
        super::Toolchain::Python,
        super::Toolchain::C,
    ] {
        assert!(super::named(toolchain).developer_tools, "{toolchain:?}");
    }
    assert!(!super::named(super::Toolchain::Node).developer_tools);
}

/// A project in a folder of the folder written, as an agent writing
/// its whole Home keeps one (`ledger/Cargo.toml`), has its build
/// folder, so the tests it builds run; a workspace's members are its
/// own, and a hidden folder's or a build folder's project is no
/// project, nor one deeper than the depth looked to.
#[test]
fn a_project_below_the_folder_written_has_its_build() {
    let home = link_test_kit::TempDir::new("toolchain-nested");
    for folder in [
        "ledger/src",
        "work/books/members/one",
        ".hidden/app",
        "ledger/target/debug/other",
        "a/b/c/d/deep",
    ] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    for file in [
        "ledger/Cargo.toml",
        "work/books/Cargo.toml",
        "work/books/members/one/Cargo.toml",
        ".hidden/app/Cargo.toml",
        "ledger/target/debug/other/Cargo.toml",
        "a/b/c/d/deep/Cargo.toml",
    ] {
        std::fs::write(home.join(file), "").unwrap();
    }
    let rust = super::named(super::Toolchain::Rust);
    let here = rust.here(
        &[std::path::Path::new("/home/x")],
        None,
        &[home.to_path_buf()],
    );
    assert_eq!(
        here.builds,
        [
            home.join("ledger/target/"),
            home.join("work/books/target/"),
            home.to_path_buf()
        ]
    );
}

/// A program a `PATH` lacks is found where its toolchain's standard
/// install puts it, and that folder is what a sandbox adds to its
/// `PATH`; an install this machine lacks adds nothing.
#[cfg(unix)]
#[test]
fn a_program_is_found_where_its_toolchain_installs_it() {
    let root = link_test_kit::TempDir::new("toolchain-installs");
    let bin = root.join("go/bin");
    std::fs::create_dir_all(&bin).unwrap();
    link_test_kit::write_program(&bin.join("go"), "#!/bin/sh\n").unwrap();
    let toolchain = super::Declared {
        runs_written: false,
        identity: None,
        developer_tools: false,
        installs: vec![format!("{}/", bin.display()), "/no/such/install/".into()],
        programs: vec!["go".into()],
        folders: vec![],
        builds: vec![],
        homes: Default::default(),
        settings: Default::default(),
    };
    // A `PATH` of an empty folder of its own: a machine's `/usr/bin`
    // may hold the program (a CI runner links its Go there).
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let here = toolchain.here(
        &[std::path::Path::new("/home/x")],
        Some(empty.as_os_str()),
        &[],
    );
    assert_eq!(here.programs, [bin.join("go").canonicalize().unwrap()]);
    let go = super::named(super::Toolchain::Go);
    assert!(go.installs.iter().any(|i| i == "/usr/local/go/bin/"));
    let found = super::installs(&[super::Toolchain::Go, super::Toolchain::Go]);
    let mut unique = found.clone();
    unique.dedup();
    assert_eq!(found, unique);
    assert!(found.iter().all(|f| f.is_dir()));
}

/// A program that's a script in front of the system's own of that name runs it:
/// a toolchain grants both.
#[test]
fn a_program_and_the_one_behind_it_are_granted() {
    let root = link_test_kit::TempDir::new("toolchain-behind");
    let front = root.join("sh");
    link_test_kit::write_program(&front, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
    let path = format!("{}:/bin", root.display());
    let shell = super::named(super::Toolchain::Shell);
    let here = shell.here(&[std::path::Path::new("/home/x")], Some(path.as_ref()), &[]);
    for program in [&front, std::path::Path::new("/bin/sh")] {
        let program = program.canonicalize().unwrap();
        assert!(here.programs.contains(&program), "{}", program.display());
    }
}

/// Go keeps no build folder: a Go project's scratch, where `go test`
/// links the test it runs, is pointed into a build folder beside its
/// `go.mod` (`GOTMPDIR`), which the sandbox runs programs from, never
/// `/tmp`; the first project found sets it, and a folder holding no Go
/// project sets nothing.
#[test]
fn a_go_project_keeps_its_scratch_in_its_build_folder() {
    let root = link_test_kit::TempDir::new("toolchain-go");
    let (first, second, other) = (root.join("a/words"), root.join("b/count"), root.join("c"));
    for folder in [&first, &second, &other] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(first.join("go.mod"), "module words\n").unwrap();
    std::fs::write(second.join("go.mod"), "module count\n").unwrap();
    let go = super::named(super::Toolchain::Go);
    let here = go.here(
        &[std::path::Path::new("/home/x")],
        None,
        &[root.to_path_buf()],
    );
    assert_eq!(
        here.builds,
        [
            first.join(".go-build/"),
            second.join(".go-build/"),
            root.to_path_buf()
        ]
    );
    let scratch = here.variables.get("GOTMPDIR").expect("GOTMPDIR is set");
    assert!(scratch.starts_with(&here.builds[0]), "{scratch:?}");
    let none = go.here(
        &[std::path::Path::new("/home/x")],
        None,
        std::slice::from_ref(&other),
    );
    assert!(
        none.builds == [other] && none.variables.is_empty(),
        "{none:?}"
    );
}

/// On macOS a toolchain whose programs are the developer tools' runs them
/// as `developer_tools` does, so a grant of git alone runs the real git
/// behind `/usr/bin/git`; elsewhere only the key itself does, and no
/// grant runs nothing.
#[test]
fn a_developer_toolchain_runs_the_developer_tools_on_macos() {
    use crate::spec::{Commands, Toolchain};
    let git = Commands {
        toolchains: Some(vec![Toolchain::Git]),
        ..Default::default()
    };
    assert!(super::developer_tools_on(Some(&git), true));
    assert!(!super::developer_tools_on(Some(&git), false));
    let node = Commands {
        toolchains: Some(vec![Toolchain::Node, Toolchain::Shell]),
        ..Default::default()
    };
    assert!(!super::developer_tools_on(Some(&node), true));
    let granted = Commands {
        developer_tools: Some(true),
        ..Default::default()
    };
    assert!(super::developer_tools_on(Some(&granted), true));
    assert!(super::developer_tools_on(Some(&granted), false));
    assert!(!super::developer_tools_on(None, true));
}

/// A toolchain that compiles to programs of the machine's own runs what's
/// made in each folder written, there yet or not, but for a file, and for
/// what is or holds a temporary folder every program shares. No other does.
#[test]
fn a_compiler_runs_what_is_made_in_the_folders_written() {
    use super::Toolchain::{C, Go, Rust};
    let root = link_test_kit::TempDir::new("toolchain-written");
    let (app, later, file) = (
        root.join("app"),
        root.join("later"),
        root.join("state.json"),
    );
    std::fs::create_dir(&app).unwrap();
    std::fs::write(&file, "{}").unwrap();
    let mut writes = vec![app.clone(), later.clone(), file, "/var".into()];
    writes.extend(super::temporary());
    for (name, toolchain) in super::all() {
        let mut here = toolchain.here(&[std::path::Path::new("/home/x")], None, &writes);
        // A project another program has in a shared folder just now has its
        // own build folder there: only the folders written are asked about.
        here.builds.retain(|build| writes.contains(build));
        match [C, Go, Rust].contains(name) {
            true => assert_eq!(here.builds, [app.clone(), later.clone()], "{name:?}"),
            false => assert!(here.builds.is_empty(), "{name:?}: {:?}", here.builds),
        }
    }
}
