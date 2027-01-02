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

/// What a press of Merge asks for.
#[derive(Debug, Default)]
pub(super) struct ToMerge {
    /// The head of each checkout that has commits the main branch does not,
    /// with the name of that branch.
    pub commits: Vec<PressedCommit>,
    /// Git did not say for some checkout, such as one with no main branch. No
    /// `commits` then does not mean that there is nothing to merge.
    pub unread: bool,
}

/// The commits `record`'s session asks to merge now. Blocks.
pub(super) fn commits_to_merge(record: &SessionRecord, project: &Project) -> Result<ToMerge, String> {
    let install = git_install().ok_or("git is not installed")?;
    let mut found = ToMerge::default();
    for Part { name, view, step } in parts(record, project)? {
        match step.ahead_of_main {
            Some(0) => continue,
            None => {
                found.unread = true;
                continue;
            }
            Some(_) => {}
        }
        let Some(commit) = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?.head_commit()? else { continue };
        // The one the bar named.
        let into = step.main_branch.ok_or("no branch to merge into was found")?;
        if !MainBranch::named(&view, project, into.clone())?.has(&commit)? {
            found.commits.push(PressedCommit { repository: name, commit, into: Some(into) });
        }
    }
    Ok(found)
}

/// Whether every one of `commits`, from [`commits_to_merge`], is now in the
/// branch it was to be merged into, and the session has no others that are
/// not. False when the name of that branch was not saved, or it is gone.
/// Blocks.
pub(super) fn are_merged(commits: &[PressedCommit], record: &SessionRecord, project: &Project) -> Result<bool, String> {
    if commits.is_empty() {
        return Ok(false);
    }
    for PressedCommit { repository, commit, into } in commits {
        let Some(into) = into else { return Ok(false) };
        let view = record.checkout_view(repository.as_deref())?;
        let main = MainBranch::named(&view, project, into.clone())?;
        if !main.exists()? || !main.has(commit)? {
            return Ok(false);
        }
    }
    Ok(!leftovers(record, project, commits)?.commits)
}

/// What `record`'s session has left. A checkout with a commit in `pressed`
/// is compared with the branch saved there. Fails when that cannot be read.
/// Blocks.
pub(super) fn leftovers(record: &SessionRecord, project: &Project, pressed: &[PressedCommit]) -> Result<Leftovers, String> {
    let mut left = Leftovers::default();
    for Part { name, view, step } in parts(record, project)? {
        left.files |= step.state == NextStepState::Uncommitted;
        let saved = pressed.iter().find(|commit| commit.repository == name).and_then(|commit| commit.into.clone());
        left.commits |= match saved {
            Some(into) => {
                let main = MainBranch::named(&view, project, into)?;
                main.lacks_branch_of(&view)? || main.lacks_head_of(&view, &step)?
            }
            None => step.ahead_of_main.unwrap_or(0) > 0 || MainBranch::found(&view, project)?.lacks_branch_of(&view)?,
        };
    }
    Ok(left)
}

/// The branch a checkout's work merges into, in the repository's main
/// checkout, which stays when a worktree is removed.
struct MainBranch {
    folder: PathBuf,
    name: String,
}

impl MainBranch {
    /// The one that is the main branch now.
    fn found(view: &SessionRecord, project: &Project) -> Result<Self, String> {
        let install = git_install().ok_or("git is not installed")?;
        let folder = main_checkout(view, project);
        let found = GuardedGit::open(install, &folder, PURPOSE)?.merge_branch(view.merge_hints(project))?.found();
        Self::named(view, project, found.ok_or("no branch to merge into was found")?)
    }

    /// The branch `name`. Fails for the session's own branch, which has all
    /// its work and proves no merge: an agent can edit the project's
    /// settings, which may name it.
    fn named(view: &SessionRecord, project: &Project, name: String) -> Result<Self, String> {
        if [&view.worktree_branch, &view.worktree_other_branch].into_iter().flatten().any(|own| *own == name) {
            return Err(format!("{name} is the session's own branch, not one to merge into"));
        }
        Ok(Self { folder: main_checkout(view, project), name })
    }

    fn git(&self) -> Result<GuardedGit<'_>, String> {
        GuardedGit::open(git_install().ok_or("git is not installed")?, &self.folder, PURPOSE)
    }

    fn exists(&self) -> Result<bool, String> {
        self.git()?.has_local_branch(&self.name)
    }

    /// Whether this branch has `commit`.
    fn has(&self, commit: &str) -> Result<bool, String> {
        self.git()?.has_in_history(commit, &self.name)
    }

    /// Whether the session's own branch is still there, with commits this
    /// one does not have.
    fn lacks_branch_of(&self, view: &SessionRecord) -> Result<bool, String> {
        let Some(branch) = &view.worktree_branch else { return Ok(false) };
        let git = self.git()?;
        Ok(git.has_local_branch(branch)? && !git.is_merged_into(branch, &self.name)?)
    }

    /// Whether what the session has checked out is not in this branch.
    fn lacks_head_of(&self, view: &SessionRecord, step: &NextStep) -> Result<bool, String> {
        // `step` is about another folder once the session's own is gone.
        if !Path::new(&view.folder).is_dir() {
            return Ok(false);
        }
        let install = git_install().ok_or("git is not installed")?;
        let head = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?.head_commit()?;
        head.map_or(Ok(false), |head| Ok(!self.has(&head)?))
    }
}

fn main_checkout(view: &SessionRecord, project: &Project) -> PathBuf {
    let recorded = Path::new(&view.folder);
    match view.worktree_branch {
        Some(_) => crate::core::session_main_checkout(Path::new(&project.directory), recorded),
        None => recorded.to_path_buf(),
    }
}
