//! Newline-delimited JSON over async byte streams.
//!
//! Claude's stream-json and Codex's app-server both send one JSON value per
//! line on stdout and read one per line on stdin.

use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines};

/// The longest line accepted from a CLI. Claude's `initialize` reply lists
/// every command and skill the user has, so lines run to tens of kilobytes.
/// The check runs after a line is read: it stops a runaway line from being
/// parsed and passed on, not from being buffered.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// What one line of CLI output was.
#[derive(Debug, PartialEq)]
pub enum Line {
    Json(Value),
    /// A line that is not JSON, such as a warning a CLI printed to stdout.
    /// Kept so the caller can log it rather than drop it silently.
    Text(String),
}

/// Reads lines from a CLI's stdout.
pub struct JsonLineReader<R> {
    lines: Lines<BufReader<R>>,
}

impl<R: AsyncRead + Unpin> JsonLineReader<R> {
    pub fn new(reader: R) -> Self {
        Self {
            lines: BufReader::new(reader).lines(),
        }
    }

    /// The next line, or `None` at end of stream.
    pub async fn next(&mut self) -> std::io::Result<Option<Line>> {
        loop {
            let Some(raw) = self.lines.next_line().await? else {
                return Ok(None);
            };
            if raw.len() > MAX_LINE_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("a line of {} bytes is over the {} byte limit", raw.len(), MAX_LINE_BYTES),
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            return Ok(Some(match serde_json::from_str::<Value>(trimmed) {
                Ok(value) => Line::Json(value),
                Err(_) => Line::Text(raw),
            }));
        }
    }
}

/// Write one JSON value as a line and flush it. Tests use it to play the
/// CLI's side; the session writes with [`write_json_while_read`].
#[cfg(test)]
pub async fn write_json<W: AsyncWrite + Unpin>(writer: &mut W, value: &Value) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}

/// Why [`write_json_while_read`] failed.
#[derive(Debug)]
pub enum WriteError {
    /// The reader took no bytes for the whole stall time. `written` of
    /// `total` bytes reached it, so the line on the other side is cut off.
    Stalled { written: usize, total: usize },
    Io(std::io::Error),
}

/// Write one JSON value as a line, failing only when the reader stops
/// taking bytes for `stall`.
///
/// A fixed limit on the whole write fails a large message, such as one
/// carrying an image, to a reader that is slow but still reading. Each
/// write call and the final flush get their own `stall` limit instead, so
/// a working reader always gets the whole line and a stuck one fails
/// within `stall` of its last progress.
pub async fn write_json_while_read<W: AsyncWrite + Unpin>(
    writer: &mut W,
    value: &Value,
    stall: Duration,
) -> Result<(), WriteError> {
    let mut line = serde_json::to_vec(value).map_err(|e| WriteError::Io(e.into()))?;
    line.push(b'\n');
    let total = line.len();
    let mut written = 0;
    while written < total {
        let n = tokio::time::timeout(stall, writer.write(&line[written..]))
            .await
            .map_err(|_| WriteError::Stalled { written, total })?
            .map_err(WriteError::Io)?;
        if n == 0 {
            return Err(WriteError::Io(std::io::ErrorKind::WriteZero.into()));
        }
        written += n;
    }
    tokio::time::timeout(stall, writer.flush())
        .await
        .map_err(|_| WriteError::Stalled { written, total })?
        .map_err(WriteError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{duplex, AsyncReadExt};

    /// A JSON line of about `len` bytes.
    fn big_value(len: usize) -> Value {
        json!({ "data": "x".repeat(len) })
    }

    #[tokio::test]
    async fn a_slow_reader_gets_the_whole_line() {
        let (mut ours, mut theirs) = duplex(4 * 1024);
        let value = big_value(256 * 1024);
        // The reader takes 4 KB every 5 ms, so the whole line needs far
        // longer than the stall limit, but no single wait reaches it.
        let reader = tokio::spawn(async move {
            let mut got = Vec::new();
            let mut buf = [0u8; 4 * 1024];
            loop {
                tokio::time::sleep(Duration::from_millis(5)).await;
                match theirs.read(&mut buf).await.unwrap() {
                    0 => return got,
                    n => got.extend_from_slice(&buf[..n]),
                }
            }
        });
        let started = std::time::Instant::now();
        write_json_while_read(&mut ours, &value, Duration::from_millis(100)).await.unwrap();
        assert!(started.elapsed() > Duration::from_millis(100), "the test reader was not slow enough");
        drop(ours);
        let got = reader.await.unwrap();
        assert_eq!(got.last(), Some(&b'\n'));
        assert_eq!(serde_json::from_slice::<Value>(&got).unwrap(), value);
    }

    #[tokio::test]
    async fn a_reader_that_stops_is_reported_with_the_bytes_written() {
        let (mut ours, _theirs) = duplex(4 * 1024);
        let value = big_value(64 * 1024);
        match write_json_while_read(&mut ours, &value, Duration::from_millis(50)).await {
            Err(WriteError::Stalled { written, total }) => {
                assert_eq!(written, 4 * 1024);
                assert_eq!(total, serde_json::to_vec(&value).unwrap().len() + 1);
            }
            other => panic!("expected a stall, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn reads_json_and_keeps_text_lines() {
        let input: &[u8] = b"{\"a\":1}\n\nnot json\n{\"b\":2}\n";
        let mut reader = JsonLineReader::new(input);
        assert_eq!(reader.next().await.unwrap(), Some(Line::Json(json!({"a": 1}))));
        assert_eq!(reader.next().await.unwrap(), Some(Line::Text("not json".into())));
        assert_eq!(reader.next().await.unwrap(), Some(Line::Json(json!({"b": 2}))));
        assert_eq!(reader.next().await.unwrap(), None);
    }

    #[tokio::test]
    async fn writes_one_line_per_value() {
        let mut out: Vec<u8> = Vec::new();
        write_json(&mut out, &json!({"a": 1})).await.unwrap();
        write_json(&mut out, &json!("b")).await.unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "{\"a\":1}\n\"b\"\n");
    }
}
