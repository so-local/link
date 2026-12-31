//! One checked request sent to a runtime, and its answer read back: its
//! body to the end its head says, and nothing the program sends after.

use anyhow::ensure;
use link_sandbox_route::io::{Activity, until_idle};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

/// What's left to send of a request's body.
pub(super) enum Body {
    /// This many bytes.
    Length(u64),
    /// Chunks, to the last.
    Chunks,
}

/// The longest line of a chunked body (a chunk's size, a trailer).
const MAX_LINE: u64 = 4096;

/// The most trailers read past a chunked body's last chunk.
const MAX_TRAILERS: usize = 64;

/// Sends `runtime` the rest of `client`'s request, `body`, `early` of it
/// read already, and `client` the answer, until both end or nothing
/// crosses for the idle time.
pub(super) async fn join<C, R>(
    client: C,
    early: Vec<u8>,
    body: Body,
    mut runtime: R,
) -> anyhow::Result<()>
where
    C: AsyncRead + AsyncWrite + Unpin,
    R: AsyncRead + AsyncWrite + Unpin,
{
    // The runtime's side alone is watched: what the program sends past its
    // request keeps nothing open.
    let activity = Activity::new();
    let (mut answer, mut request) = tokio::io::split(activity.watch(&mut runtime));
    let (client_in, mut client_out) = tokio::io::split(client);
    let mut client_in = BufReader::new(std::io::Cursor::new(early).chain(client_in));
    let sending = async {
        send(&mut client_in, body, &mut request).await?;
        // Nothing more is the runtime's. The program's end still is: a
        // runtime stops working on an answer nobody waits for.
        tokio::io::copy(&mut client_in, &mut tokio::io::sink()).await?;
        shut(&mut request).await;
        Ok(())
    };
    let answering = async {
        tokio::io::copy(&mut answer, &mut client_out).await?;
        shut(&mut client_out).await;
        Ok(())
    };
    let both = async { tokio::try_join!(sending, answering).map(|_| ()) };
    until_idle(&activity, both).await
}

/// Ends what's written to `stream`, whose other end may have gone first.
async fn shut<W: AsyncWrite + Unpin>(stream: &mut W) {
    link_format::Reported::reported(stream.shutdown().await, "shut a stream down");
}

/// Sends `body` of `from` to `to`. Chunks are written afresh, each its
/// size and its data, so the runtime reads the end that was read here.
async fn send<R, W>(from: &mut BufReader<R>, body: Body, to: &mut W) -> anyhow::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    if let Body::Length(length) = body {
        return exactly(from, length, to).await;
    }
    loop {
        let size = size(&line(from).await?)?;
        if size == 0 {
            break;
        }
        to.write_all(format!("{size:x}\r\n").as_bytes()).await?;
        exactly(from, size, to).await?;
        ensure!(line(from).await?.is_empty(), "a chunk longer than it said");
        to.write_all(b"\r\n").await?;
    }
    let mut trailers = 0;
    while !line(from).await?.is_empty() {
        trailers += 1;
        ensure!(trailers <= MAX_TRAILERS, "too many trailers");
    }
    to.write_all(b"0\r\n\r\n").await?;
    Ok(())
}

/// `length` bytes of `from` to `to`.
async fn exactly<R, W>(from: &mut BufReader<R>, length: u64, to: &mut W) -> anyhow::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let sent = tokio::io::copy_buf(&mut from.take(length), to).await?;
    ensure!(sent == length, "the request's body didn't arrive whole");
    Ok(())
}

/// The next line of a chunked body, without its end.
async fn line<R: AsyncRead + Unpin>(from: &mut BufReader<R>) -> anyhow::Result<Vec<u8>> {
    let mut line = Vec::new();
    from.take(MAX_LINE).read_until(b'\n', &mut line).await?;
    ensure!(
        line.ends_with(b"\r\n"),
        "a chunked body's line without its end"
    );
    line.truncate(line.len() - 2);
    Ok(line)
}

/// The size a chunk's `line` says, before any extension.
fn size(line: &[u8]) -> anyhow::Result<u64> {
    let digits = line.split(|byte| *byte == b';').next().unwrap_or_default();
    let digits = digits.trim_ascii();
    ensure!(
        (1..=15).contains(&digits.len()) && digits.iter().all(u8::is_ascii_hexdigit),
        "a chunk without a size"
    );
    Ok(u64::from_str_radix(std::str::from_utf8(digits)?, 16)?)
}
