//! The merge, rebase, cherry-pick or revert in progress, whoever started
//! it, and the files it left in conflict. Read for the Git area's conflict
//! banner and its Conflicts list.
//!
//! The state comes from the files git keeps in the checkout's git folder
//! (`MERGE_HEAD`, `rebase-merge/`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`).
//! Each is read capped and parsed strictly: only a hash or a branch ref
//! is taken from it, never shown as it is.

use std::io::Read;
use std::path::Path;

use serde::Serialize;

use super::fingerprint::parse_scoped_settings;
use super::status::{detect_operation, Operation};
use super::validate::{check_branch_ref, check_hash};
use super::GitRepo;

/// Bytes of one state file read. Each holds a hash, a ref or a count.
const MAX_STATE_FILE: u64 = 4096;
/// Conflicted files listed. A tree with more is cut short.
pub const MAX_CONFLICTS: usize = 2000;

/// A commit the operation names, with a branch at it when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitName {
    pub hash: String,
    /// A local branch, else a remote branch, whose tip is this commit.
    pub branch: Option<String>,
    pub subject: String,
}

/// One file left in conflict, and which sides have a version of it.
/// A side without one deleted the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    /// From the top of the repository.
    pub path: String,
    /// `git checkout --ours` has a version: the branch HEAD was on, or for
    /// a rebase the branch being rebased onto.
    pub ours: bool,
    /// `git checkout --theirs` has a version: what comes in, or for a
    /// rebase the commit being replayed.
    pub theirs: bool,
}

/// How far a rebase has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseStep {
    /// The commit it stopped on, counting from 1.
    pub current: u32,
    pub total: u32,
}

/// An operation that stopped part way, for the conflict banner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationState {
    pub operation: Operation,
    /// The branch the operation changes: the one HEAD is on, or for a
    /// rebase the one being rebased. `None` on a detached HEAD.
    pub branch: Option<String>,
    /// What comes in: the branch a merge brings in, the commit a
    /// cherry-pick or revert applies, or the commit a rebase stopped on.
    pub incoming: Option<CommitName>,
    /// A rebase's new base.
    pub onto: Option<CommitName>,
    pub step: Option<RebaseStep>,
    pub conflicts: Vec<ConflictFile>,
    /// True when [`MAX_CONFLICTS`] cut the list short.
    pub truncated: bool,
    /// Why Automatic leaves this one to the terminal, as for a `git am`
    /// or a rebase of the old kind. `None` when it can continue and abort
    /// it.
    pub unsupported: Option<String>,
}

/// Parse `git ls-files -u -z` output: `mode SP hash SP stage TAB path NUL`
/// records, one per stage. Stage 2 is ours and 3 theirs.
pub(crate) fn parse_unmerged(output: &[u8]) -> Vec<ConflictFile> {
    let mut files: Vec<ConflictFile> = Vec::new();
    for record in output.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let text = String::from_utf8_lossy(record);
        let Some((meta, path)) = text.split_once('\t') else {
            continue;
        };
        let stage = meta.rsplit(' ').next().unwrap_or("");
        if path.is_empty() {
            continue;
        }
        let index = match files.iter().position(|f| f.path == path) {
            Some(index) => index,
            None => {
                files.push(ConflictFile {
                    path: path.to_string(),
                    ours: false,
                    theirs: false,
                });
                files.len() - 1
            }
        };
        match stage {
            "2" => files[index].ours = true,
            "3" => files[index].theirs = true,
            _ => {}
        }
    }
    files
}

/// The first line of a state file, trimmed, read capped. `None` when the
/// file is missing or cannot be read.
pub(crate) fn read_state_line(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(MAX_STATE_FILE).read_to_string(&mut text).ok()?;
    let line = text.lines().next()?.trim().to_string();
    (!line.is_empty()).then_some(line)
}

/// A state file holding a full commit hash, checked.
pub(crate) fn read_state_hash(path: &Path) -> Option<String> {
    let line = read_state_line(path)?;
    let hash = check_hash(&line).ok()?;
    matches!(hash.len(), 40 | 64).then_some(hash)
}

