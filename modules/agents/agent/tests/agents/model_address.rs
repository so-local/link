//! A model at an address of its owner's, through `lnk`.

use super::*;

/// `lnk agent model set --base-url --secret` puts the model at an address of
/// its owner's, whose secret the proxy adds. It's checked before it's saved:
/// one sealed for another host changes nothing.
#[test]
fn a_model_is_set_at_an_address_that_takes_a_secret() {
    let world = World::new("model-address");
    let kept = stripe_key_granted(&world);
    // It takes its model's address from its proxy.
    let teller = world.bin.join("lnk-teller");
    let takes = read(&teller).replace("\"proxy\":false", "\"proxy\":true");
    assert!(takes.contains("\"proxy\":true"), "{takes}");
    link_test_kit::write_program(&teller, takes).unwrap();
    let set = |more: &[&str]| {
        let set = [
            "model",
            "set",
            "openai/my-model",
            "--base-url",
            "https://gw.example/v1",
        ];
        world.lnk(&[&set[..], more].concat())
    };
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let before = read(&settings);
    let refused = set(&["--secret", "STRIPE_KEY"]);
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stderr);
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(said.contains("sealed for api.stripe.com"), "{said}");
    assert!(said.contains("--internet-host gw.example"), "{said}");
    assert_eq!(read(&settings), before);

    let store = world.home.join(".lnk/safe/secrets/secrets.toml");
    let kept = kept.replace("api.stripe.com", "gw.example");
    link_files::write_private(&store, kept.as_bytes()).unwrap();
    ok(&set(&["--secret", "STRIPE_KEY"]));
    let written = read(&settings);
    assert!(written.contains("secret = \"STRIPE_KEY\""), "{written}");
    assert!(!written.contains("sk_live_granted"), "{written}");
    ok(&world.start("main", &["start"]));
    let told = read(&teller_home(&world).join("told.json"));
    let env = read(&teller_home(&world).join("env.txt"));
    assert!(!told.contains("sk_live_granted"), "{told}");
    assert!(
        !told.contains("STRIPE_KEY") && !env.contains("STRIPE_KEY"),
        "{told} {env}"
    );
    let told: serde_json::Value = serde_json::from_str(&told).unwrap();
    let base = told["model"]["base_url"].as_str().unwrap();
    assert!(base.ends_with("/_link/model-at/v1"), "{base}");
    // It isn't running, which `show` exits with.
    let shown = String::from_utf8(world.lnk(&["show"]).stdout).unwrap();
    assert!(
        shown.contains("gw.example") && shown.contains("STRIPE_KEY"),
        "{shown}"
    );

    // Where its owner buys more stays with the address, however it's typed.
    let written = read(&settings).replace(
        "secret = \"STRIPE_KEY\"",
        "secret = \"STRIPE_KEY\"\naccount_url = \"https://gw.example/pay\"",
    );
    link_files::write_private(&settings, written.as_bytes()).unwrap();
    let mut slashed = vec!["model", "set", "openai/my-model", "--base-url"];
    slashed.extend(["https://gw.example/v1/", "--secret", "STRIPE_KEY"]);
    ok(&world.lnk(&slashed));
    assert!(read(&settings).contains("https://gw.example/pay"));

    // With none named it's sent no key, which the start and `show` say, with
    // the commands that give it one.
    ok(&set(&[]));
    let words = |output: std::process::Output| {
        let said = [output.stdout, output.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let started = world.start("main", &["start"]);
    ok(&started);
    for said in [words(started), words(world.lnk(&["show"]))] {
        assert!(said.contains("isn't sent to"), "{said}");
        for command in [
            "lnk secret create GW_EXAMPLE_KEY --internet-host gw.example",
            "lnk secret add GW_EXAMPLE_KEY --to agent:main",
            "lnk agent model set openai/my-model --base-url https://gw.example/v1 --agent main \
             --secret GW_EXAMPLE_KEY",
        ] {
            assert!(said.contains(command), "{command}: {said}");
        }
    }
}

/// A list of full IDs holds the agent's own model, which its settings name
/// without the maker. A start names the small model its harness asks for by itself when the
/// agent's list leaves it out, and the command it names lists it.
#[test]
fn a_small_model_the_list_leaves_out_is_named_at_the_start() {
    let world = World::new("small-model");
    stripe_key_granted(&world);
    let teller = world.bin.join("lnk-teller");
    let takes = read(&teller).replace(
        "\"proxy\":false",
        "\"proxy\":true,\"small_models\":[\"anthropic/small-1-5\"]",
    );
    assert!(takes.contains("small-1-5"), "{takes}");
    link_test_kit::write_program(&teller, takes).unwrap();
    let start = |more: &[&str]| {
        let started = world.start("main", &[&["start"], more].concat());
        ok(&started);
        let said = [started.stdout, started.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert!(!start(&[]).contains("small-1-5"));
    let model = link_harness_contract::harness::default_model("anthropic").unwrap();
    let model = format!("anthropic/{model}");
    let said = start(&["--model.allow", &model]);
    let lists = format!("--model.allow {model} --model.allow anthropic/small-1-5");
    assert!(said.contains(&lists), "{said}");
    let lists: Vec<_> = lists.split(' ').collect();
    assert!(!start(&lists).contains("small-1-5"));
}

/// A model server on another computer of yours is behind the sandbox's
/// wall until the machine is granted, which setting its address says, with
/// the command that grants it.
#[test]
fn a_model_on_your_network_names_the_grant_it_needs() {
    let world = World::new("model-lan");
    stripe_key_granted(&world);
    // It takes its model's address from its proxy.
    let teller = world.bin.join("lnk-teller");
    let takes = read(&teller).replace("\"proxy\":false", "\"proxy\":true");
    link_test_kit::write_program(&teller, takes).unwrap();
    let set = || {
        let set = world.lnk(&[
            "model",
            "set",
            "openai/my-model",
            "--base-url",
            "http://192.168.1.2:5000/v1",
        ]);
        ok(&set);
        let said = [set.stdout, set.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let grant = "lnk agent permission add --lan.hosts 192.168.1.2";
    let said = set();
    assert!(said.contains(grant), "{said}");
    ok(&world.lnk(&["permission", "add", "--lan.hosts", "192.168.1.2"]));
    let said = set();
    assert!(!said.contains(grant), "{said}");
}
