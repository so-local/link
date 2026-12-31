use super::*;

/// The program Link starts in each sandbox here: the harness's.
fn h() -> &'static Path {
    Path::new("/opt/lnk-h")
}

/// A harness that keeps to the layout reads Home and its own folder's
/// instructions and skills, and writes only its conversations and
/// what the agent's sandbox file lets it; any other writes the whole
/// of Home, and never reaches the agent's own folder.
#[test]
fn the_files_folder_is_written_as_the_sandbox_file_says() {
    let mut boxed = Boxed {
        name: "h".into(),
        waits: false,
        chosen: false,
        agent: "main".into(),
        identity: None,
        service: None,
        programs: None,
        profile: "main-h".into(),
        folders: None,
        stores: Vec::new(),
        teams: Default::default(),
        port: None,
        block: settings::PORT_BLOCK,
        dir: "/nonexistent/home/h".into(),
        folder: link_agent_contract::folder::Folder {
            home: "/nonexistent/files".into(),
            agent: "/nonexistent/agent".into(),
            data: "/nonexistent/data".into(),
        },
        sandbox: true,
        ports: BTreeSet::new(),
        models: BTreeSet::new(),
        path: String::new(),
        net: "/nonexistent/net".into(),
        wires: None,
        spec: Spec::default(),
        proxied: Spec::default(),
    };
    let files = PathBuf::from("/nonexistent/files");
    let own = PathBuf::from("/nonexistent/agent");
    let confined = |boxed: &Boxed, with_files: bool| {
        let (spec, way) = boxed.unproxied("p");
        boxed
            .confinement(spec, h(), "p", &[], &[], with_files, way)
            .unwrap()
    };
    let whole = confined(&boxed, true);
    assert!(whole.write.contains(&files));
    assert!(
        !whole
            .read
            .iter()
            .chain(&whole.write)
            .any(|p| p.starts_with(&own))
    );
    boxed.folders = Some(link_harness_contract::harness::Folders {
        write: vec!["work".into()],
        read: vec!["instructions".into(), "chats".into()],
        teams: Default::default(),
    });
    let kept = confined(&boxed, true);
    assert!(!kept.write.contains(&files));
    assert_eq!(
        kept.read,
        [
            files.clone(),
            own.join("instructions"),
            own.join("skills"),
            own.join("memory")
        ]
    );
    // Its conversations: their copies, and their events in its data;
    // and what it saves for its owner.
    assert_eq!(
        kept.write[1..],
        [
            files.join("work"),
            own.join("chats"),
            PathBuf::from("/nonexistent/data/chats"),
            own.join("exports")
        ]
    );
    // Its instructions, granted by name beside the whole of Home.
    boxed.folders = Some(link_harness_contract::harness::Folders {
        write: vec![".".into(), "instructions".into()],
        read: Vec::new(),
        teams: Default::default(),
    });
    let both = confined(&boxed, true);
    assert_eq!(both.read, [own.join("skills"), own.join("memory")]);
    assert_eq!(
        both.write[1..],
        [
            files.clone(),
            own.join("instructions"),
            own.join("chats"),
            PathBuf::from("/nonexistent/data/chats"),
            own.join("exports")
        ]
    );
    // A step that isn't the harness touches none of it.
    let step = confined(&boxed, false);
    assert!(!step.read.contains(&files) && !step.write.iter().any(|w| w.starts_with(&files)));
    // Its own folder first, its dot files its own; any program;
    // Link's folders hidden; no network.
    assert_eq!(step.write, [PathBuf::from("/nonexistent/home/h")]);
    assert_eq!(step.write_dot_files, step.write);
    // Granted no `[commands]`, the program Link starts alone.
    assert_eq!(
        step.commands,
        link_sandbox_client::Programs::Only(vec![h().into()])
    );
    assert_eq!(
        step.hide,
        [settings::agents(), link_agent_contract::archive_dir()]
    );
    assert_eq!(step.tmp_prefix.as_deref(), Some("h"));
    assert_eq!(step.net, Net::Closed);
}

