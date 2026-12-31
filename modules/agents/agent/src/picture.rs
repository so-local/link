//! The admitted picture in an agent's own folder, carried in a move's manifest.
use anyhow::{Context, ensure};
use link_agent_identity::picture::{MediaType, Picture};
use std::path::Path;

pub(crate) fn read(own: &Path) -> anyhow::Result<Option<Picture>> {
    let dir = match link_files::nofollow::Dir::open(own) {
        Ok(dir) => dir,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let mut picture = None;
    for format in MediaType::ALL {
        let name = format.file_name();
        match dir.read(name.as_ref(), link_agent_identity::picture::max_bytes()) {
            Ok(bytes) => {
                ensure!(
                    picture.is_none(),
                    "the agent has two pictures: keep one SVG or PNG"
                );
                picture = Some(Picture::from_file(&name, &bytes)?);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(err).context("reading the agent picture without following links");
            }
        }
    }
    Ok(picture)
}
pub(crate) fn put(own: &Path, picture: Option<&Picture>) -> anyhow::Result<()> {
    let decoded = picture.map(|p| p.bytes()).transpose()?;
    if let Some(picture) = picture {
        link_files::write_private(
            &own.join(picture.media_type.file_name()),
            decoded.as_deref().expect("decoded picture"),
        )?;
    }
    let dir = match link_files::nofollow::Dir::open(own) {
        Ok(dir) => dir,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    for format in MediaType::ALL {
        if picture.is_some_and(|p| p.media_type == format) {
            continue;
        }
        match dir.remove_file(format.file_name().as_ref()) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_arrives_with_its_bytes_and_replaces_the_previous_format() {
        let dir = link_test_kit::TempDir::new("agent-picture");
        let own = dir.join("agent");
        let svg = Picture::from_file("portrait.svg", b"<svg/>").unwrap();
        put(&own, Some(&svg)).unwrap();
        assert_eq!(read(&own).unwrap(), Some(svg));
        let png = Picture::from_file("portrait.png", b"\x89PNG\r\n\x1a\n\0\xff").unwrap();
        put(&own, Some(&png)).unwrap();
        assert!(!own.join("picture.svg").exists());
        assert_eq!(read(&own).unwrap(), Some(png));
        put(&own, None).unwrap();
        assert_eq!(read(&own).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_never_reads_or_overwrites_a_link_target() {
        let dir = link_test_kit::TempDir::new("agent-picture-link");
        let own = dir.join("agent");
        std::fs::create_dir_all(&own).unwrap();
        let target = dir.join("elsewhere");
        std::fs::write(&target, "private").unwrap();
        std::os::unix::fs::symlink(&target, own.join("picture.svg")).unwrap();
        assert!(read(&own).is_err());
        let picture = Picture::from_file("portrait.svg", b"<svg/>").unwrap();
        put(&own, Some(&picture)).unwrap();
        assert_eq!(std::fs::read_to_string(target).unwrap(), "private");
        assert_eq!(read(&own).unwrap(), Some(picture));
    }
}
