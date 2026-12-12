//! The Changes view: the files a session changed, and the diff of each.
//!
//! What counts as the session's changes depends on where it runs:
//!
//! - In a worktree Automatic made, everything on the branch since it forked
//!   from main, plus uncommitted and untracked files.
//! - Otherwise, everything since the commit HEAD was on when the session
//!   started ([`SessionRecord::head_at_start`]), plus uncommitted and
//!   untracked files.
//! - A record saved before that commit was kept, or whose commit is gone,
//!   shows uncommitted and untracked files only, and says so.
//!
//! The list and each file's diff are separate reads, so no single git call
//! returns an unbounded patch. A file is diffed only when the list holds
//! it, which also keeps the page from naming an arbitrary path to read.
//!
//! Read-only. Git runs through [`guarded_git`](super::guarded_git); parsing
//! is pure and tested without git.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::agent_sessions::guarded_git::{is_commit_hash, GuardedGit};
use crate::agent_sessions::next_step::agent_config_paths;
use crate::agent_sessions::transcript::SessionRecord;
use crate::core::git_guard::git_install;
use crate::core::Project;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "see what a session changed";
/// Files the list shows. A session that touched more is cut short.
pub const MAX_FILES: usize = 500;
/// Added plus removed lines above which a file's diff is not shown.
pub const MAX_DIFF_LINES: u64 = 5000;
/// Bytes of an untracked file read to show it as added.
pub const MAX_UNTRACKED_BYTES: u64 = 512 * 1024;
/// Characters of a commit hash the view shows.
const SHORT_HASH: usize = 8;

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    /// A file became a link, or the other way round.
    TypeChanged,
    /// Left in a conflict by a merge or rebase.
    Conflicted,
    /// New and not yet added to git.
    Untracked,
}

/// One file the session changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    /// Relative to the session folder, with `/` separators.
    pub path: String,
    pub kind: ChangeKind,
    /// `None` for a binary file, or an untracked file too large to count.
    pub insertions: Option<u64>,
    pub deletions: Option<u64>,
}

/// What the changes are measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BaseKind {
    /// Where the worktree's branch forked from main.
    ForkPoint,
    /// The commit HEAD was on when the session started.
    SessionStart,
    /// The current HEAD: only uncommitted and untracked files show, because
    /// the session's starting commit is unknown or gone.
    Head,
    /// The repository has no commits: only untracked files show.
    NoCommits,
}

/// The base a listing is measured from. `hash` is `None` only for
/// [`BaseKind::NoCommits`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Base {
    kind: BaseKind,
    hash: Option<String>,
    main_branch: Option<String>,
}

/// What the Changes view shows for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionChanges {
    /// False when git is not installed, or the folder is not a repository
    /// or no longer exists. Everything else is then empty.
    pub available: bool,
    pub folder: String,
    pub in_worktree: bool,
    pub base_kind: BaseKind,
    /// The short hash of the base commit.
    pub base: Option<String>,
    /// The branch a worktree's fork point is measured against.
    pub main_branch: Option<String>,
    /// Sorted by path.
    pub files: Vec<ChangedFile>,
    /// True when [`MAX_FILES`] cut the list short.
    pub truncated: bool,
    pub insertions: u64,
    pub deletions: u64,
}

impl SessionChanges {
    fn unavailable(folder: &Path, in_worktree: bool) -> Self {
        Self {
            available: false,
            folder: folder.to_string_lossy().into_owned(),
            in_worktree,
            base_kind: BaseKind::Head,
            base: None,
            main_branch: None,
            files: Vec::new(),
            truncated: false,
            insertions: 0,
            deletions: 0,
        }
    }
}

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
    /// Line number in the base. `None` for an added line.
    pub old_line: Option<u64>,
    /// Line number in the working tree. `None` for a removed line.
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
    Text { hunks: Vec<Hunk> },
    Binary,
    /// Over [`MAX_DIFF_LINES`] lines, or over [`MAX_UNTRACKED_BYTES`] for
    /// an untracked file.
    TooLarge,
    /// Changed only in mode, or emptied and refilled the same.
    Empty,
}

/// The diff of one changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub kind: ChangeKind,
    pub body: DiffBody,
}

// ── Entry points ──────────────────────────────────────────────────────────────

/// The commit HEAD is on in `folder` now, for a new session's record.
/// `None` when git is missing, the folder is not a repository, or it has no
/// commits. A failure to read is also `None`: the session can still start,
/// and its Changes view then says it shows uncommitted files only.
pub fn head_now(folder: &Path) -> Option<String> {
    let install = git_install()?;
    match GuardedGit::open(install, folder, PURPOSE).and_then(|git| git.head_commit()) {
        Ok(head) => head,
        Err(e) => {
            eprintln!("[automatic] could not read HEAD in {} for a new session: {}", folder.display(), e);
            None
        }
    }
}

