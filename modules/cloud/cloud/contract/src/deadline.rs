//! A machine's maximum lifetime, counted from when it was asked for:
//! core's duration, any whole number of seconds a person names. A signed
//! upload's is at most seven days, the longest a cloud signs one.

pub use link_types::Duration as Deadline;

/// The longest a signed upload works, seven days, in seconds: the cloud's.
const UPLOAD_LONGEST: u64 = 7 * 24 * 60 * 60;

/// A hundred years, in seconds: past it a time in milliseconds overflows
/// what counts it.
const LONGEST: u64 = 100 * 365 * 24 * 60 * 60;

/// An error unless `deadline` is whole seconds, one or more.
pub fn check(deadline: Deadline) -> Result<(), String> {
    match within(deadline, LONGEST) {
        true => Ok(()),
        false => Err("a deadline is from one second to 36500 days, as 30m, 4h or 30d".into()),
    }
}

/// [`check`] of how long a signed upload works: at most seven days.
pub fn check_upload(expires: Deadline) -> Result<(), String> {
    match within(expires, UPLOAD_LONGEST) {
        true => Ok(()),
        false => {
            Err("a signed upload works from one second to seven days, as 30m, 4h or 7d".into())
        }
    }
}

fn within(deadline: Deadline, longest: u64) -> bool {
    let length = deadline.get();
    length.subsec_nanos() == 0 && (1..=longest).contains(&length.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_lives_as_long_as_named_and_an_upload_seven_days() {
        for good in ["1s", "30m", "4h", "7d", "8d", "365d"] {
            assert!(check(good.parse().unwrap()).is_ok(), "{good}");
        }
        for bad in ["0s", "500ms", "36501d"] {
            assert!(check(bad.parse().unwrap()).is_err(), "{bad}");
        }
        assert!(check_upload("7d".parse().unwrap()).is_ok());
        assert!(check_upload("8d".parse().unwrap()).is_err());
        assert!("4h; echo bad".parse::<Deadline>().is_err());
    }
}
