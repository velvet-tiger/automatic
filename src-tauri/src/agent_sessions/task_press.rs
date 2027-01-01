//! Git reads for a press of the bar's Merge button: which commits it asks
//! the agent to merge, and whether they are merged now.
//!
//! The agent is asked to delete the worktree and its branch after the merge,
//! so the check looks for the exact commits in the main branch, from the
//! repository's main checkout. A squash merge never has them. Read-only.

use std::path::{Path, PathBuf};

use super::guarded_git::GuardedGit;
use super::next_step::{next_step_for, NextStep, NextStepState};
use super::task_move_log::PressedCommit;
use super::transcript::SessionRecord;
use crate::core::git_guard::git_install;
use crate::core::Project;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "see whether a session's work is merged";

/// What a session has left that is not in the main branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Leftovers {
    /// Uncommitted files.
    pub files: bool,
    pub commits: bool,
}

/// One checkout of a session: its repository's name when the session works
/// on several, and the record as if it worked there alone.
struct Part {
    name: Option<String>,
    view: SessionRecord,
    step: NextStep,
}

/// Every checkout of `record`'s session with what it needs next. Fails when
/// one cannot be read.
fn parts(record: &SessionRecord, project: &Project) -> Result<Vec<Part>, String> {
    let step = next_step_for(record, project)?;
    if record.repositories.is_empty() {
        return Ok(vec![Part { name: None, view: record.clone(), step }]);
    }
    step.repositories
        .into_iter()
        .map(|found| {
            if found.unread {
                return Err(format!("{} could not be read", found.name));
            }
            let view = record.for_repository(record.repository(&found.name)?);
            Ok(Part { name: Some(found.name), view, step: found.step })
        })
        .collect()
}

/// The commits `record`'s session asks to merge now: the head of each of its
/// checkouts that has commits the main branch does not. Empty when there is
/// nothing to merge. Blocks.
pub(super) fn commits_to_merge(record: &SessionRecord, project: &Project) -> Result<Vec<PressedCommit>, String> {
    let install = git_install().ok_or("git is not installed")?;
    let mut commits = Vec::new();
    for Part { name, view, step } in parts(record, project)? {
        if step.ahead_of_main.unwrap_or(0) == 0 {
            continue;
        }
        let Some(commit) = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?.head_commit()? else { continue };
        if !MainBranch::of(&view, project).has(&commit)? {
            commits.push(PressedCommit { repository: name, commit });
        }
    }
    Ok(commits)
}

/// Whether every one of `commits`, from [`commits_to_merge`], is in the main
/// branch now, and no branch of the session has others that are not. Blocks.
pub(super) fn are_merged(commits: &[PressedCommit], record: &SessionRecord, project: &Project) -> Result<bool, String> {
    if commits.is_empty() {
        return Ok(false);
    }
    for PressedCommit { repository, commit } in commits {
        let view = record.checkout_view(repository.as_deref())?;
        if !MainBranch::of(&view, project).has(commit)? {
            return Ok(false);
        }
    }
    Ok(!leftovers(record, project)?.commits)
}

/// What `record`'s session has left. Fails when that cannot be read. Blocks.
pub(super) fn leftovers(record: &SessionRecord, project: &Project) -> Result<Leftovers, String> {
    let mut left = Leftovers::default();
    for Part { view, step, .. } in parts(record, project)? {
        left.files |= step.state == NextStepState::Uncommitted;
        left.commits |= step.ahead_of_main.unwrap_or(0) > 0 || MainBranch::of(&view, project).lacks_branch_of(&view)?;
    }
    Ok(left)
}

/// The branch a checkout's work merges into, in the repository's main
/// checkout, which stays when a worktree is removed.
struct MainBranch<'a> {
    folder: PathBuf,
    view: &'a SessionRecord,
    project: &'a Project,
}

impl<'a> MainBranch<'a> {
    fn of(view: &'a SessionRecord, project: &'a Project) -> Self {
        let recorded = Path::new(&view.folder);
        let folder = match view.worktree_branch {
            Some(_) => crate::core::session_main_checkout(Path::new(&project.directory), recorded),
            None => recorded.to_path_buf(),
        };
        Self { folder, view, project }
    }

    /// Ask the repository, with the name of its main branch.
    fn ask(&self, question: impl FnOnce(&GuardedGit, &str) -> Result<bool, String>) -> Result<bool, String> {
        let install = git_install().ok_or("git is not installed")?;
        let git = GuardedGit::open(install, &self.folder, PURPOSE)?;
        let main = git.merge_branch(self.view.merge_hints(self.project))?.found().ok_or("no branch to merge into was found")?;
        // The project's settings, which an agent can edit, name this branch.
        // A session's own branch has all its work, and proves no merge.
        if [&self.view.worktree_branch, &self.view.worktree_other_branch].into_iter().flatten().any(|own| *own == main) {
            return Err(format!("{main} is the session's own branch, not one to merge into"));
        }
        question(&git, &main)
    }

    /// Whether the main branch has `commit`.
    fn has(&self, commit: &str) -> Result<bool, String> {
        self.ask(|git, main| git.has_in_history(commit, main))
    }

    /// Whether the session's own branch is still there, with commits the main
    /// branch does not have.
    fn lacks_branch_of(&self, view: &SessionRecord) -> Result<bool, String> {
        let Some(branch) = &view.worktree_branch else { return Ok(false) };
        self.ask(|git, main| Ok(git.has_local_branch(branch)? && !git.is_merged_into(branch, main)?))
    }
}
