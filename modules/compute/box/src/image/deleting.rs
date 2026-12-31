//! `lnk box image delete`: an image with its copy of the disk, or the
//! copies one that's gone left.

use super::*;

/// What [`images`] of `owner`'s in `account` left when they went: copies
/// of a disk, still billed, which no list of images shows.
fn leftovers(account: &Account, owner: &str) -> anyhow::Result<Vec<FoundImage>> {
    listed(account, owner, Some(true))
}

/// `lnk box image delete <image> <cloud>`.
pub fn delete(out: &mut Out, account_name: &str, image: &str, yes: bool) -> anyhow::Result<Done> {
    let account = account(account_name)?;
    let owner = need_owner()?;
    cloud::check_image(image)?;
    // An image that went and left its copy of the disk (its removal cut
    // short, or done in the cloud's console) is found by its name still.
    let named = |found: Vec<FoundImage>| -> Vec<FoundImage> {
        found.into_iter().filter(|i| i.name == image).collect()
    };
    let found = named(images(&account, &owner)?);
    let left = match found.is_empty() {
        true => named(leftovers(&account, &owner)?),
        false => Vec::new(),
    };
    let found = match left.is_empty() {
        true => vec![one(&account, image, found)?],
        false => left.clone(),
    };
    let shown = Value::from(image.to_string());
    let copies = link_format::Count::new(left.len() as u64, "copy", "copies");
    if !out.asks(
        Question::confirm(
            match left.is_empty() {
                true => sentence!(
                    "Delete the image {} and its copy of the disk? Boxes made from it stay.",
                    &shown
                ),
                false => sentence!(
                    "The image {} is gone, but left {} of its disk, still billed. Delete what it left?",
                    &shown,
                    copies
                ),
            },
            false,
        )
        .yes(yes),
    )? {
        return Err(said(
            Report::refusal(
                Refuser::Person,
                sentence!("Didn't delete the image {}.", &shown),
            )
            .next(
                cmd!("lnk box image list {}", Name::new("account", account_name)),
                "list its images",
            ),
        ));
    }
    let deleting = out.activity(phrase!("Deleting the image {}", &shown));
    for one in &found {
        let request = Request {
            account: account.duplicate(),
            place: Some(one.place.clone()).filter(|p| !p.is_empty()),
            image: Some(one.id.clone()),
            owner: Some(owner.clone()),
            ..Request::default()
        };
        cloud::call(&account.kind, "image-remove", &request)?;
    }
    drop(deleting);
    Ok(Done::success(match left.is_empty() {
        true => sentence!("The image {} is gone, with its copy of the disk.", &shown),
        false => sentence!(
            "Deleted {} of the disk that the image {} left.",
            copies,
            &shown
        ),
    })
    .next(
        cmd!("lnk box image list {}", Name::new("account", account_name)),
        "list its images",
    ))
}
