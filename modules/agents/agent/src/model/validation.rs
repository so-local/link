//! Validate the selected provider ID before saving settings or restarting.
use link_format::{Exit, Name, Report, Sentence, WithinExt, sentence};
use link_harness_contract::harness::Model;
use link_model_contract::{chat::client, selection};

/// An explicit selection needs no spec read. Bare provider selections use
/// the same snapshot supplied to first-run prompts and harness naming.
pub(super) fn name(
    model: &Model,
    spec: Option<&link_agent_spec::Resolved>,
) -> Result<Option<String>, Report> {
    if model.name.is_some() {
        return Ok(model.name.clone());
    }
    Ok(link_agent::settings::Settings::model_name(
        model,
        spec.within("the effective spec is needed to name an unpinned model")?,
    ))
}

pub(super) async fn selected(
    model: &Model,
    spec: Option<&link_agent_spec::Resolved>,
) -> Result<(), Report> {
    // An address set by hand names its models itself.
    if model.is_local() || link_agent::settings::unkeyed(model) {
        return Ok(());
    }
    let name = name(model, spec)?.unwrap_or_default();
    selection::name(&name).map_err(|why| Report::error(Sentence::adopt(&why)).exit(Exit::Usage))?;
    // Built-in provider IDs are already known to exist. Only IDs newer than
    // this catalogue need discovery; facts alone never prove account access.
    if link_model_contract::link().model.contains_key(&name) {
        return Ok(());
    }
    link_fetch::install_crypto_provider();
    let keyed = client::keyed().within("making the client that checks a model with its key")?;
    let offered = client::listed(
        &keyed,
        &client::Model {
            provider: model.provider.clone(),
            name: Some(name.clone()),
            base_url: model.base_url.clone(),
            api_key: model.api_key.duplicate(),
            names_requests: model.names_requests,
        },
    )
    .await
    .map_err(|why| {
        Report::error(sentence!(
            "Couldn't verify {} with its provider.",
            Name::new("model", &name)
        ))
        .why(Sentence::adopt(&format!("{why:#}")))
    })?;
    selection::offered(&name, &offered)
        .map_err(|why| Report::error(Sentence::adopt(&why)).exit(Exit::Usage))
}

/// The host of `address` when it's a machine of your network that `agent`'s
/// sandbox doesn't list (`[lan] hosts`), which its proxy then refuses: an
/// address only a network of your own has, or a name only it answers.
pub(super) fn behind_the_wall(agent: &str, address: &str) -> anyhow::Result<Option<String>> {
    let Some((host, carrier)) = yours(address) else {
        return Ok(None);
    };
    let listed = link_agent::sandbox_file::load(agent)?
        .spec
        .on(link_sandbox_contract::spec::Os::here())
        .unwrap_or_default()
        .lan
        .and_then(|lan| lan.hosts)
        .unwrap_or_default();
    Ok((!granted(&listed, &host, carrier)).then_some(host))
}

/// The host of `address` when it's on a network of yours, which a sandbox
/// reaches only by name, and whether it's 100.64/10 (Tailscale's).
fn yours(address: &str) -> Option<(String, bool)> {
    let url = reqwest::Url::parse(address).ok()?;
    let host = url
        .host_str()?
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    let carrier = holds("100.64.0.0/10", &host);
    let yours = match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_private() || carrier,
        Ok(std::net::IpAddr::V6(v6)) => v6.is_unique_local(),
        Err(_) => {
            [".local", ".lan", ".home.arpa"]
                .iter()
                .any(|end| host.ends_with(end))
                || !host.contains('.')
        }
    };
    yours.then_some((host, carrier))
}

/// Whether `[lan] hosts` as `listed` opens `host`. A 100.64/10 address
/// (`carrier`) is opened by its exact name alone, as the proxy has it.
fn granted(listed: &[String], host: &str, carrier: bool) -> bool {
    listed.iter().any(|entry| {
        entry.eq_ignore_ascii_case(host) || (!carrier && (entry == "*" || holds(entry, host)))
    })
}

/// Whether `range`, as `192.168.1.0/24`, holds the address `host`.
fn holds(range: &str, host: &str) -> bool {
    let Some((base, bits)) = range.split_once('/') else {
        return false;
    };
    let (Ok(base), Ok(host), Ok(bits)) = (
        base.parse::<std::net::Ipv4Addr>(),
        host.parse::<std::net::Ipv4Addr>(),
        bits.parse::<u32>(),
    ) else {
        return false;
    };
    let mask = u32::MAX.checked_shl(32 - bits.min(32)).unwrap_or(0);
    u32::from(base) & mask == u32::from(host) & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Tailscale address needs its exact grant, and an IPv6 host is
    /// compared and named without its brackets.
    #[test]
    fn a_grant_is_asked_as_the_proxy_reads_it() {
        let ts = "100.101.102.103";
        assert_eq!(
            yours(&format!("http://{ts}:5000/v1")),
            Some((ts.to_string(), true))
        );
        let open = |entry: &str| granted(&[entry.to_string()], ts, true);
        assert!(open(ts) && !open("*") && !open("100.64.0.0/10"));
        assert_eq!(
            yours("http://[fd00::1]:5000/v1"),
            Some(("fd00::1".to_string(), false))
        );
        assert_eq!(yours("http://100.200.0.1/v1"), None);
    }

    #[test]
    fn a_selected_name_uses_the_effective_opinion_without_changing_the_saved_model() {
        let mut model = Model {
            provider: "anthropic".into(),
            ..Default::default()
        };
        let spec = link_agent_spec::resolve(
            Some(
                &link_agent_spec::parse(
                    "schema = 1\n[model.anthropic]\ndefault='claude-sonnet-5-6'\n",
                )
                .unwrap(),
            ),
            &[],
            &link_agent_spec::Known {
                name: "main".into(),
            },
        )
        .unwrap();
        assert_eq!(
            name(&model, Some(&spec)).unwrap().as_deref(),
            Some("claude-sonnet-5-6")
        );
        assert!(model.name.is_none());
        assert!(
            name(&model, None).is_err(),
            "never substitute a built-in for a missing effective snapshot"
        );
        model.name = Some("claude-opus-5-6".into());
        assert_eq!(
            name(&model, None).unwrap().as_deref(),
            Some("claude-opus-5-6")
        );
    }
}