/// A state file holding `refs/heads/<name>`, as the branch's name.
fn read_state_branch(path: &Path) -> Option<String> {
    let line = read_state_line(path)?;
    check_branch_ref(&line).ok()?;
    line.strip_prefix("refs/heads/").map(str::to_string)
}

fn read_state_count(path: &Path) -> Option<u32> {
    read_state_line(path)?.parse().ok()
}

/// Why Automatic leaves merges, rebases, cherry-picks and reverts in a
/// repository whose own config includes another file to the terminal.
///
/// These run several git processes in turn (`merge --continue` runs
/// `git commit`, `merge --abort` runs `git reset`, and each conflict action
/// is its own process), and each reads the config again. An included file
/// can sit in the working tree, where the operation itself rewrites it, so
/// a later process could run a filter, a merge driver or a signing program
/// from a version of that file the user never trusted. Config in the git
/// folder cannot change that way.
pub(crate) fn includes_refusal(key: &str, value: &str) -> String {
    format!(
        "This repository's git config includes another file ({key} = {value}). A merge or rebase \
         could change that file part way and make git run a program from it, so Automatic does not \
         merge, rebase, cherry-pick, revert or resolve conflicts here. Use the Terminal."
    )
}

impl GitRepo {
    /// Why a merge, rebase, cherry-pick or revert, or a conflict action,
    /// cannot run here because the repository's config (local or worktree
    /// scope, or a file one of them includes) includes another file. `None`
    /// when it includes none. See [`includes_refusal`].
    pub(crate) fn config_includes_refusal(&self) -> Result<Option<String>, String> {
        let out = self.output_allowing(
            &["config", "--show-scope", "-z", "--get-regexp", r"^(include\.path|includeif\..*\.path)$"],
            "config",
            Some(1),
        )?;
        Ok(parse_scoped_settings(&out)
            .into_iter()
            .find(|s| s.scope == "local" || s.scope == "worktree")
            .map(|s| includes_refusal(&s.key, &s.value)))
    }

    /// The files left in conflict, from the top of the repository, at most
    /// [`MAX_CONFLICTS`], and whether the list was cut short.
    pub(crate) fn conflict_files(&self) -> Result<(Vec<ConflictFile>, bool), String> {
        let out = self.output(
            &["ls-files", "-u", "-z", "--full-name", "--", ":(top)"],
            "ls-files",
        )?;
        let mut files = parse_unmerged(&out);
        let truncated = files.len() > MAX_CONFLICTS;
        files.truncate(MAX_CONFLICTS);
        Ok((files, truncated))
    }

    /// The operation in progress, or `None` when there is none.
    pub fn operation_state(&self) -> Result<Option<OperationState>, String> {
        let paths = self.repo_paths()?;
        let Some(operation) = detect_operation(&paths, |p| p.exists()) else {
            return Ok(None);
        };
        let (conflicts, truncated) = self.conflict_files()?;
        let mut state = OperationState {
            operation,
            branch: None,
            incoming: None,
            onto: None,
            step: None,
            conflicts,
            truncated,
            unsupported: self.config_includes_refusal()?,
        };
        let path = |name: &str| paths.path(name).map(Path::to_path_buf);
        match operation {
            Operation::Rebase => {
                let merge = path("rebase-merge").filter(|p| p.is_dir());
                let apply = path("rebase-apply").filter(|p| p.is_dir());
                if let Some(dir) = merge {
                    state.branch = read_state_branch(&dir.join("head-name"));
                    state.onto = self.commit_name(read_state_hash(&dir.join("onto")));
                    state.incoming = self.commit_name(read_state_hash(&dir.join("stopped-sha")));
                    if let (Some(current), Some(total)) =
                        (read_state_count(&dir.join("msgnum")), read_state_count(&dir.join("end")))
                    {
                        state.step = Some(RebaseStep { current, total });
                    }
                } else if let Some(dir) = apply {
                    state.branch = read_state_branch(&dir.join("head-name"));
                    state.unsupported = Some(if dir.join("applying").exists() {
                        "A git am is in progress. Finish or stop it in a terminal.".to_string()
                    } else {
                        "This rebase uses git's older apply mode. Finish or stop it in a terminal.".to_string()
                    });
                }
            }
            Operation::Merge => {
                state.branch = self.head_branch()?;
                state.incoming = self.commit_name(path("MERGE_HEAD").and_then(|p| read_state_hash(&p)));
            }
            Operation::CherryPick => {
                state.branch = self.head_branch()?;
                state.incoming = self.commit_name(path("CHERRY_PICK_HEAD").and_then(|p| read_state_hash(&p)));
            }
            Operation::Revert => {
                state.branch = self.head_branch()?;
                state.incoming = self.commit_name(path("REVERT_HEAD").and_then(|p| read_state_hash(&p)));
            }
        }
        Ok(Some(state))
    }

