//! How long a busy provider asks to be left alone, which a person is told.
//! Nothing here waits it out.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The longest wait that's believed: a month's limit is, and past that
/// it's a provider's mistake.
pub(super) const MOST: Duration = Duration::from_secs(32 * 24 * 60 * 60);

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// How long `provider` asks to be left alone at `now`, by the header of
/// its answer that says so, each looked up by its name in lower case.
pub fn said<'a>(
    provider: &str,
    header: impl Fn(&str) -> Option<&'a str>,
    now: SystemTime,
) -> Option<Duration> {
    header("retry-after")
        .and_then(|wait| asked(wait, now))
        .or_else(|| match provider {
            "openrouter" => until(header("x-ratelimit-reset")?, now),
            _ => None,
        })
}

/// The wait a `Retry-After` of `said` asks for at `now`, in seconds or as
/// the date it ends; none that's over, silly or can't be read.
pub(super) fn asked(said: &str, now: SystemTime) -> Option<Duration> {
    let said = said.trim();
    let wait = match said.bytes().all(|byte| byte.is_ascii_digit()) {
        true => said.parse().map(Duration::from_secs).ok()?,
        false => ends(said)?.duration_since(now).ok()?,
    };
    (!wait.is_zero() && wait <= MOST).then_some(wait)
}

/// The wait until `said`, milliseconds since 1970, as OpenRouter's
/// `X-RateLimit-Reset` has it; none as [`asked`] has none.
pub(super) fn until(said: &str, now: SystemTime) -> Option<Duration> {
    let at = UNIX_EPOCH.checked_add(Duration::from_millis(said.trim().parse().ok()?))?;
    let wait = at.duration_since(now).ok()?;
    (!wait.is_zero() && wait <= MOST).then_some(wait)
}

/// When `date`, as HTTP writes one (`Tue, 22 Dec 2026 17:00:00 GMT`), is.
fn ends(date: &str) -> Option<SystemTime> {
    let (_, date) = date.split_once(", ")?;
    let parts: Vec<_> = date.split(' ').collect();
    let [day, month, year, time, "GMT"] = parts[..] else {
        return None;
    };
    let month = MONTHS.iter().position(|name| *name == month)? + 1;
    let days = crate::models::day(&format!("{year}-{month:02}-{day}"))?;
    let mut seconds = u64::try_from(days).ok()?.checked_mul(24)?;
    let mut parts = time.split(':');
    let mut next = |most: u64| {
        let part: u64 = parts.next()?.parse().ok()?;
        (part < most).then_some(part)
    };
    // A leap second is 60.
    seconds = (seconds + next(24)?) * 60 + next(60)?;
    seconds = seconds * 60 + next(61)?;
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// `wait` as a person is told it, never shorter than it is.
pub(super) fn words(wait: Duration) -> String {
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let (count, unit) = match seconds {
        0..=7200 => (seconds.div_ceil(60).max(1), "minute"),
        7201..=172_800 => (seconds.div_ceil(60 * 60), "hour"),
        _ => (seconds.div_ceil(24 * 60 * 60), "day"),
    };
    let more = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{more}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_read_in_both_its_forms() {
        // Tue, 22 Dec 2026 17:00:00 GMT.
        let now = UNIX_EPOCH + Duration::from_secs(1_797_958_800);
        for (said, wait) in [
            ("7", Some(7)),
            (" 86400 ", Some(86_400)),
            ("Tue, 22 Dec 2026 17:00:30 GMT", Some(30)),
            ("Wed, 23 Dec 2026 17:00:00 GMT", Some(86_400)),
            ("Mon, 01 Feb 2027 00:00:00 GMT", None),
            ("Tue, 22 Dec 2026 16:59:59 GMT", None),
            ("Tue, 22 Dec 2026 25:00:00 GMT", None),
            ("Tue, 22 Dec 2026 17:00 GMT", None),
            ("Tue, 22 Dec 2026 17:00:30 PST", None),
            ("Tuesday, 22-Dec-26 17:00:30 GMT", None),
            ("Tue, 22 Dec \u{e9}026 17:00:30 GMT", None),
            ("0", None),
            ("", None),
            ("-1", None),
            ("1.5", None),
            ("2764801", None),
            ("99999999999999999999999", None),
        ] {
            assert_eq!(asked(said, now), wait.map(Duration::from_secs), "{said:?}");
        }
    }

    #[test]
    fn a_reset_is_read_in_milliseconds() {
        let now = UNIX_EPOCH + Duration::from_secs(1_797_958_800);
        assert_eq!(until("1797958890000", now), Some(Duration::from_secs(90)));
        // In seconds, over, or no number.
        for said in ["1797958890", "1797958800000", "soon", ""] {
            assert_eq!(until(said, now), None, "{said:?}");
        }
    }

    #[test]
    fn a_wait_is_never_told_shorter_than_it_is() {
        for (seconds, told) in [
            (1, "1 minute"),
            (61, "2 minutes"),
            (7200, "120 minutes"),
            (7201, "3 hours"),
            (86_400, "24 hours"),
            (172_801, "3 days"),
        ] {
            assert_eq!(words(Duration::from_secs(seconds)), told);
        }
    }
}
