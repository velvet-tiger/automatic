//! Staging, unstaging, discarding and committing.
//!
//! The queries are reads on [`GitRepo`]: what "Change the last commit"
//! would change, and the staged changes "Write message with AI" sends.
//! The applies are writes on [`WriteRepo`].

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::undo::{commit_summary, MoveAction, Recorded};
use super::{args, Kind, MessageFile, WriteRepo};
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
    /// A remote branch already has the last commit, so changing it
    /// rewrites history others may have.
    pub on_remote: bool,
    /// The first few remote branches that have it, such as `origin/main`.
    pub remotes: Vec<String>,
}

/// Remote branches named in [`AmendInfo::remotes`].
const MAX_AMEND_REMOTES: usize = 3;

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
    /// Staged files whose content was left out because they may hold
    /// secrets. Their summary lines stay.
    pub withheld: Vec<String>,
}

/// File names whose content is never sent to the AI.
const SECRET_NAMES: &[&str] = &[
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".htpasswd",
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "token",
    "tokens",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
];
/// Extensions whose content is never sent to the AI.
const SECRET_EXTENSIONS: &[&str] = &[
    "pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "asc", "gpg", "kdbx",
];
/// More secret files than this leave the whole patch out.
const MAX_WITHHELD: usize = 200;

/// Whether `path` names a file that may hold secrets: `.env` files, keys,
/// certificates' private parts, credential and token files, and anything
/// under `.ssh`, `.aws` or `.gnupg`.
pub(crate) fn is_secret_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('/').collect();
    let name = parts.last().copied().unwrap_or("");
    if parts
        .iter()
        .any(|p| matches!(*p, ".ssh" | ".aws" | ".gnupg" | ".docker"))
    {
        return true;
    }
    if name.starts_with(".env")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || SECRET_NAMES.contains(&name)
    {
        return true;
    }
    if name.contains("secret") || name.contains("credential") {
        return true;
    }
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| SECRET_EXTENSIONS.contains(&ext))
}

/// `text` with strings shaped like credentials replaced by `[redacted]`:
/// private key blocks, cloud and service tokens, JWTs, passwords in
/// addresses, and the values of `password=`, `token:` and similar.
pub(crate) fn redact_secrets(text: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        [
            (r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?(-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)", "[redacted]"),
            (r"\bAKIA[0-9A-Z]{16}\b", "[redacted]"),
            (r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}", "[redacted]"),
            (r"\bgithub_pat_[A-Za-z0-9_]{20,}", "[redacted]"),
            (r"\bsk-[A-Za-z0-9_\-]{16,}", "[redacted]"),
            (r"\bxox[abprs]-[A-Za-z0-9-]{10,}", "[redacted]"),
            (r"\bglpat-[A-Za-z0-9_\-]{16,}", "[redacted]"),
            (r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", "[redacted]"),
            (r"://[^/\s:@]+:[^@\s/]+@", "://[redacted]@"),
            (
                r#"(?i)\b((?:[a-z0-9_]*_)?(?:password|passwd|pwd|secret|token|api_?key|apikey|access_?key|private_?key|client_?secret|auth)[a-z0-9_]*)(["']?\s*[:=]\s*["']?)[^\s"',;]{4,}"#,
                "${1}${2}[redacted]",
            ),
        ]
        .into_iter()
        .map(|(pattern, with)| (Regex::new(pattern).expect("secret pattern"), with))
        .collect()
    });
    let mut out = text.to_string();
    for (pattern, with) in PATTERNS.iter() {
        out = pattern.replace_all(&out, *with).into_owned();
    }
    out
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
        // Every remote branch that has HEAD, the upstream or any other.
        let out = self.output(
            &[
                "for-each-ref",
                "--contains",
                "HEAD",
                "--format=%(refname:short)%00%(symref)",
                "refs/remotes",
            ],
            "for-each-ref",
        )?;
        let remotes: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|line| line.split_once('\0'))
            .filter(|(_, symref)| symref.is_empty())
            .map(|(name, _)| name.to_string())
            .collect();
        Ok(Some(AmendInfo {
            message,
            on_remote: !remotes.is_empty(),
            remotes: remotes.into_iter().take(MAX_AMEND_REMOTES).collect(),
        }))
    }

    /// The staged changes for writing a commit message: the summary, the
    /// patch cut to [`MAX_AI_DIFF_BYTES`], and recent subjects. External
    /// diff programs and textconv stay off. The content of files that may
    /// hold secrets ([`is_secret_path`]) is left out, and strings shaped
    /// like credentials are redacted ([`redact_secrets`]), because the text
    /// goes to the AI provider.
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
        let names = self
            .output_capped(
                &[
                    "diff",
                    "--cached",
                    "--name-only",
                    "--no-renames",
                    "-z",
                    "--",
                ],
                "diff",
                MAX_AI_DIFF_READ,
            )?
            .unwrap_or_default();
        let withheld: Vec<String> = names
            .split(|b| *b == 0)
            .filter(|n| !n.is_empty())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .filter(|n| is_secret_path(n))
            .collect();
        let excludes: Vec<String> = withheld
            .iter()
            .map(|p| format!(":(top,literal,exclude){p}"))
            .collect();
        let mut patch_args: Vec<&str> = diff.iter().copied().chain(["--"]).collect();
        patch_args.extend(excludes.iter().map(String::as_str));
        let read = if withheld.len() > MAX_WITHHELD {
            None
        } else {
            self.output_capped(&patch_args, "diff", MAX_AI_DIFF_READ)?
        };
        let (patch, mut truncated) = match read {
            Some(out) => {
                let text = redact_secrets(&String::from_utf8_lossy(&out));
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
            stat: redact_secrets(stat),
            patch,
            truncated,
            recent_subjects,
            withheld,
        })
    }
}

