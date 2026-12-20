//! The working tree: staged, not staged, untracked and conflicted files, the
//! branch and its upstream, an operation in progress, and the last fetch.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::remotes::{push_block, PushBlock};
use super::GitRepo;

/// Entries each list holds. A tree with more is cut short.
pub const MAX_ENTRIES: usize = 2000;

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    /// A file became a link, or the other way round.
    TypeChanged,
    /// New and not yet added to git.
    Untracked,
    /// Left in a conflict by a merge, rebase, cherry-pick or revert.
    Conflicted,
}

impl EntryKind {
    /// The kind for one status letter, as `git status` and
    /// `git diff --name-status` print it.
    pub fn from_letter(letter: char) -> Self {
        match letter {
            'A' => EntryKind::Added,
            'D' => EntryKind::Deleted,
            'R' => EntryKind::Renamed,
            'C' => EntryKind::Copied,
            'T' => EntryKind::TypeChanged,
            'U' => EntryKind::Conflicted,
            _ => EntryKind::Modified,
        }
    }
}

/// One file in a status list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntry {
    /// From the top of the repository, with `/` separators.
    pub path: String,
    /// The path before a rename or copy.
    pub orig_path: Option<String>,
    pub kind: EntryKind,
}

/// A merge, rebase, cherry-pick or revert that stopped part way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// The `# branch.*` headers of `git status --porcelain=v2 --branch`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchHeader {
    /// The commit HEAD is on. `None` before the first commit.
    pub head: Option<String>,
    /// `None` on a detached HEAD.
    pub branch: Option<String>,
    /// Set even when the upstream branch no longer exists, in which case
    /// `ahead` and `behind` are `None`.
    pub upstream: Option<String>,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
}

/// `git status --porcelain=v2 --branch -z` output, parsed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedStatus {
    pub header: BranchHeader,
    pub staged: Vec<StatusEntry>,
    pub unstaged: Vec<StatusEntry>,
    pub untracked: Vec<StatusEntry>,
    pub conflicted: Vec<StatusEntry>,
    /// Changed, staged, conflicted and untracked records. A file both staged
    /// and changed again counts once.
    pub records: usize,
}

/// What the Git area shows about the working tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// The top of the working tree.
    pub root: String,
    pub branch: Option<String>,
    /// The full hash HEAD is on. `None` before the first commit.
    pub head: Option<String>,
    pub upstream: Option<String>,
    /// The upstream is set but its branch no longer exists.
    pub upstream_gone: bool,
    /// Commits to push.
    pub ahead: Option<u64>,
    /// Commits to pull.
    pub behind: Option<u64>,
    pub staged: Vec<StatusEntry>,
    pub unstaged: Vec<StatusEntry>,
    pub untracked: Vec<StatusEntry>,
    pub conflicted: Vec<StatusEntry>,
    /// True when [`MAX_ENTRIES`] cut a list short.
    pub truncated: bool,
    pub operation: Option<Operation>,
    /// When `FETCH_HEAD` was last written, in seconds since 1970. `None`
    /// when this checkout has never fetched.
    pub last_fetch_secs: Option<u64>,
    /// The upstream is a branch of the same name, as `main` tracking
    /// `origin/main`. A push then goes there, and `ahead` counts what it
    /// sends.
    pub upstream_same_name: bool,
    /// The remote the header's Push would use. `None` when there is no
    /// branch, no remote, or several and none is the default.
    pub push_remote: Option<String>,
    /// Why the app will not push to that remote: it is a folder on this
    /// computer, or Automatic could not check. `None` when it may.
    pub push_block: Option<PushBlock>,
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// Parse `git status --porcelain=v2 --branch -z` output. Ignored entries
/// (`!`) are not changes and are skipped.
pub fn parse_status(output: &[u8]) -> ParsedStatus {
    let text = String::from_utf8_lossy(output);
    let mut parsed = ParsedStatus::default();
    let mut records = text.split('\0').filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            apply_branch_header(&mut parsed.header, header);
            continue;
        }
        match record.as_bytes().first() {
            Some(b'1') => {
                parsed.records += 1;
                if let Some((xy, path)) = fields(record, 8) {
                    push_tracked(&mut parsed, xy, path, None);
                }
            }
            Some(b'2') => {
                parsed.records += 1;
                // A rename or copy is followed by a record holding the
                // original path, which is not a separate change.
                let orig = records.next().map(str::to_string);
                if let Some((xy, path)) = fields(record, 9) {
                    push_tracked(&mut parsed, xy, path, orig);
                }
            }
            Some(b'u') => {
                parsed.records += 1;
                if let Some((_, path)) = fields(record, 10) {
                    parsed
                        .conflicted
                        .push(entry(path, None, EntryKind::Conflicted));
                }
            }
            Some(b'?') => {
                parsed.records += 1;
                if let Some(path) = record.strip_prefix("? ").filter(|p| !p.is_empty()) {
                    parsed
                        .untracked
                        .push(entry(path, None, EntryKind::Untracked));
                }
            }
            _ => {}
        }
    }
    parsed
}

