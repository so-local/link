//! Verified immutable downloads, shared across checkouts under a byte budget.

use anyhow::ensure;
use link_format::WithinExt;
use std::{
    future::Future,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The waits before each further try of a download. A busy host is given
/// minutes: GitHub's turns away an address many share, as a phone's hotspot
/// does, for longer than the first three.
const WAITS: [Duration; 5] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];

/// How many of [`WAITS`] a host that can't be reached at all is given: a
/// machine with no connection is its person's to mend, so they hear sooner.
const UNREACHABLE_WAITS: usize = 3;

/// The body at `url`, at most `limit` bytes. A host that's busy (429),
/// failing (5xx) or cut off is asked again after each of `waits`, or after
/// longer where it asks for longer. One never reached is asked fewer times
/// ([`UNREACHABLE_WAITS`]).
async fn fetched(url: &str, limit: u64, waits: &[Duration]) -> Result<Vec<u8>, link_fetch::Error> {
    let client = link_fetch::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .streaming(Duration::from_secs(60))
        .outside()
        .follow_redirects(10)
        .build()?;
    let longest = waits.iter().max().copied().unwrap_or_default();
    let mut waits = waits.iter().enumerate();
    loop {
        let failed = match client.get(url).limit(limit).bytes().await {
            Ok(body) => return Ok(body),
            Err(failed) => failed,
        };
        let asked = match &failed {
            link_fetch::Error::Later(refusal) | link_fetch::Error::Failed(refusal) => {
                refusal.retry_after()
            }
            link_fetch::Error::Unreachable { .. } => None,
            _ => return Err(failed),
        };
        let unreachable = matches!(failed, link_fetch::Error::Unreachable { .. });
        let wait = match waits.next() {
            Some((tried, &wait)) if !unreachable || tried < UNREACHABLE_WAITS => wait,
            _ => return Err(failed),
        };
        let wait = until_next(wait, asked, longest);
        link_format::aside(link_format::Report::warning(link_format::sentence!(
            "A download failed, so Link tries it again in {} seconds: {}.",
            wait.as_secs().to_string(),
            failed.to_string()
        )));
        #[allow(clippy::disallowed_methods, reason = "a wait the host asks for")]
        tokio::time::sleep(wait).await;
    }
}

/// How long to wait for the next try: `wait`, or as long as the host
/// `asked` where that's longer, up to the `longest`. One that asks for less,
/// as GitHub's servers ask for 0 seconds when they're full, would have
/// every try at once.
fn until_next(wait: Duration, asked: Option<Duration>, longest: Duration) -> Duration {
    asked.map_or(wait, |asked| asked.clamp(wait, longest.max(wait)))
}

