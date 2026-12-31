//! rclone's own setup of a storage type, its questions asked by Link one
//! at a time: rclone would show what's typed for a key or an account, and
//! then the settings it wrote. rclone still says what to ask and in what
//! order, signs in where the type has a sign-in, and writes the settings.

use super::*;
use crate::constants::UNMARKED_SECRETS;

/// A question of rclone's setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// What it's asked as: `hard_delete: Permanently delete files ...`.
    pub prompt: String,
    /// The rest of what rclone says of it, a line each.
    pub about: Vec<String>,
    /// Values rclone suggests, each with what it says of it.
    pub suggested: Vec<(String, String)>,
    pub asks: Asks,
    /// Why rclone didn't take the answer before.
    pub refused: Option<String>,
}

/// How a [`Setting`] is asked, and what Enter alone means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// Typed unseen; `optional` where Enter alone keeps rclone's default.
    Hidden { optional: bool },
    /// Yes or no, answered `true` or `false`.
    YesNo { default: bool },
    /// One of the suggested values, by its place there.
    OneOf { default: Option<usize> },
    /// Any text, with rclone's default; None where one is needed.
    Text { default: Option<String> },
}

/// Asks a person a [`Setting`]: the answer, empty where Enter kept
/// rclone's default.
pub type Asker<'a> = &'a mut dyn FnMut(&Setting) -> anyhow::Result<Secret>;

/// Where rclone's setup is, as it says with `--non-interactive`. Its
/// options hold more than is read here.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Step {
    /// Empty once it's done.
    state: String,
    option: Option<Opt>,
    /// Why the last answer wasn't taken.
    error: String,
    /// What to go on with where nothing is asked.
    result: Secret,
}

#[derive(serde::Deserialize, Default, Clone)]
#[serde(rename_all = "PascalCase", default)]
struct Opt {
    name: String,
    help: String,
    /// The default, or the value it has.
    default_str: String,
    required: bool,
    is_password: bool,
    sensitive: bool,
    exclusive: bool,
    r#type: String,
    examples: Option<Vec<Example>>,
}

#[derive(serde::Deserialize, Default, Clone)]
#[serde(rename_all = "PascalCase", default)]
struct Example {
    value: String,
    help: String,
}

/// What a state of rclone's that asks for a type's own settings starts
/// with; any other is a step of its sign-in.
const SETTINGS: &str = "*all";

impl Opt {
    /// Whether what's typed is shown nowhere: rclone marks a type's
    /// settings, less [`UNMARKED_SECRETS`], but not what a step of its sign-in asks for, which may be
    /// a token, a code or a client's secret.
    fn hidden(&self, state: &str) -> bool {
        let marked =
            self.is_password || self.sensitive || UNMARKED_SECRETS.contains(&self.name.as_str());
        let chosen = self.r#type == "bool" || self.exclusive;
        marked || (!state.starts_with(SETTINGS) && !chosen)
    }

    /// The question as it's asked in `state`.
    fn setting(&self, state: &str, refused: &str) -> Setting {
        let setting = state.starts_with(SETTINGS) && !self.name.starts_with("config_");
        let mut about: Vec<&str> = self.help.trim().lines().map(str::trim_end).collect();
        // Its first line, unless a step's explanation runs on from there:
        // then what to do is its last.
        let whole = |line: &str| line.ends_with(['.', '?', '!', ':']);
        let at = match about.first() {
            Some(first) if !setting && !whole(first) => about.len() - 1,
            _ => 0,
        };
        let says = match about.is_empty() {
            true => "",
            false => about.remove(at),
        };
        let prompt = match (setting, says) {
            (_, "") => self.name.clone(),
            (true, says) => format!("{}: {says}", self.name),
            (false, says) => says.to_string(),
        };
        let yes_no = self.r#type == "bool";
        let suggested: Vec<(String, String)> = self
            .examples
            .iter()
            .flatten()
            .filter(|_| !yes_no)
            .map(|e| {
                let help = e.help.lines().next().unwrap_or_default();
                (e.value.clone(), help.to_string())
            })
            .collect();
        let needed = self.required && self.default_str.is_empty();
        let asks = if self.hidden(state) {
            Asks::Hidden { optional: !needed }
        } else if yes_no {
            Asks::YesNo {
                default: self.default_str == "true",
            }
        } else if self.exclusive && !suggested.is_empty() {
            Asks::OneOf {
                default: suggested.iter().position(|(v, _)| *v == self.default_str),
            }
        } else {
            Asks::Text {
                default: (!needed).then(|| self.default_str.clone()),
            }
        };
        Setting {
            prompt,
            about: about
                .iter()
                .skip_while(|line| line.is_empty())
                .map(ToString::to_string)
                .collect(),
            suggested,
            asks,
            refused: (!refused.is_empty()).then(|| refused.trim().to_string()),
        }
    }
}