/// The `XY` field and the path of a record with `before` fields ahead of
/// its path. The path may hold spaces.
fn fields(record: &str, before: usize) -> Option<(&str, &str)> {
    let mut parts = record.splitn(before + 1, ' ');
    let xy = parts.nth(1)?;
    let path = parts.nth(before - 2)?;
    (xy.len() == 2 && !path.is_empty()).then_some((xy, path))
}

fn entry(path: &str, orig_path: Option<String>, kind: EntryKind) -> StatusEntry {
    StatusEntry {
        path: path.to_string(),
        orig_path,
        kind,
    }
}

/// Add a tracked file to the staged list for its `X` letter and to the not
/// staged list for its `Y` letter. `.` means unchanged on that side.
fn push_tracked(parsed: &mut ParsedStatus, xy: &str, path: &str, orig: Option<String>) {
    let mut letters = xy.chars();
    let (x, y) = (letters.next().unwrap_or('.'), letters.next().unwrap_or('.'));
    if x != '.' {
        let orig = if matches!(x, 'R' | 'C') { orig } else { None };
        parsed
            .staged
            .push(entry(path, orig, EntryKind::from_letter(x)));
    }
    if y != '.' {
        parsed
            .unstaged
            .push(entry(path, None, EntryKind::from_letter(y)));
    }
}

/// Apply one `branch.*` header, without its `# ` prefix.
pub fn apply_branch_header(header: &mut BranchHeader, line: &str) {
    let Some((key, value)) = line.split_once(' ') else {
        return;
    };
    match key {
        "branch.oid" => header.head = (value != "(initial)").then(|| value.to_string()),
        "branch.head" => header.branch = (value != "(detached)").then(|| value.to_string()),
        "branch.upstream" => header.upstream = Some(value.to_string()),
        "branch.ab" => {
            let mut parts = value.split(' ');
            let ahead = parts.next().and_then(|p| p.strip_prefix('+'));
            let behind = parts.next().and_then(|p| p.strip_prefix('-'));
            header.ahead = ahead.and_then(|n| n.parse().ok());
            header.behind = behind.and_then(|n| n.parse().ok());
        }
        _ => {}
    }
}

// ── Repository paths ──────────────────────────────────────────────────────────

/// The files in the git folder that mark an operation in progress, and
/// `FETCH_HEAD`, in the order [`PATH_ARGS`] asks for them.
const GIT_PATHS: [&str; 6] = [
    "FETCH_HEAD",
    "rebase-merge",
    "rebase-apply",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
];

/// Where this checkout keeps its state. A linked worktree keeps its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepoPaths {
    pub(crate) root: PathBuf,
    /// One path per [`GIT_PATHS`] entry.
    git_paths: Vec<PathBuf>,
}

