//! Typed diffs: one file's change as hunks of lines, read from git's
//! unified patch. Shared by the Git area and the session Changes view.
//!
//! A file's diff is read on its own, so no single git call returns an
//! unbounded patch. Counts are read first, and a binary file or one with
//! more than [`MAX_DIFF_LINES`] changed lines is reported without its
//! patch.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::status::EntryKind;
use super::validate::{check_hash, check_repo_path, literal_pathspec};
use super::GitRepo;

/// Added plus removed lines above which a file's diff is not shown.
pub const MAX_DIFF_LINES: u64 = 5000;
/// Bytes of a patch read. A larger one is reported as too large.
pub const MAX_PATCH_BYTES: usize = 2 * 1024 * 1024;
/// Bytes of an untracked file read to show it as added.
pub const MAX_UNTRACKED_BYTES: u64 = 512 * 1024;
/// Files a commit's detail lists. A commit that changed more is cut short.
pub const MAX_COMMIT_FILES: usize = 2000;
/// The options every diff read shares. No external diff program, no
/// textconv, no colour, no rename pairing (each side is listed as its own
/// path), and submodules left out.
const DIFF_ARGS: [&str; 5] = [
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-renames",
    "--ignore-submodules=all",
];

/// One line of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    /// Line number in the old side. `None` for an added line.
    pub old_line: Option<u64>,
    /// Line number in the new side. `None` for a removed line.
    pub new_line: Option<u64>,
}

/// One `@@` block of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// The `@@ -a,b +c,d @@ context` line as git printed it.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// What a file's diff holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DiffBody {
    Text {
        hunks: Vec<Hunk>,
    },
    Binary,
    /// Over [`MAX_DIFF_LINES`] lines, or over [`MAX_UNTRACKED_BYTES`] for
    /// an untracked file.
    TooLarge,
    /// Changed only in mode, or emptied and refilled the same.
    Empty,
}

/// Which change of a file to diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffSource {
    /// The working tree against the index. A conflicted file is diffed
    /// against HEAD, so its conflict markers show.
    Unstaged,
    /// The index against HEAD.
    Staged,
    /// A file not yet added to git, shown as added.
    Untracked,
    /// A commit against its first parent. The hash is checked.
    Commit(String),
}

impl DiffSource {
    /// The source a caller names: `unstaged`, `staged`, `untracked` or
    /// `commit` with `hash`.
    pub fn parse(source: &str, hash: Option<&str>) -> Result<Self, String> {
        match (source, hash) {
            ("unstaged", None) => Ok(DiffSource::Unstaged),
            ("staged", None) => Ok(DiffSource::Staged),
            ("untracked", None) => Ok(DiffSource::Untracked),
            ("commit", Some(hash)) => Ok(DiffSource::Commit(check_hash(hash)?)),
            ("commit", None) => Err("A commit diff needs the commit's hash".into()),
            (other, _) => Err(format!("'{}' is not a diff Automatic can show", other)),
        }
    }
}

/// The diff of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileDiff {
    pub path: String,
    pub body: DiffBody,
}

/// A file a commit changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitFile {
    pub path: String,
    pub kind: EntryKind,
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// The non-empty NUL-separated parts of `output`.
pub(crate) fn split_nul(output: &[u8]) -> Vec<String> {
    output
        .split(|b| *b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

/// `git diff --name-status -z --no-renames`: a status, then a path. Returns
/// (status, path) pairs.
pub(crate) fn parse_name_status(output: &[u8]) -> Vec<(String, String)> {
    split_nul(output)
        .chunks(2)
        .filter_map(|pair| match pair {
            [status, path] => Some((status.clone(), path.clone())),
            _ => None,
        })
        .collect()
}

/// The added and removed line counts in `git diff --numstat -z` output for
/// one file. A count is `None` for a binary file, which git shows as `-`.
/// `None` when git listed nothing.
fn parse_one_numstat(output: &[u8]) -> Option<(Option<u64>, Option<u64>)> {
    let record = split_nul(output).into_iter().next()?;
    let mut fields = record.splitn(3, '\t');
    let added = fields.next()?.parse().ok();
    let removed = fields.next()?.parse().ok();
    Some((added, removed))
}

/// Parse a unified patch for one file. Headers before the first `@@` are
/// skipped; `\ No newline at end of file` markers are dropped.
pub fn parse_patch(output: &[u8]) -> DiffBody {
    let text = String::from_utf8_lossy(output);
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut in_header = true;
    let (mut old_no, mut new_no) = (0u64, 0u64);
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            in_header = true;
            continue;
        }
        if let Some((old_start, new_start)) = parse_hunk_header(line) {
            in_header = false;
            old_no = old_start;
            new_no = new_start;
            hunks.push(Hunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }
        if in_header {
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                return DiffBody::Binary;
            }
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        let (kind, body) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Added, &line[1..]),
            Some(b'-') => (LineKind::Removed, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            // An empty context line, when a tool stripped its space.
            None => (LineKind::Context, ""),
            _ => continue,
        };
        let (old_line, new_line) = match kind {
            LineKind::Added => (None, Some(new_no)),
            LineKind::Removed => (Some(old_no), None),
            LineKind::Context => (Some(old_no), Some(new_no)),
        };
        if old_line.is_some() {
            old_no += 1;
        }
        if new_line.is_some() {
            new_no += 1;
        }
        hunk.lines.push(DiffLine {
            kind,
            text: body.to_string(),
            old_line,
            new_line,
        });
    }
    if hunks.is_empty() {
        DiffBody::Empty
    } else {
        DiffBody::Text { hunks }
    }
}

