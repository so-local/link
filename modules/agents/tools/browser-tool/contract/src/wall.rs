//! What keeps the browser's pages in on this OS: Link's sandbox around
//! Chromium, or Chromium's own sandbox beside Link's proxy. It's a
//! decision each OS makes, never a setting: on Linux Chromium's own
//! sandbox can't start inside Link's, and on macOS Chromium can't start
//! inside Link's at all.

/// The wall that keeps the browser's pages in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wall {
    /// Link's sandbox, `lnk sandbox run`, around Chromium, whose own
    /// sandbox is off: Chromium's needs a user namespace, which Link's
    /// sandbox refuses to the programs it runs. Linux's.
    Link,
    /// Chromium's own sandbox, with no wall of Link's around Chromium,
    /// beside the proxy `lnk sandbox wrap` gives a program with no wall:
    /// Chromium's helper processes can't apply their own Seatbelt profile
    /// inside Link's, and it can't start in one open far enough to let
    /// them. macOS's.
    Chromium,
}

impl Wall {
    /// The wall on this OS.
    pub fn here() -> Wall {
        match cfg!(target_os = "macos") {
            true => Wall::Chromium,
            false => Wall::Link,
        }
    }

    /// Whether `serve` is given Link's sandbox after its `--`: with
    /// [`Wall::Link`] alone.
    pub fn takes_sandbox(self) -> bool {
        self == Wall::Link
    }
}

#[cfg(test)]
mod tests {
    use super::Wall;

    /// Linux keeps Chromium in Link's sandbox, and macOS in Chromium's
    /// own, and only Link's is given after `serve`'s `--`.
    #[test]
    fn each_os_has_its_wall() {
        let here = Wall::here();
        assert_eq!(here == Wall::Chromium, cfg!(target_os = "macos"));
        assert!(Wall::Link.takes_sandbox() && !Wall::Chromium.takes_sandbox());
    }
}
