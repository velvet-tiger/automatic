//! Staging, unstaging, discarding and committing.
//!
//! The queries are reads on [`GitRepo`]: what "Change the last commit"
//! would change, and the staged changes "Write message with AI" sends.
//! The applies are writes on [`WriteRepo`].

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{args, Index, MessageFile, WriteRepo};
use crate::core::git_ops::validate::{check_message, check_repo_path, literal_pathspec};
use crate::core::git_ops::GitRepo;

/// Files one stage or unstage call takes.
pub const MAX_PATHS: usize = 2000;
/// Bytes of staged diff sent to the AI. The summary of every file is sent
/// whatever the size.
pub const MAX_AI_DIFF_BYTES: usize = 48 * 1024;
/// A staged diff larger than this is not read at all for the AI: only the
/// summary goes.
const MAX_AI_DIFF_READ: usize = 1024 * 1024;
/// Bytes of the summary sent.
const MAX_AI_STAT_BYTES: usize = 16 * 1024;
/// Recent commit subjects sent, so the AI can match the repository's style.
const AI_RECENT_SUBJECTS: usize = 10;

/// What "Change the last commit" would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendInfo {
    /// The last commit's full message.
    pub message: String,
    /// The current branch's upstream already has the last commit, so
    /// changing it rewrites history others may have.
    pub on_upstream: bool,
    /// The upstream, such as `origin/main`, when there is one.
    pub upstream: Option<String>,
}

/// The staged changes, cut to size, for writing a commit message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StagedSummary {
    /// `git diff --cached --stat`.
    pub stat: String,
    /// The staged patch, at most [`MAX_AI_DIFF_BYTES`].
    pub patch: String,
    /// The patch was cut short or left out.
    pub truncated: bool,
    /// Subjects of the last few commits, newest first.
    pub recent_subjects: Vec<String>,
}

/// The result of a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitResult {
    /// The new commit's full hash.
    pub hash: String,
}

