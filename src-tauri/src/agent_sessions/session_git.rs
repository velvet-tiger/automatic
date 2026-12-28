//! Direct git actions from an agent session: which checkout they run in,
//! whether it is trusted for git actions, and where "Merge to main" runs.
//!
//! A session in a worktree Automatic made for it acts on that worktree.
//! Any other session acts on the project folder. The worktree shares the
//! project's repository, so it may use the project folder's git trust, but
//! only while its own git fingerprint, worktree-scope settings included,
//! is exactly the one the user trusted there, or differs from it only by
//! the worktree's own submodule git folders mirroring the project's. Anything else needs the
//! worktree's own trust, through the usual trust notice. A pull request's
//! worktree never uses the project folder's trust.
//!
//! The review that trusts a folder for sessions records its git trust too
//! ([`TrustStore::accept`]). Folders trusted before that get theirs from one
//! pass at launch ([`super::git_trust_pass`]), never from a check here.
//!
//! "Merge to main" runs in the folder where the main branch is checked
//! out, usually the project folder, with that folder's own git trust.
//!
//! The folders come from the saved session record and the project
//! registry, never from the page.

use std::path::{Path, PathBuf};

use crate::agent_sessions::events::{GitStopReason, SessionEvent, SessionGitAction};
use crate::agent_sessions::transcript::SessionRecord;
use crate::agent_sessions::trust::TrustStore;
use crate::core::git_ops::write::integrate::{IntegrateAction, IntegrateOutcome, IntegratePreview};
use crate::core::git_ops::write::network::PushOutcome;
use crate::core::git_ops::write::{CancelFlag, WriteRepo};
use crate::core::git_ops::branches::{Branches, MergeHints};
use crate::core::git_ops::fingerprint::GitTrustScan;
use crate::core::git_ops::GitRepo;

/// The checkout a git command acts on, and whose trust it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitCheckout {
    /// A folder that needs its own git trust: the project folder, or the
    /// folder the main branch is checked out in.
    Own(PathBuf),
    /// A worktree Automatic made for a session, in the repository whose
    /// main checkout is `project`: the project folder, or a repository
    /// directly inside it when the folder is not one.
    SessionWorktree { worktree: PathBuf, project: PathBuf },
}

impl GitCheckout {
    /// The checkout `record`'s direct git actions use. `project` is the
    /// project's folder from the registry. A session with a worktree
    /// Automatic made (its record names the worktree's branch) acts on
    /// it, as the Next Step bar reads it, with the main checkout it was made
    /// from ([`crate::core::session_main_checkout`]); any other session on
    /// `project`.
    pub fn for_session(record: &SessionRecord, project: &Path) -> Self {
        if record.worktree_branch.is_some() {
            let worktree = PathBuf::from(&record.folder);
            let project = crate::core::session_main_checkout(project, &worktree);
            Self::SessionWorktree { worktree, project }
        } else {
            Self::Own(project.to_path_buf())
        }
    }

    /// The main checkout of the repository this checkout belongs to: the
    /// project's folder, or a repository inside it.
    pub fn project_dir(&self) -> &Path {
        match self {
            Self::Own(dir) => dir,
            Self::SessionWorktree { project, .. } => project,
        }
    }

    /// The folder git runs in.
    pub fn dir(&self) -> &Path {
        match self {
            Self::Own(dir) => dir,
            Self::SessionWorktree { worktree, .. } => worktree,
        }
    }

    /// Whether git actions may run here when `scan` is what git would run.
    /// A folder needs its own git trust with exactly the scan's
    /// fingerprint. A session worktree may instead use the project
    /// folder's, when that was recorded with exactly the same fingerprint,
    /// or with the one the main checkout would have when the worktree adds
    /// nothing but its own submodule git folders
    /// ([`GitTrustScan::main_checkout_fingerprint`]), and the two share one
    /// repository. A pull request's worktree may not. Runs git only to
    /// check those last two.
    pub fn git_trusted(&self, store: &TrustStore, scan: &GitTrustScan) -> Result<bool, String> {
        match self {
            Self::Own(dir) => store.is_git_trusted(dir, &scan.fingerprint),
            Self::SessionWorktree { worktree, project } => {
                if store.is_git_trusted(worktree, &scan.fingerprint)? {
                    return Ok(true);
                }
                let project_trusted = store.is_git_trusted(project, &scan.fingerprint)?
                    || match &scan.main_checkout_fingerprint {
                        Some(main) => store.is_git_trusted(project, main)?,
                        None => false,
                    };
                Ok(project_trusted && self.may_use_projects_trust() && shares_repository(worktree, project)?)
            }
        }
    }

    /// Whether the project folder's trust may answer for this checkout: it
    /// is a session worktree that holds no pull request. A pull request's
    /// files come from its author, so its worktree needs its own trust.
    /// Runs git.
    fn may_use_projects_trust(&self) -> bool {
        matches!(self, Self::SessionWorktree { worktree, .. } if !crate::sync::is_pull_request_worktree(worktree))
    }

    /// Carry over the git trust this checkout relies on, its own and a
    /// session worktree's project folder's, when Automatic's check changed
    /// but the folder did not ([`carry_over_git_trust`]). Call it before
    /// [`GitCheckout::git_trusted`].
    pub fn carry_over_trust(&self, store: &TrustStore) -> Result<(), String> {
        carry_over_git_trust(store, self.dir())?;
        if let Self::SessionWorktree { project, .. } = self {
            // Its own current record answers for it, so the project folder
            // is not scanned.
            if !store.git_record_current(self.dir())? {
                carry_over_git_trust(store, project)?;
            }
        }
        Ok(())
    }

    /// Whether the user ever trusted this checkout, or the project folder a
    /// session worktree relies on, for git actions.
    pub fn trust_recorded(&self, store: &TrustStore) -> Result<bool, String> {
        Ok(store.git_recorded(self.dir())? || (self.may_use_projects_trust() && store.git_recorded(self.project_dir())?))
    }

    /// Whether this checkout needs git trust again because Automatic's
    /// check changed, for one [`GitCheckout::git_trusted`] refused. A
    /// session worktree with no record of its own relied on the project
    /// folder's, so that record answers for it.
    pub fn check_changed(&self, store: &TrustStore) -> Result<bool, String> {
        match self {
            Self::SessionWorktree { worktree, project } if !store.git_recorded(worktree)? => {
                Ok(self.may_use_projects_trust() && store.git_record_outdated(project)?)
            }
            _ => store.git_record_outdated(self.dir()),
        }
    }
}

/// The checkout a saved session's direct git actions use, for a command
/// about the project `project_ident` whose folder is `project_dir`.
/// `record_ident` is the record's own project, made canonical the same
/// way. Refused when the session belongs to another project.
pub fn session_checkout(project_ident: &str, project_dir: &Path, record: &SessionRecord, record_ident: &str) -> Result<GitCheckout, String> {
    if record_ident != project_ident {
        return Err("This session belongs to another project.".to_string());
    }
    Ok(GitCheckout::for_session(record, project_dir))
}

/// Whether `worktree` is a linked worktree of the repository whose main
/// checkout is `project`: both use one common git folder, and the
/// worktree has a git folder of its own.
pub fn shares_repository(worktree: &Path, project: &Path) -> Result<bool, String> {
    let (Some(linked), Some(main)) = (GitRepo::open(worktree)?, GitRepo::open(project)?) else {
        return Ok(false);
    };
    let canonical = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("Could not find {}: {}", p.display(), e));
    let linked = linked.write_paths()?;
    let main = main.write_paths()?;
    let common = canonical(&linked.common_dir)?;
    Ok(common == canonical(&main.common_dir)? && canonical(&linked.git_dir)? != common)
}

/// Where merging a session's branch into the main branch runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeTarget {
    /// The session's branch.
    pub branch: String,
    /// The branch it merges into.
    pub main: String,
    /// The folder `main` is checked out in.
    pub folder: PathBuf,
}

