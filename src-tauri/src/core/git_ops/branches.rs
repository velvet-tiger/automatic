//! Local and remote branches, with their upstream, ahead and behind
//! counts, whether each is merged into the current branch, and the worktree
//! each is checked out in.

use std::collections::HashSet;
use std::path::{Component, Path};

use serde::Serialize;

use super::GitRepo;

/// Branch names tried, in order, as the main branch after the one
/// `origin/HEAD` names.
const MAIN_NAMES: [&str; 2] = ["main", "master"];

/// The `for-each-ref` format for [`parse_branch_refs`]. Fields are
/// NUL-separated and records end at a line feed, which no ref name holds.
const BRANCH_FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)%00%(committerdate:iso-strict)%00%(symref)";

/// One local branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalBranch {
    /// The short name, such as `feature/x`.
    pub name: String,
    /// The full ref, `refs/heads/<name>`.
    pub full_ref: String,
    /// The commit the branch is on.
    pub head: String,
    /// Committer date of that commit, ISO 8601.
    pub date: String,
    /// The upstream, such as `origin/main`. Set even when it is gone.
    pub upstream: Option<String>,
    /// The upstream is set but its branch no longer exists.
    pub upstream_gone: bool,
    /// Commits to push. `None` without a live upstream.
    pub ahead: Option<u64>,
    /// Commits to pull. `None` without a live upstream.
    pub behind: Option<u64>,
    /// Checked out in this folder.
    pub current: bool,
    /// Its commit is in the current branch's history.
    pub merged: bool,
    /// The worktree it is checked out in, when that is not this folder.
    pub worktree: Option<String>,
    /// That worktree is one an Automatic session made.
    pub session_worktree: bool,
}

/// One remote-tracking branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranch {
    /// Such as `origin/main`.
    pub name: String,
    /// The full ref, `refs/remotes/<name>`.
    pub full_ref: String,
    pub remote: String,
    pub head: String,
    pub date: String,
}

/// Every branch in the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branches {
    pub local: Vec<LocalBranch>,
    pub remote: Vec<RemoteBranch>,
    /// The branch checked out here. `None` on a detached HEAD.
    pub current: Option<String>,
    /// The branch work merges into: the one `origin/HEAD` names, else
    /// `main`, else `master`, whichever exists locally first.
    pub main_branch: Option<String>,
    /// Why no branch says which worktree has it checked out, when this git
    /// cannot list worktrees safely. `None` when the list was read.
    pub worktrees_unavailable: Option<String>,
}

/// Why worktrees are not listed on a git older than
/// [`MIN_VERSION_WORKTREE_LIST_Z`](crate::core::git_guard::MIN_VERSION_WORKTREE_LIST_Z).
pub const WORKTREES_NEED_NEWER_GIT: &str =
    "Git 2.36 or later is needed to show which worktree has each branch checked out. Update git to see it.";

/// A ref as `for-each-ref` printed it with [`BRANCH_FORMAT`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchRef {
    full_ref: String,
    head: String,
    upstream: Option<String>,
    track: Track,
    current: bool,
    date: String,
}

/// The `%(upstream:track,nobracket)` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Track {
    Counts { ahead: u64, behind: u64 },
    Gone,
}

/// One checkout of the repository, from `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Worktree {
    pub(crate) path: String,
    /// The full ref checked out. `None` when detached or bare.
    pub(crate) branch: Option<String>,
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// Parse `for-each-ref` output written with [`BRANCH_FORMAT`]. Symbolic
/// refs, such as `origin/HEAD`, are left out.
pub(crate) fn parse_branch_refs(output: &[u8]) -> Vec<BranchRef> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\0').collect();
            let [full_ref, head, upstream, track, current, date, symref] = fields.as_slice() else {
                return None;
            };
            if !symref.is_empty() || full_ref.is_empty() {
                return None;
            }
            Some(BranchRef {
                full_ref: full_ref.to_string(),
                head: head.to_string(),
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
                track: parse_track(track),
                current: *current == "*",
                date: date.to_string(),
            })
        })
        .collect()
}