/// What starts rclone's command for a sign-in on another computer.
const ELSEWHERE: &str = "rclone authorize ";

/// `help`, which says to run [`ELSEWHERE`]'s command, with no secret in it:
/// rclone puts every setting given in its last word, encoded for anyone to
/// read back. It's left empty, which has rclone answer as it would, and
/// each setting `given` goes there in the variable rclone reads it from.
fn signs_in_elsewhere(help: &str, provider: &config::Provider, given: &[String]) -> String {
    let mut lines = Vec::new();
    for line in help.lines() {
        let holds = line
            .trim()
            .strip_prefix(ELSEWHERE)
            .and_then(|words| words.strip_prefix('"')?.split_once('"'))
            .is_some_and(|(_, settings)| !settings.trim().is_empty());
        if !holds {
            lines.push(line.to_string());
            continue;
        }
        let variables: Vec<String> = given.iter().map(|name| provider.variable(name)).collect();
        lines.extend([
            format!("\t{ELSEWHERE}\"{}\" \"\"", provider.name),
            String::new(),
            format!(
                "Before you run it, give it there what you gave here, in these variables: {}.",
                variables.join(", ")
            ),
        ]);
    }
    lines.join("\n")
}

impl Rclone {
    /// Runs rclone's setup for `name`, of rclone type `kind`, in this
    /// terminal: `settings` as given, a browser sign-in where the type has
    /// one, and what's left asked with `ask`, where there's someone to.
    pub fn create_interactive(
        &self,
        name: &str,
        kind: &str,
        settings: &[(&str, &str)],
        ask: Option<Asker>,
    ) -> anyhow::Result<()> {
        let given: Vec<String> = settings
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let mut args = vec!["config", "create", name, kind];
        args.extend(given.iter().map(String::as_str));
        let Some(ask) = ask else {
            // Else it prints the settings it wrote, a sign-in's token too.
            args.push("--no-output");
            let status = self.set_up(&args)?;
            ensure!(status.success(), "setting up {name} didn't finish");
            return Ok(());
        };
        args.extend(STEPS);
        self.set_up_with(|copy| {
            let mut step = self.step(copy, name, &args, None)?;
            let mut last: Option<(String, Opt)> = None;
            // The settings given, on the command line or as answers.
            let mut gave: Vec<String> = settings.iter().map(|(key, _)| key.to_string()).collect();
            while !step.state.is_empty() {
                // An answer refused with no new question is asked again.
                let asked = step.option.take().or_else(|| {
                    last.take()
                        .filter(|(state, _)| *state == step.state && !step.error.is_empty())
                        .map(|(_, option)| option)
                });
                let asked = match asked {
                    Some(mut option) if option.help.contains(ELSEWHERE) => {
                        let providers = self.providers()?;
                        let provider = providers
                            .iter()
                            .find(|p| p.name == kind)
                            .within(format!("rclone doesn't list {kind}"))?;
                        option.help = signs_in_elsewhere(&option.help, provider, &gave);
                        Some(option)
                    }
                    asked => asked,
                };
                let answer = match &asked {
                    None => std::mem::take(&mut step.result),
                    // Given already, unless rclone refused what was given.
                    Some(option)
                        if step.error.is_empty()
                            && settings.iter().any(|(key, _)| *key == option.name) =>
                    {
                        Secret::new(option.default_str.clone())
                    }
                    Some(option) => {
                        let answer = ask(&option.setting(&step.state, &step.error))?;
                        match answer.is_empty() {
                            true => Secret::new(option.default_str.clone()),
                            // rclone takes a password only as it keeps one.
                            false if option.is_password => self.obscure(answer.expose())?.into(),
                            false => answer,
                        }
                    }
                };
                if let Some(option) = &asked
                    && step.state.starts_with(SETTINGS)
                    && !answer.is_empty()
                    && *answer.expose() != option.default_str
                    && !gave.contains(&option.name)
                {
                    gave.push(option.name.clone());
                }
                let args = [&["config", "update", name, "--continue"][..], &STEPS].concat();
                let mut next = self.step(copy, name, &args, Some((&step.state, &answer)))?;
                if !answer.is_empty() {
                    next.error = next.error.replace(answer.expose(), "***");
                }
                // One said with no question is said with the next.
                if asked.is_none() && next.error.is_empty() {
                    next.error = std::mem::take(&mut step.error);
                }
                last = asked.map(|option| (std::mem::take(&mut step.state), option));
                step = next;
            }
            ensure!(
                step.error.is_empty(),
                "setting up {name} didn't finish: {}",
                link_format::clean(step.error.trim())
            );
            Ok(())
        })
    }

