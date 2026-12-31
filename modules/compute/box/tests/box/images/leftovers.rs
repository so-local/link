//! Copies of a disk whose image is gone: still billed, and in no list of
//! images, so `lnk box image delete` finds them by the image's name.

use super::*;

const LEFT: &str = r#"{"images": [
    {"id": "copy-1", "name": "web-ready", "place": "moon-1", "state": "leftover", "disk_gb": 30},
    {"id": "copy-2", "name": "web-ready", "place": "moon-2", "state": "leftover", "disk_gb": 30},
    {"id": "copy-3", "name": "other", "place": "moon-1", "state": "leftover"}]}"#;

#[test]
fn what_a_gone_image_left_is_deleted_by_its_name() {
    let Some(world) = World::new("leftovers") else {
        return;
    };
    let delete = ["box", "image", "delete", "web-ready", "acct", "--yes"];
    let none = world.fails(&delete);
    assert!(none.contains("Couldn't find an image named"), "{none}");

    std::fs::write(world.dir.join("leftovers.json"), LEFT).unwrap();
    let said = world.said(&delete);
    assert!(said.contains("2 copies"), "{said}");
    let log = world.read("adapter.log");
    let removed: Vec<serde_json::Value> = log
        .lines()
        .filter_map(|l| l.strip_prefix("image-remove "))
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let of = |key: &str| removed.iter().map(|r| r[key].clone()).collect::<Vec<_>>();
    assert_eq!(of("image"), ["copy-1", "copy-2"]);
    assert_eq!(of("place"), ["moon-1", "moon-2"]);
    assert_eq!(of("owner"), ["github-7", "github-7"]);

    // An image of the name is what's deleted, its copy with it.
    std::fs::write(world.dir.join("images.json"), SAVED).unwrap();
    world.ok(&delete);
    assert_eq!(world.request("image-remove")["image"], "img-1");
}