/// The files `record`'s session changed. The folder comes from the record.
pub fn session_changes(record: &SessionRecord) -> Result<SessionChanges, String> {
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    read_changes(
        Path::new(&record.folder),
        record.worktree_branch.is_some(),
        record.head_at_start.as_deref(),
        &project,
    )
}

/// The diff of `path` in `record`'s session. Refused unless the session's
/// change list holds `path`.
pub fn session_file_diff(record: &SessionRecord, path: &str) -> Result<FileDiff, String> {
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    read_file_diff(
        Path::new(&record.folder),
        record.worktree_branch.is_some(),
        record.head_at_start.as_deref(),
        &project,
        path,
    )
}

// ── Reading ───────────────────────────────────────────────────────────────────

fn read_changes(
    folder: &Path,
    in_worktree: bool,
    head_at_start: Option<&str>,
    project: &Project,
) -> Result<SessionChanges, String> {
    let Some((git, base)) = open_with_base(folder, in_worktree, head_at_start)? else {
        return Ok(SessionChanges::unavailable(folder, in_worktree));
    };
    let mut files = list_files(&git, &base, folder, project)?;
    let truncated = files.len() > MAX_FILES;
    files.truncate(MAX_FILES);
    // Counted only for the files kept, so a folder full of untracked files
    // is not read in full.
    for file in files.iter_mut().filter(|f| f.kind == ChangeKind::Untracked) {
        file.insertions = count_untracked_lines(folder, &file.path);
        file.deletions = file.insertions.map(|_| 0);
    }
    Ok(SessionChanges {
        available: true,
        folder: folder.to_string_lossy().into_owned(),
        in_worktree,
        base_kind: base.kind,
        base: base.hash.as_ref().map(|h| h.chars().take(SHORT_HASH).collect()),
        main_branch: base.main_branch.clone(),
        insertions: files.iter().filter_map(|f| f.insertions).sum(),
        deletions: files.iter().filter_map(|f| f.deletions).sum(),
        files,
        truncated,
    })
}

fn read_file_diff(
    folder: &Path,
    in_worktree: bool,
    head_at_start: Option<&str>,
    project: &Project,
    path: &str,
) -> Result<FileDiff, String> {
    let Some((git, base)) = open_with_base(folder, in_worktree, head_at_start)? else {
        return Err("Git cannot read this session's folder".into());
    };
    let file = list_files(&git, &base, folder, project)?
        .into_iter()
        .find(|f| f.path == path)
        .ok_or_else(|| format!("'{}' is not one of the files this session changed", path))?;
    let body = match (file.kind, file.insertions, file.deletions) {
        (ChangeKind::Untracked, _, _) => untracked_body(folder, &file.path)?,
        // A conflicted file has no counts, but its patch is text.
        (ChangeKind::Conflicted, _, _) => tracked_patch(&git, &base, &file.path)?,
        (_, None, _) | (_, _, None) => DiffBody::Binary,
        (_, Some(added), Some(removed)) if added + removed > MAX_DIFF_LINES => DiffBody::TooLarge,
        _ => tracked_patch(&git, &base, &file.path)?,
    };
    Ok(FileDiff { path: file.path, kind: file.kind, body })
}

fn tracked_patch(git: &GuardedGit, base: &Base, path: &str) -> Result<DiffBody, String> {
    // Tracked files are listed only when there is a base commit.
    let hash = base.hash.as_deref().ok_or("This repository has no commits to compare with")?;
    Ok(parse_patch(&git.diff_patch(hash, path)?))
}

/// Git for `folder` and the base its changes are measured from. `None`
/// when git is missing or the folder is not a repository.
fn open_with_base<'a>(
    folder: &'a Path,
    in_worktree: bool,
    head_at_start: Option<&str>,
) -> Result<Option<(GuardedGit<'a>, Base)>, String> {
    if !folder.is_dir() {
        return Ok(None);
    }
    let Some(install) = git_install() else {
        return Ok(None);
    };
    let git = GuardedGit::open(install, folder, PURPOSE)?;
    if !git.is_work_tree()? {
        return Ok(None);
    }
    let base = resolve_base(&git, in_worktree, head_at_start)?;
    Ok(Some((git, base)))
}

/// The base for a session, in the order the module docs give.
fn resolve_base(git: &GuardedGit, in_worktree: bool, head_at_start: Option<&str>) -> Result<Base, String> {
    let Some(head) = git.head_commit()? else {
        return Ok(Base { kind: BaseKind::NoCommits, hash: None, main_branch: None });
    };
    if in_worktree {
        if let Some(main) = git.main_branch()? {
            if let Some(fork) = git.merge_base_with(&main)? {
                return Ok(Base { kind: BaseKind::ForkPoint, hash: Some(fork), main_branch: Some(main) });
            }
        }
    }
    if let Some(start) = head_at_start.filter(|h| is_commit_hash(h)) {
        if git.has_commit(start)? {
            return Ok(Base { kind: BaseKind::SessionStart, hash: Some(start.to_string()), main_branch: None });
        }
    }
    Ok(Base { kind: BaseKind::Head, hash: Some(head), main_branch: None })
}

