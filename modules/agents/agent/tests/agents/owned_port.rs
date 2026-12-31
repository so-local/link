//! A new agent on a port its test holds.

use super::*;

impl World {
    /// Creation writes the configuration, then lists the modules before the
    /// launcher rereads it and fits its block. Stop at that list to give the
    /// fixture its owned proxy port. The fake serves no harness port; only
    /// its proxy binds on the host.
    pub(crate) fn start_on_owned_port(&self, name: &str, args: &[&str]) -> Output {
        let port = link_test_kit::HeldNumber::port();
        let ready = self.bin.join(format!("configured-{name}"));
        let proceed = self.bin.join(format!("proceed-{name}"));
        let _ = std::fs::remove_file(&ready);
        let _ = std::fs::remove_file(&proceed);
        let path = link_files::layout::Home::AgentSettings
            .at(&self.home.join("Link"))
            .join(name)
            .join("agent.toml");
        let contract = "  contract) printf '{\"version\":1,\"ports\":1}' ;;\n";
        link_test_kit::write_program(
            &self.bin.join("lnk-fake"),
            ADAPTER.replacen(
                "case \"$1\" in\n",
                &format!("case \"$1\" in\n{contract}"),
                1,
            ),
        )
        .unwrap();
        let core = self.bin.join("lnk");
        let script = std::fs::read_to_string(&core).unwrap();
        let stop = format!(
            "#!/bin/sh\n[ \"$1 $2\" = \"module list\" ] && [ -f '{}' ] && {{ touch '{}'; while [ ! -f '{}' ]; do sleep 0.01; done; }}\n",
            path.display(),
            ready.display(),
            proceed.display()
        );
        let stopping = script.replacen("#!/bin/sh\n", &stop, 1);
        link_test_kit::write_core(&core, stopping).unwrap();
        // Release the child also when fixture preparation panics, before
        // the scoped thread joins it.
        struct Release<'a>(&'a Path);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                let _ = std::fs::write(self.0, "");
            }
        }
        std::thread::scope(|scope| {
            let running = scope.spawn(|| self.start(name, args));
            let release = Release(&proceed);
            link_test_kit::wait::appears(
                "the saved configuration",
                &ready,
                std::time::Duration::from_secs(30),
            );
            assert!(path.is_file(), "{}", path.display());
            let base = i64::from(port.port_number()) - 1;
            crate::common::set_record(&self.home, name, "here.toml", "port", base.into());
            crate::common::set_record(&self.home, name, "here.toml", "block", 2.into());
            self.proxy_ports.lock().unwrap().push(port);
            drop(release);
            running.join().unwrap()
        })
    }
}