pub struct Cache {
    root: PathBuf,
    budget: u64,
}
impl Cache {
    pub fn shared() -> anyhow::Result<Self> {
        let root = match std::env::var_os("LNK_ARTIFACT_CACHE") {
            Some(root) => PathBuf::from(root),
            None => link_files::layout::Hidden::Artifacts.try_path()?,
        };
        let budget = std::env::var("LNK_ARTIFACT_BUDGET")
            .ok()
            .map(|v| v.parse::<u64>())
            .transpose()
            .within("LNK_ARTIFACT_BUDGET is a byte count")?
            .unwrap_or(2 * 1024 * 1024 * 1024);
        ensure!(budget > 0, "artifact cache budget must be positive");
        Ok(Self { root, budget })
    }
    pub async fn bytes(&self, url: &str, digest: &str, max_bytes: u64) -> anyhow::Result<Vec<u8>> {
        ensure!(
            url.starts_with("https://"),
            "pinned downloads require HTTPS"
        );
        self.acquire(digest, max_bytes, || async {
            fetched(url, max_bytes.min(self.budget), &WAITS)
                .await
                .within(format!("downloading {url}"))
        })
        .await
    }
    async fn acquire<F, Fut>(
        &self,
        digest: &str,
        max_bytes: u64,
        fetch: F,
    ) -> anyhow::Result<Vec<u8>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = anyhow::Result<Vec<u8>>>,
    {
        ensure!(
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "artifact needs a SHA-256 content identity"
        );
        link_files::create_private_dir(&self.root)?;
        let lock_path = self.root.join(".lock");
        let lock = tokio::task::spawn_blocking(move || link_files::lock_file(&lock_path)).await??;
        let cached = self.root.join(digest);
        let mut bytes = None;
        if let Ok(meta) = std::fs::symlink_metadata(&cached) {
            if meta.file_type().is_file() && meta.len() <= max_bytes.min(self.budget) {
                let found = std::fs::read(&cached)?;
                if link_digest::sha256(&found) == digest {
                    bytes = Some(found);
                }
            }
            if bytes.is_none() {
                std::fs::remove_file(&cached)?;
            }
        }
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => {
                let bytes = fetch().await?;
                ensure!(
                    bytes.len() as u64 <= max_bytes.min(self.budget),
                    "artifact exceeds its size or cache bound"
                );
                ensure!(
                    link_digest::sha256(&bytes) == digest,
                    "artifact integrity check failed"
                );
                self.prune(bytes.len() as u64, None)?;
                let partial = self.root.join(format!(
                    "download-{}-{}",
                    std::process::id(),
                    link_files::random_token()?
                ));
                let written = (|| -> anyhow::Result<()> {
                    link_files::write_private(&partial, &bytes)?;
                    std::fs::File::open(&partial)?.sync_all()?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o444))?;
                    }
                    std::fs::rename(&partial, &cached)?;
                    Ok(())
                })();
                if written.is_err() {
                    link_format::aside_unless_missing(&partial, std::fs::remove_file(&partial));
                }
                written?;
                bytes
            }
        };
        std::fs::File::open(&cached)?.set_modified(SystemTime::now())?;
        self.prune(0, Some(&cached))?;
        drop(lock);
        Ok(bytes)
    }
    fn prune(&self, reserve: u64, keep: Option<&Path>) -> anyhow::Result<()> {
        let mut files = vec![];
        let mut total = 0u64;
        for entry in std::fs::read_dir(&self.root)?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.len() != 64
                || !name.bytes().all(|b| b.is_ascii_hexdigit())
                || !entry.file_type()?.is_file()
            {
                continue;
            }
            let meta = entry.metadata()?;
            total = total.saturating_add(meta.len());
            files.push((meta.modified()?, entry.path(), meta.len()));
        }
        files.sort();
        for (_, path, len) in files {
            if total.saturating_add(reserve) <= self.budget {
                break;
            }
            if keep == Some(path.as_path()) {
                continue;
            }
            std::fs::remove_file(path)?;
            total = total.saturating_sub(len);
        }
        ensure!(
            total.saturating_add(reserve) <= self.budget,
            "selected artifact exceeds the cache budget"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A server giving `answers` in turn, one a connection, each after the
    /// request is read whole, and how many it was asked.
    fn server(answers: &'static [&str]) -> (String, std::thread::JoinHandle<usize>) {
        use std::io::{BufRead, Write};
        let held = link_test_kit::net::Held::loopback();
        let url = format!("http://{}/file", held.address());
        let listener = held.listener();
        let asked = std::thread::spawn(move || {
            let mut asked = 0;
            for answer in answers {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = std::io::BufReader::new(stream);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                reader.get_mut().write_all(answer.as_bytes()).unwrap();
                asked += 1;
            }
            asked
        });
        (url, asked)
    }

    #[tokio::test]
    async fn a_busy_or_cut_download_is_tried_again() {
        let (url, asked) = server(&[
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nhalf",
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfile",
        ]);
        let got = fetched(&url, 100, &[Duration::ZERO; 3]).await.unwrap();
        assert_eq!(got, b"file");
        assert_eq!(asked.join().unwrap(), 3);
    }

    /// A busy host is given longer than one that can't be reached.
    #[test]
    fn a_busy_host_is_given_minutes_and_no_connection_less() {
        let total = |waits: &[Duration]| waits.iter().sum::<Duration>().as_secs();
        assert_eq!(total(&WAITS), 222);
        assert_eq!(total(&WAITS[..UNREACHABLE_WAITS]), 42);
    }

    /// With no host to answer, only the first waits are taken.
    #[tokio::test]
    async fn a_host_never_reached_ends_after_its_fewer_waits() {
        let held = link_test_kit::net::HeldNumber::port();
        let url = format!("http://127.0.0.1:{}", held.port_number());
        // The waits past those would outlast the test's deadline.
        let mut waits = vec![Duration::ZERO; UNREACHABLE_WAITS];
        waits.push(Duration::from_secs(3600));
        let failed = tokio::time::timeout(Duration::from_secs(20), fetched(&url, 10, &waits))
            .await
            .expect("it waited for a host that isn't there");
        assert!(matches!(failed, Err(link_fetch::Error::Unreachable { .. })));
    }

    #[test]
    fn a_host_that_asks_for_no_wait_still_gets_one() {
        let [first, .., longest] = WAITS;
        let after = |asked: Option<u64>| until_next(first, asked.map(Duration::from_secs), longest);
        assert_eq!(after(None), first);
        assert_eq!(after(Some(0)), first);
        assert_eq!(after(Some(5)), Duration::from_secs(5));
        assert_eq!(after(Some(600)), longest);
    }

    #[tokio::test]
    async fn a_missing_file_is_asked_for_once() {
        let (url, asked) =
            server(&["HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"]);
        let refused = fetched(&url, 100, &[Duration::ZERO; 3]).await.unwrap_err();
        assert_eq!(refused.status(), Some(404));
        assert_eq!(asked.join().unwrap(), 1);
    }

    #[tokio::test]
    async fn shared_content_is_checked_and_bounded_while_callers_own_their_bytes() {
        let root = link_test_kit::TempDir::new("artifact-cache");
        let bytes = b"one immutable download".to_vec();
        let digest = link_digest::sha256(&bytes);
        let first = Cache {
            root: root.join("cache"),
            budget: 30,
        };
        let mut local = first
            .acquire(&digest, 30, || async { Ok(bytes.clone()) })
            .await
            .unwrap();
        let second = Cache {
            root: first.root.clone(),
            budget: 30,
        };
        let other = second
            .acquire(&digest, 30, || async {
                panic!("warm cache downloaded again")
            })
            .await
            .unwrap();
        local[0] = b'X';
        assert_eq!(other, bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                first.root.join(&digest),
                std::fs::Permissions::from_mode(0o644),
            )
            .unwrap();
        }
        std::fs::write(first.root.join(&digest), b"corrupted").unwrap();
        assert_eq!(
            second
                .acquire(&digest, 30, || async { Ok(bytes.clone()) })
                .await
                .unwrap(),
            bytes
        );
        assert!(
            second
                .acquire(&"0".repeat(64), 30, || async { Ok(bytes.clone()) })
                .await
                .is_err()
        );
        let replacement = b"a different immutable file".to_vec();
        let next = link_digest::sha256(&replacement);
        second
            .acquire(&next, 30, || async { Ok(replacement) })
            .await
            .unwrap();
        assert!(!first.root.join(digest).exists());
    }
}

#[cfg(test)]
link_test_kit::program!(system);