/// The old and new start lines of `@@ -a[,b] +c[,d] @@...`.
fn parse_hunk_header(line: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix("@@ -")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let start = |range: &str| range.split(',').next()?.parse::<u64>().ok();
    Some((start(old)?, start(new)?))
}

/// An untracked file shown as one hunk of added lines.
pub fn added_file_body(text: &str) -> DiffBody {
    if text.is_empty() {
        return DiffBody::Empty;
    }
    let lines: Vec<DiffLine> = text
        .lines()
        .enumerate()
        .map(|(i, line)| DiffLine {
            kind: LineKind::Added,
            text: line.to_string(),
            old_line: None,
            new_line: Some(i as u64 + 1),
        })
        .collect();
    let header = format!("@@ -0,0 +1,{} @@", lines.len());
    DiffBody::Text {
        hunks: vec![Hunk { header, lines }],
    }
}

// ── Untracked files ───────────────────────────────────────────────────────────

/// An untracked file's content, as far as a diff needs it.
pub enum Untracked {
    Text(String),
    Binary,
    TooLarge,
}

/// Read untracked `path` inside `folder`. Refuses a path that leaves the
/// folder, and never follows a link: a link shows as binary.
pub fn read_untracked(folder: &Path, path: &str) -> Result<Untracked, String> {
    let relative = Path::new(path);
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(format!("'{}' is not a path inside the folder", path));
    }
    let full: PathBuf = folder.join(relative);
    let meta = fs::symlink_metadata(&full)
        .map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
    if !meta.file_type().is_file() {
        return Ok(Untracked::Binary);
    }
    if meta.len() > MAX_UNTRACKED_BYTES {
        return Ok(Untracked::TooLarge);
    }
    let mut bytes = Vec::new();
    fs::File::open(&full)
        .and_then(|f| f.take(MAX_UNTRACKED_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
    if bytes.len() as u64 > MAX_UNTRACKED_BYTES {
        return Ok(Untracked::TooLarge);
    }
    // Git treats a NUL in the first 8000 bytes as binary.
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Ok(Untracked::Binary);
    }
    Ok(String::from_utf8(bytes)
        .map(Untracked::Text)
        .unwrap_or(Untracked::Binary))
}

/// The diff body for untracked `path` inside `folder`.
pub fn untracked_body(folder: &Path, path: &str) -> Result<DiffBody, String> {
    Ok(match read_untracked(folder, path)? {
        Untracked::Text(text) => added_file_body(&text),
        Untracked::Binary => DiffBody::Binary,
        Untracked::TooLarge => DiffBody::TooLarge,
    })
}

/// The body for a file whose counts are `counts`: binary, too large, or
/// `None` when its patch should be read.
fn body_from_counts(counts: Option<(Option<u64>, Option<u64>)>) -> Option<DiffBody> {
    match counts {
        // Nothing changed on this side.
        None => Some(DiffBody::Empty),
        Some((None, _)) | Some((_, None)) => Some(DiffBody::Binary),
        Some((Some(added), Some(removed))) if added + removed > MAX_DIFF_LINES => {
            Some(DiffBody::TooLarge)
        }
        Some(_) => None,
    }
}

// ── Reading ───────────────────────────────────────────────────────────────────