/// A step running what it writes in a folder runs it there alone: the
/// folder a build folder of its sandbox and in its commands, and no
/// other folder it writes, its home among them, either.
#[test]
fn a_step_runs_what_it_writes_only_where_it_is_told() {
    let boxed = Boxed::for_tests();
    let staged = PathBuf::from("/nonexistent/staging/abc");
    let confined = |runs: &[PathBuf]| {
        let (spec, way) = boxed.unproxied("p");
        let mut confinement = boxed
            .confinement(
                spec,
                h(),
                "p",
                std::slice::from_ref(&staged),
                &[],
                false,
                way,
            )
            .unwrap();
        run_written(&mut confinement, runs);
        confinement
    };
    let listed = |c: &Confinement| c.commands.clone().listed().unwrap_or_default();
    let plain = confined(&[]);
    assert!(plain.write.contains(&staged));
    assert!(plain.builds.is_empty());
    assert!(!listed(&plain).contains(&staged));
    let installing = confined(std::slice::from_ref(&staged));
    assert_eq!(installing.builds, std::slice::from_ref(&staged));
    assert!(listed(&installing).contains(&staged));
    for written in installing.write.iter().filter(|w| **w != staged) {
        assert!(
            !listed(&installing).contains(written),
            "{}",
            written.display()
        );
    }
}

/// A coding agent granted its repository's dot files (`[files]
/// write_dot_files`) writes them in its files folder, so it commits;
/// without the grant only its own folder's are its own.
#[test]
fn dot_files_granted_reach_its_confinement() {
    let files = PathBuf::from("/nonexistent/files");
    let confined = |boxed: &Boxed| {
        let (spec, way) = boxed.unproxied("p");
        boxed
            .confinement(spec, h(), "p", &[], &[], true, way)
            .unwrap()
    };
    let plain = Boxed::for_tests().granted("[files]\nwrite = [\".\"]\n", "");
    assert!(!confined(&plain).write_dot_files.contains(&files));
    let granted =
        Boxed::for_tests().granted("[files]\nwrite = [\".\"]\nwrite_dot_files = [\".\"]\n", "");
    let confinement = confined(&granted);
    assert!(
        confinement.write_dot_files.contains(&files),
        "{:?}",
        confinement.write_dot_files
    );
    assert!(
        confinement
            .write_dot_files
            .contains(&PathBuf::from("/nonexistent/home/h"))
    );
}

/// Its notes are in its prompt from the next message: the harness
/// reads the folder Notepad writes them to, whichever folders it writes.
#[test]
fn the_harness_reads_the_notes_notepad_writes() {
    let notes = std::path::Path::new("/nonexistent/agent")
        .join(link_harness_contract::harness::layout::NOTES);
    for write in [
        vec!["work".to_string()],
        vec![".".into(), "instructions".into()],
    ] {
        let mut boxed = Boxed::for_tests();
        boxed.folders = Some(link_harness_contract::harness::Folders {
            write,
            read: Vec::new(),
            teams: Default::default(),
        });
        let (spec, way) = boxed.unproxied("p");
        let confinement = boxed
            .confinement(spec, h(), "p", &[], &[], true, way)
            .unwrap();
        assert!(
            confinement
                .read
                .iter()
                .any(|p| Some(p.as_path()) == notes.parent()),
            "{:?}",
            confinement.read
        );
    }
}

/// An agent working in a repository: its own sandbox file, its files folder
/// the repository. The harness writes the whole folder and reaches
/// the service's port, and no other, as the file says.
#[test]
fn an_agent_in_a_repository_is_sandboxed_as_its_file_says() {
    let sandbox = crate::sandbox_file::Sandbox::parse(
        "schema = 1\n[files]\nwrite = [\".\"]\n[internet]\nhosts = [\"pypi.org\"]\n\
         [localhost]\nports = [5432]\n[commands]\nallow = [\"sh\"]\n",
    )
    .unwrap();
    let files = PathBuf::from("/nonexistent/u/app");
    let text = sandbox.text("main").unwrap();
    let boxed = Boxed {
        name: "link".into(),
        waits: false,
        chosen: false,
        agent: "main".into(),
        identity: None,
        service: None,
        programs: None,
        profile: "main-link".into(),
        folders: Some(sandbox.folders()),
        stores: Vec::new(),
        teams: Default::default(),
        port: None,
        block: settings::PORT_BLOCK,
        dir: "/nonexistent/home/link".into(),
        folder: link_agent_contract::folder::Folder {
            home: files.clone(),
            agent: "/nonexistent/agent".into(),
            data: "/nonexistent/data".into(),
        },
        sandbox: true,
        ports: BTreeSet::new(),
        models: BTreeSet::new(),
        path: String::new(),
        net: "/nonexistent/net".into(),
        wires: None,
        spec: Spec::default(),
        proxied: Spec::default(),
    };
    let boxed = boxed.granted(&text, "");
    let at = ProxyAt {
        upstream: "direct".into(),
        dir: "/nonexistent/net/link".into(),
        ..ProxyAt::default()
    };
    let confinement = boxed
        .confinement(boxed.spec(true), h(), "p", &[], &[], true, Way::Proxy(at))
        .unwrap();
    assert!(
        confinement.write.contains(&files),
        "{:?}",
        confinement.write
    );
    assert!(!confinement.read.contains(&files));
    let Net::Proxied { proxy, ports } = &confinement.net else {
        panic!("{:?}", confinement.net)
    };
    assert_eq!(*ports, BTreeSet::from([5432]));
    assert!(proxy.pages().is_none() && !proxy.no_internet);
    assert_eq!(proxy.hosts, ["pypi.org"]);
    assert_eq!(sandbox.spec.internet.unwrap().hosts.unwrap(), ["pypi.org"]);
    // Its `[commands]` bind the harness as they bind its `run`: the
    // program Link starts, and those they name.
    let sh = link_harness_base::find_program("sh", crate::sandbox_file::PATH)
        .unwrap()
        .canonicalize()
        .unwrap();
    assert_eq!(
        confinement.commands,
        link_sandbox_client::Programs::Only(vec![sh, h().into()])
    );
}