/// `ahead 2, behind 3`, `ahead 2`, `behind 3`, `gone`, or empty for even.
fn parse_track(text: &str) -> Track {
    if text.trim() == "gone" {
        return Track::Gone;
    }
    let (mut ahead, mut behind) = (0, 0);
    for part in text.split(", ") {
        if let Some(n) = part.trim().strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.trim().strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    Track::Counts { ahead, behind }
}

/// Parse `git worktree list --porcelain -z`: blocks of `key value`
/// fields, each ended by a NUL, one block per checkout, with an empty field
/// between blocks. NUL-separated, so a folder name holding a newline cannot
/// add a field of its own, such as a `branch` line that claims a checkout.
pub(crate) fn parse_worktrees(output: &[u8]) -> Vec<Worktree> {
    let text = String::from_utf8_lossy(output);
    let mut worktrees = Vec::new();
    let mut current: Option<Worktree> = None;
    for line in text.split('\0') {
        if line.is_empty() {
            worktrees.extend(current.take());
        } else if let Some(path) = line.strip_prefix("worktree ") {
            worktrees.extend(current.take());
            current = Some(Worktree {
                path: path.to_string(),
                branch: None,
            });
        } else if let Some(branch) = line.strip_prefix("branch ") {
            if let Some(worktree) = current.as_mut() {
                worktree.branch = Some(branch.to_string());
            }
        }
    }
    worktrees.extend(current);
    worktrees
}

/// Whether `path` is a worktree an Automatic session made: a folder inside
/// `.automatic/worktrees`.
pub fn is_session_worktree(path: &str) -> bool {
    let parts: Vec<Component> = Path::new(path).components().collect();
    parts.windows(3).any(|w| {
        matches!(w, [Component::Normal(a), Component::Normal(b), Component::Normal(_)] if *a == ".automatic" && *b == "worktrees")
    })
}

/// The main branch among `local` names: `origin_head`'s branch when it
/// exists locally, else `main`, else `master`.
pub(crate) fn pick_main_branch(origin_head: Option<&str>, local: &[&str]) -> Option<String> {
    let from_origin = origin_head
        .and_then(|name| name.strip_prefix("origin/"))
        .filter(|n| !n.is_empty());
    from_origin
        .into_iter()
        .chain(MAIN_NAMES)
        .find(|name| local.contains(name))
        .map(str::to_string)
}

/// Join refs, merged names and worktrees into the branch lists. `here` is
/// the top of this checkout, whose branch is shown as current rather than
/// as checked out elsewhere.
pub(crate) fn assemble(
    refs: Vec<BranchRef>,
    merged: &HashSet<String>,
    worktrees: &[Worktree],
    here: &Path,
    origin_head: Option<&str>,
) -> Branches {
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for r in refs {
        if let Some(name) = r.full_ref.strip_prefix("refs/heads/") {
            let elsewhere = worktrees
                .iter()
                .find(|w| {
                    w.branch.as_deref() == Some(r.full_ref.as_str())
                        && !same_path(Path::new(&w.path), here)
                })
                .map(|w| w.path.clone());
            let (ahead, behind, gone) = match (r.upstream.is_some(), r.track) {
                (true, Track::Counts { ahead, behind }) => (Some(ahead), Some(behind), false),
                (true, Track::Gone) => (None, None, true),
                (false, _) => (None, None, false),
            };
            local.push(LocalBranch {
                name: name.to_string(),
                merged: merged.contains(&r.full_ref),
                session_worktree: elsewhere.as_deref().is_some_and(is_session_worktree),
                worktree: elsewhere,
                full_ref: r.full_ref.clone(),
                head: r.head,
                date: r.date,
                upstream: r.upstream,
                upstream_gone: gone,
                ahead,
                behind,
                current: r.current,
            });
        } else if let Some(name) = r.full_ref.strip_prefix("refs/remotes/") {
            let remote_name = name.split('/').next().unwrap_or(name).to_string();
            remote.push(RemoteBranch {
                name: name.to_string(),
                full_ref: r.full_ref.clone(),
                remote: remote_name,
                head: r.head,
                date: r.date,
            });
        }
    }
    let current = local.iter().find(|b| b.current).map(|b| b.name.clone());
    let names: Vec<&str> = local.iter().map(|b| b.name.as_str()).collect();
    let main_branch = pick_main_branch(origin_head, &names);
    Branches {
        local,
        remote,
        current,
        main_branch,
        worktrees_unavailable: None,
    }
}

/// Whether `a` and `b` name the same folder, following links where they
/// exist.
fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl GitRepo {
    /// Every local and remote branch.
    pub fn branches(&self) -> Result<Branches, String> {
        let paths = self.repo_paths()?;
        let refs = parse_branch_refs(&self.output(
            &["for-each-ref", BRANCH_FORMAT, "refs/heads", "refs/remotes"],
            "for-each-ref",
        )?);
        // Before the first commit there is no HEAD to be merged into.
        let has_head = !self
            .output_allowing(
                &["rev-parse", "--quiet", "--verify", "HEAD"],
                "rev-parse",
                Some(1),
            )?
            .is_empty();
        let merged: HashSet<String> = if has_head {
            String::from_utf8_lossy(&self.output(
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "--merged=HEAD",
                    "refs/heads",
                ],
                "for-each-ref",
            )?)
            .lines()
            .map(str::to_string)
            .collect()
        } else {
            HashSet::new()
        };
        // A git too old for `-z` lists no worktrees, and the reply says so.
        // git itself still refuses to check out a branch another worktree has.
        let listed = self.install.version >= crate::core::git_guard::MIN_VERSION_WORKTREE_LIST_Z;
        let worktrees = if listed {
            parse_worktrees(&self.output(&["worktree", "list", "--porcelain", "-z"], "worktree list")?)
        } else {
            Vec::new()
        };
        let origin = self.output_allowing(
            &[
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ],
            "symbolic-ref",
            Some(1),
        )?;
        let origin = String::from_utf8_lossy(&origin).trim().to_string();
        let origin_head = (!origin.is_empty()).then_some(origin.as_str());
        let mut branches = assemble(refs, &merged, &worktrees, &paths.root, origin_head);
        if !listed {
            branches.worktrees_unavailable = Some(WORKTREES_NEED_NEWER_GIT.to_string());
        }
        Ok(branches)
    }

    /// The main branch, as [`Branches::main_branch`] picks it.
    pub fn main_branch(&self) -> Result<Option<String>, String> {
        Ok(self.branches()?.main_branch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "1111111111111111111111111111111111111111";

    fn record(fields: &[&str]) -> String {
        format!("{}\n", fields.join("\0"))
    }

    #[test]
    fn parses_branches_with_tracking_state() {
        let out = [
            record(&[
                "refs/heads/main",
                H,
                "origin/main",
                "ahead 2, behind 3",
                "*",
                "2026-12-01T10:00:00+11:00",
                "",
            ]),
            record(&[
                "refs/heads/old",
                H,
                "origin/old",
                "gone",
                " ",
                "2026-11-01T10:00:00Z",
                "",
            ]),
            record(&[
                "refs/heads/local",
                H,
                "",
                "",
                " ",
                "2026-11-01T10:00:00Z",
                "",
            ]),
            record(&[
                "refs/remotes/origin/HEAD",
                H,
                "",
                "",
                " ",
                "2026-11-01T10:00:00Z",
                "refs/remotes/origin/main",
            ]),
            record(&[
                "refs/remotes/origin/main",
                H,
                "",
                "",
                " ",
                "2026-11-01T10:00:00Z",
                "",
            ]),
            "broken line\n".to_string(),
        ]
        .concat();
        let refs = parse_branch_refs(out.as_bytes());
        assert_eq!(
            refs.len(),
            4,
            "the symbolic ref and the broken line are left out"
        );
        assert_eq!(
            refs[0].track,
            Track::Counts {
                ahead: 2,
                behind: 3
            }
        );
        assert!(refs[0].current);
        assert_eq!(refs[1].track, Track::Gone);
        assert_eq!(refs[2].upstream, None);

        let merged: HashSet<String> = ["refs/heads/old".to_string()].into();
        let worktrees = vec![
            Worktree {
                path: "/repo".into(),
                branch: Some("refs/heads/main".into()),
            },
            Worktree {
                path: "/repo/.automatic/worktrees/session-1".into(),
                branch: Some("refs/heads/local".into()),
            },
        ];
        let branches = assemble(
            refs,
            &merged,
            &worktrees,
            Path::new("/repo"),
            Some("origin/main"),
        );
        assert_eq!(branches.current.as_deref(), Some("main"));
        assert_eq!(branches.main_branch.as_deref(), Some("main"));
        let main = &branches.local[0];
        assert_eq!(
            (
                main.ahead,
                main.behind,
                main.upstream_gone,
                main.worktree.as_deref()
            ),
            (Some(2), Some(3), false, None)
        );
        let old = &branches.local[1];
        assert!(old.merged && old.upstream_gone && old.ahead.is_none());
        let local = &branches.local[2];
        assert_eq!(
            local.worktree.as_deref(),
            Some("/repo/.automatic/worktrees/session-1")
        );
        assert!(local.session_worktree);
        assert_eq!(local.upstream, None);
        assert_eq!(branches.remote.len(), 1);
        assert_eq!(
            (
                branches.remote[0].name.as_str(),
                branches.remote[0].remote.as_str()
            ),
            ("origin/main", "origin")
        );
    }

    #[test]
    fn track_text_reads_each_form() {
        assert_eq!(
            parse_track(""),
            Track::Counts {
                ahead: 0,
                behind: 0
            }
        );
        assert_eq!(
            parse_track("ahead 4"),
            Track::Counts {
                ahead: 4,
                behind: 0
            }
        );
        assert_eq!(
            parse_track("behind 1"),
            Track::Counts {
                ahead: 0,
                behind: 1
            }
        );
        assert_eq!(parse_track("gone"), Track::Gone);
    }

    #[test]
    fn parses_worktree_blocks() {
        let out = b"worktree /repo\0HEAD abc\0branch refs/heads/main\0\0worktree /repo/wt\0HEAD def\0detached\0\0worktree /x y\0HEAD 123\0branch refs/heads/a b\0locked\0\0";
        let worktrees = parse_worktrees(out);
        assert_eq!(worktrees.len(), 3);
        assert_eq!(worktrees[0].branch.as_deref(), Some("refs/heads/main"));
        assert_eq!(worktrees[1].branch, None);
        assert_eq!(worktrees[2].path, "/x y");
    }

    #[test]
    fn a_folder_name_with_a_newline_cannot_claim_a_branch() {
        let out = b"worktree /repo\0HEAD abc\0branch refs/heads/main\0\0worktree /tmp/evil\nbranch refs/heads/main\0HEAD def\0detached\0\0";
        let worktrees = parse_worktrees(out);
        assert_eq!(worktrees.len(), 2);
        assert_eq!(worktrees[1].path, "/tmp/evil\nbranch refs/heads/main");
        assert_eq!(worktrees[1].branch, None);
    }

    #[test]
    fn session_worktrees_sit_in_automatic_worktrees() {
        assert!(is_session_worktree(
            "/home/me/app/.automatic/worktrees/session-20261216-b41f"
        ));
        assert!(!is_session_worktree("/home/me/app/.automatic/worktrees"));
        assert!(!is_session_worktree("/home/me/worktrees/x"));
        assert!(!is_session_worktree("/home/me/app"));
    }

    #[test]
    fn the_main_branch_follows_origin_head_then_common_names() {
        assert_eq!(
            pick_main_branch(Some("origin/trunk"), &["trunk", "main"]).as_deref(),
            Some("trunk")
        );
        assert_eq!(
            pick_main_branch(Some("origin/trunk"), &["main"]).as_deref(),
            Some("main")
        );
        assert_eq!(
            pick_main_branch(None, &["master", "dev"]).as_deref(),
            Some("master")
        );
        assert_eq!(pick_main_branch(None, &["dev"]), None);
    }
}
