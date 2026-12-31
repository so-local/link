//! A box made from an image, brought to the `lnk` checked here.
use super::*;

/// A box from an image runs this version's lnk and modules: an image's
/// lnk of another version is replaced, and the new one brings the
/// image's modules to its version; one of this version is kept as it is.
#[test]
#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_box_from_an_image_of_another_lnk_upgrades_it() {
    let machine = Installation {
        id: "k3v9q2x7m1ab".into(),
        name: "aws-1".into(),
    };
    let own = Releases {
        source: "https://builds.example/staging".parse().unwrap(),
        version: None,
        followed: false,
        signers: String::new(),
    };
    // An lnk saying it's `version`, each run's arguments in `ran`. Its
    // upgrade asks first, as lnk's does, and a box's setup has no
    // terminal to answer on: one without `--yes` is refused.
    let lnk = |version: &str| {
        format!(
            "mkdir -p \"$HOME/.lnk/exec/bin\"\n\
             printf '#!/bin/sh\\ncase \"$*\" in --version) echo \"%s\"; exit ;; *--yes*) ;; upgrade*) echo \"--yes answers it\" >&2; exit 2 ;; esac\\necho \"%s $*\" >> \"$HOME/ran\"\\n' \
             'lnk {version}' '{version}' > \"$HOME/.lnk/exec/bin/lnk\"\n\
             chmod +x \"$HOME/.lnk/exec/bin/lnk\"\n"
        )
    };
    let checked = Checked {
        version: "0.0.4".parse().unwrap(),
        script: lnk("0.0.4"),
    };
    let script = install_script(&machine, &own, &checked).unwrap();
    let run = |image: &str| {
        let home = link_test_kit::TempDir::new("box-setup-image");
        let made = std::process::Command::new("sh")
            .args(["-c", &lnk(image)])
            .env("HOME", &*home)
            .status()
            .unwrap();
        assert!(made.success());
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("HOME", &*home)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::read_to_string(home.join("ran")).unwrap()
    };
    let ran = run("0.0.3");
    assert!(
        ran.lines()
            .next()
            .unwrap()
            .starts_with("0.0.4 upgrade 0.0.4 --yes"),
        "{ran}"
    );
    assert!(ran.contains("0.0.4 module add"), "{ran}");
    assert!(!ran.contains("0.0.3"), "{ran}");
    let ran = run("0.0.4");
    assert!(!ran.contains("upgrade"), "{ran}");
    assert!(ran.contains("0.0.4 module add"), "{ran}");
}
