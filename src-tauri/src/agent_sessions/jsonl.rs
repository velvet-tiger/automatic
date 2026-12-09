//! Newline-delimited JSON over async byte streams.
//!
//! Claude's stream-json and Codex's app-server both send one JSON value per
//! line on stdout and read one per line on stdin.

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

/// `value` as one line of JSON, ending in a newline.
pub fn json_line(value: &Value) -> serde_json::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

/// Write `line`, which already ends in a newline, and flush it.
pub async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, line: &[u8]) -> std::io::Result<()> {
    writer.write_all(line).await?;
    writer.flush().await
}

/// Write one JSON value as a line and flush it. Tests use it to play the
/// CLI's side.
#[cfg(test)]
pub async fn write_json<W: AsyncWrite + Unpin>(writer: &mut W, value: &Value) -> std::io::Result<()> {
    write_line(writer, &json_line(value)?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    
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