    /// The branch HEAD is on, `None` when it is detached.
    pub(crate) fn head_branch(&self) -> Result<Option<String>, String> {
        let out = self.output_allowing(
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
            "symbolic-ref",
            Some(1),
        )?;
        let name = String::from_utf8_lossy(&out).trim().to_string();
        Ok((!name.is_empty()).then_some(name))
    }

    /// `hash` with its subject and a branch at it. `None` for `None`, and
    /// when git no longer has the commit.
    fn commit_name(&self, hash: Option<String>) -> Option<CommitName> {
        let hash = hash?;
        let subject = self
            .output(
                &["log", "-1", "--no-show-signature", "--format=%s", "--end-of-options", &hash, "--"],
                "log",
            )
            .ok()?;
        let points = format!("--points-at={hash}");
        let refs = self
            .output(
                &["for-each-ref", &points, "--format=%(refname)", "refs/heads", "refs/remotes"],
                "for-each-ref",
            )
            .unwrap_or_default();
        let refs = String::from_utf8_lossy(&refs);
        let names: Vec<&str> = refs.lines().filter(|r| !r.ends_with("/HEAD")).collect();
        let branch = names
            .iter()
            .find_map(|r| r.strip_prefix("refs/heads/"))
            .or_else(|| names.iter().find_map(|r| r.strip_prefix("refs/remotes/")))
            .map(str::to_string);
        Some(CommitName {
            hash,
            branch,
            subject: String::from_utf8_lossy(&subject).trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmerged_stages_say_which_sides_have_the_file() {
        let out = b"100644 aaa 1\tboth.txt\0100644 bbb 2\tboth.txt\0100644 ccc 3\tboth.txt\0\
100644 aaa 1\tgone theirs.txt\0100644 bbb 2\tgone theirs.txt\0100644 ccc 3\tnew ours.txt\0";
        let files = parse_unmerged(out);
        assert_eq!(
            files,
            vec![
                ConflictFile { path: "both.txt".into(), ours: true, theirs: true },
                ConflictFile { path: "gone theirs.txt".into(), ours: true, theirs: false },
                ConflictFile { path: "new ours.txt".into(), ours: false, theirs: true },
            ]
        );
    }

    #[test]
    fn state_files_give_only_hashes_and_branches() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "a".repeat(40);
        std::fs::write(dir.path().join("h"), format!("{hash}\n")).unwrap();
        std::fs::write(dir.path().join("short"), "abcd\n").unwrap();
        std::fs::write(dir.path().join("b"), "refs/heads/feature/x\n").unwrap();
        std::fs::write(dir.path().join("bad"), "refs/heads/-x\n").unwrap();
        assert_eq!(read_state_hash(&dir.path().join("h")), Some(hash));
        assert_eq!(read_state_hash(&dir.path().join("short")), None);
        assert_eq!(read_state_branch(&dir.path().join("b")).as_deref(), Some("feature/x"));
        assert_eq!(read_state_branch(&dir.path().join("bad")), None);
        assert_eq!(read_state_line(&dir.path().join("missing")), None);
    }
}