/// Tracked changes against the base, then untracked files, sorted by path.
/// Untracked files carry no counts here: [`read_changes`] adds them for the
/// files it keeps.
fn list_files(git: &GuardedGit, base: &Base, folder: &Path, project: &Project) -> Result<Vec<ChangedFile>, String> {
    let mut files = match &base.hash {
        Some(hash) => merge_tracked(&parse_name_status(&git.diff_name_status(hash)?), &parse_numstat(&git.diff_numstat(hash)?)),
        None => Vec::new(),
    };
    for path in split_nul(&git.untracked_files(&agent_config_paths(folder, project))?) {
        files.push(ChangedFile { path, kind: ChangeKind::Untracked, insertions: None, deletions: None });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

/// The lines of untracked `path`, or `None` when it is binary, too large, a
/// link or unreadable.
fn count_untracked_lines(folder: &Path, path: &str) -> Option<u64> {
    match read_untracked(folder, path) {
        Ok(Untracked::Text(text)) => Some(text.lines().count() as u64),
        _ => None,
    }
}

fn untracked_body(folder: &Path, path: &str) -> Result<DiffBody, String> {
    Ok(match read_untracked(folder, path)? {
        Untracked::Text(text) => added_file_body(&text),
        Untracked::Binary => DiffBody::Binary,
        Untracked::TooLarge => DiffBody::TooLarge,
    })
}

enum Untracked {
    Text(String),
    Binary,
    TooLarge,
}

/// Read untracked `path` inside `folder`. Refuses a path that leaves the
/// folder, and never follows a link: a link shows as binary.
fn read_untracked(folder: &Path, path: &str) -> Result<Untracked, String> {
    let relative = Path::new(path);
    if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("'{}' is not a path inside the session folder", path));
    }
    let full: PathBuf = folder.join(relative);
    let meta = fs::symlink_metadata(&full).map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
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
    Ok(String::from_utf8(bytes).map(Untracked::Text).unwrap_or(Untracked::Binary))
}

// ── Parsing ───────────────────────────────────────────────────────────────────

fn split_nul(output: &[u8]) -> Vec<String> {
    output
        .split(|b| *b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

/// `git diff --name-status -z --no-renames`: a status letter, then a path.
fn parse_name_status(output: &[u8]) -> Vec<(ChangeKind, String)> {
    let parts = split_nul(output);
    parts
        .chunks(2)
        .filter_map(|pair| match pair {
            [status, path] => Some((change_kind(status), path.clone())),
            _ => None,
        })
        .collect()
}

fn change_kind(status: &str) -> ChangeKind {
    match status.chars().next() {
        Some('A') => ChangeKind::Added,
        Some('D') => ChangeKind::Deleted,
        Some('T') => ChangeKind::TypeChanged,
        Some('U') => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    }
}

/// `git diff --numstat -z --no-renames`: `added\tremoved\tpath`, with `-`
/// for both counts on a binary file.
fn parse_numstat(output: &[u8]) -> BTreeMap<String, (Option<u64>, Option<u64>)> {
    split_nul(output)
        .into_iter()
        .filter_map(|record| {
            let mut fields = record.splitn(3, '\t');
            let added = fields.next()?.parse().ok();
            let removed = fields.next()?.parse().ok();
            let path = fields.next()?.to_string();
            Some((path, (added, removed)))
        })
        .collect()
}

fn merge_tracked(
    statuses: &[(ChangeKind, String)],
    counts: &BTreeMap<String, (Option<u64>, Option<u64>)>,
) -> Vec<ChangedFile> {
    statuses
        .iter()
        .map(|(kind, path)| {
            // A conflicted file has no numstat line; show it without counts.
            let (insertions, deletions) = counts.get(path).copied().unwrap_or((None, None));
            ChangedFile { path: path.clone(), kind: *kind, insertions, deletions }
        })
        .collect()
}

/// Parse a unified patch for one file. Headers before the first `@@` are
/// skipped; `\ No newline at end of file` markers are dropped.
fn parse_patch(output: &[u8]) -> DiffBody {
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
            hunks.push(Hunk { header: line.to_string(), lines: Vec::new() });
            continue;
        }
        if in_header {
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                return DiffBody::Binary;
            }
            continue;
        }
        let Some(hunk) = hunks.last_mut() else { continue };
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
        hunk.lines.push(DiffLine { kind, text: body.to_string(), old_line, new_line });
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
fn added_file_body(text: &str) -> DiffBody {
    if text.is_empty() {
        return DiffBody::Empty;
    }
    let lines: Vec<DiffLine> = text
        .lines()
        .enumerate()
        .map(|(i, line)| DiffLine { kind: LineKind::Added, text: line.to_string(), old_line: None, new_line: Some(i as u64 + 1) })
        .collect();
    let header = format!("@@ -0,0 +1,{} @@", lines.len());
    DiffBody::Text { hunks: vec![Hunk { header, lines }] }
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
