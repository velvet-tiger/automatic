//! Reading git's `--progress` output for the Git area's network actions,
//! and cleaning what git printed before it is shown.
//!
//! git redraws a progress line by ending it with a carriage return, and
//! ends it with a line feed once that step is done. [`ProgressReader`]
//! turns each line into a phase and a percentage for the header notice,
//! and keeps the other lines (errors, hook output, the server's messages)
//! for the action's result, so a long progress stream cannot push them out
//! of the kept output.
//!
//! Pure: no git runs here.

use serde::Serialize;

/// One step of a network action, as the header shows it: "Writing objects
/// 62%".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressUpdate {
    /// The step, in git's words, such as "Receiving objects".
    pub phase: String,
    /// How far the step is, 0 to 100. `None` for a step git counts without
    /// a total, such as "Enumerating objects".
    pub percent: Option<u8>,
}

/// Where progress goes while a network action runs. The desktop app sends
/// it to the window as an event; tests collect it.
pub trait ProgressSink: Send + Sync {
    fn report(&self, update: &ProgressUpdate);
}

/// A sink that drops every update, for callers nobody watches.
pub struct NoProgress;

impl ProgressSink for NoProgress {
    fn report(&self, _update: &ProgressUpdate) {}
}

/// The steps git reports that the header names. Others are kept as text.
const PHASES: [&str; 8] = [
    "Enumerating objects",
    "Counting objects",
    "Compressing objects",
    "Writing objects",
    "Receiving objects",
    "Resolving deltas",
    "Checking connectivity",
    "Updating files",
];

/// Bytes of non-progress output kept. Past this the rest is dropped.
pub(crate) const MAX_KEPT: usize = 64 * 1024;
/// The longest line held while waiting for its end. A line longer than this
/// is cut, so output with no line breaks cannot fill memory.
const MAX_LINE: usize = 4 * 1024;

/// Parse one progress line, without its line ending: `Phase: 62% (31/50)`
/// or `Phase: 31`, either with a `remote: ` prefix. `None` for any other
/// line.
pub fn parse_progress_line(line: &str) -> Option<ProgressUpdate> {
    let line = line.trim_start();
    let line = line
        .strip_prefix("remote:")
        .map(str::trim_start)
        .unwrap_or(line);
    let (phase, rest) = line.split_once(':')?;
    let phase = phase.trim();
    if !PHASES.contains(&phase) {
        return None;
    }
    let rest = rest.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let after = &rest[digits.len()..];
    let percent = match after.strip_prefix('%') {
        Some(_) => Some(digits.parse::<u32>().ok()?.min(100) as u8),
        None => None,
    };
    Some(ProgressUpdate {
        phase: phase.to_string(),
        percent,
    })
}

/// Reads git's error output as it arrives: reports progress to a sink and
/// keeps every other line.
pub(crate) struct ProgressReader {
    sink: std::sync::Arc<dyn ProgressSink>,
    line: Vec<u8>,
    kept: Vec<u8>,
    last: Option<ProgressUpdate>,
}

impl ProgressReader {
    pub(crate) fn new(sink: std::sync::Arc<dyn ProgressSink>) -> Self {
        Self {
            sink,
            line: Vec::new(),
            kept: Vec::new(),
            last: None,
        }
    }

    /// Take the next bytes git printed.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            match byte {
                b'\r' => self.end_line(false),
                b'\n' => self.end_line(true),
                _ if self.line.len() < MAX_LINE => self.line.push(byte),
                _ => {}
            }
        }
    }

    /// The output that was not progress, with any part still unended.
    pub(crate) fn finish(&mut self) -> String {
        if !self.line.is_empty() {
            self.end_line(true);
        }
        String::from_utf8_lossy(&self.kept).into_owned()
    }

    /// One line ended. A redrawn line (`\r`) that is not progress is a
    /// partial line some tools print; it is kept only once it ends with a
    /// line feed, so it is not kept twice.
    fn end_line(&mut self, finished: bool) {
        let line = String::from_utf8_lossy(&self.line).into_owned();
        self.line.clear();
        if let Some(update) = parse_progress_line(&line) {
            if self.last.as_ref() != Some(&update) {
                self.sink.report(&update);
                self.last = Some(update);
            }
            return;
        }
        let text = line.trim_end();
        if !finished || text.is_empty() || is_quiet_line(text) {
            return;
        }
        let room = MAX_KEPT.saturating_sub(self.kept.len());
        let bytes = text.as_bytes();
        let take = bytes.len().min(room.saturating_sub(1));
        if take > 0 {
            self.kept.extend_from_slice(&bytes[..take]);
            self.kept.push(b'\n');
        }
    }
}

/// Lines git prints around progress that say nothing to the user.
fn is_quiet_line(line: &str) -> bool {
    let line = line
        .strip_prefix("remote:")
        .map(str::trim_start)
        .unwrap_or(line);
    line.starts_with("Delta compression using up to")
        || line.starts_with("Total ")
        || line.is_empty()
}