    /// One step of `name`'s setup in config file `copy`, given `answer` to
    /// the state it answers.
    /// What rclone says along the way, such as the address to sign in at,
    /// goes to the terminal.
    fn step(
        &self,
        copy: &Path,
        name: &str,
        args: &[&str],
        answer: Option<(&str, &Secret)>,
    ) -> anyhow::Result<Step> {
        let mut command = self.command_on(args, Some(copy), None)?;
        if let Some((state, answer)) = answer {
            // `--state` and `--result`, whose values every user here could
            // read: a sign-in's state may hold an answer too.
            let state = Secret::from(state.to_string());
            link_secretive::process::give(&mut command, "RCLONE_STATE", &state);
            link_secretive::process::give(&mut command, "RCLONE_RESULT", answer);
        }
        let output = command
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()
            .within("running rclone")?;
        ensure!(output.status.success(), "setting up {name} didn't finish");
        let printed = Secret::new(output.stdout);
        serde_json::from_slice(printed.expose()).within("reading what rclone's setup asks")
    }
}

/// The flags of each step: every setting asked, one a run, as JSON.
const STEPS: [&str; 2] = ["--all", "--non-interactive"];

#[cfg(test)]
mod tests {
    use super::*;

    fn option(json: serde_json::Value) -> Opt {
        serde_json::from_value(json).unwrap()
    }

    /// What rclone marks is typed unseen, and so is what a sign-in's step
    /// asks for, which it doesn't mark; a choice or a yes or no is shown.
    #[test]
    fn a_secret_and_a_sign_ins_answer_are_hidden() {
        let hidden =
            |state: &str, json| matches!(option(json).setting(state, "").asks, Asks::Hidden { .. });
        let all = "*all-set,0,false";
        let oauth = "*oauth-authorize,teamdrive,oauth,";
        for marked in ["IsPassword", "Sensitive"] {
            assert!(hidden(
                all,
                serde_json::json!({"Name": "key", marked: true})
            ));
        }
        assert!(!hidden(all, serde_json::json!({"Name": "host"})));
        assert!(hidden(oauth, serde_json::json!({"Name": "config_token"})));
        let local = serde_json::json!({"Name": "config_is_local", "Type": "bool"});
        assert!(!hidden(oauth, local));
    }

    /// What a type's setting holds a secret in, rclone marks or not.
    #[test]
    fn a_secret_rclone_doesnt_mark_is_hidden() {
        let asks = |name: &str| {
            option(serde_json::json!({"Name": name}))
                .setting("*all", "")
                .asks
        };
        for name in ["headers", "ibm_api_key", "sse_customer_key"] {
            assert_eq!(asks(name), Asks::Hidden { optional: true }, "{name}");
        }
        assert!(matches!(asks("vendor"), Asks::Text { .. }));
    }

    /// Signing in on another computer: rclone's command for it holds every
    /// setting given, so Link's holds none, and names the variables they go
    /// in there.
    #[test]
    fn a_sign_in_elsewhere_shows_no_secret() {
        let dir = link_test_kit::TempDir::new("rclone-setup-elsewhere");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            r#"#!/bin/sh
says() { printf '%s\n' "$1"; }
case "$*" in
  *" providers"*) says '[{"Name": "google photos", "Prefix": "gphotos", "Options": []}]' ;;
  *" create "*) says '{"State": "*all-set,0,false", "Option": {"Name": "client_secret", "Sensitive": true}}' ;;
  *)
    case "$RCLONE_STATE" in
      "*all-set,0,false") says '{"State": "*all-set,1,false", "Option": {"Name": "client_id"}}' ;;
      "*all-set,1,false") says '{"State": "*oauth-authorize,,", "Option": {"Name": "config_token", "Help": "You will need rclone\n\nExecute this:\n\n\trclone authorize \"google photos\" \"eyJhbGw\"\n\nThen paste the result.\n"}}' ;;
      *) says '{"State": ""}' ;;
    esac ;;