/// Where merging the branch checked out in `session` into the branch it
/// merges into would run: the folder that branch is checked out in.
/// `hints` hold the project's "Merge into" branch and the session's
/// recorded start branch ([`Branches::merge_branch`] picks the branch). Refused, with a plain
/// reason, when there is no branch, the configured branch is missing, there
/// is nothing to merge into, or no folder has the branch checked out.
pub fn merge_target(session: &GitRepo, hints: MergeHints) -> Result<MergeTarget, String> {
    merge_target_in(&session.branches()?, hints)
}

/// [`merge_target`] from the branches already read, so the decision is
/// tested without git.
pub fn merge_target_in(branches: &Branches, hints: MergeHints) -> Result<MergeTarget, String> {
    let pair = merge_pair_in(branches, hints)?;
    let folder = pair.folder.ok_or_else(|| not_checked_out(&pair.main))?;
    Ok(MergeTarget { branch: pair.branch, main: pair.main, folder })
}

/// Why a merge into `main` has nowhere to run while no folder has it
/// checked out.
fn not_checked_out(main: &str) -> String {
    format!("{main} is not checked out in any folder. Switch the project folder to {main} first, or ask the agent instead.")
}

/// A session's branch and the branch it merges into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MergePair {
    pub branch: String,
    /// The branch it merges into.
    pub main: String,
    /// The folder `main` is checked out in. `None` when none has it now.
    pub folder: Option<PathBuf>,
}

/// The session's branch and the branch it merges into, from the branches
/// already read. Refused as [`merge_target`] is, except that `main` need not
/// be checked out anywhere.
pub(super) fn merge_pair_in(branches: &Branches, hints: MergeHints) -> Result<MergePair, String> {
    if branches.worktrees_unavailable.is_some() {
        return Err("Git 2.36 or later is needed for this. Update git, or ask the agent instead.".to_string());
    }
    let branch = branches
        .current
        .clone()
        .ok_or_else(|| "HEAD is not on a branch here, so there is nothing to merge.".to_string())?;
    let main = branches
        .merge_branch(hints)
        .into_result()?
        .ok_or_else(|| "This repository has no main branch to merge into.".to_string())?;
    if branch == main {
        return Err(format!("This session works on {main} itself, so there is nothing to merge."));
    }
    let folder = branches
        .local
        .iter()
        .find(|b| b.name == main)
        .and_then(|b| b.worktree.clone())
        .map(PathBuf::from);
    Ok(MergePair { branch, main, folder })
}

/// Refuse a merge target whose folder is not part of the project's
/// repository: the project folder itself, or a linked worktree sharing its
/// common git folder. The folder comes from `git worktree list`, which a
/// downloaded repository can fill with records of its own.
pub fn check_merge_folder(target: &MergeTarget, project_dir: &Path) -> Result<(), String> {
    let canonical = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("Could not find {}: {}", p.display(), e));
    if canonical(&target.folder)? == canonical(project_dir)? || shares_repository(&target.folder, project_dir)? {
        return Ok(());
    }
    Err(format!(
        "{} is checked out in {}, which is not part of this project's repository. Ask the agent instead.",
        target.main,
        target.folder.display()
    ))
}

/// The session's merge target, checked to be in the project's repository,
/// and the main checkout's repository. `hints` are as for [`merge_target`].
fn resolve_merge(checkout: &GitCheckout, hints: MergeHints) -> Result<(MergeTarget, GitRepo), String> {
    let session_repo = GitRepo::open(checkout.dir())?
        .ok_or_else(|| "This session's folder is not in a git repository, or git is not installed.".to_string())?;
    let target = merge_target(&session_repo, hints)?;
    check_merge_folder(&target, checkout.project_dir())?;
    let main_repo = GitRepo::open(&target.folder)?
        .ok_or_else(|| format!("{} is not in a git repository.", target.folder.display()))?;
    Ok((target, main_repo))
}

/// What "Merge to main" from the session in `checkout` would do, and the
/// folder it runs in. The main checkout needs its own git trust in `store`.
/// `hints` are as for [`merge_target`].
pub fn session_merge_preview(
    store: &TrustStore,
    checkout: &GitCheckout,
    hints: MergeHints,
) -> Result<(PathBuf, IntegratePreview), String> {
    let (target, main_repo) = resolve_merge(checkout, hints)?;
    carry_over_git_trust(store, &target.folder)?;
    let scan = main_repo.trust_scan()?;
    let trust = main_checkout_trust(store, &target.folder, &scan)?;
    let preview = merge_preview(&main_repo, &target, &trust)?;
    Ok((target.folder, preview))
}

/// Whether the main checkout may take a merge, and if not, why: the same
/// reasons the project's Git area gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainCheckoutTrust {
    Trusted,
    /// Never trusted for git actions.
    NotTrusted,
    /// Trusted, but its git settings or hooks changed since.
    Changed,
    /// Trusted, but Automatic's check changed since.
    CheckChanged,
    /// The scan found something Automatic cannot check, with the reason.
    Untrustable(String),
}

/// Whether `repo` is a main checkout, not a linked worktree: its git folder
/// is the repository's common one.
pub(super) fn is_main_checkout(repo: &GitRepo) -> Result<bool, String> {
    let paths = repo.write_paths()?;
    let canonical = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("Could not find {}: {}", p.display(), e));
    Ok(canonical(&paths.git_dir)? == canonical(&paths.common_dir)?)
}

/// Move `folder`'s git trust record to the current check when it was made
/// with an older one and the folder has not changed since
/// ([`TrustStore::carry_git_trust`]). Runs git only for a record it
/// can compare. Never records trust the folder did not have. Waits for the
/// one-time pass that does ([`super::git_trust_pass`]). Blocks.
pub(super) fn carry_over_git_trust(store: &TrustStore, folder: &Path) -> Result<(), String> {
    super::git_trust_pass::wait();
    if !store.git_record_carriable(folder)? {
        return Ok(());
    }
    if let Some(repo) = GitRepo::open(folder)? {
        store.carry_git_trust(folder, &repo.trust_scan()?)?;
    }
    Ok(())
}

/// The git trust of the main checkout `folder`, whose scan is `scan`.
pub fn main_checkout_trust(store: &TrustStore, folder: &Path, scan: &GitTrustScan) -> Result<MainCheckoutTrust, String> {
    if let Some(reason) = &scan.untrustable {
        return Ok(MainCheckoutTrust::Untrustable(reason.clone()));
    }
    if store.is_git_trusted(folder, &scan.fingerprint)? {
        return Ok(MainCheckoutTrust::Trusted);
    }
    if store.git_record_outdated(folder)? {
        return Ok(MainCheckoutTrust::CheckChanged);
    }
    if store.git_recorded(folder)? {
        return Ok(MainCheckoutTrust::Changed);
    }
    Ok(MainCheckoutTrust::NotTrusted)
}

/// Why `trust` keeps the main checkout `folder` from taking a merge, or
/// `None` when it does not.
pub(super) fn untrusted_reason(folder: &Path, trust: &MainCheckoutTrust) -> Option<String> {
    let folder = folder.display();
    match trust {
        MainCheckoutTrust::Trusted => None,
        MainCheckoutTrust::NotTrusted => Some(format!(
            "{folder} is not trusted for git actions. Trust it in the project's Git area first, or ask the agent instead."
        )),
        MainCheckoutTrust::Changed => Some(format!(
            "The git settings or hooks of {folder} changed since you trusted it, so it is not trusted for git actions. \
             Review and trust it in the project's Git area, or ask the agent instead."
        )),
        MainCheckoutTrust::CheckChanged => Some(format!(
            "Automatic changed how it checks git settings, so {folder} is not trusted for git actions until you trust it again. \
             Review and trust it in the project's Git area, or ask the agent instead."
        )),
        MainCheckoutTrust::Untrustable(reason) => Some(reason.clone()),
    }
}

/// What "Merge to main" did, and what the session's chat records of it.
#[derive(Debug)]
pub struct SessionMerge {
    pub outcome: IntegrateOutcome,
    /// The chat's record of the merge, or of why it did not finish.
    pub event: SessionEvent,
}