/// `text` with the user name and password taken out of every URL in it,
/// so a credential in a remote's address never reaches the window, a log
/// or an error. `https://user:token@host/x` becomes `https://host/x`.
pub fn hide_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        // The authority runs to the first character that cannot be in it.
        let end = after
            .find(|c: char| {
                c == '/' || c == '?' || c == '#' || c.is_whitespace() || "'\"<>()[]{}`".contains(c)
            })
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(sign) => out.push_str(&authority[sign + 1..]),
            None => out.push_str(authority),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Collect(Mutex<Vec<ProgressUpdate>>);

    impl ProgressSink for Collect {
        fn report(&self, update: &ProgressUpdate) {
            self.0.lock().unwrap().push(update.clone());
        }
    }

    fn update(phase: &str, percent: Option<u8>) -> ProgressUpdate {
        ProgressUpdate {
            phase: phase.into(),
            percent,
        }
    }

    #[test]
    fn progress_lines_give_a_phase_and_a_percentage() {
        assert_eq!(
            parse_progress_line("Writing objects:  62% (31/50), 1.20 MiB | 2.00 MiB/s"),
            Some(update("Writing objects", Some(62)))
        );
        assert_eq!(
            parse_progress_line("remote: Counting objects: 100% (5/5), done."),
            Some(update("Counting objects", Some(100)))
        );
        assert_eq!(
            parse_progress_line("Enumerating objects: 5, done."),
            Some(update("Enumerating objects", None))
        );
        assert_eq!(
            parse_progress_line("Resolving deltas:   7% (1/14)"),
            Some(update("Resolving deltas", Some(7)))
        );
        assert_eq!(
            parse_progress_line("error: failed to push some refs to 'origin'"),
            None
        );
        assert_eq!(parse_progress_line("To github.com:o/r.git"), None);
        assert_eq!(parse_progress_line("hint: Updates were rejected"), None);
        assert_eq!(parse_progress_line("Writing objects: lots"), None);
    }

    /// What `git push --progress` printed for a small push, carriage
    /// returns and all, with a hook's line and git's error after it.
    const CAPTURED: &[u8] = b"Enumerating objects: 5, done.\n\
Counting objects:  20% (1/5)\rCounting objects: 100% (5/5), done.\n\
Delta compression using up to 8 threads\n\
Compressing objects:  50% (1/2)\rCompressing objects: 100% (2/2), done.\n\
Writing objects:  33% (1/3)\rWriting objects:  66% (2/3)\rWriting objects: 100% (3/3), 284 bytes | 284.00 KiB/s, done.\n\
Total 3 (delta 1), reused 0 (delta 0), pack-reused 0\n\
remote: Resolving deltas: 100% (1/1), completed with 1 local object.\n\
remote: Create a pull request for 'feature' on GitHub by visiting:\n\
remote:      https://github.com/o/r/pull/new/feature\n\
To https://github.com/o/r.git\n\
 ! [rejected]        main -> main (fetch first)\n";

    #[test]
    fn captured_output_reports_each_step_once_and_keeps_the_rest() {
        let sink = Arc::new(Collect::default());
        let mut reader = ProgressReader::new(sink.clone());
        // Fed in uneven chunks, as a pipe hands them over.
        for chunk in CAPTURED.chunks(7) {
            reader.feed(chunk);
        }
        let kept = reader.finish();
        let seen = sink.0.lock().unwrap().clone();
        assert_eq!(
            seen,
            [
                update("Enumerating objects", None),
                update("Counting objects", Some(20)),
                update("Counting objects", Some(100)),
                update("Compressing objects", Some(50)),
                update("Compressing objects", Some(100)),
                update("Writing objects", Some(33)),
                update("Writing objects", Some(66)),
                update("Writing objects", Some(100)),
                update("Resolving deltas", Some(100)),
            ]
        );
        assert_eq!(
            kept,
            "remote: Create a pull request for 'feature' on GitHub by visiting:\n\
remote:      https://github.com/o/r/pull/new/feature\n\
To https://github.com/o/r.git\n\
 ! [rejected]        main -> main (fetch first)\n"
        );
    }

    #[test]
    fn kept_output_is_capped_and_a_line_without_an_end_is_cut() {
        let mut reader = ProgressReader::new(Arc::new(NoProgress));
        for _ in 0..10_000 {
            reader.feed(b"remote: a message line that goes on for a while\n");
        }
        reader.feed(&vec![b'x'; 100_000]);
        let kept = reader.finish();
        assert!(kept.len() <= MAX_KEPT, "{}", kept.len());
    }

    #[test]
    fn url_credentials_are_hidden_anywhere_in_the_text() {
        assert_eq!(
            hide_url_credentials(
                "fatal: unable to access 'https://me:ghp_secret@github.com/o/r.git/': 403"
            ),
            "fatal: unable to access 'https://github.com/o/r.git/': 403"
        );
        assert_eq!(
            hide_url_credentials(
                "To https://x-access-token:t0k@example.com\nand ssh://git@host:22/r"
            ),
            "To https://example.com\nand ssh://host:22/r"
        );
        assert_eq!(hide_url_credentials("https://host/a@b"), "https://host/a@b");
        assert_eq!(
            hide_url_credentials("git@github.com:o/r.git"),
            "git@github.com:o/r.git"
        );
        assert_eq!(hide_url_credentials("no urls"), "no urls");
        assert_eq!(
            hide_url_credentials("ends with https://"),
            "ends with https://"
        );
    }
}
