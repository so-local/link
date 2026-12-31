//! How a box ends: gone only by its own project's word, and at its
//! deadline.

use super::*;

/// Each answer about a box names the project it's from, so a box another
/// project made is never taken for gone.
#[test]
fn an_answer_about_a_box_names_its_project() {
    let dir = TempDir::new("adapter-project");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let account = serde_json::json!({
        "name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project", "env": {}
    });
    for command in ["defaults", "state", "list"] {
        let said = call(
            &dir,
            &gcloud,
            command,
            serde_json::json!({"account": account, "id": "lnk-work"}),
        );
        assert_eq!(said["cloud_account"], "my-project", "{command}: {said}");
    }
}

#[test]
fn a_disposable_job_has_only_its_own_deletion_and_a_cloud_deadline() {
    let dir = TempDir::new("adapter-job-end");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let account = serde_json::json!({"name":"gcp", "kind":"gcp", "place":"us-central1-a", "project":"my-project", "env":{}});
    // A box's first boot, its deadline in, as the box module writes it.
    let (files, commands) = link_cloud_contract::first_boot::deadline(14500);
    let boot = link_cloud_contract::first_boot::with(
        "#cloud-config\nwrite_files:\n  - path: /etc/lnk/kind.toml\n    owner: root:root\n    \
         permissions: '0644'\n    content: |\n      kind = \"box\"\nruncmd:\n  - [chmod, '0755', /etc/lnk]\n",
        &files,
        &commands,
    );
    call(
        &dir,
        &gcloud,
        "launch",
        serde_json::json!({"account":account,"spec":{
            "name":"job", "id":"k3v9q2x7m1ab", "size":"e2-small", "public_key":"ssh-ed25519 AAAA",
            "user_data":boot, "deadline":"4h", "self_remove":true,
            "tags": {"lnk-deadline": "2000000000"}
        }}),
    );
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
    assert!(
        log.contains("--permissions=compute.instances.delete --stage=GA"),
        "{log}"
    );
    assert!(
        log.contains(
            "resource.name == 'projects/my-project/zones/us-central1-a/instances/lnk-k3v9q2x7m1ab'"
        ),
        "{log}"
    );
    assert!(
        log.contains("--service-account lnk-job-k3v9q2x7m1ab@my-project.iam.gserviceaccount.com")
    );
    // The grant IAM refused while the account was new was tried again.
    assert_eq!(
        log.matches("projects add-iam-policy-binding my-project")
            .count(),
        2,
        "{log}"
    );
    // At a time, never after a duration, which a stop would start again.
    assert!(
        log.contains(
            "--termination-time 2033-05-18T03:33:20Z --instance-termination-action DELETE"
        ),
        "{log}"
    );
    assert!(!log.contains("--max-run-duration"), "{log}");
    let init = std::fs::read_to_string(dir.join("first-boot")).unwrap();
    assert!(init.contains("/etc/lnk/end.json"));
    assert!(
        init.contains(
            "compute/v1/projects/my-project/zones/us-central1-a/instances/lnk-k3v9q2x7m1ab"
        )
    );
    assert!(!init.contains("/sbin/poweroff"));
    assert!(!init.contains("lnk-deadline"), "{init}");
    // Every list item two spaces in, as the box module's: one out of step
    // and cloud-init reads none of the file.
    let items: Vec<&str> = init
        .lines()
        .filter(|l| l.trim_start().starts_with("- "))
        .collect();
    assert_eq!(items.len(), 3, "{init}");
    assert!(items.iter().all(|l| l.starts_with("  - ")), "{init}");
    let signed = call(
        &dir,
        &gcloud,
        "upload-once",
        serde_json::json!({"account":account,"bucket":"results","object":"job/output.tar","expires":"4h"}),
    );
    assert_eq!(
        signed["upload"]["headers"]["x-goog-if-generation-match"],
        "0"
    );
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
    assert!(log.contains("--http-verb=PUT --headers=x-goog-if-generation-match=0"));
    // A role already there, made by the project's setup, is read and
    // never made again, so an account that may not make roles can launch.
    call(
        &dir,
        &gcloud,
        "launch",
        serde_json::json!({"account":account,"spec":{
            "name":"job2", "id":"m4n5p6q7r8st", "size":"e2-small", "public_key":"ssh-ed25519 AAAA",
            "user_data":boot, "deadline":"4h", "self_remove":true
        }}),
    );
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
    assert_eq!(
        log.matches("iam roles create lnkBoxEnd").count(),
        1,
        "{log}"
    );
}