impl RepoPaths {
    pub(crate) fn path(&self, name: &str) -> Option<&Path> {
        let index = GIT_PATHS.iter().position(|p| *p == name)?;
        self.git_paths.get(index).map(PathBuf::as_path)
    }
}

/// Parse `git rev-parse --show-toplevel --git-path ...` output: one path per
/// line. A relative path is from `dir`, where git ran. Fails when the line
/// count is not the one asked for, as when a path holds a line feed.
pub(crate) fn parse_repo_paths(output: &[u8], dir: &Path) -> Result<RepoPaths, String> {
    let text = String::from_utf8_lossy(output);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != GIT_PATHS.len() + 1 {
        return Err(format!(
            "git printed paths for {} that Automatic cannot read",
            dir.display()
        ));
    }
    let resolve = |line: &str| {
        let path = PathBuf::from(line);
        if path.is_absolute() {
            path
        } else {
            dir.join(path)
        }
    };
    Ok(RepoPaths {
        root: resolve(lines[0]),
        git_paths: lines[1..].iter().map(|l| resolve(l)).collect(),
    })
}

/// The operation in progress, read from the marker files that exist.
pub(crate) fn detect_operation(
    paths: &RepoPaths,
    exists: impl Fn(&Path) -> bool,
) -> Option<Operation> {
    let has = |name: &str| paths.path(name).is_some_and(&exists);
    // A rebase that stops on a conflict can leave other markers too, so it
    // is checked first.
    if has("rebase-merge") || has("rebase-apply") {
        Some(Operation::Rebase)
    } else if has("MERGE_HEAD") {
        Some(Operation::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(Operation::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(Operation::Revert)
    } else {
        None
    }
}

impl GitRepo {
    /// The top of the working tree and the checkout's state files.
    pub(crate) fn repo_paths(&self) -> Result<RepoPaths, String> {
        let mut args = vec!["rev-parse", "--show-toplevel"];
        for name in GIT_PATHS {
            args.extend(["--git-path", name]);
        }
        parse_repo_paths(&self.output(&args, "rev-parse")?, self.dir())
    }

    /// The working tree's state. Untracked files are listed one by one.
    pub fn status(&self) -> Result<GitStatus, String> {
        let paths = self.repo_paths()?;
        let args = [
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ];
        let mut parsed = parse_status(&self.output(&args, "status")?);
        let mut truncated = false;
        for list in [
            &mut parsed.staged,
            &mut parsed.unstaged,
            &mut parsed.untracked,
            &mut parsed.conflicted,
        ] {
            truncated |= list.len() > MAX_ENTRIES;
            list.truncate(MAX_ENTRIES);
        }
        let last_fetch_secs = paths
            .path("FETCH_HEAD")
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let header = parsed.header;
        // One config read for the push view and one for the push
        // addresses, so a status read is four git calls in all.
        let (push_remote, upstream_same_name) = match &header.branch {
            Some(branch) => self.push_view(branch),
            None => (None, false),
        };
        let push_block = push_remote
            .as_deref()
            .and_then(|remote| push_block(&self.push_addresses(), remote));
        Ok(GitStatus {
            upstream_same_name,
            push_remote,
            push_block,
            root: paths.root.to_string_lossy().into_owned(),
            upstream_gone: header.upstream.is_some() && header.ahead.is_none(),
            branch: header.branch,
            head: header.head,
            upstream: header.upstream,
            ahead: header.ahead,
            behind: header.behind,
            staged: parsed.staged,
            unstaged: parsed.unstaged,
            untracked: parsed.untracked,
            conflicted: parsed.conflicted,
            truncated,
            operation: detect_operation(&paths, |p| p.exists()),
            last_fetch_secs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_kind_of_record_into_its_list() {
        let out = b"# branch.oid 0123\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -5\0\
1 .M N... 100644 100644 100644 a a src/a b.rs\0\
1 MM N... 100644 100644 100644 a a both.rs\0\
1 A. N... 000000 100644 100644 0 a new.rs\0\
2 R. N... 100644 100644 100644 a a R100 renamed.rs\0old.rs\0\
u UU N... 1 2 3 4 a b c conflict.rs\0\
? scratch/x.txt\0\
! ignored.log\0";
        let parsed = parse_status(out);
        assert_eq!(parsed.header.branch.as_deref(), Some("main"));
        assert_eq!(parsed.header.head.as_deref(), Some("0123"));
        assert_eq!(parsed.header.ahead, Some(2));
        assert_eq!(parsed.header.behind, Some(5));
        assert_eq!(parsed.records, 6);
        let paths = |list: &[StatusEntry]| {
            list.iter()
                .map(|e| (e.path.clone(), e.kind))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            paths(&parsed.staged),
            vec![
                ("both.rs".into(), EntryKind::Modified),
                ("new.rs".into(), EntryKind::Added),
                ("renamed.rs".into(), EntryKind::Renamed)
            ]
        );
        assert_eq!(parsed.staged[2].orig_path.as_deref(), Some("old.rs"));
        assert_eq!(
            paths(&parsed.unstaged),
            vec![
                ("src/a b.rs".into(), EntryKind::Modified),
                ("both.rs".into(), EntryKind::Modified)
            ]
        );
        assert_eq!(
            paths(&parsed.conflicted),
            vec![("conflict.rs".into(), EntryKind::Conflicted)]
        );
        assert_eq!(
            paths(&parsed.untracked),
            vec![("scratch/x.txt".into(), EntryKind::Untracked)]
        );
    }

    #[test]
    fn a_gone_upstream_keeps_its_name_without_counts() {
        let parsed =
            parse_status(b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/old\0");
        assert_eq!(parsed.header.upstream.as_deref(), Some("origin/old"));
        assert_eq!(parsed.header.ahead, None);
    }

    #[test]
    fn a_new_repository_and_a_detached_head() {
        let parsed = parse_status(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!(parsed.header.head, None);
        assert_eq!(parsed.header.branch, None);
        assert_eq!(parsed.records, 0);
    }

    #[test]
    fn a_truncated_record_is_skipped() {
        let parsed = parse_status(b"1 .M\0? \0");
        assert!(parsed.unstaged.is_empty());
        assert!(parsed.untracked.is_empty());
    }

    fn paths_for(root: &str) -> RepoPaths {
        let mut text = format!("{root}\n");
        for name in GIT_PATHS {
            text.push_str(&format!(".git/{name}\n"));
        }
        parse_repo_paths(text.as_bytes(), Path::new("/repo/sub")).unwrap()
    }

    #[test]
    fn relative_git_paths_are_resolved_from_the_folder() {
        let paths = paths_for("/repo");
        assert_eq!(paths.root, PathBuf::from("/repo"));
        assert_eq!(
            paths.path("FETCH_HEAD"),
            Some(Path::new("/repo/sub/.git/FETCH_HEAD"))
        );
        assert!(parse_repo_paths(b"/repo\n", Path::new("/repo")).is_err());
    }

    #[test]
    fn operations_are_found_from_their_marker_files() {
        let paths = paths_for("/repo");
        let with = |names: &'static [&'static str]| {
            detect_operation(&paths, |p| names.iter().any(|n| p.ends_with(n)))
        };
        assert_eq!(with(&[]), None);
        assert_eq!(with(&["MERGE_HEAD"]), Some(Operation::Merge));
        assert_eq!(
            with(&["rebase-merge", "CHERRY_PICK_HEAD"]),
            Some(Operation::Rebase)
        );
        assert_eq!(with(&["rebase-apply"]), Some(Operation::Rebase));
        assert_eq!(with(&["CHERRY_PICK_HEAD"]), Some(Operation::CherryPick));
        assert_eq!(with(&["REVERT_HEAD"]), Some(Operation::Revert));
    }
}
