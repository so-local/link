//! Whether a harness as its maker ships it, installed for real, sends a
//! turn to the address it's given, for each provider it's given one of.
//! A harness that doesn't recognize an address can leave it for its
//! provider's own without a word, which no stand-in harness shows.

use super::*;
use link_harness_contract::models::route;

/// The variable naming a home for this check alone, where the harness is
/// installed, configured and spoken to. One already installed there is
/// kept.
pub const INSTALLED: &str = "LNK_TEST_HARNESS_HOME";

/// The providers a hosted model's address is handed for.
const HOSTED: &[&str] = &["anthropic", "openai", "openrouter"];

/// What the model here says, and nothing else does.
const HEARD: &str = "heard-at-the-address";

/// The model as Link hands it, and the path every request must be under.
struct Handed {
    model: Model,
    under: String,
}

/// `provider`'s model as Link hands it, its proxy on `port`: at the
/// provider's route, or, with `gateway`, at the route of an address of
/// its own.
fn hosted(provider: &str, port: u16, gateway: bool) -> anyhow::Result<Handed> {
    let under = match gateway {
        false => route::HOSTED,
        true => route::HOSTED_AT,
    };
    let url = route::url(provider, port).context("no address for the provider")?;
    Ok(Handed {
        model: Model {
            provider: provider.into(),
            name: Some(MODEL.into()),
            base_url: Some(url.replacen(route::HOSTED, under, 1)),
            api_key: "conformance-model-key".to_string().into(),
            ..Model::default()
        },
        under: format!("{under}/"),
    })
}

impl Check {
    /// Panics, naming the provider, unless a turn of the real harness, in
    /// the home [`INSTALLED`] names, reaches the address it's handed for
    /// each provider. Skips where the variable isn't set.
    pub fn reaches_its_model(self) {
        let Some(home) = std::env::var_os(INSTALLED).map(PathBuf::from) else {
            link_test_kit::gate::lacks(
                "an installed harness",
                format!("{INSTALLED} isn't set"),
                None,
            );
            return;
        };
        let adapter = self.adapter.clone();
        if let Err(err) = self.try_reaches(home) {
            panic!("{}: {err:#}", adapter.display());
        }
    }

    fn try_reaches(self, home: PathBuf) -> anyhow::Result<()> {
        let mut kit = Kit::new(self)?;
        kit.home = home;
        kit.run("install", None)?;
        let stand_in = link_model_stand_in::StandIn::new(link_model_stand_in::Script {
            otherwise: HEARD.into(),
            ..Default::default()
        })?;
        let model = stand_in.listen(0)?;
        let mut handed = vec![Handed {
            model: Model {
                provider: kit.provider.clone(),
                name: Some(MODEL.into()),
                base_url: Some(model.url()),
                ..Model::default()
            },
            under: "/".into(),
        }];
        for provider in HOSTED {
            for gateway in [false, true] {
                handed.push(hosted(provider, model.port(), gateway)?);
            }
        }
        let mut lost = Vec::new();
        for Handed { model, under } in handed {
            let what = format!("{} at {under}", model.provider);
            let before = stand_in.asked().len();
            let turn = kit.a_turn(model).with_context(|| what.clone());
            let paths: Vec<String> = stand_in.asked()[before..]
                .iter()
                .filter(|asked| asked.method == "POST")
                .map(|asked| asked.path.clone())
                .collect();
            let reached = !paths.is_empty() && paths.iter().all(|path| path.starts_with(&under));
            match turn {
                Ok(said) if said.contains(HEARD) && reached => {
                    println!("{what}: {} requests", paths.len());
                }
                said => lost.push(format!("{what}: said {said:?}, asked {paths:?}")),
            }
        }
        ensure!(
            lost.is_empty(),
            "a turn didn't reach the address it was handed:\n{}\n{}",
            lost.join("\n"),
            kit.log()
        );
        Ok(())
    }
}

impl Kit {
    /// One turn of the harness, configured for `model`: what it said.
    fn a_turn(&self, model: Model) -> anyhow::Result<String> {
        let mut settings: Settings = serde_json::from_str(&self.settings(true))?;
        let thread = format!("conformance:{}", random());
        settings.model = model;
        self.run("configure", Some(&serde_json::to_string(&settings)?))?;
        let launch: Launch = serde_json::from_str(&self.run("command", None)?)
            .context("command didn't print a Launch")?;
        let mut running = self.launch(&launch)?;
        self.wait_healthy(&launch)?;
        let url = self.endpoint()?.context("it has no endpoint")?;
        let said = self.runtime.block_on(say(
            &url,
            Saying {
                agent: Some(AGENT),
                key: Some(KEY),
                thread: &thread,
                text: "Hello",
                ..Saying::default()
            },
        ))?;
        running.close()?;
        ensure!(said.ok(), "it answered {}: {}", said.status, said.text);
        Ok(said.text)
    }
}
