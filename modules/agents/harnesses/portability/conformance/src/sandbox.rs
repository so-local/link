//! The sandbox's side of the seam, as an adapter's `command` meets it.
//! The sandbox points the harness at its proxy in `HTTPS_PROXY`, the
//! run's secret in its address, and the proxy takes no request without
//! it; the machine's CAs reach it as the machine set them. A `command`
//! that sets a proxy variable of its own takes the harness past the
//! proxy or drops the secret, one that sets a CA variable makes its
//! runtime refuse the proxy's TLS, and `lnk-agent` runs neither.

use super::*;

/// `launch`, as `command` printed it for an agent at port `base`, meets the
/// sandbox's proxy, and asks nothing an agent's start would refuse it.
pub(super) fn launch_checks(launch: &Launch, base: u16) -> anyhow::Result<()> {
    launch
        .check(Some(base..base + harness::PORT_BLOCK))
        .context("command")?;
    // Node reads `HTTPS_PROXY` only when told to.
    if let Some(told) = launch.env.get("NODE_USE_ENV_PROXY") {
        ensure!(
            told == "1",
            "command sets NODE_USE_ENV_PROXY to {told:?}: Node then ignores the proxy"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_meets_the_proxy_only_as_the_sandbox_points_it() {
        let launch = |env: &[(&str, &str)]| Launch {
            env: env
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Launch::default()
        };
        assert!(
            launch_checks(
                &launch(&[("NODE_USE_ENV_PROXY", "1"), ("OTTER_HOME", "/h")]),
                21_000
            )
            .is_ok()
        );
        for env in [
            ("HTTPS_PROXY", "http://127.0.0.1:3128"),
            ("no_proxy", "*"),
            ("SSL_CERT_FILE", ""),
            // What an agent's start refuses, the kit does.
            ("SSL_CERT_FILE", "/ca.pem"),
            ("SSL_CERT_DIR", "/certs"),
            ("PIP_CERT", "/ca.pem"),
            ("HOME", "/h"),
            ("XDG_RUNTIME_DIR", "/run"),
            ("LNK_INSTALLATION_DIR", "/h"),
            ("LD_PRELOAD", "/x.so"),
            ("not-a-name", "x"),
            ("NODE_USE_ENV_PROXY", "0"),
        ] {
            assert!(launch_checks(&launch(&[env]), 21_000).is_err(), "{env:?}");
        }
    }

    /// The rest of a launch is held to what an agent's start holds it to.
    #[test]
    fn a_command_asks_only_what_a_start_allows() {
        let good = Launch {
            ports: vec![21_000, 21_001],
            serve: Some(vec![21_000]),
            read: vec!["/opt/tools".into()],
            write: vec!["/srv/h-data".into()],
            services: vec!["ai.otter.gateway".into()],
            ..Launch::default()
        };
        launch_checks(&good, 21_000).unwrap();
        for (what, change) in [
            (
                "another agent's port",
                (|l| l.ports.push(18_789)) as fn(&mut Launch),
            ),
            ("a port not its own", |l| l.serve = Some(vec![21_002])),
            ("a relative folder", |l| l.read.push("tools".into())),
            ("a folder's parent", |l| l.read.push("/opt/../etc".into())),
            ("the system's folder", |l| l.write.push("/etc/h".into())),
            ("everything", |l| l.write.push("/".into())),
            ("Link's service", |l| {
                l.services.push("lnk-agent-main.service".into())
            }),
            ("a service's path", |l| l.services.push("../unit".into())),
        ] {
            let mut launch = good.clone();
            change(&mut launch);
            assert!(launch_checks(&launch, 21_000).is_err(), "{what}");
        }
    }
}