#[test]
fn a_health_check_reaches_the_harness_on_the_loopback_alone() {
    let mut boxed = Boxed::for_tests().granted(
        "[network]\nmode = \"host\"\n[internet]\nhosts = [\"*\"]\n[localhost]\nports = \
         [\"*\"]\n[files]\nread = [\"~\"]\n[commands.macos]\ndeveloper_tools = true\n",
        "",
    );
    boxed.port = Some(20000);
    boxed.ports = BTreeSet::from([20000, 11434]);
    boxed.models = BTreeSet::from([11434]);
    boxed.wires = Some("/nonexistent/net".into());
    let health = health_confinement(&boxed, h(), &[PathBuf::from("/opt/lnk-h")]).unwrap();
    // Its own port, not the model's, and nothing that opens a network.
    assert_eq!(
        health.net,
        Net::Loopback {
            ports: BTreeSet::from([20000]),
            dir: PathBuf::from("/nonexistent/net/h-health")
        }
    );
    assert_eq!(health.read, [PathBuf::from("/opt/lnk-h")]);
    assert!(health.read_home);
    assert_eq!(health.developer_tools, cfg!(target_os = "macos"));
}

/// Each way the harness runs, its network: behind its proxy, its
/// ports and a local model's for inference only; on the network as it is,
/// the network
/// as it is, every port with localhost; without network, its ports
/// alone, on the loopback.
#[test]
fn its_network_is_one_mode_for_each_way_it_runs() {
    let mut boxed = Boxed::for_tests();
    boxed.ports = BTreeSet::from([20000, 11434]);
    boxed.models = BTreeSet::from([11434]);
    let at = || ProxyAt {
        upstream: "direct".into(),
        dir: "/nonexistent/net/h".into(),
        ..ProxyAt::default()
    };
    let proxied = |boxed: &Boxed| {
        boxed
            .confinement(boxed.spec(true), h(), "p", &[], &[], true, Way::Proxy(at()))
            .unwrap()
            .net
    };
    let unproxied = |boxed: &Boxed| {
        let (spec, way) = boxed.unproxied("p");
        boxed
            .confinement(spec, h(), "p", &[], &[], true, way)
            .unwrap()
            .net
    };
    let network = boxed.granted(
        "[internet]\nhosts = [\"*\"]\n[browser]\nhosts = [\"*\"]\n",
        "",
    );
    let Net::Proxied { proxy, ports } = proxied(&network) else {
        panic!()
    };
    assert_eq!(ports, BTreeSet::from([20000]));
    assert_eq!(proxy.models(), BTreeSet::from([11434]));
    assert!(proxy.pages().unwrap() == ["*"] && !proxy.no_internet);
    let mut lan = Boxed::for_tests().granted(
        "[network]\nmode = \"host\"\n[internet]\nhosts = [\"*\"]\n[localhost]\nports = \
         [\"*\"]\n",
        "",
    );
    lan.ports = BTreeSet::from([20000, 11434]);
    assert_eq!(
        unproxied(&lan),
        Net::Host {
            ports: BTreeSet::new(),
            localhost: true
        }
    );
    // Routed through an exit, the network as it is reaches nothing past
    // its proxy.
    assert!(matches!(proxied(&lan), Net::Proxied { proxy, .. } if proxy.lan.is_empty()));
    let mut offline = Boxed::for_tests().granted("", "");
    offline.ports = BTreeSet::from([20000, 11434]);
    offline.models = BTreeSet::from([11434]);
    // Without a proxy, a model's port isn't reached: nothing would
    // keep it to inference.
    assert_eq!(
        unproxied(&offline),
        Net::Loopback {
            ports: BTreeSet::from([20000]),
            dir: "/nonexistent/net/p".into()
        }
    );
    // Routed, it reaches no host it isn't granted: behind its proxy
    // for its model alone.
    assert!(matches!(proxied(&offline), Net::Proxied { proxy, .. } if proxy.no_internet));
    let nothing = Boxed::for_tests().granted("", "");
    assert_eq!(unproxied(&nothing), Net::Closed);
    // Its internet taken away, a tool, a machine of your network or a
    // page kept: a step with no proxy runs on the loopback, reaching
    // none of them, never refused.
    let mut kept = Boxed::for_tests().granted(
        "[tools]\nnames = [\"web\"]\n[lan]\nhosts = [\"nas.local\"]\n",
        "",
    );
    kept.ports = BTreeSet::from([20000]);
    assert_eq!(
        unproxied(&kept),
        Net::Loopback {
            ports: BTreeSet::from([20000]),
            dir: "/nonexistent/net/p".into()
        }
    );
}

