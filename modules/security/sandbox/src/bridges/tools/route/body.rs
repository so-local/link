//! A call's body, read whole as its head says.

use anyhow::ensure;
use tokio::io::{AsyncRead, AsyncReadExt};

/// `length` bytes of body: `rest` and what follows it.
pub(super) async fn read_body<S: AsyncRead + Unpin>(
    client: &mut S,
    mut body: Vec<u8>,
    length: usize,
) -> anyhow::Result<Vec<u8>> {
    ensure!(
        body.len() <= length,
        "more than one request on the connection"
    );
    let mut chunk = vec![0u8; 64 * 1024];
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = client.read(&mut chunk[..want]).await?;
        ensure!(n > 0, "the connection closed mid-body");
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(body)
}