/// The longest prefix of `text` that fits in `max` bytes, on a character
/// boundary.
pub(crate) fn cut_to(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// `paths`, checked, as literal pathspecs. At least one and at most
/// [`MAX_PATHS`].
fn pathspecs(paths: &[String]) -> Result<Vec<String>, String> {
    if paths.is_empty() || paths.len() > MAX_PATHS {
        return Err(format!("Choose between 1 and {MAX_PATHS} files"));
    }
    paths
        .iter()
        .map(|p| {
            check_repo_path(p)?;
            Ok(literal_pathspec(p))
        })
        .collect()
}

impl GitRepo {
    /// What "Change the last commit" would change. `None` before the first
    /// commit.
    pub fn amend_info(&self) -> Result<Option<AmendInfo>, String> {
        let status = self.status()?;
        let Some(head) = status.head else {
            return Ok(None);
        };
        let message = self.output_capped(
            &[
                "log",
                "-1",
                "--no-color",
                "--no-show-signature",
                "--format=%B",
                "--end-of-options",
                &head,
                "--",
            ],
            "log",
            crate::core::git_ops::validate::MAX_MESSAGE_BYTES * 2,
        )?;
        let message = message
            .map(|m| String::from_utf8_lossy(&m).trim_end().to_string())
            .unwrap_or_default();
        let on_upstream = match (&status.upstream, status.upstream_gone) {
            (Some(_), false) => {
                // Commits in HEAD that the upstream lacks. None means the
                // upstream has HEAD.
                let out = self.output(
                    &["rev-list", "--count", "HEAD", "^@{upstream}", "--"],
                    "rev-list",
                )?;
                String::from_utf8_lossy(&out).trim() == "0"
            }
            _ => false,
        };
        Ok(Some(AmendInfo {
            message,
            on_upstream,
            upstream: status.upstream.filter(|_| !status.upstream_gone),
        }))
    }

    /// The staged changes for writing a commit message: the summary, the
    /// patch cut to [`MAX_AI_DIFF_BYTES`], and recent subjects. External
    /// diff programs and textconv stay off.
    pub fn staged_summary(&self) -> Result<StagedSummary, String> {
        let diff = [
            "diff",
            "--cached",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
        ];
        let stat_args: Vec<&str> = diff.iter().copied().chain(["--stat=120", "--"]).collect();
        let stat = self
            .output_capped(&stat_args, "diff", MAX_AI_DIFF_READ)?
            .map(|s| String::from_utf8_lossy(&s).into_owned())
            .unwrap_or_default();
        if stat.trim().is_empty() {
            return Err(
                "Stage some changes first. The message is written from the staged changes.".into(),
            );
        }
        let patch_args: Vec<&str> = diff.iter().copied().chain(["--"]).collect();
        let (patch, mut truncated) =
            match self.output_capped(&patch_args, "diff", MAX_AI_DIFF_READ)? {
                Some(out) => {
                    let text = String::from_utf8_lossy(&out);
                    let (cut, short) = cut_to(&text, MAX_AI_DIFF_BYTES);
                    (cut.to_string(), short)
                }
                None => (String::new(), true),
            };
        let (stat, stat_short) = cut_to(&stat, MAX_AI_STAT_BYTES);
        truncated |= stat_short;
        let count = format!("--max-count={AI_RECENT_SUBJECTS}");
        // An empty repository has no history to read.
        let recent_subjects = match self.status()?.head {
            Some(_) => self
                .output_capped(
                    &[
                        "log",
                        "--no-color",
                        "--no-show-signature",
                        "--format=%s",
                        &count,
                        "HEAD",
                        "--",
                    ],
                    "log",
                    64 * 1024,
                )?
                .map(|o| {
                    String::from_utf8_lossy(&o)
                        .lines()
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(StagedSummary {
            stat: stat.to_string(),
            patch,
            truncated,
            recent_subjects,
        })
    }
}

impl WriteRepo<'_> {
    /// Stage `paths`, or every change when `paths` is `None`, new and
    /// deleted files included.
    pub fn stage(&self, paths: Option<&[String]>) -> Result<(), String> {
        let mut a = args(["add", "--all"]);
        if let Some(paths) = paths {
            a.extend(args(["--"]));
            a.extend(args(pathspecs(paths)?));
        }
        self.run(&a, "add", Index::Locks).map(|_| ())
    }

    /// Unstage `paths`, or everything when `paths` is `None`. Their changes
    /// stay in the working tree. Works before the first commit too.
    pub fn unstage(&self, paths: Option<&[String]>) -> Result<(), String> {
        let mut a = args(["reset", "--quiet"]);
        if let Some(paths) = paths {
            a.extend(args(["--"]));
            a.extend(args(pathspecs(paths)?));
        }
        self.run(&a, "reset", Index::Locks).map(|_| ())
    }

    /// Throw away the unstaged changes to `path`. A tracked file goes back
    /// to its staged content. An untracked file is deleted, after a check
    /// that it is still untracked and that the path stays inside the
    /// repository.
    pub fn discard(&self, path: &str, untracked: bool) -> Result<(), String> {
        check_repo_path(path)?;
        if !untracked {
            let a = args(["restore", "--worktree", "--", &literal_pathspec(path)]);
            return self.run(&a, "restore", Index::Locks).map(|_| ());
        }
        let listed = self.repo.output(
            &[
                "ls-files",
                "-z",
                "--others",
                "--exclude-standard",
                "--",
                &literal_pathspec(path),
            ],
            "ls-files",
        )?;
        if !listed
            .split(|b| *b == 0)
            .any(|name| name == path.as_bytes())
        {
            return Err(format!(
                "{} is no longer an untracked file, so Automatic left it alone.",
                path
            ));
        }
        let target = contained_path(self.top(), path)?;
        std::fs::remove_file(&target)
            .map_err(|e| format!("Could not delete {}: {}", target.display(), e))
    }

    /// Commit the staged changes with `message`, or replace the last commit
    /// when `amend`. Hooks and signing run as configured. A failing hook's
    /// output is in the error.
    pub fn commit(&self, message: &str, amend: bool) -> Result<CommitResult, String> {
        check_message(message)?;
        let file = MessageFile::new(message)?;
        let mut a = args(["commit"]);
        a.push(file.arg());
        if amend {
            a.extend(args(["--amend"]));
        }
        self.run(&a, "commit", Index::Locks)?;
        let head = self
            .repo
            .output(&["rev-parse", "--verify", "HEAD"], "rev-parse")?;
        Ok(CommitResult {
            hash: String::from_utf8_lossy(&head).trim().to_string(),
        })
    }
}

/// The file at `path`, from the top of the repository at `top`, when
/// deleting it cannot touch anything outside the repository: every folder
/// on the way is inside it, and the file is a plain file, or a link whose
/// target is inside it. `path` was checked with [`check_repo_path`].
pub(crate) fn contained_path(top: &Path, path: &str) -> Result<PathBuf, String> {
    let top = std::fs::canonicalize(top)
        .map_err(|e| format!("Could not find {}: {}", top.display(), e))?;
    let full = path
        .split('/')
        .fold(top.clone(), |acc, part| acc.join(part));
    let outside = || {
        format!(
            "{} leads outside the repository, so Automatic will not delete it.",
            path
        )
    };
    let parent = full.parent().ok_or_else(outside)?;
    let parent = std::fs::canonicalize(parent)
        .map_err(|e| format!("Could not find {}: {}", parent.display(), e))?;
    if !parent.starts_with(&top) {
        return Err(outside());
    }
    let meta = std::fs::symlink_metadata(&full)
        .map_err(|e| format!("Could not find {}: {}", full.display(), e))?;
    if meta.file_type().is_symlink() {
        match std::fs::canonicalize(&full) {
            Ok(target) if target.starts_with(&top) => {}
            _ => return Err(outside()),
        }
    } else if !meta.is_file() {
        return Err(format!(
            "{} is not a file, so Automatic will not delete it.",
            path
        ));
    }
    Ok(parent.join(full.file_name().ok_or_else(outside)?))
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn text_is_cut_on_a_character_boundary() {
        assert_eq!(cut_to("abc", 5), ("abc", false));
        assert_eq!(cut_to("aé", 2), ("a", true));
    }

    #[test]
    fn pathspecs_are_literal_and_bounded() {
        assert_eq!(pathspecs(&["a b".into()]).unwrap(), [":(top,literal)a b"]);
        assert!(pathspecs(&[]).is_err());
        assert!(pathspecs(&["../x".into()]).is_err());
    }
}
