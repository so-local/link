//! A start under `zero_retention` says once which providers its harness
//! could reach with a login of its own, past Link's proxy.

use link_harness_contract::harness::Contract;
use link_test_kit::{TempDir, env};

struct Scenario {
    root: TempDir,
}

impl Scenario {
    /// A harness whose adapter answers `logins` with the shell `answer`,
    /// or, for none, doesn't answer that question.
    fn new(answer: Option<&str>) -> Self {
        let root = TempDir::new("logins");
        let contract = serde_json::to_string(&Contract {
            logins: answer.is_some(),
            ..Contract::new(true)
        })
        .unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        link_test_kit::write_program(
            &root.join("bin/lnk-fake"),
            format!(
                "#!/bin/sh\ncase \"$1\" in\n\
                 contract) echo '{contract}' ;;\n\
                 logins) echo \"$2\" >> '{asked}'; {answer} ;;\n\
                 configure) cat > /dev/null ;;\n\
                 command) echo '{{\"argv\":[\"/bin/sh\",\"-c\",\"true\"]}}' ;;\n\
                 traces|connections) echo '[]' ;;\n\
                 esac\n",
                asked = root.join("asked").display(),
                answer = answer.unwrap_or("true"),
            ),
        )
        .unwrap();
        // Its proxy is wrapped by the real sandbox module.
        link_test_kit::write_core(
            &root.join("lnk"),
            format!(
                "#!/bin/sh\n[ \"$1\" = sandbox ] && shift && exec '{}' \"$@\"\nprintf '[]\\n'\n",
                crate::common::sandbox_module().display()
            ),
        )
        .unwrap();
        let home = &*root;
        crate::common::write_agent(
            home,
            "main",
            "harness = \"fake\"\n[model]\nprovider = \"anthropic\"\nname = \"test-model\"\n\
             api_key = \"sk-ant-test-key\"\n",
        );
        Self { root }
    }

    fn rule(&self, filter: &str) {
        let path = link_files::layout::Hidden::ModelPolicy.in_home(&self.root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("schema = 1\n[filter]\n{filter}\n")).unwrap();
    }

    /// What a start says, which it does all the same.
    fn start(&self, more: &[&str]) -> String {
        let out = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.root)
            .args(["start", "--no-sandbox"])
            .args(more)
            .env("LNK_EXE", self.root.join("lnk"))
            .env("LNK_SERVICES", "off")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.join("bin").display()),
            )
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.status.success(), "{said}");
        // However wide the terminal it wrapped for.
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The homes `logins` was asked about.
    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("asked"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.join(".lnk/data/agents/main/logs/fake.log"))
            .unwrap_or_default()
    }
}

const ZERO: &str = "data = \"zero_retention\"";
const BOTH: &str = r#"echo '{"providers":["anthropic","openai"]}'"#;

#[test]
fn a_login_of_the_harnesss_own_is_said_once_and_the_agent_starts() {
    let agent = Scenario::new(Some(BOTH));
    agent.rule(ZERO);
    let said = agent.start(&[]);
    assert_eq!(
        said.matches("keeps a login of its own").count(),
        1,
        "{said}"
    );
    assert!(
        said.contains("fake keeps a login of its own for anthropic and openai."),
        "{said}"
    );
    assert!(said.contains("straight to the provider"), "{said}");
    assert!(said.contains("openrouter/<maker>/<model>"), "{said}");
    // Of its home, where its login would be.
    let home = agent.root.join(".lnk/data/agents/main/harnesses/fake");
    assert_eq!(agent.asked(), [home.display().to_string()]);
    let log = agent.log();
    assert_eq!(log.matches("keeps a login of its own").count(), 1, "{log}");
}

/// The adapter isn't even run under another rule, and a provider whose
/// agreement the owner confirmed isn't named.
#[test]
fn nothing_is_said_under_another_rule_or_of_a_confirmed_provider() {
    let agent = Scenario::new(Some(BOTH));
    // No policy of the owner's: Link's own rule, no_training.
    let said = agent.start(&[]);
    assert!(!said.contains("login of its own"), "{said}");
    for rule in ["no_training", "training_allowed"] {
        agent.rule(&format!("data = \"{rule}\""));
        let said = agent.start(&[]);
        assert!(!said.contains("login of its own"), "{rule}: {said}");
    }
    assert!(agent.asked().is_empty(), "{:?}", agent.asked());
    agent.rule(&format!(
        "{ZERO}\nzero_retention_agreements = [\"anthropic\"]"
    ));
    let said = agent.start(&[]);
    assert!(said.contains("a login of its own for openai."), "{said}");
    agent.rule(&format!(
        "{ZERO}\nzero_retention_agreements = [\"anthropic\", \"openai\"]"
    ));
    let said = agent.start(&[]);
    assert!(!said.contains("login of its own"), "{said}");
}

/// OpenRouter keeps the rule by what Link puts in each request, which a
/// login of the harness's own doesn't carry.
#[test]
fn an_openrouter_login_of_its_own_is_said() {
    let agent = Scenario::new(Some(r#"echo '{"providers":["openrouter"]}'"#));
    agent.rule(ZERO);
    let said = agent.start(&[]);
    assert!(said.contains("its own for openrouter."), "{said}");
}

#[test]
fn a_harness_with_no_login_says_nothing() {
    let agent = Scenario::new(Some(r#"echo '{"providers":[]}'"#));
    agent.rule(ZERO);
    let said = agent.start(&[]);
    assert!(!said.contains("login of its own"), "{said}");
    assert_eq!(agent.asked().len(), 1);
    assert!(!agent.log().contains("login of its own"));
}

/// An adapter that fails, answers something else or was never asked is
/// said and logged as unknown, never taken as none; nothing it printed in
/// its answer is repeated.
#[test]
fn an_answer_link_cannot_read_is_said_as_unknown() {
    for answer in [
        Some("echo 'its store is locked' >&2; exit 1"),
        Some(r#"echo '{"providers":["sk-ant-SECRET"]}'"#),
        Some("true"),
        None,
    ] {
        let agent = Scenario::new(answer);
        agent.rule(ZERO);
        let said = agent.start(&[]);
        let unknown = "Link couldn't tell whether fake keeps a login of its own.";
        assert_eq!(said.matches(unknown).count(), 1, "{answer:?}: {said}");
        let log = agent.log();
        assert!(log.contains(unknown), "{answer:?}: {log}");
        assert!(!said.contains("SECRET") && !log.contains("SECRET"));
        if answer.is_some_and(|a| a.contains("locked")) {
            assert!(said.contains("its store is locked"), "{said}");
        }
        assert_eq!(agent.asked().len(), usize::from(answer.is_some()));
    }
}

#[test]
fn a_start_in_a_terminal_says_it_there() {
    let agent = Scenario::new(Some(BOTH));
    agent.rule(ZERO);
    let said = agent.start(&["--foreground"]);
    assert_eq!(
        said.matches("keeps a login of its own").count(),
        1,
        "{said}"
    );
}
