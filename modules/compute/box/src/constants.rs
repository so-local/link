//! Box's names that TOML can't hold: each read where it's used by this
//! one name.

use std::time::Duration;

/// The variable `lnk box run` and `ssh` set to the name of the box here
/// they run in: `lnk box user` refuses there.
pub const HERE_BOX: &str = "LNK_BOX_HERE";

/// The most a box's answer read whole may be (a script's output, a
/// socket's folder): more is refused, never held in memory.
pub const MOST_OUTPUT: u64 = 16 * 1024 * 1024;

/// The most of one line of a box's output held before it's shown: a
/// longer line is shown in parts, as it comes.
pub const MOST_OF_A_LINE: usize = 64 * 1024;

/// The folder in `~/Link/Boxes/<name>` that is a box here's home.
pub const HOME: &str = "home";

/// How long after making a machine its cloud may still leave it out of a
/// list: AWS's answers follow a change only eventually, most often within
/// seconds.
pub const LISTED_WITHIN: Duration = Duration::from_secs(60);

/// How long a cloud may take to make a machine it was asked for, before
/// [`LISTED_WITHIN`] counts: a box's record says when it was asked, never
/// when it answered.
pub const MADE_WITHIN: Duration = Duration::from_secs(600);

/// How many times a cloud is asked again in [`LISTED_WITHIN`], evenly.
pub const LIST_TIMES: u32 = 12;

/// How often a box with a port forwarded to it is looked at for users of
/// its own, whose port it would be too.
pub const USERS_EVERY: Duration = Duration::from_secs(5);

/// What `ssh` exits with when it couldn't connect (its own error, never
/// the remote command's).
pub const SSH_FAILED: i32 = 255;
