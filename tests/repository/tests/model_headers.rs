//! Each header a harness sends with a model's request is passed on, or left
//! out on purpose, at the version of the harness Link pins.

use std::collections::BTreeMap;
use std::path::Path;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Harness {
    version: String,
    /// By the provider asked.
    sends: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    left_out: Vec<String>,
    /// By the provider that isn't sent it, though another is.
    #[serde(default)]
    left_out_at: BTreeMap<String, Vec<String>>,
}

#[derive(serde::Deserialize)]
struct Fields {
    headers: BTreeMap<String, Vec<String>>,
}

impl Fields {
    fn pass(&self, provider: &str, name: &str) -> bool {
        ["all", provider]
            .iter()
            .flat_map(|of| &self.headers[*of])
            .any(|listed| match listed.strip_suffix('*') {
                Some(start) => name.starts_with(start),
                None => listed == name,
            })
    }
}

/// The version Link pins of `harness`, whose folder is `folder`.
fn pinned(folder: &Path, harness: &str) -> String {
    let text = std::fs::read_to_string(folder.join("externals.json")).unwrap();
    let pins: serde_json::Value = serde_json::from_str(&text).unwrap();
    pins[harness]["version"].as_str().unwrap().to_string()
}

#[test]
fn every_header_a_harness_sends_is_passed_or_left_out_on_purpose() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read: BTreeMap<String, Harness> =
        toml::from_str(include_str!("../model-headers.toml")).unwrap();
    let fields = root.join("modules/agents/model/src/bridge/hosted/fields.toml");
    let fields: Fields = toml::from_str(&std::fs::read_to_string(fields).unwrap()).unwrap();
    let mut wrong = Vec::new();
    for folder in std::fs::read_dir(root.join("interop/agents/harnesses")).unwrap() {
        let folder = folder.unwrap().path();
        if !folder.join("externals.json").exists() {
            continue;
        }
        let harness = folder.file_name().unwrap().to_str().unwrap();
        let version = pinned(&folder, harness);
        let Some(read) = read.get(harness) else {
            wrong.push(format!("{harness}: read the headers it sends"));
            continue;
        };
        if read.version != version {
            wrong.push(format!(
                "{harness}: {version} is pinned, and its headers were read at {}: read them again",
                read.version
            ));
        }
        for (provider, sends) in &read.sends {
            for name in sends.iter().filter(|name| !fields.pass(provider, name)) {
                wrong.push(format!(
                    "{harness}: {name} is dropped on its way to {provider}"
                ));
            }
            for name in read
                .left_out
                .iter()
                .chain(read.left_out_at.get(provider).into_iter().flatten())
                .filter(|name| fields.pass(provider, name))
            {
                wrong.push(format!("{harness}: {name} passes to {provider}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
