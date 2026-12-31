//! This computer's clock beside a cloud's. A deadline is a time this
//! computer's clock gave, so one that's off ends a box that much too soon
//! or too late.

use std::time::{Duration, SystemTime};

use link_format::{Report, aside, prose, sentence};

/// How far apart the clocks may be before it's said.
const APART: Duration = Duration::from_secs(60);

/// Which way this computer's clock is off, and by how much.
#[derive(Debug, PartialEq, Eq)]
pub enum Off {
    Ahead(Duration),
    Behind(Duration),
}

/// Says when this computer's clock isn't the cloud's, from the time `said`
/// the cloud gave a machine it was asked for at `asked` and has just made.
/// A time that doesn't read says nothing.
pub fn check(said: Option<&str>, asked: SystemTime) {
    let Some(said) = said.and_then(read) else {
        return;
    };
    let (minutes, way, ends) = match off(said, asked, SystemTime::now()) {
        None => return,
        Some(Off::Ahead(by)) => (by.as_secs() / 60, "ahead of", "after"),
        Some(Off::Behind(by)) => (by.as_secs() / 60, "behind", "before"),
    };
    aside(
        Report::warning(sentence!(
            "This computer's clock is {} minutes {} the cloud's.",
            minutes,
            way
        ))
        .why(prose!(
            "The box's deadline was counted by it, so the box ends that long {} it should. Set the \
             clock, then make the box again if that matters.",
            ends
        )),
    );
}

/// How a machine made at `said`, by the cloud's clock, between `asked` and
/// `answered` by this computer's, shows its clock to be off; none within
/// [`APART`].
fn off(said: SystemTime, asked: SystemTime, answered: SystemTime) -> Option<Off> {
    let past = |by: Result<Duration, _>| by.ok().filter(|by| *by > APART);
    past(asked.duration_since(said))
        .map(Off::Ahead)
        .or_else(|| past(said.duration_since(answered)).map(Off::Behind))
}

/// A time as a cloud writes one: RFC 3339, in UTC or at an offset.
fn read(text: &str) -> Option<SystemTime> {
    if text.ends_with('Z') {
        return link_format::time::parse_rfc3339(text);
    }
    let (local, offset) = text.split_at_checked(text.len().checked_sub(6)?)?;
    let (hours, minutes) = offset.get(1..)?.split_once(':')?;
    let by =
        Duration::from_secs(hours.parse::<u64>().ok()? * 3600 + minutes.parse::<u64>().ok()? * 60);
    let local = link_format::time::parse_rfc3339(&format!("{local}Z"))?;
    match offset.as_bytes()[0] {
        b'+' => local.checked_sub(by),
        b'-' => local.checked_add(by),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clouds_time_reads_at_any_offset() {
        let utc = read("2026-10-01T10:00:00Z").unwrap();
        for same in [
            "2026-10-01T10:00:00.000Z",
            "2026-10-01T10:00:00+00:00",
            "2026-10-01T03:00:00.000-07:00",
            "2026-10-01T15:30:00+05:30",
        ] {
            assert_eq!(read(same), Some(utc), "{same}");
        }
        for bad in [
            "",
            "soon",
            "2026-10-01",
            "2026-10-01T10:00:00 07:00",
            "\u{e9}\u{e9}\u{e9}\u{e9}",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_clock_is_off_past_a_minute_either_way() {
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert_eq!(off(at(1000), at(1000), at(1030)), None);
        assert_eq!(off(at(950), at(1000), at(1030)), None);
        assert_eq!(off(at(1085), at(1000), at(1030)), None);
        let by = |s| Duration::from_secs(s);
        assert_eq!(off(at(700), at(1000), at(1030)), Some(Off::Ahead(by(300))));
        assert_eq!(
            off(at(1330), at(1000), at(1030)),
            Some(Off::Behind(by(300)))
        );
    }
}