/// Run "Merge to main" for the session in `checkout`, on exactly the
/// commits the preview showed. The main checkout needs its own git trust
/// in `store`; `prepare` readies the writer, such as with an undo log.
/// `hints` are as for [`merge_target`].
pub fn session_merge(
    store: &TrustStore,
    checkout: &GitCheckout,
    hints: MergeHints,
    branch_head: &str,
    main_head: &str,
    cancel: CancelFlag,
    prepare: impl for<'a> FnOnce(WriteRepo<'a>) -> Result<WriteRepo<'a>, String>,
) -> Result<SessionMerge, String> {
    let (target, main_repo) = resolve_merge(checkout, hints)?;
    carry_over_git_trust(store, &target.folder)?;
    let writer = main_repo.for_writes(|fingerprint| store.is_git_trusted(&target.folder, fingerprint), cancel)?;
    let outcome = merge_into_main(&prepare(writer)?, &target, branch_head, main_head)?;
    let event = merge_event(&target.branch, &target.main, &outcome);
    Ok(SessionMerge { outcome, event })
}

/// The chat's record of merging the session's branch `branch` into `main`:
/// the merge when `outcome` finished, else why it did not, so the chat
/// keeps the result the merge panel showed.
pub fn merge_event(branch: &str, main: &str, outcome: &IntegrateOutcome) -> SessionEvent {
    let stopped = |reason, conflicts| SessionEvent::GitStopped {
        action: SessionGitAction::Merge,
        reason,
        branch: Some(branch.to_string()),
        into: Some(main.to_string()),
        conflicts,
        nothing_merged: false,
        error: None,
    };
    match outcome {
        IntegrateOutcome::Done { branch: into, after, not_undoable, .. } => SessionEvent::GitActed {
            action: SessionGitAction::Merge,
            branch: Some(branch.to_string()),
            into: Some(into.clone()),
            commit: Some(after.clone()),
            note: not_undoable.clone(),
        },
        IntegrateOutcome::Stopped { conflicts, .. } => stopped(GitStopReason::Conflicts, conflicts.len()),
        IntegrateOutcome::UpToDate => stopped(GitStopReason::NothingToDo, 0),
        IntegrateOutcome::Detached { .. } => stopped(GitStopReason::Detached, 0),
    }
}

/// The chat's record of pushing the session's branch: the push, or the
/// remote's refusal. `None` when nothing was tried, because the user must
/// first choose a remote.
pub fn pushed_event(outcome: &PushOutcome) -> Option<SessionEvent> {
    match outcome {
        PushOutcome::Pushed { remote, target, .. } => Some(SessionEvent::GitActed {
            action: SessionGitAction::Push,
            branch: Some(target.clone()),
            into: Some(remote.clone()),
            commit: None,
            note: None,
        }),
        PushOutcome::Rejected { remote, target, .. } => Some(SessionEvent::GitStopped {
            action: SessionGitAction::Push,
            reason: GitStopReason::Rejected,
            branch: Some(target.clone()),
            into: Some(remote.clone()),
            conflicts: 0,
            nothing_merged: false,
            error: None,
        }),
        PushOutcome::ChooseRemote { .. } => None,
    }
}

/// The chat's record of git action `action` failing with `error`, so the
/// chat keeps the error the panel showed.
pub fn failed_event(action: SessionGitAction, error: &str) -> SessionEvent {
    SessionEvent::GitStopped {
        action,
        reason: GitStopReason::Failed,
        branch: None,
        into: None,
        conflicts: 0,
        nothing_merged: false,
        error: Some(error.to_string()),
    }
}

/// The chat's record of a commit made in the session's checkout on
/// `branch`, `None` on a detached HEAD. `amend` when it changed the last
/// commit.
pub fn committed_event(branch: Option<String>, commit: &str, amend: bool) -> SessionEvent {
    SessionEvent::GitActed {
        action: if amend { SessionGitAction::Amend } else { SessionGitAction::Commit },
        branch,
        into: None,
        commit: Some(commit.to_string()),
        note: None,
    }
}

/// What keeps the main checkout from taking a session's merge for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MainCheckoutBlock {
    /// It is no longer on the branch to merge into.
    OtherBranch,
    /// It has tracked changes that are not committed.
    Uncommitted,
}

/// Why the main checkout `main_repo` cannot take the merge of `target`,
/// in words about that folder, or `None` when it can. Checked before the
/// engine's own checks, whose reasons speak of "your" changes.
fn main_checkout_blocked(main_repo: &GitRepo, target: &MergeTarget) -> Result<Option<String>, String> {
    let folder = target.folder.display();
    let main = &target.main;
    Ok(main_checkout_block(main_repo, target)?.map(|block| match block {
        MainCheckoutBlock::OtherBranch => format!("{folder} is no longer on {main}. Look again before you merge."),
        MainCheckoutBlock::Uncommitted => format!(
            "{folder} has changes that are not committed, so {main} cannot take the merge. Commit or stash them there first, or ask the agent instead."
        ),
    }))
}

/// What keeps the main checkout `main_repo` from taking the merge of
/// `target` for now, or `None` when nothing does.
pub(super) fn main_checkout_block(main_repo: &GitRepo, target: &MergeTarget) -> Result<Option<MainCheckoutBlock>, String> {
    let status = main_repo.status()?;
    if status.branch.as_deref() != Some(target.main.as_str()) {
        return Ok(Some(MainCheckoutBlock::OtherBranch));
    }
    if !status.staged.is_empty() || !status.unstaged.is_empty() || !status.conflicted.is_empty() {
        return Ok(Some(MainCheckoutBlock::Uncommitted));
    }
    Ok(None)
}

/// What merging `target` would do, read in the main checkout `main_repo`.
/// `trust` is that folder's git trust. A reason it cannot run goes into
/// the preview's `blocked`.
pub fn merge_preview(main_repo: &GitRepo, target: &MergeTarget, trust: &MainCheckoutTrust) -> Result<IntegratePreview, String> {
    let blocked = main_checkout_blocked(main_repo, target)?;
    let mut preview = main_repo.integrate_preview(IntegrateAction::Merge, &target.branch)?;
    if blocked.is_some() {
        preview.blocked = blocked;
    } else if preview.blocked.is_none() {
        preview.blocked = untrusted_reason(&target.folder, trust);
    }
    Ok(preview)
}

