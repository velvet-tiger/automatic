//! The stash list. Every worktree shares it, and another session can push a
//! stash at any time, so each entry is named by its commit hash, never by
//! its position (`stash@{n}`).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

use super::diff::split_nul;
use super::GitRepo;

/// Stashes listed. A longer list is cut short.
pub const MAX_STASHES: usize = 100;

/// The `--format` for [`parse_stashes`].
const STASH_FORMAT: &str = "--format=%H%x00%P%x00%cI%x00%gs";
const STASH_FIELDS: usize = 4;

/// One stash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashEntry {
    /// The stash commit's full hash.
    pub hash: String,
    /// The message given when stashing, or git's `WIP on ...` text.
    pub message: String,
    /// The branch it was made on. `None` on a detached HEAD.
    pub branch: Option<String>,
    /// When it was made, ISO 8601.
    pub timestamp: String,
    /// Files it holds, untracked ones included.
    pub files: usize,
}

/// A stash as the reflog lists it, before its files are counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedStash {
    pub(crate) hash: String,
    pub(crate) parents: Vec<String>,
    pub(crate) timestamp: String,
    pub(crate) subject: String,
}

/// Parse `git log -g -z` output written with [`STASH_FORMAT`].
pub(crate) fn parse_stashes(output: &[u8]) -> Vec<ParsedStash> {
    let text = String::from_utf8_lossy(output);
    let fields: Vec<&str> = text.split('\0').collect();
    let mut stashes = Vec::new();
    for record in fields.chunks(STASH_FIELDS) {
        let [hash, parents, timestamp, subject] = record else {
            break;
        };
        let hash = hash.trim();
        if !(hash.len() == 40 || hash.len() == 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            break;
        }
        stashes.push(ParsedStash {
            hash: hash.to_string(),
            parents: parents
                .split(' ')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect(),
            timestamp: timestamp.to_string(),
            subject: subject.to_string(),
        });
    }
    stashes
}

/// The branch and message in a stash's reflog subject: `On <branch>: <msg>`
/// for a named stash, `WIP on <branch>: <commit>` otherwise. A detached
/// HEAD shows as `(no branch)`. A named stash shows its message alone; any
/// other keeps git's whole text.
pub(crate) fn split_subject(subject: &str) -> (Option<String>, String) {
    let (named, rest) = if let Some(rest) = subject.strip_prefix("On ") {
        (true, rest)
    } else if let Some(rest) = subject.strip_prefix("WIP on ") {
        (false, rest)
    } else {
        return (None, subject.to_string());
    };
    let Some((branch, message)) = rest.split_once(": ") else {
        return (None, subject.to_string());
    };
    let branch = (branch != "(no branch)").then(|| branch.to_string());
    (
        branch,
        if named {
            message.to_string()
        } else {
            subject.to_string()
        },
    )
}

/// Stash file counts already read, by stash commit hash. A commit never
/// changes, so a count never goes stale, and a refresh reads only new
/// stashes. Cleared when it holds [`MAX_CACHED_COUNTS`].
static COUNTS: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
const MAX_CACHED_COUNTS: usize = 1000;

fn counts() -> std::sync::MutexGuard<'static, HashMap<String, usize>> {
    COUNTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The cached count for `hash`. The lock is held only for the lookup,
/// never while git runs.
fn cached_count(hash: &str) -> Option<usize> {
    counts().get(hash).copied()
}

fn remember_count(hash: &str, files: usize) {
    let mut cache = counts();
    if cache.len() >= MAX_CACHED_COUNTS {
        cache.clear();
    }
    cache.insert(hash.to_string(), files);
}

impl GitRepo {
    /// Every stash, newest first, with its file count.
    pub fn stashes(&self) -> Result<Vec<StashEntry>, String> {
        let exists = self.output(
            &["for-each-ref", "--format=%(objectname)", "refs/stash"],
            "for-each-ref",
        )?;
        if exists.is_empty() {
            return Ok(Vec::new());
        }
        let count = format!("--max-count={MAX_STASHES}");
        let out = self.output(
            &[
                "log",
                "-g",
                "-z",
                "--no-color",
                "--no-show-signature",
                STASH_FORMAT,
                &count,
                "refs/stash",
                "--",
            ],
            "log",
        )?;
        parse_stashes(&out)
            .into_iter()
            .map(|stash| {
                let files = match cached_count(&stash.hash) {
                    Some(files) => files,
                    None => {
                        let files = self.stash_file_count(&stash)?;
                        remember_count(&stash.hash, files);
                        files
                    }
                };
                let (branch, message) = split_subject(&stash.subject);
                Ok(StashEntry {
                    hash: stash.hash,
                    message,
                    branch,
                    timestamp: stash.timestamp,
                    files,
                })
            })
            .collect()
    }

    /// The tracked files a stash changed against its base, plus the
    /// untracked files it saved.
    fn stash_file_count(&self, stash: &ParsedStash) -> Result<usize, String> {
        let Some(base) = stash.parents.first() else {
            return Ok(0);
        };
        let tracked = self.output(
            &[
                "diff-tree",
                "-r",
                "-z",
                "--name-only",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--end-of-options",
                base,
                &stash.hash,
                "--",
            ],
            "diff-tree",
        )?;
        let mut files: BTreeSet<String> = split_nul(&tracked).into_iter().collect();
        if let Some(untracked) = stash.parents.get(2) {
            // `ls-tree` reads a `--` as a path, so none follows the tree.
            let listed = self.output(
                &[
                    "ls-tree",
                    "-r",
                    "-z",
                    "--name-only",
                    "--full-tree",
                    "--end-of-options",
                    untracked,
                ],
                "ls-tree",
            )?;
            files.extend(split_nul(&listed));
        }
        Ok(files.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: &str = "1111111111111111111111111111111111111111";
    const H2: &str = "2222222222222222222222222222222222222222";

    #[test]
    fn parses_stash_records() {
        let out = format!("{H1}\0{H2} {H2}\02026-12-01T10:00:00Z\0On main: WIP before rebase\0{H2}\0{H1}\02026-11-01T10:00:00Z\0WIP on (no branch): 1234567 x\0");
        let stashes = parse_stashes(out.as_bytes());
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].parents.len(), 2);
        assert_eq!(stashes[1].subject, "WIP on (no branch): 1234567 x");
        assert!(parse_stashes(b"").is_empty());
    }

    #[test]
    fn counts_are_remembered_by_hash() {
        let hash = "9".repeat(40);
        assert_eq!(cached_count(&hash), None);
        remember_count(&hash, 3);
        assert_eq!(cached_count(&hash), Some(3));
    }

    #[test]
    fn subjects_give_the_branch_and_message() {
        assert_eq!(
            split_subject("On main: WIP before rebase"),
            (Some("main".into()), "WIP before rebase".into())
        );
        assert_eq!(
            split_subject("WIP on feature/x: abc123 fix: thing"),
            (
                Some("feature/x".into()),
                "WIP on feature/x: abc123 fix: thing".into()
            )
        );
        assert_eq!(
            split_subject("WIP on (no branch): abc x"),
            (None, "WIP on (no branch): abc x".into())
        );
        assert_eq!(split_subject("autostash"), (None, "autostash".into()));
    }
}