/// A commit's full hash and its parents, first parent first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommitParents {
    pub(crate) hash: String,
    pub(crate) parents: Vec<String>,
}

impl GitRepo {
    /// The full hash and parents of commit `hash`, already checked.
    pub(crate) fn commit_parents(&self, hash: &str) -> Result<CommitParents, String> {
        let out = self.output(
            &[
                "log",
                "-1",
                "-z",
                "--no-show-signature",
                "--format=%H%x00%P",
                "--end-of-options",
                hash,
                "--",
            ],
            "log",
        )?;
        let text = String::from_utf8_lossy(&out);
        let mut fields = text.split('\0');
        let full = fields
            .next()
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .ok_or_else(|| format!("No commit {} in this repository", hash))?;
        let parents = fields
            .next()
            .unwrap_or("")
            .split(' ')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        Ok(CommitParents {
            hash: full.to_string(),
            parents,
        })
    }

    /// The `diff-tree` arguments that compare `commit` with its first
    /// parent, or with nothing for a root commit.
    fn commit_range(commit: &CommitParents) -> Vec<String> {
        match commit.parents.first() {
            Some(parent) => vec![
                "--end-of-options".into(),
                parent.clone(),
                commit.hash.clone(),
            ],
            None => vec![
                "--root".into(),
                "--end-of-options".into(),
                commit.hash.clone(),
            ],
        }
    }

    /// The files `commit` changed against its first parent.
    pub(crate) fn commit_files(
        &self,
        commit: &CommitParents,
    ) -> Result<(Vec<CommitFile>, bool), String> {
        let range = Self::commit_range(commit);
        let mut args: Vec<&str> = vec!["diff-tree", "-r", "-z", "--no-commit-id", "--name-status"];
        args.extend(DIFF_ARGS);
        args.extend(range.iter().map(String::as_str));
        args.push("--");
        let mut files: Vec<CommitFile> = parse_name_status(&self.output(&args, "diff-tree")?)
            .into_iter()
            .map(|(status, path)| CommitFile {
                kind: EntryKind::from_letter(status.chars().next().unwrap_or('M')),
                path,
            })
            .collect();
        let truncated = files.len() > MAX_COMMIT_FILES;
        files.truncate(MAX_COMMIT_FILES);
        Ok((files, truncated))
    }

    /// The diff of `path` from `source`. An untracked file must be one git
    /// lists as untracked, so a caller cannot read an ignored or outside
    /// file this way.
    pub fn file_diff(&self, path: &str, source: &DiffSource) -> Result<GitFileDiff, String> {
        check_repo_path(path)?;
        let spec = literal_pathspec(path);
        let body = match source {
            DiffSource::Untracked => {
                let paths = self.repo_paths()?;
                let listed = self.output(
                    &[
                        "ls-files",
                        "--others",
                        "--exclude-standard",
                        "--full-name",
                        "-z",
                        "--",
                        &spec,
                    ],
                    "ls-files",
                )?;
                if !split_nul(&listed).iter().any(|p| p == path) {
                    return Err(format!(
                        "'{}' is not an untracked file in this repository",
                        path
                    ));
                }
                untracked_body(&paths.root, path)?
            }
            DiffSource::Unstaged => {
                let unmerged =
                    self.output(&["ls-files", "--unmerged", "-z", "--", &spec], "ls-files")?;
                // A conflicted file is compared with HEAD, so its markers show.
                let against: Vec<&str> = if unmerged.is_empty() {
                    vec![]
                } else {
                    vec!["HEAD"]
                };
                self.working_diff(&against, &spec)?
            }
            DiffSource::Staged => self.working_diff(&["--cached"], &spec)?,
            DiffSource::Commit(hash) => {
                let commit = self.commit_parents(hash)?;
                let range = Self::commit_range(&commit);
                let range: Vec<&str> = range.iter().map(String::as_str).collect();
                self.counted_patch("diff-tree", &["-r", "--no-commit-id"], &range, &spec)?
            }
        };
        Ok(GitFileDiff {
            path: path.to_string(),
            body,
        })
    }

    /// A `git diff` of one pathspec, with `extra` naming what is compared.
    fn working_diff(&self, extra: &[&str], spec: &str) -> Result<DiffBody, String> {
        // `HEAD` and `--cached` are fixed words, never caller text.
        let (options, revisions): (Vec<&str>, Vec<&str>) =
            extra.iter().partition(|a| a.starts_with("--"));
        self.counted_patch("diff", &options, &revisions, spec)
    }