esac
"#,
        )
        .unwrap();
        std::fs::write(crate::rclone::config_in(&dir), "").unwrap();
        let mut asked = Vec::new();
        Rclone::with(program, &dir)
            .unwrap()
            .create_interactive(
                "mine",
                "google photos",
                &[("auth_url", "https://sign.example")],
                Some(&mut |setting: &Setting| {
                    asked.push(setting.clone());
                    let kept = setting.prompt.starts_with("client_id");
                    let answer = if kept { "" } else { "made-up" };
                    Ok(Secret::from(answer.to_string()))
                }),
            )
            .unwrap();
        let paste = asked.last().unwrap();
        let about = paste.about.join("\n");
        assert!(
            about.contains("rclone authorize \"google photos\" \"\""),
            "{about}"
        );
        assert!(!about.contains("eyJ"), "{about}");
        // Those given, not one left at its default.
        assert!(
            about.contains("variables: RCLONE_GPHOTOS_AUTH_URL, RCLONE_GPHOTOS_CLIENT_SECRET."),
            "{about}"
        );
        assert_eq!(paste.prompt, "Then paste the result.");
        assert_eq!(paste.asks, Asks::Hidden { optional: true });
    }

    /// A setting given on the command line isn't asked for, unless rclone
    /// refuses it: then it's asked for, saying why.
    #[test]
    fn a_given_setting_rclone_refuses_is_asked_for() {
        let dir = link_test_kit::TempDir::new("rclone-setup-refused");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            r#"#!/bin/sh
asks() { echo "{\"State\": \"*all-set,0,false\", \"Option\": {\"Name\": \"port\", \"DefaultStr\": \"x\"}, \"Error\": \"$1\"}"; }
case "$*" in *" create "*) asks "" ;; *)
  case "$RCLONE_STATE=$RCLONE_RESULT" in
    "*all-set,0,false=22") echo '{"State": ""}' ;;
    *) asks "not a number" ;;
  esac
esac
"#,
        )
        .unwrap();
        std::fs::write(crate::rclone::config_in(&dir), "").unwrap();
        let mut refused = Vec::new();
        Rclone::with(program, &dir)
            .unwrap()
            .create_interactive(
                "nas",
                "sftp",
                &[("port", "x")],
                Some(&mut |setting: &Setting| {
                    refused.push(setting.refused.clone());
                    assert!(refused.len() < 3, "{refused:?}");
                    Ok(Secret::from("22".to_string()))
                }),
            )
            .unwrap();
        assert_eq!(refused, [Some("not a number".to_string())]);
    }

    /// Enter alone answers only where rclone has a default or needs none.
    #[test]
    fn a_setting_is_asked_as_rclone_would() {
        let state = "*all-set,1,false";
        let asked = |json| option(json).setting(state, "");
        let key = asked(serde_json::json!({
            "Name": "key", "Help": "Application Key.\n\nMore of it.", "Required": true,
            "Sensitive": true
        }));
        assert_eq!(key.prompt, "key: Application Key.");
        assert_eq!(key.about, ["More of it."]);
        assert_eq!(key.asks, Asks::Hidden { optional: false });
        let token = option(serde_json::json!({
            "Name": "config_token",
            "Help": "For this to work, you will need rclone on a machine\nwith a browser.\nThen paste the result."
        }));
        let token = token.setting("*oauth-authorize", "");
        assert_eq!(token.prompt, "Then paste the result.");
        assert_eq!(token.about.len(), 2);
        let tier = asked(serde_json::json!({
            "Name": "tier", "DefaultStr": "b", "Exclusive": true,
            "Examples": [{"Value": "a", "Help": "one"}, {"Value": "b", "Help": "two"}]
        }));
        assert_eq!(tier.asks, Asks::OneOf { default: Some(1) });
        let port = asked(serde_json::json!({"Name": "port", "DefaultStr": "22"}));
        let default = Some("22".to_string());
        assert_eq!(port.asks, Asks::Text { default });
        let url = asked(serde_json::json!({"Name": "url", "Required": true}));
        assert_eq!(url.asks, Asks::Text { default: None });
    }
}
