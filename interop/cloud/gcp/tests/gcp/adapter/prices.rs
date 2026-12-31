//! Sizes and their prices from Google's price catalogue, and what the
//! adapter says when the catalogue can't be read.

use super::*;

/// Sizes whose prices Google's catalogue didn't give: listed without
/// them, never guessed, and why said beside the reply, so the person sees
/// what failed rather than prices gone without a word. The fake `gcloud`
/// has no access token to give the catalogue.
#[test]
fn sizes_without_prices_say_why() {
    let dir = TempDir::new("adapter-unpriced");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let account = serde_json::json!({
        "name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project",
        "env": {}
    });
    let request = serde_json::json!({"account": account, "place": "us-central1-a"});
    let mut child = lnk_gcp(&dir, &gcloud)
        .arg("sizes")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let sizes: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let listed = sizes["sizes"].as_array().unwrap();
    assert!(!listed.is_empty(), "{sizes}");
    assert!(listed.iter().all(|s| s.get("price").is_none()), "{sizes}");
    assert!(sizes.get("rates").is_none(), "{sizes}");
    assert!(said.contains("price catalog"), "{said}");
    assert!(said.contains("auth print-access-token"), "{said}");
}