impl WriteRepo<'_> {
    /// Stage `paths`, or every change when `paths` is `None`, new and
    /// deleted files included.
    pub fn stage(&self, paths: Option<&[String]>) -> Result<(), String> {
        // `add --all` would stage each conflicted file as it is, markers and
        // all, and so mark it resolved.
        if paths.is_none() && !self.repo.status()?.conflicted.is_empty() {
            return Err("Some files have conflicts. Resolve them first, or stage the other files one by one.".into());
        }
        let mut a = args(["add", "--all"]);
        if let Some(paths) = paths {
            a.extend(args(["--"]));
            a.extend(args(pathspecs(paths)?));
        }
        self.run(&a, "add", Kind::Index).map(|_| ())
    }

    /// Unstage `paths`, or everything when `paths` is `None`. Their changes
    /// stay in the working tree. Works before the first commit too. For a
    /// staged rename, pass both the old and the new path.
    pub fn unstage(&self, paths: Option<&[String]>) -> Result<(), String> {
        let mut a = args(["reset", "--quiet"]);
        if let Some(paths) = paths {
            a.extend(args(["--"]));
            a.extend(args(pathspecs(paths)?));
        }
        self.run(&a, "reset", Kind::Index).map(|_| ())
    }

    /// Throw away the unstaged changes to `path`. A tracked file goes back
    /// to its staged content. An untracked file is deleted, after a check
    /// that it is still untracked and that the path stays inside the
    /// repository.
    pub fn discard(&self, path: &str, untracked: bool) -> Result<(), String> {
        check_repo_path(path)?;
        if !untracked {
            let a = args(["restore", "--worktree", "--", &literal_pathspec(path)]);
            return self.run(&a, "restore", Kind::Tree).map(|_| ());
        }
        let listed = self.repo.output(
            &[
                "ls-files",
                "-z",
                "--full-name",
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
        let before = self.repo.resolve("HEAD")?;
        let branch = self.repo.head_branch()?;
        let file = MessageFile::new(message)?;
        let mut a = args(["commit"]);
        a.push(file.arg());
        if amend {
            a.extend(args(["--amend"]));
        }
        self.run(&a, "commit", Kind::Index)?;
        let head = self
            .repo
            .output(&["rev-parse", "--verify", "HEAD"], "rev-parse")?;
        let hash = String::from_utf8_lossy(&head).trim().to_string();
        if let Some(branch) = branch {
            let action = if amend { MoveAction::Amend } else { MoveAction::Commit };
            let moved = Recorded::BranchMoved { action, branch, before, after: hash.clone() };
            self.record(moved, commit_summary(action, message));
        }
        Ok(CommitResult { hash })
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
    fn secret_files_are_found_by_name() {
        for secret in [
            ".env",
            "app/.env.local",
            "certs/server.key",
            "a/.ssh/config",
            "id_rsa",
            "id_ed25519.pub",
            "config/credentials.json",
            "my-secret.txt",
            "x.pem",
        ] {
            assert!(is_secret_path(secret), "{}", secret);
        }
        for plain in [
            "src/main.rs",
            "README.md",
            "src/keyboard.rs",
            "docs/token-bucket.md",
        ] {
            assert!(!is_secret_path(plain), "{}", plain);
        }
    }

    #[test]
    fn credential_shaped_strings_are_redacted() {
        let text = "+API_KEY=abcd1234efgh\n+token: 'xyzxyzxyz'\n+url = https://me:hunter2@host/r\n+aws AKIAABCDEFGHIJKLMNOP\n+gh ghp_abcdefghijklmnopqrstuvwxyz0123\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\n+keep = plain";
        let out = redact_secrets(text);
        for gone in [
            "abcd1234efgh",
            "xyzxyzxyz",
            "hunter2",
            "AKIAABCDEFGHIJKLMNOP",
            "ghp_abc",
            "MIIE",
        ] {
            assert!(!out.contains(gone), "{} in {}", gone, out);
        }
        assert!(out.contains("API_KEY=[redacted]"));
        assert!(out.contains("+keep = plain"));
    }

    #[test]
    fn pathspecs_are_literal_and_bounded() {
        assert_eq!(pathspecs(&["a b".into()]).unwrap(), [":(top,literal)a b"]);
        assert!(pathspecs(&[]).is_err());
        assert!(pathspecs(&["../x".into()]).is_err());
    }
}