/// Merge `target`'s branch, still at `branch_head`, into the main branch,
/// still at `main_head`, in the main checkout `writer` opened. Refused
/// with a plain reason when that folder is no longer on the main branch or
/// has uncommitted changes.
pub fn merge_into_main(
    writer: &WriteRepo<'_>,
    target: &MergeTarget,
    branch_head: &str,
    main_head: &str,
) -> Result<IntegrateOutcome, String> {
    if let Some(reason) = main_checkout_blocked(writer.repo(), target)? {
        return Err(reason);
    }
    writer.merge_branch(&target.branch, branch_head, main_head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::trust::settings_fingerprint;
    use crate::core::git_guard::git_available;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A project folder on `main` with one commit, its own identity,
    /// signing off and worktree config on, and a session worktree under
    /// `.automatic/worktrees` on `session/one`.
    struct Fixture {
        _tmp: tempfile::TempDir,
        project: PathBuf,
        worktree: PathBuf,
        store: TrustStore,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let project = base.join("app");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgSign", "false"),
            ("extensions.worktreeConfig", "true"),
        ] {
            git(&project, &["config", key, value]);
        }
        std::fs::write(project.join(".gitignore"), ".automatic/\n").unwrap();
        std::fs::write(project.join("a.txt"), "one\n").unwrap();
        git(&project, &["add", "."]);
        git(&project, &["commit", "-q", "--no-verify", "-m", "first"]);
        let worktree = project.join(".automatic").join("worktrees").join("session-one");
        git(&project, &["worktree", "add", "-q", "-b", "session/one", worktree.to_str().unwrap()]);
        let store = TrustStore::at(base.join("trusted-folders.json"));
        Fixture {
            _tmp: tmp,
            project,
            worktree,
            store,
        }
    }

    fn open(dir: &Path) -> GitRepo {
        GitRepo::open(dir).unwrap().expect("a repository")
    }

    fn fingerprint(dir: &Path) -> String {
        open(dir).trust_scan().unwrap().fingerprint
    }

    /// Trust `dir` for agent sessions and git actions as it is now.
    fn trust(store: &TrustStore, dir: &Path) {
        store
            .trust_git(dir, Some(&settings_fingerprint(dir)), &fingerprint(dir))
            .unwrap();
    }

    fn session_worktree(f: &Fixture) -> GitCheckout {
        GitCheckout::SessionWorktree {
            worktree: f.worktree.clone(),
            project: f.project.clone(),
        }
    }

    #[test]
    fn a_session_worktree_uses_the_project_folders_trust_when_its_fingerprint_is_identical() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let checkout = session_worktree(&f);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert!(!checkout.git_trusted(&f.store, &scan).unwrap(), "nothing is trusted yet");
        trust(&f.store, &f.project);
        assert_eq!(scan.fingerprint, fingerprint(&f.project), "the fixture's two checkouts match");
        assert!(checkout.git_trusted(&f.store, &scan).unwrap());
        // Nothing was written for the worktree itself.
        assert!(!f.store.is_trusted(&f.worktree).unwrap());
    }

    #[test]
    fn a_session_worktree_with_its_own_worktree_config_needs_its_own_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        git(&f.worktree, &["config", "--worktree", "core.sshCommand", "ssh -i /tmp/other"]);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_ne!(scan.fingerprint, fingerprint(&f.project));
        let checkout = session_worktree(&f);
        assert!(!checkout.git_trusted(&f.store, &scan).unwrap());
        // Trusting the worktree itself lets it write.
        trust(&f.store, &f.worktree);
        assert!(checkout.git_trusted(&f.store, &scan).unwrap());
    }

    /// Rewrite `dir`'s git trust record as form `form` saved it, for the
    /// repository as it is now.
    fn record_as_form(store: &TrustStore, dir: &Path, form: u32) {
        let older = open(dir).trust_scan().unwrap().older_fingerprints;
        let mut list = store.load().unwrap();
        let record = list.git.get_mut(&dir.to_string_lossy().into_owned()).unwrap();
        record.form = form;
        record.fingerprint = older.get(&form).cloned().unwrap_or_else(|| record.fingerprint.clone());
        record.trusted_at = "2026-12-20T00:00:00Z".into();
        store.save(&list).unwrap();
    }

    #[test]
    fn trust_of_an_older_form_carries_over_while_nothing_changed() {
        if !git_available() {
            return;
        }
        for form in [2, 3] {
            let f = submodule_fixture(true);
            git(&f.project, &["config", "branch.session/one.automaticBase", "main"]);
            record_as_form(&f.store, &f.project, form);
            assert_eq!(both_trusted(&f), (false, false), "form {form} before");
            // From the session worktree, which relies on the project's record.
            session_worktree(&f).carry_over_trust(&f.store).unwrap();
            assert_eq!(both_trusted(&f), (true, true), "form {form} after");
            let list = f.store.load().unwrap();
            let record = &list.git[&f.project.to_string_lossy().into_owned()];
            assert_eq!(record.trusted_at, "2026-12-20T00:00:00Z");
            session_worktree(&f).carry_over_trust(&f.store).unwrap();
            assert_eq!(f.store.load().unwrap(), list, "a second run changes nothing");
        }
    }

    #[test]
    fn trust_of_an_older_form_is_not_carried_over_a_change() {
        if !git_available() {
            return;
        }
        let changes: [(&str, fn(&Fixture)); 6] = [
            ("setting", |f| {
                git(&f.project, &["config", "core.sshCommand", "touch /tmp/x"]);
            }),
            ("submodule setting", |f| {
                git(&f.project.join("lib"), &["config", "core.fsmonitor", "touch /tmp/x"]);
            }),
            ("branch setting", |f| {
                git(&f.project, &["config", "branch.main.pushRemote", "elsewhere"]);
            }),
            ("submodule address", |f| {
                git(&f.project, &["config", "submodule.lib.url", "https://example.com/other"]);
            }),
            // Makes the scan one that cannot be trusted at all.
            ("submodule include", |f| {
                git(&f.project.join("lib"), &["config", "include.path", "/tmp/x"]);
            }),
            ("hook", |f| {
                let hooks = f.project.join(".git").join("hooks");
                std::fs::create_dir_all(&hooks).unwrap();
                std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\n").unwrap();
            }),
        ];
        for (what, change) in changes {
            for form in [2, 3] {
                let f = submodule_fixture(false);
                record_as_form(&f.store, &f.project, form);
                change(&f);
                let checkout = GitCheckout::Own(f.project.clone());
                checkout.carry_over_trust(&f.store).unwrap();
                assert!(!f.store.is_git_trusted(&f.project, &fingerprint(&f.project)).unwrap(), "{what}, form {form}");
                assert!(!checkout.check_changed(&f.store).unwrap(), "{what}, form {form}: the repository changed");
                assert!(checkout.trust_recorded(&f.store).unwrap());
            }
        }
    }

    #[test]
    fn an_untrustable_scan_carries_nothing_over() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        record_as_form(&f.store, &f.project, 3);
        let mut scan = open(&f.project).trust_scan().unwrap();
        scan.untrustable = Some("too large to hash".into());
        assert!(!f.store.carry_git_trust(&f.project, &scan).unwrap());
        scan.untrustable = None;
        assert!(f.store.carry_git_trust(&f.project, &scan).unwrap());
    }

    #[test]
    fn a_form_1_record_is_never_carried_over() {
        if !git_available() {
            return;
        }
        // Form 1 did not cover every setting. Even a fingerprint that would
        // match a later form is refused.
        let f = fixture();
        trust(&f.store, &f.project);
        record_as_form(&f.store, &f.project, 3);
        set_record_form(&f.store, &f.project.parent().unwrap().join("trusted-folders.json"), &f.project, 1);
        let checkout = GitCheckout::Own(f.project.clone());
        checkout.carry_over_trust(&f.store).unwrap();
        assert!(!f.store.is_git_trusted(&f.project, &fingerprint(&f.project)).unwrap());
        assert!(checkout.check_changed(&f.store).unwrap());
    }

    #[test]
    fn a_session_merge_carries_older_trust_over() {
        if !git_available() {
            return;
        }
        let f = fixture();
        std::fs::write(f.worktree.join("b.txt"), "two\n").unwrap();
        git(&f.worktree, &["add", "."]);
        git(&f.worktree, &["commit", "-q", "--no-verify", "-m", "second"]);
        trust(&f.store, &f.project);
        record_as_form(&f.store, &f.project, 3);
        let (head, main) = (git(&f.worktree, &["rev-parse", "HEAD"]), git(&f.project, &["rev-parse", "HEAD"]));
        session_merge(&f.store, &session_worktree(&f), MergeHints::default(), &head, &main, CancelFlag::default(), |w| Ok(w)).unwrap();
        assert!(f.project.join("b.txt").exists());
    }

    /// A library repository beside the project, added to it as the
    /// submodule `lib` on `main`. The session worktree takes the commit
    /// and, with `in_worktree`, initialises the submodule too, as running
    /// `git submodule update --init` there does. The project folder is
    /// trusted as it is then.
    fn submodule_fixture(in_worktree: bool) -> Fixture {
        let f = fixture();
        let lib = f.project.parent().unwrap().join("lib-source");
        std::fs::create_dir_all(&lib).unwrap();
        git(&lib, &["init", "-q", "-b", "main"]);
        std::fs::write(lib.join("l.txt"), "lib\n").unwrap();
        git(&lib, &["add", "."]);
        git(&lib, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "--no-verify", "-m", "lib"]);
        git(&f.project, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lib.to_str().unwrap(), "lib"]);
        git(&f.project, &["commit", "-q", "--no-verify", "-m", "add lib"]);
        git(&f.worktree, &["merge", "-q", "--ff-only", "main"]);
        if in_worktree {
            git(&f.worktree, &["-c", "protocol.file.allow=always", "submodule", "update", "--init", "-q"]);
        }
        // Editors add settings to the main checkout's copy that a fresh
        // worktree copy lacks. A setting the worktree lacks adds nothing.
        git(&f.project.join("lib"), &["config", "branch.main.vscode-merge-base", "origin/main"]);
        trust(&f.store, &f.project);
        f
    }

    /// Whether the project folder and the session worktree both keep the
    /// project folder's git trust, as they are now.
    fn both_trusted(f: &Fixture) -> (bool, bool) {
        let project = f.store.is_git_trusted(&f.project, &fingerprint(&f.project)).unwrap();
        let scan = open(&f.worktree).trust_scan().unwrap();
        (project, session_worktree(f).git_trusted(&f.store, &scan).unwrap())
    }

    /// Turn the submodule at `path` off and on again in the worktree, as
    /// an agent's clean-up and set-up do, and check trust after each.
    fn assert_trust_survives_submodule_commands(f: &Fixture, path: &str) {
        let listed = |dir: &Path| git(dir, &["config", "--local", "--list"]).contains("submodule.");
        assert!(listed(&f.project));
        assert_eq!(both_trusted(f), (true, true), "before");
        git(&f.worktree, &["submodule", "deinit", "-q", "-f", path]);
        assert!(!listed(&f.project), "deinit in a worktree changes the shared config");
        assert_eq!(both_trusted(f), (true, true), "after deinit");
        git(&f.worktree, &["-c", "protocol.file.allow=always", "submodule", "update", "--init", "-q", path]);
        assert!(listed(&f.project));
        assert_eq!(both_trusted(f), (true, true), "after update --init");
    }

    #[test]
    fn turning_a_submodule_off_and_on_in_a_worktree_keeps_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        assert_trust_survives_submodule_commands(&submodule_fixture(true), "lib");
        // A developer's fork beside `origin` changes nothing.
        let f = submodule_fixture(true);
        git(&f.project.join("lib"), &["remote", "add", "fork", "https://example.com/fork.git"]);
        trust(&f.store, &f.project);
        assert_trust_survives_submodule_commands(&f, "lib");
    }

    #[test]
    fn a_submodule_whose_name_is_not_its_path_keeps_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(false);
        let source = f.project.parent().unwrap().join("lib-source");
        git(
            &f.project,
            &["-c", "protocol.file.allow=always", "submodule", "add", "-q", "--name", "group/named.lib", source.to_str().unwrap(), "vendor"],
        );
        git(&f.project, &["commit", "-q", "--no-verify", "-m", "add vendor"]);
        git(&f.worktree, &["merge", "-q", "--ff-only", "main"]);
        git(&f.project, &["config", "--remove-section", "submodule.lib"]);
        git(&f.worktree, &["-c", "protocol.file.allow=always", "submodule", "update", "--init", "-q", "vendor"]);
        trust(&f.store, &f.project);
        assert_trust_survives_submodule_commands(&f, "vendor");
        assert_trust_survives_switching_away(&f, "vendor", "main~2");
    }

    #[test]
    fn a_submodule_setting_that_could_run_or_fetch_something_new_still_needs_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        let url = git(&f.project, &["config", "submodule.lib.url"]);
        for (key, value) in [
            ("submodule.lib.url", "https://example.com/other.git"),
            ("submodule.lib.update", "!touch /tmp/x"),
            // No git folder for it yet, so git would clone from here.
            ("submodule.new.url", url.as_str()),
        ] {
            git(&f.worktree, &["config", "--local", key, value]);
            assert_eq!(both_trusted(&f), (false, false), "{key}");
            git(&f.worktree, &["config", "--local", "--unset", key]);
            assert_eq!(both_trusted(&f), (true, true), "{key} removed");
        }
        // The submodule's own address is still checked, even when both
        // change together.
        let module = f.project.join(".git/modules/lib/config");
        git(&f.project, &["config", "--local", "submodule.lib.url", "https://example.com/other.git"]);
        git(&f.project, &["config", "--file", module.to_str().unwrap(), "remote.origin.url", "https://example.com/other.git"]);
        assert_eq!(both_trusted(&f), (false, false));
    }

    /// Move the worktree to a new branch at `without`, a commit that has no
    /// submodule at `path`, and back, and check trust at each step.
    fn assert_trust_survives_switching_away(f: &Fixture, path: &str, without: &str) {
        let has_gitlink = || git(&f.worktree, &["ls-files", "-s"]).contains("160000");
        assert_eq!(both_trusted(f), (true, true), "before");
        git(&f.worktree, &["switch", "-q", "-c", "plain", without]);
        assert!(!has_gitlink());
        assert!(f.worktree.join(path).join(".git").exists(), "git leaves the checkout");
        assert_eq!(both_trusted(f), (true, true), "checkout left");
        std::fs::remove_dir_all(f.worktree.join(path)).unwrap();
        assert_eq!(both_trusted(f), (true, true), "checkout gone");
        git(&f.worktree, &["switch", "-q", "session/one"]);
        assert!(has_gitlink());
        assert_eq!(both_trusted(f), (true, true), "back, not checked out");
        git(&f.worktree, &["-c", "protocol.file.allow=always", "submodule", "update", "--init", "-q", path]);
        // This switch also unsets the submodule folder's core.worktree.
        git(&f.worktree, &["switch", "-q", "--recurse-submodules", "plain"]);
        assert!(!f.worktree.join(path).exists());
        assert_eq!(both_trusted(f), (true, true), "removed by git");
    }

    #[test]
    fn a_branch_without_the_submodule_keeps_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        assert_trust_survives_switching_away(&submodule_fixture(true), "lib", "main~1");
    }

    #[test]
    fn a_leftover_submodule_folder_that_differs_still_needs_the_worktrees_own_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        let dir = worktree_submodule_git_dir(&f);
        let config = dir.join("config");
        let config = config.to_str().unwrap();
        git(&f.worktree, &["switch", "-q", "-c", "plain", "main~1"]);
        assert_eq!(both_trusted(&f), (true, true));
        let work_tree = git(&f.project, &["config", "--file", config, "core.worktree"]);
        let elsewhere = f.project.parent().unwrap().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut refused = vec![elsewhere.to_str().unwrap().to_string(), format!("{work_tree}/../.."), f.worktree.to_str().unwrap().to_string()];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&elsewhere, f.worktree.join("link")).unwrap();
            for inside in ["link", "link/not-there"] {
                refused.push(f.worktree.join(inside).to_str().unwrap().to_string());
            }
        }
        for value in &refused {
            git(&f.project, &["config", "--file", config, "core.worktree", value]);
            assert_eq!(both_trusted(&f), (true, false), "{value}");
        }
        git(&f.project, &["config", "--file", config, "core.worktree", &work_tree]);
        assert_eq!(both_trusted(&f), (true, true));
        // A setting or a hook the project's copy lacks.
        git(&f.project, &["config", "--file", config, "core.fsmonitor", "/tmp/x"]);
        assert_eq!(both_trusted(&f), (true, false));
        git(&f.project, &["config", "--file", config, "--unset", "core.fsmonitor"]);
        std::fs::create_dir_all(dir.join("hooks")).unwrap();
        std::fs::write(dir.join("hooks").join("post-checkout"), "#!/bin/sh\n").unwrap();
        assert_eq!(both_trusted(&f), (true, false));
    }

    /// Rewrite `dir`'s git trust record as one of fingerprint form `form`.
    fn set_record_form(store: &TrustStore, file: &Path, dir: &Path, form: u32) {
        assert!(store.git_recorded(dir).unwrap());
        let mut saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        saved["git"][dir.to_str().unwrap()]["form"] = form.into();
        std::fs::write(file, saved.to_string()).unwrap();
    }

    #[test]
    fn a_session_worktree_says_the_check_changed_when_the_trust_it_relied_on_is_of_an_older_form() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let file = f.project.parent().unwrap().join("trusted-folders.json");
        let checkout = session_worktree(&f);
        let project = GitCheckout::Own(f.project.clone());
        assert!(!checkout.check_changed(&f.store).unwrap(), "nothing was ever trusted");
        trust(&f.store, &f.project);
        assert!(!checkout.check_changed(&f.store).unwrap());
        set_record_form(&f.store, &file, &f.project, 1);
        assert_eq!(both_trusted(&f), (false, false));
        assert!(project.check_changed(&f.store).unwrap());
        assert!(checkout.check_changed(&f.store).unwrap());
        let scan = open(&f.project).trust_scan().unwrap();
        assert_eq!(main_checkout_trust(&f.store, &f.project, &scan).unwrap(), MainCheckoutTrust::CheckChanged);
        // A record of its own answers for the worktree.
        trust(&f.store, &f.worktree);
        assert!(!checkout.check_changed(&f.store).unwrap());
        set_record_form(&f.store, &file, &f.worktree, 1);
        trust(&f.store, &f.project);
        assert!(checkout.check_changed(&f.store).unwrap());
    }

    /// The git folder of the worktree's own copy of the submodule.
    fn worktree_submodule_git_dir(f: &Fixture) -> PathBuf {
        let dir = PathBuf::from(git(&f.worktree.join("lib"), &["rev-parse", "--absolute-git-dir"]));
        assert!(dir.starts_with(f.project.join(".git").join("worktrees")), "the worktree has its own submodule folder: {}", dir.display());
        dir
    }

    #[test]
    fn a_session_worktree_with_its_own_submodule_folder_uses_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        worktree_submodule_git_dir(&f);
        let project = open(&f.project).trust_scan().unwrap();
        assert_eq!(project.main_checkout_fingerprint, None, "a main checkout has no other fingerprint");
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_ne!(scan.fingerprint, project.fingerprint, "its submodule's core.worktree differs");
        assert_eq!(scan.main_checkout_fingerprint.as_deref(), Some(project.fingerprint.as_str()));
        let checkout = session_worktree(&f);
        assert!(checkout.git_trusted(&f.store, &scan).unwrap());
        // And a commit runs.
        std::fs::write(f.worktree.join("b.txt"), "new\n").unwrap();
        let repo = open(&f.worktree);
        let writer = repo
            .for_writes_scanned(|scan| checkout.git_trusted(&f.store, scan), CancelFlag::default())
            .unwrap();
        writer.stage(Some(&["b.txt".to_string()])).unwrap();
        writer.commit("add b", false).unwrap();
        assert_eq!(git(&f.worktree, &["log", "-1", "--format=%s", "session/one"]), "add b");
    }

    #[test]
    fn a_hook_in_the_worktrees_own_submodule_folder_needs_the_worktrees_own_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        let hooks = worktree_submodule_git_dir(&f).join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\necho planted\n").unwrap();
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_eq!(scan.main_checkout_fingerprint, None);
        assert!(!session_worktree(&f).git_trusted(&f.store, &scan).unwrap());
    }

    #[test]
    fn a_setting_in_the_worktrees_own_submodule_folder_needs_the_worktrees_own_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        git(&f.worktree.join("lib"), &["config", "core.sshCommand", "ssh -i /tmp/other"]);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_eq!(scan.main_checkout_fingerprint, None);
        assert!(!session_worktree(&f).git_trusted(&f.store, &scan).unwrap());
    }

    #[test]
    fn a_worktree_submodule_folder_whose_work_tree_is_elsewhere_needs_the_worktrees_own_trust() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(true);
        let elsewhere = f.project.parent().unwrap().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let config = worktree_submodule_git_dir(&f).join("config");
        git(&f.project, &["config", "--file", config.to_str().unwrap(), "core.worktree", elsewhere.to_str().unwrap()]);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_eq!(scan.main_checkout_fingerprint, None);
        assert!(!session_worktree(&f).git_trusted(&f.store, &scan).unwrap());
    }

    #[test]
    fn a_submodule_only_the_worktree_has_needs_the_worktrees_own_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        let lib = f.project.parent().unwrap().join("lib-source");
        std::fs::create_dir_all(&lib).unwrap();
        git(&lib, &["init", "-q", "-b", "main"]);
        std::fs::write(lib.join("l.txt"), "lib\n").unwrap();
        git(&lib, &["add", "."]);
        git(&lib, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "--no-verify", "-m", "lib"]);
        git(&f.worktree, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lib.to_str().unwrap(), "lib"]);
        worktree_submodule_git_dir(&f);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_eq!(scan.main_checkout_fingerprint, None);
        assert!(!session_worktree(&f).git_trusted(&f.store, &scan).unwrap());
    }

    #[test]
    fn a_worktree_without_the_submodule_initialised_matches_the_project_folder() {
        if !git_available() {
            return;
        }
        let f = submodule_fixture(false);
        let scan = open(&f.worktree).trust_scan().unwrap();
        assert_eq!(scan.fingerprint, fingerprint(&f.project));
        assert!(session_worktree(&f).git_trusted(&f.store, &scan).unwrap());
    }

    #[test]
    fn a_folder_in_another_repository_never_uses_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        // A separate clone has the same settings, so the same fingerprint,
        // but it is another repository.
        let other = f.project.parent().unwrap().join(".automatic").join("worktrees").join("clone");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        git(f.project.parent().unwrap(), &["clone", "-q", f.project.to_str().unwrap(), other.to_str().unwrap()]);
        let checkout = GitCheckout::SessionWorktree {
            worktree: other.clone(),
            project: f.project.clone(),
        };
        assert!(!shares_repository(&other, &f.project).unwrap());
        assert!(!checkout.git_trusted(&f.store, &open(&other).trust_scan().unwrap()).unwrap());
        assert!(shares_repository(&f.worktree, &f.project).unwrap());
        // The project folder is not a worktree of itself.
        assert!(!shares_repository(&f.project, &f.project).unwrap());
    }

    #[test]
    fn a_commit_in_a_session_worktree_lands_on_its_branch() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        let checkout = session_worktree(&f);
        std::fs::write(f.worktree.join("b.txt"), "new\n").unwrap();
        let repo = open(checkout.dir());
        let writer = repo
            .for_writes_scanned(|scan| checkout.git_trusted(&f.store, scan), CancelFlag::default())
            .unwrap();
        writer.stage(Some(&["b.txt".to_string()])).unwrap();
        writer.commit("add b", false).unwrap();
        assert_eq!(git(&f.worktree, &["log", "-1", "--format=%s", "session/one"]), "add b");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "first");
        assert!(!f.project.join("b.txt").exists());
    }

    #[test]
    fn an_untrusted_session_worktree_cannot_commit() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let checkout = session_worktree(&f);
        let repo = open(checkout.dir());
        let refused = repo.for_writes_scanned(|scan| checkout.git_trusted(&f.store, scan), CancelFlag::default());
        assert!(refused.is_err());
    }

    /// A commit on the session branch, so it has something to merge.
    fn commit_in_worktree(f: &Fixture) {
        std::fs::write(f.worktree.join("b.txt"), "new\n").unwrap();
        git(&f.worktree, &["add", "b.txt"]);
        git(&f.worktree, &["commit", "-q", "--no-verify", "-m", "add b"]);
    }

    #[test]
    fn merge_to_main_runs_in_the_folder_main_is_checked_out_in() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        assert_eq!(target.branch, "session/one");
        assert_eq!(target.main, "main");
        assert_eq!(std::fs::canonicalize(&target.folder).unwrap(), f.project);

        let main_repo = open(&target.folder);
        let scan = main_repo.trust_scan().unwrap();
        let trust = main_checkout_trust(&f.store, &target.folder, &scan).unwrap();
        assert_eq!(trust, MainCheckoutTrust::Trusted);
        let preview = merge_preview(&main_repo, &target, &trust).unwrap();
        assert_eq!(preview.blocked, None);
        assert_eq!(preview.total, 1);
        assert_eq!(preview.conflicts, Some(Vec::new()));

        let writer = main_repo
            .for_writes(|fp| f.store.is_git_trusted(&target.folder, fp), CancelFlag::default())
            .unwrap();
        let outcome = merge_into_main(&writer, &target, &preview.branch_head, &preview.current_head).unwrap();
        assert!(matches!(outcome, IntegrateOutcome::Done { .. }), "{outcome:?}");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "add b");
        assert!(f.project.join("b.txt").exists(), "the merge ran in the project folder");
    }

    #[test]
    fn merge_to_main_is_refused_while_the_main_checkout_has_uncommitted_changes() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        std::fs::write(f.project.join("a.txt"), "changed\n").unwrap();
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        let main_repo = open(&target.folder);
        let preview = merge_preview(&main_repo, &target, &MainCheckoutTrust::Trusted).unwrap();
        let reason = preview.blocked.clone().expect("blocked");
        assert!(reason.contains("has changes that are not committed"), "{reason}");

        let writer = main_repo
            .for_writes(|fp| f.store.is_git_trusted(&target.folder, fp), CancelFlag::default())
            .unwrap();
        let err = merge_into_main(&writer, &target, &preview.branch_head, &preview.current_head).unwrap_err();
        assert!(err.contains("has changes that are not committed"), "{err}");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "first");
    }

    #[test]
    fn merge_to_main_says_when_the_main_checkout_is_not_trusted() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        let main_repo = open(&target.folder);
        let scan = main_repo.trust_scan().unwrap();
        let trust = main_checkout_trust(&f.store, &target.folder, &scan).unwrap();
        assert_eq!(trust, MainCheckoutTrust::NotTrusted);
        let preview = merge_preview(&main_repo, &target, &trust).unwrap();
        assert!(preview.blocked.unwrap().contains("is not trusted for git actions"));
    }

    #[test]
    fn merge_to_main_says_when_the_main_checkouts_git_settings_changed() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        git(&f.project, &["config", "core.sshCommand", "ssh -v"]);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        let main_repo = open(&target.folder);
        let scan = main_repo.trust_scan().unwrap();
        let trust = main_checkout_trust(&f.store, &target.folder, &scan).unwrap();
        assert_eq!(trust, MainCheckoutTrust::Changed);
        let reason = merge_preview(&main_repo, &target, &trust).unwrap().blocked.expect("blocked");
        assert!(reason.contains("changed since you trusted it"), "{reason}");
    }

    #[test]
    fn a_new_session_branch_keeps_the_main_checkouts_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        // Starting another session records its start branch in main's config.
        git(&f.project, &["config", "--local", "branch.session/two.automaticBase", "main"]);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        let scan = open(&target.folder).trust_scan().unwrap();
        assert_eq!(main_checkout_trust(&f.store, &target.folder, &scan).unwrap(), MainCheckoutTrust::Trusted);
    }

    #[test]
    fn merge_to_main_is_refused_when_main_is_not_checked_out_anywhere() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        git(&f.project, &["switch", "-q", "-c", "other"]);
        let err = merge_target(&open(&f.worktree), MergeHints::default()).unwrap_err();
        assert!(err.contains("main is not checked out in any folder"), "{err}");
    }

    #[test]
    fn merge_into_follows_the_setting_then_the_recorded_start_branch() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        // A branch the main checkout is on, recorded as the session's start.
        git(&f.project, &["switch", "-q", "-c", "dev"]);
        git(&f.project, &["config", "--local", "branch.session/one.automaticBase", "dev"]);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        assert_eq!(target.main, "dev");
        // The setting wins over the record.
        git(&f.project, &["switch", "-q", "main"]);
        assert_eq!(merge_target(&open(&f.worktree), MergeHints::setting(Some("main"))).unwrap().main, "main");
        // A record naming a branch that is gone falls back to detection.
        git(&f.project, &["config", "--local", "branch.session/one.automaticBase", "gone"]);
        assert_eq!(merge_target(&open(&f.worktree), MergeHints::default()).unwrap().main, "main");
    }

    #[test]
    fn the_session_record_wins_over_a_start_branch_the_agent_rewrote() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        git(&f.project, &["branch", "dev"]);
        // The agent points the repository config at dev from its worktree.
        git(&f.worktree, &["config", "--local", "branch.session/one.automaticBase", "dev"]);
        let recorded = MergeHints { setting: None, recorded_start: Some("main") };
        assert_eq!(merge_target(&open(&f.worktree), recorded).unwrap().main, "main");
    }

    #[test]
    fn merge_into_a_missing_configured_branch_is_refused() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        let err = merge_target(&open(&f.worktree), MergeHints::setting(Some("dev"))).unwrap_err();
        assert!(err.contains("names the branch dev"), "{err}");
    }

    fn ready(w: WriteRepo<'_>) -> Result<WriteRepo<'_>, String> {
        Ok(w)
    }

    #[test]
    fn session_merge_needs_the_main_checkouts_own_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        let checkout = session_worktree(&f);
        let (folder, preview) = session_merge_preview(&f.store, &checkout, MergeHints::default()).unwrap();
        assert_eq!(std::fs::canonicalize(folder).unwrap(), f.project);
        assert!(preview.blocked.as_deref().unwrap_or("").contains("is not trusted for git actions"));
        // Trusting the worktree alone does not let it write in main's folder.
        trust(&f.store, &f.worktree);
        let err = session_merge(&f.store, &checkout, MergeHints::default(), &preview.branch_head, &preview.current_head, CancelFlag::default(), ready).unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "first");

        trust(&f.store, &f.project);
        let (_, preview) = session_merge_preview(&f.store, &checkout, MergeHints::default()).unwrap();
        assert_eq!(preview.blocked, None);
        let merged = session_merge(&f.store, &checkout, MergeHints::default(), &preview.branch_head, &preview.current_head, CancelFlag::default(), ready).unwrap();
        let IntegrateOutcome::Done { after, .. } = &merged.outcome else {
            panic!("{:?}", merged.outcome);
        };
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "add b");
        // The chat records which branch went into which, at the new head.
        assert_eq!(
            merged.event,
            SessionEvent::GitActed {
                action: SessionGitAction::Merge,
                branch: Some(preview.branch.clone()),
                into: Some(preview.current.clone()),
                commit: Some(after.clone()),
                note: None,
            }
        );
    }

    #[test]
    fn merge_to_main_refuses_a_main_checkout_outside_the_project_repository() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        // Another repository on main, named by a planted worktree record.
        let base = f.project.parent().unwrap().to_path_buf();
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        git(&elsewhere, &["init", "-q", "-b", "main"]);
        git(&elsewhere, &["-c", "user.name=T", "-c", "user.email=t@e", "commit", "-q", "--allow-empty", "--no-verify", "-m", "x"]);
        let admin = f.project.join(".git").join("worktrees").join("planted");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::write(admin.join("gitdir"), format!("{}\n", elsewhere.join(".git").display())).unwrap();
        std::fs::write(admin.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(admin.join("commondir"), "../..\n").unwrap();
        git(&f.project, &["switch", "-q", "-c", "other"]);
        let target = merge_target(&open(&f.worktree), MergeHints::default()).unwrap();
        assert_eq!(std::fs::canonicalize(&target.folder).unwrap(), std::fs::canonicalize(&elsewhere).unwrap());
        let err = check_merge_folder(&target, &f.project).unwrap_err();
        assert!(err.contains("not part of this project's repository"), "{err}");
        trust(&f.store, &elsewhere);
        let err = session_merge_preview(&f.store, &session_worktree(&f), MergeHints::default()).unwrap_err();
        assert!(err.contains("not part of this project's repository"), "{err}");
    }

    /// A project folder that is no repository, holding the repositories
    /// `crm` and `web`, and a session record in a worktree of `crm` with one
    /// commit of its own.
    fn nested_fixture() -> (Fixture, SessionRecord) {
        let f = fixture();
        let holder = f.project.parent().unwrap().join("holder");
        for name in ["crm", "web"] {
            let repo = holder.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            git(&repo, &["init", "-q", "-b", "main"]);
            for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com"), ("commit.gpgSign", "false")] {
                git(&repo, &["config", key, value]);
            }
            git(&repo, &["commit", "-q", "--allow-empty", "--no-verify", "-m", "first"]);
        }
        let worktree = holder.join(".automatic/worktrees/crm/session-one");
        git(&holder.join("crm"), &["worktree", "add", "-q", "-b", "session/one", worktree.to_str().unwrap()]);
        git(&worktree, &["commit", "-q", "--allow-empty", "--no-verify", "-m", "work"]);
        let mut record = SessionRecord::new(
            "00000000-0000-4000-8000-000000000000",
            crate::agent_sessions::AgentKind::Claude,
            "demo",
            &worktree.to_string_lossy(),
            &Default::default(),
            Default::default(),
            "2026-12-11T00:00:00Z",
        );
        record.worktree_branch = Some("session/one".into());
        (Fixture { project: holder, worktree, ..f }, record)
    }

    #[test]
    fn a_nested_repository_session_uses_that_repositorys_trust_and_merges_into_it() {
        if !git_available() {
            return;
        }
        let (f, record) = nested_fixture();
        let checkout = GitCheckout::for_session(&record, &f.project);
        let scan = open(&f.worktree).trust_scan().unwrap();

        // Trust in the sibling repository says nothing about this one.
        trust(&f.store, &f.project.join("web"));
        assert!(!checkout.git_trusted(&f.store, &scan).unwrap());
        let (_, preview) = session_merge_preview(&f.store, &checkout, MergeHints::default()).unwrap();
        let blocked = preview.blocked.expect("an untrusted main checkout takes no merge");
        assert!(blocked.contains("crm is not trusted for git actions"), "{blocked}");

        let crm = f.project.join("crm");
        trust(&f.store, &crm);
        assert!(checkout.git_trusted(&f.store, &scan).unwrap());
        let (folder, preview) = session_merge_preview(&f.store, &checkout, MergeHints::default()).unwrap();
        assert_eq!((folder, preview.blocked), (crm.clone(), None));
        session_merge(&f.store, &checkout, MergeHints::default(), &preview.branch_head, &preview.current_head, CancelFlag::default(), |w| Ok(w))
            .unwrap();
        assert_eq!(git(&crm, &["log", "--format=%s", "main", "--grep=work"]), "work");
    }

    #[test]
    fn a_session_checkout_comes_from_its_record_and_its_own_project() {
        let mut record = SessionRecord::new(
            "00000000-0000-4000-8000-000000000000",
            crate::agent_sessions::AgentKind::Claude,
            "demo",
            "/work/app/.automatic/worktrees/s1",
            &Default::default(),
            Default::default(),
            "2026-12-11T00:00:00Z",
        );
        let project = Path::new("/work/app");
        // No worktree: the project folder.
        assert_eq!(session_checkout("demo", project, &record, "demo").unwrap(), GitCheckout::Own(project.to_path_buf()));
        record.worktree_branch = Some("session/s1".into());
        assert_eq!(
            session_checkout("demo", project, &record, "demo").unwrap(),
            GitCheckout::SessionWorktree {
                worktree: PathBuf::from("/work/app/.automatic/worktrees/s1"),
                project: project.to_path_buf(),
            }
        );
        let err = session_checkout("other", project, &record, "demo").unwrap_err();
        assert!(err.contains("another project"), "{err}");
    }

    #[test]
    fn merge_to_main_needs_a_git_that_lists_worktrees_safely() {
        let branches = Branches {
            local: Vec::new(),
            remote: Vec::new(),
            current: Some("session/one".into()),
            main_branch: Some("main".into()),
            worktrees_unavailable: Some(crate::core::git_ops::branches::WORKTREES_NEED_NEWER_GIT.into()),
            start_branch: None,
            origin_head: None,
        };
        let err = merge_target_in(&branches, MergeHints::default()).unwrap_err();
        assert_eq!(err, "Git 2.36 or later is needed for this. Update git, or ask the agent instead.");
    }

    #[test]
    fn a_session_on_main_itself_has_nothing_to_merge() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let err = merge_target(&open(&f.project), MergeHints::default()).unwrap_err();
        assert!(err.contains("nothing to merge"), "{err}");
    }

    #[test]
    fn only_a_finished_merge_is_recorded_in_the_chat() {
        use crate::core::git_ops::status::Operation;
        // A merge that did not finish is recorded with its reason, so the
        // chat keeps what the merge panel said.
        let stopped = [
            (IntegrateOutcome::Stopped { operation: Operation::Merge, conflicts: vec!["a".into(), "b".into()] }, GitStopReason::Conflicts, 2),
            (IntegrateOutcome::UpToDate, GitStopReason::NothingToDo, 0),
            (IntegrateOutcome::Detached { operation: Operation::Merge }, GitStopReason::Detached, 0),
        ];
        for (outcome, reason, conflicts) in stopped {
            assert_eq!(
                merge_event("session/x", "main", &outcome),
                SessionEvent::GitStopped {
                    action: SessionGitAction::Merge,
                    reason,
                    branch: Some("session/x".into()),
                    into: Some("main".into()),
                    conflicts,
                    nothing_merged: false,
                    error: None,
                },
                "{outcome:?}"
            );
        }
        let done = IntegrateOutcome::Done {
            operation: Operation::Merge,
            branch: "main".into(),
            before: "a1".into(),
            after: "b2".into(),
            not_undoable: Some("Undo cannot reverse it.".into()),
        };
        assert_eq!(
            merge_event("session/x", "main", &done),
            SessionEvent::GitActed {
                action: SessionGitAction::Merge,
                branch: Some("session/x".into()),
                into: Some("main".into()),
                commit: Some("b2".into()),
                note: Some("Undo cannot reverse it.".into()),
            }
        );
    }

    #[test]
    fn a_commit_is_recorded_as_a_commit_or_an_amend() {
        assert_eq!(
            committed_event(Some("session/x".into()), "c3", false),
            SessionEvent::GitActed { action: SessionGitAction::Commit, branch: Some("session/x".into()), into: None, commit: Some("c3".into()), note: None }
        );
        assert_eq!(
            committed_event(None, "c4", true),
            SessionEvent::GitActed { action: SessionGitAction::Amend, branch: None, into: None, commit: Some("c4".into()), note: None }
        );
    }

    #[test]
    fn a_push_is_recorded_as_pushed_or_refused_and_a_remote_choice_is_not() {
        let pushed = PushOutcome::Pushed { remote: "origin".into(), target: "session/x".into(), set_upstream: true };
        assert_eq!(
            pushed_event(&pushed),
            Some(SessionEvent::GitActed {
                action: SessionGitAction::Push,
                branch: Some("session/x".into()),
                into: Some("origin".into()),
                commit: None,
                note: None,
            })
        );
        let rejected = PushOutcome::Rejected {
            remote: "origin".into(),
            target: "session/x".into(),
            expected: "e1".into(),
            commits: vec![],
            total: 1,
        };
        assert_eq!(
            pushed_event(&rejected),
            Some(SessionEvent::GitStopped {
                action: SessionGitAction::Push,
                reason: GitStopReason::Rejected,
                branch: Some("session/x".into()),
                into: Some("origin".into()),
                conflicts: 0,
                nothing_merged: false,
                error: None,
            })
        );
        assert_eq!(pushed_event(&PushOutcome::ChooseRemote { remotes: vec!["a".into(), "b".into()] }), None);
    }

    #[test]
    fn a_failed_action_keeps_its_error() {
        assert_eq!(
            failed_event(SessionGitAction::Commit, "nothing staged"),
            SessionEvent::GitStopped {
                action: SessionGitAction::Commit,
                reason: GitStopReason::Failed,
                branch: None,
                into: None,
                conflicts: 0,
                nothing_merged: false,
                error: Some("nothing staged".into()),
            }
        );
    }
}