    /// Read the counts of one file's change, then its patch when it is text
    /// and small enough.
    fn counted_patch(
        &self,
        command: &str,
        options: &[&str],
        revisions: &[&str],
        spec: &str,
    ) -> Result<DiffBody, String> {
        let build = |format: [&'static str; 2]| -> Vec<String> {
            let mut args: Vec<&str> = vec![command];
            args.extend(options);
            args.extend(format);
            args.extend(DIFF_ARGS);
            args.extend(revisions);
            args.extend(["--", spec]);
            args.into_iter().map(String::from).collect()
        };
        let numstat = build(["--numstat", "-z"]);
        let numstat: Vec<&str> = numstat.iter().map(String::as_str).collect();
        let counts = parse_one_numstat(&self.output(&numstat, command)?);
        if let Some(body) = body_from_counts(counts) {
            return Ok(body);
        }
        let patch = build(["-p", "-U3"]);
        let patch: Vec<&str> = patch.iter().map(String::as_str).collect();
        // Few lines can still be many bytes, such as one very long line.
        Ok(
            match self.output_capped(&patch, command, MAX_PATCH_BYTES)? {
                Some(out) => parse_patch(&out),
                None => DiffBody::TooLarge,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_patch_into_numbered_lines() {
        let patch = b"diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@ fn x\n a\n-b\n+B\n c\n\\ No newline at end of file\n";
        let DiffBody::Text { hunks } = parse_patch(patch) else {
            panic!("not text")
        };
        assert_eq!(hunks.len(), 1);
        let lines = &hunks[0].lines;
        assert_eq!(lines.len(), 4);
        assert_eq!(
            (lines[1].kind, lines[1].old_line, lines[1].new_line),
            (LineKind::Removed, Some(2), None)
        );
        assert_eq!(
            (lines[2].kind, lines[2].old_line, lines[2].new_line),
            (LineKind::Added, None, Some(2))
        );
        assert_eq!((lines[3].old_line, lines[3].new_line), (Some(3), Some(3)));
    }

    #[test]
    fn hunk_headers_without_counts() {
        assert_eq!(parse_hunk_header("@@ -5 +7,2 @@"), Some((5, 7)));
        assert_eq!(parse_hunk_header("@@ -0,0 +1 @@ x"), Some((0, 1)));
        assert_eq!(parse_hunk_header("@@@ -1 +1 @@@"), None);
        assert_eq!(parse_hunk_header(" @@ -1 +1 @@"), None);
    }

    #[test]
    fn binary_and_empty_patches() {
        assert_eq!(
            parse_patch(b"diff --git a/i b/i\nBinary files a/i and b/i differ\n"),
            DiffBody::Binary
        );
        assert_eq!(parse_patch(b""), DiffBody::Empty);
    }

    #[test]
    fn counts_decide_when_the_patch_is_read() {
        assert_eq!(body_from_counts(None), Some(DiffBody::Empty));
        assert_eq!(body_from_counts(Some((None, None))), Some(DiffBody::Binary));
        assert_eq!(
            body_from_counts(Some((Some(MAX_DIFF_LINES), Some(1)))),
            Some(DiffBody::TooLarge)
        );
        assert_eq!(body_from_counts(Some((Some(1), Some(1)))), None);
        assert_eq!(parse_one_numstat(b"3\t1\ta.rs\0"), Some((Some(3), Some(1))));
        assert_eq!(parse_one_numstat(b"-\t-\tbin\0"), Some((None, None)));
        assert_eq!(parse_one_numstat(b""), None);
    }

    #[test]
    fn name_status_pairs_each_status_with_its_path() {
        let pairs = parse_name_status(b"M\0a b.rs\0A\0new.rs\0D\0");
        assert_eq!(
            pairs,
            vec![
                ("M".to_string(), "a b.rs".to_string()),
                ("A".to_string(), "new.rs".to_string())
            ]
        );
    }

    #[test]
    fn diff_sources_are_named_and_checked() {
        assert_eq!(
            DiffSource::parse("staged", None).unwrap(),
            DiffSource::Staged
        );
        assert_eq!(
            DiffSource::parse("commit", Some("ABCD")).unwrap(),
            DiffSource::Commit("abcd".into())
        );
        assert!(DiffSource::parse("commit", Some("--all")).is_err());
        assert!(DiffSource::parse("commit", None).is_err());
        assert!(DiffSource::parse("staged", Some("abcd")).is_err());
        assert!(DiffSource::parse("worktree", None).is_err());
    }
}
