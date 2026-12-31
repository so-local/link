//! `lnk-gcp`: the Google Cloud adapter. `lnk cloud` and `lnk box` run it
//! (the contract is `link_cloud_contract`); nobody types it.

mod boxes;
mod buckets;
mod cli;
mod connect;
mod images;
mod install;
mod metadata;
mod prices;

use link_cloud_contract::{self as cloud, Reply};
use link_format::WithinExt;
use link_format::{Done, Exit, Foreign, Out, Product, Report, sentence};

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::describe_component!();
    link_settings::output::run(|out| {
        // Run by `lnk cloud`, `lnk box` and `lnk storage`, which say what
        // to do next: a failure here is the cloud's or the person's, never
        // Link's own, and says only what went wrong.
        try_main(out).map_err(|mut report| {
            report.adopted = false;
            report
        })
    })
}

/// The commands of the cloud adapter contract it answers on stdin, beside
/// `connect` and `tunnel`.
fn try_main(out: &mut Out) -> Result<Done, Report> {
    let parsed = link_gcp::flags::parse().command.command;

    // `lnk uninstall` and `lnk module remove` (`link_core::uninstall`).
    if let link_gcp::flags::Command::Uninstall(given) = &parsed {
        let args = given;
        use link_core::uninstall as u;
        let kept = u::Kept {
            parts: vec![
            u::Part {
                name: "clouds".into(),
                about: "your cloud accounts' keys, and Link's SSH key to your boxes (the boxes keep running, and billing)".into(),
                paths: vec![u::settings(link_files::layout::Hidden::Gcp)?],
                keys: vec![],
                credentials: connect::held()?,
                ..u::Part::default()
            },
            ],
            ..u::Kept::default()
        };
        u::run(args, &kept, || Ok(()), |_| Ok(()))?;
        return Ok(Done::shown());
    }
    if matches!(
        parsed,
        link_gcp::flags::Command::GcpResourceJournalSchema(_)
    ) {
        out.data(&cloud::ownership::Schema::with_job_identities().bytes());
        return Ok(Done::shown());
    }
    if let link_gcp::flags::Command::GcpConnect(given) = parsed {
        cloud::connecting(out, "gcp")?;
        let account = connect::connect(out, given)?;
        cloud::reply(&account)?;
        return Ok(Done::shown());
    }
    // A box's SSH over IAP: stdin and stdout are the tunnel's.
    if let link_gcp::flags::Command::GcpTunnel(given) = &parsed {
        let named = given
            .cloud
            .as_deref()
            .within("a tunnel names its cloud account, --cloud <cloud>")?;
        let tunnel = cloud::Tunnel::new(named, &given.zone, &given.id)?;
        let account = cloud::account(&tunnel.cloud)
            .within(format!("no cloud account named {:?}", tunnel.cloud))?;
        let gcp = cli::Gcp::new(&account, Some(&tunnel.zone))?;
        // ssh's own bytes flow through stdin and stdout, and only gcloud's
        // errors reach the person: its warnings (such as its advice to
        // install NumPy) are noise on every `lnk box run`.
        let _ = out.hand_over();
        let carried = gcp.cli.carry(&[
            "compute",
            "start-iap-tunnel",
            &tunnel.id,
            "22",
            "--listen-on-stdin",
            &format!("--zone={}", tunnel.zone),
            "--verbosity",
            "error",
        ]);
        // An instance deleted in the console: said in one line, as a fact
        // to act on, not gcloud's words.
        if carried.is_err()
            && gcp.state(&tunnel.id).ok() == Some(link_cloud_contract::MachineState::Gone)
        {
            return Err(Report::error(sentence!(
                "Google Cloud no longer has the instance {}.",
                Foreign::new(&tunnel.id)
            ))
            .exit(Exit::Usage));
        }
        carried?;
        return Ok(Done::shown());
    }
    let command = parsed.word();
    let request: cloud::Request = cloud::read_request()?;
    // The account's own: no gcloud needed.
    match command {
        "storage" => {
            cloud::reply(&connect::storage(&request.account)?)?;
            return Ok(Done::shown());
        }
        "disconnect" => {
            connect::forget(&request.account)?;
            cloud::reply(&Reply::default())?;
            return Ok(Done::shown());
        }
        _ => {}
    }
    // Every other command is gcloud's: installed first when it's missing.
    install::ensure(out).map_err(|err| {
        Report::error(sentence!("Gcloud, Google Cloud's CLI, didn't install.")).why(
            link_format::prose!(
                "Boxes need it: {}. https://cloud.google.com/sdk/docs/install installs it by hand.",
                Foreign::new(&format!("{err:#}"))
            ),
        )
    })?;
    let gcp = cli::Gcp::new(&request.account, request.place.as_deref())?;
    let id = || request.id.as_deref().within("no box id in the request");
    let bucket = || request.bucket.as_deref().within("no bucket in the request");
    let reply = match command {
        "defaults" => {
            if let Some(spec) = &request.spec {
                gcp.attachment_args(spec.attach())?;
            }
            Reply {
                attachments: request.spec.as_ref().map(|_| true),
                place: Some(gcp.zone.clone()),
                size: Some("e2-small".into()),
                // Its scheduling's termination time.
                cloud_deadline: Some(true),
                cloud_account: Some(gcp.project.clone()),
                ..Reply::default()
            }
        }
        "sizes" => {
            let mut sizes = gcp.sizes()?;
            // Sizes without their prices when Google gives none here (the
            // project may not have the billing catalog on): none, never a
            // guess, and why said beside the reply, which `lnk` shows.
            let prices = match gcp.prices(&sizes) {
                Ok(prices) => Some(prices),
                Err(err) => {
                    link_format::aside_failed(
                        "read Google Cloud's price catalog, so the sizes have no prices",
                        &format!("{err:#}"),
                    );
                    None
                }
            };
            if let Some(prices) = &prices {
                for size in &mut sizes {
                    size.price = prices.sizes.get(&size.size).copied();
                }
            }
            Reply {
                sizes: cloud::carried(sizes),
                rates: prices.map(|p| p.rates),
                ..Reply::default()
            }
        }
        "launch" => Reply {
            id: Some(gcp.launch(
                request.spec.as_ref().within("no spec in the request")?,
                request.image.as_deref(),
            )?),
            ..Reply::default()
        },
        "wait" => Reply {
            ip: Some(gcp.wait_running(id()?)?),
            ..Reply::default()
        },
        "start" => Reply {
            ip: Some(gcp.start(id()?)?),
            cloud_deadline: Some(true),
            ..Reply::default()
        },
        "stop" => {
            gcp.stop(id()?)?;
            Reply::default()
        }
        "state" => Reply {
            state: Some(gcp.state(id()?)?),
            cloud_account: Some(gcp.project.clone()),
            ..Reply::default()
        },
        "describe" => Reply {
            boxes: Some(vec![gcp.describe_box(id()?)?]),
            ..Reply::default()
        },
        "remove" => {
            gcp.remove(id()?)?;
            Reply::default()
        }
        "hostkeys" => Reply {
            host_keys: cloud::carried(gcp.host_keys(id()?)?),
            ..Reply::default()
        },
        // Link's firewall rules stay with the project's last box: deleting
        // them could race a launch that found them. Nothing else is left.
        "cleanup" => Reply::default(),
        "save-hostkeys" => {
            gcp.save_host_keys(id()?, request.host_keys())?;
            Reply::default()
        }
        "add-key" => {
            let key = request
                .public_key
                .as_deref()
                .within("no key in the request")?;
            gcp.add_key(id()?, key)?;
            Reply::default()
        }
        "remove-keys" => {
            gcp.remove_keys(id()?)?;
            Reply::default()
        }
        "tag" => {
            gcp.tag(id()?, &request.tags)?;
            Reply::default()
        }
        "list" => {
            let (boxes, whole) = gcp.list(request.owner.as_deref())?;
            Reply {
                boxes: cloud::carried(boxes),
                partial: (!whole).then_some(true),
                cloud_account: Some(gcp.project.clone()),
                ..Reply::default()
            }
        }
        "label" => {
            gcp.label(bucket()?, &request.labels)?;
            Reply::default()
        }
        "buckets" => Reply {
            buckets: cloud::carried(gcp.buckets(&request.labels)?),
            cloud_account: Some(gcp.project.clone()),
            ..Reply::default()
        },
        "upload-once" => Reply {
            upload: Some(
                gcp.upload_once(
                    bucket()?,
                    request
                        .object
                        .as_deref()
                        .within("no object in the request")?,
                    request.expires.within("no upload lifetime")?,
                )?,
            ),
            ..Reply::default()
        },
        "object-read" => Reply {
            contents: gcp.object_read(
                bucket()?,
                request
                    .object
                    .as_deref()
                    .within("no object in the request")?,
            )?,
            ..Reply::default()
        },
        "bucket-credential" => Reply {
            credential: gcp.bucket_credential(bucket()?)?,
            ..Reply::default()
        },
        "revoke-key" => {
            gcp.revoke_key(bucket()?)?;
            Reply {
                cloud_account: Some(gcp.project.clone()),
                ..Reply::default()
            }
        }
        "image-save" => {
            let name = request
                .image
                .as_deref()
                .within("no image name in the request")?;
            Reply {
                images: Some(vec![gcp.save_image(id()?, name, &request.tags)?]),
                ..Reply::default()
            }
        }
        "image-list" => Reply {
            // An image here holds its own copy of the disk: none is left.
            images: cloud::carried(match request.leftovers {
                Some(true) => Vec::new(),
                _ => gcp.images(request.owner.as_deref())?,
            }),
            ..Reply::default()
        },
        "image-remove" => {
            let image = request.image.as_deref().within("no image in the request")?;
            let owner = request.owner.as_deref().within("no owner in the request")?;
            gcp.remove_image(image, owner)?;
            Reply::default()
        }
        other => return Err(no_command(other)),
    };
    cloud::reply(&reply)?;
    Ok(Done::shown())
}

/// What a caller reads to know the adapter lacks a command (it says "has no
/// command").
fn no_command(command: &str) -> Report {
    Report::error(sentence!(
        "{} has no command {}.",
        Product::new("lnk-gcp"),
        Foreign::new(command)
    ))
    .exit(Exit::Usage)
}

#[cfg(test)]
link_test_kit::program!(unit);