/// A harness granted a toolchain whose programs on a Mac are the developer
/// tools' (git, as an outside harness's installer needs) runs them there,
/// as the sandbox's own `[commands] toolchains` promises: `/usr/bin/git`
/// is only their launcher, and without them `git --version` fails and an
/// installer reports the Command Line Tools missing. Elsewhere the grant
/// runs no developer tools.
#[test]
fn a_harness_granted_git_runs_the_developer_tools_on_a_mac() {
    let boxed = Boxed::for_tests().granted("[commands]\ntoolchains = [\"git\", \"shell\"]\n", "");
    let (spec, way) = boxed.unproxied("p");
    let confinement = boxed
        .confinement(spec, h(), "p", &[], &[], true, way)
        .unwrap();
    assert_eq!(confinement.developer_tools, cfg!(target_os = "macos"));
    let without = Boxed::for_tests().granted("[commands]\ntoolchains = [\"shell\"]\n", "");
    let (spec, way) = without.unproxied("p");
    let confinement = without
        .confinement(spec, h(), "p", &[], &[], true, way)
        .unwrap();
    assert!(!confinement.developer_tools);
}

/// A home and its `tmp` are made only this user's, one already there made
/// so again. The harness writes its home, so whatever else it left at
/// `tmp` goes, never followed, and the agent starts: the folder a link
/// named keeps its permissions and what's in it.
#[test]
fn a_homes_tmp_is_its_own_whatever_was_left_there() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| {
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    let open = std::fs::Permissions::from_mode(0o755);
    let root = link_test_kit::TempDir::new("home-tmp");
    let home = root.join("harnesses/h");
    let tmp = home.join("tmp");
    make_home(&home).unwrap();
    std::fs::set_permissions(&tmp, open.clone()).unwrap();
    make_home(&home).unwrap();
    assert_eq!((mode(&home), mode(&tmp)), (0o700, 0o700));

    let yours = root.join("yours");
    std::fs::create_dir(&yours).unwrap();
    std::fs::write(yours.join("kept"), "yours").unwrap();
    std::fs::set_permissions(&yours, open).unwrap();
    let left: [(&str, &dyn Fn()); 4] = [
        ("a link to a folder", &|| {
            std::os::unix::fs::symlink(&yours, &tmp).unwrap()
        }),
        ("a link to nothing", &|| {
            std::os::unix::fs::symlink(root.join("nowhere"), &tmp).unwrap()
        }),
        ("a file", &|| std::fs::write(&tmp, "x").unwrap()),
        ("a folder with no permissions", &|| {
            std::fs::create_dir(&tmp).unwrap();
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o000)).unwrap();
        }),
    ];
    for (what, leave) in left {
        match std::fs::symlink_metadata(&tmp).unwrap().is_dir() {
            true => std::fs::remove_dir(&tmp).unwrap(),
            false => std::fs::remove_file(&tmp).unwrap(),
        }
        leave();
        make_home(&home).unwrap_or_else(|err| panic!("{what}: {err:#}"));
        assert!(std::fs::symlink_metadata(&tmp).unwrap().is_dir(), "{what}");
        assert_eq!(mode(&tmp), 0o700, "{what}");
        assert_eq!(mode(&yours), 0o755, "{what}");
        assert!(yours.join("kept").exists(), "{what}");
    }
    assert!(!root.join("nowhere").exists());
}

/// Its programs are told which sandbox is around the agent, both ways, so
/// none takes it from a file the agent may write.
#[test]
fn its_programs_are_told_which_sandbox_is_around_it() {
    for (sandbox, by) in [(true, "link"), (false, "harness")] {
        let boxed = Boxed {
            sandbox,
            ..Boxed::for_tests()
        };
        assert_eq!(boxed.env()["LNK_SANDBOXED_BY"], by);
    }
}
