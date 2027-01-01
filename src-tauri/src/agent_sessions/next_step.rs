//! The Next Step bar: what a session's work needs next, read from git.
//!
//! When a turn ends, the panel asks for the state of the folder the work
//! is in. That is the worktree Automatic made for the session, else a
//! worktree the agent made during the session, else the session folder.
//! A worktree that another session made is never this session's work
//! (see [`made_by_another_session`]).
//! The state picks the bar's buttons: commit, merge, delete the worktree,
//! or archive the chat. A worktree whose branch never moved gets a quiet
//! note instead, since the work in it has not started. A session whose
//! worktree and branch have both been removed is finished, and gets a
//! quiet note that offers to archive the chat.
//!
//! Files that were already uncommitted when the session started, and that
//! the session has not changed, are not the session's work. The bar leaves
//! them out of its count (see [`before_session`]).
//!
//! Read-only. Every git call goes through [`git_guard`], because the
//! repository can be one the user downloaded. Deciding the state is pure
//! ([`classify`], [`new_worktrees`]), so tests reach it without git.
//!
//! [`git_guard`]: crate::core::git_guard
//! [`before_session`]: crate::agent_sessions::before_session

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agent_sessions::before_session::{before_session_paths, split_before_session, FileFingerprints};
use crate::agent_sessions::guarded_git::GuardedGit;
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::core::git_activity::{read_git_checkout, GitCheckoutState};
use crate::core::git_guard::git_install;
use crate::core::git_ops::branches::MergeHints;
use crate::core::{Project, SESSION_WORKTREE_DIR};

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "see what a session needs next";
/// Characters of the commit hash the bar shows.
const SHORT_HASH: usize = 8;
/// Starts the folder name of a worktree Claude Code makes for a subagent.
/// The subagent's id follows.
const SUBAGENT_WORKTREE_PREFIX: &str = "agent-";

/// Where the session's work stands. Picks the bar's buttons. The last one
/// found is stored on the session record, so the session list can group by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NextStepState {
    /// Files changed and not committed.
    Uncommitted,
    /// Committed on a branch, with commits main does not have.
    Unmerged,
    /// On a branch in a worktree that had commits of its own, and main
    /// already has every one.
    Merged,
    /// On a branch in a worktree that has not moved since it was made.
    /// Read from the branch's reflog, so a branch with no reflog counts.
    Untouched,
    /// The worktree Automatic made for the session, and its branch, have
    /// both been removed. The chat can be archived.
    Finished,
    /// Nothing to commit or merge.
    Clean,
    /// No bar: not a repository, no commits, a detached HEAD, or no main
    /// branch to compare with.
    None,
}

/// The state, and what the bar's header and messages name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextStep {
    pub state: NextStepState,
    /// The folder the state was read in.
    pub folder: String,
    /// `folder` is a worktree, not the session folder.
    pub in_worktree: bool,
    pub branch: Option<String>,
    /// The branch work merges into. `None` when there is none to find.
    pub main_branch: Option<String>,
    /// Uncommitted files that are the session's work. Files listed in
    /// `before_session_files` are not counted.
    pub uncommitted_files: usize,
    /// Uncommitted files that were already uncommitted when the session
    /// started and that the session has not changed, relative to `folder`.
    /// Empty when the session has no record of them.
    pub before_session_files: Vec<String>,
    /// Commits on `branch` that `main_branch` does not have.
    pub ahead_of_main: Option<u64>,
    /// Commits made since the session started, in the session folder.
    /// `None` in a worktree, which has `ahead_of_main` instead, and when the
    /// starting commit is unknown or no longer in HEAD's history.
    pub session_commits: Option<u64>,
    /// The start of the HEAD commit's hash.
    pub head: Option<String>,
    /// For a session that works on several repositories: the state of each
    /// one that has work of the session's, or a worktree of it. The fields
    /// above then sum them up, and `state` is the most urgent
    /// ([`combined_state`]). Empty for any other session.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<RepositoryStep>,
    /// For such a session in the project folder: the files of
    /// `before_session_files` in each repository it left alone, by the
    /// repository's name. Those have no entry in `repositories`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub left_alone: BTreeMap<String, Vec<String>>,
}

/// The next step of one repository of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryStep {
    pub name: String,
    /// Git could not be read there, so `step` says nothing, not even which
    /// files are from before the session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    #[serde(flatten)]
    pub step: NextStep,
}

impl NextStep {
    fn none(folder: &Path, in_worktree: bool) -> Self {
        Self {
            state: NextStepState::None,
            folder: folder.to_string_lossy().into_owned(),
            in_worktree,
            branch: None,
            main_branch: None,
            uncommitted_files: 0,
            before_session_files: Vec::new(),
            ahead_of_main: None,
            session_commits: None,
            head: None,
            repositories: Vec::new(),
            left_alone: BTreeMap::new(),
        }
    }
}

/// What a session's record says about where it started, for the folder the
/// bar reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct StartRecord<'a> {
    /// The commit HEAD was on. Given only for the session folder outside a
    /// worktree, where the session's commits are counted from it.
    pub head: Option<&'a str>,
    /// The files that were uncommitted. Given only when the bar reads the
    /// session folder, which is where they were recorded.
    pub dirty: Option<&'a FileFingerprints>,
    /// The branch the session's worktree was started from. Given only for
    /// the worktree Automatic made for the session.
    pub branch: Option<&'a str>,
}

/// What [`classify`] decides from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts<'a> {
    pub has_commits: bool,
    pub uncommitted_files: usize,
    pub branch: Option<&'a str>,
    pub main_branch: Option<&'a str>,
    pub ahead_of_main: Option<u64>,
    pub in_worktree: bool,
    /// The branch moved after it was made: its reflog has more than the
    /// creation entry.
    pub branch_moved: bool,
}

/// The state for `facts`. Uncommitted files come first, so a branch with
/// both uncommitted files and unmerged commits asks for a commit.
pub fn classify(facts: &Facts) -> NextStepState {
    if facts.uncommitted_files > 0 {
        return NextStepState::Uncommitted;
    }
    if !facts.has_commits {
        return NextStepState::None;
    }
    let (Some(branch), Some(main)) = (facts.branch, facts.main_branch) else {
        return NextStepState::None;
    };
    if branch == main {
        return NextStepState::Clean;
    }
    match facts.ahead_of_main {
        Some(0) if facts.in_worktree && facts.branch_moved => NextStepState::Merged,
        Some(0) if facts.in_worktree => NextStepState::Untouched,
        Some(0) => NextStepState::Clean,
        Some(_) => NextStepState::Unmerged,
        None => NextStepState::None,
    }
}

/// The saved sessions the sweep checks: a session made in a worktree, not
/// archived, not running, whose folder is gone, and whose state is not
/// already `Finished`. A merged session is still checked, because its
/// branch can be removed later and make it finished. Pure, so the selection
/// is tested without git. `is_running` and `folder_exists` answer for the
/// session list and the disk.
pub fn sweep_candidates(
    records: &[SessionRecord],
    is_running: impl Fn(&str) -> bool,
    folder_exists: impl Fn(&str) -> bool,
) -> Vec<&SessionRecord> {
    records
        .iter()
        .filter(|record| record.worktree_branch.is_some() || record.runs_in_set())
        .filter(|record| !record.archived && record.work_state != Some(NextStepState::Finished))
        .filter(|record| !is_running(&record.id))
        // The folder of a set can outlive its worktrees, for a file beside
        // them.
        .filter(|record| match record.runs_in_set() {
            true => record.repositories.iter().all(|repository| !folder_exists(&repository.folder)),
            false => !folder_exists(&record.folder),
        })
        .collect()
}

/// Whether a session with `state` should be archived now. Only a session
/// whose state is `Finished` is archived, and only when the user has the
/// setting on and has not marked the session not complete. Callers check
/// that the state is newly detected and that the session is not archived.
pub fn auto_archive_due(state: NextStepState, complete_override: Option<bool>, setting_on: bool) -> bool {
    setting_on && state == NextStepState::Finished && complete_override != Some(false)
}

/// What a check's state does to a saved session. `store`: the state differs
/// from the saved one, so it is saved. `archive`: the state is newly
/// finished, the session is not archived yet, and the user's setting and
/// mark allow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkStateUpdate {
    pub store: bool,
    pub archive: bool,
}

/// What a check that found `state` does to `record`. Pure, so the decision
/// is tested without git or the disk.
///
/// `tasks_open`: the session has background tasks open. Archiving stops the
/// CLI, and with it a server the user may be using, so it waits. The state
/// is not saved then, so the first check after the tasks end archives.
pub fn work_state_update(record: &SessionRecord, state: NextStepState, setting_on: bool, tasks_open: bool) -> WorkStateUpdate {
    let store = record.work_state != Some(state);
    let archive = store && !record.archived && auto_archive_due(state, record.complete_override, setting_on);
    if archive && tasks_open {
        return WorkStateUpdate { store: false, archive: false };
    }
    WorkStateUpdate { store, archive }
}

/// The worktrees in `now` that were not in `at_start`. Both hold canonical
/// paths, as `linked_worktrees` returns them.
pub fn new_worktrees(at_start: &[String], now: &[PathBuf]) -> Vec<PathBuf> {
    now.iter()
        .filter(|path| !at_start.iter().any(|start| Path::new(start) == path.as_path()))
        .cloned()
        .collect()
}

/// The id of the subagent Claude Code made `worktree` for, from its path
/// `.claude/worktrees/agent-<id>`. `None` for any other worktree.
fn subagent_of(worktree: &Path) -> Option<&str> {
    if !worktree.parent()?.ends_with(".claude/worktrees") {
        return None;
    }
    worktree.file_name()?.to_str()?.strip_prefix(SUBAGENT_WORKTREE_PREFIX)
}

/// Whether `worktree` is known to belong to a session other than the one
/// that started `own_subagents`. That is a worktree Automatic made, since
/// this is asked only for a session that has none, or one Claude Code made
/// for a subagent this session did not start. Sessions share a repository,
/// so a worktree being new does not make it this session's.
fn made_by_another_session(worktree: &Path, own_subagents: &HashSet<String>) -> bool {
    worktree.ancestors().skip(1).any(|folder| folder.ends_with(SESSION_WORKTREE_DIR))
        || subagent_of(worktree).is_some_and(|id| !own_subagents.contains(id))
}

/// The ids of the subagents session `id` started, from its transcript.
fn subagents_started(id: &str) -> Result<HashSet<String>, String> {
    let events = TranscriptStore::default_location()?.read_events(id)?;
    Ok(events
        .into_iter()
        .filter_map(|saved| match saved.event {
            SessionEvent::SubagentUpdated { subagent_id, .. } => Some(subagent_id),
            _ => None,
        })
        .collect())
}

/// The linked worktrees of the session folder, as strings for the record.
/// Empty when the folder is not a main checkout.
pub fn worktrees_now(folder: &Path) -> Vec<String> {
    crate::sync::linked_worktrees(folder)
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// What `record`'s session needs next. Blocks on git.
pub fn session_next_step(record: &SessionRecord) -> Result<NextStep, String> {
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    next_step_for(record, &project)
}

/// The next step of a session that works on several repositories: each
/// repository's own, and one state for all of them.
fn repositories_next_step(record: &SessionRecord, project: &Project) -> Result<NextStep, String> {
    let in_set = record.runs_in_set();
    let mut steps = Vec::new();
    let mut left_alone = BTreeMap::new();
    let mut unread = None;
    for repository in &record.repositories {
        let view = record.for_repository(repository);
        let gone = !in_set && !Path::new(&view.folder).is_dir();
        let folder = Path::new(&view.folder);
        let read = if gone { Ok(NextStep::none(folder, false)) } else { next_step_for(&view, project) };
        let step = match read {
            Ok(step) => step,
            Err(e) => {
                // Its state is unknown, which also keeps the session from
                // counting as finished. The other repositories still show.
                eprintln!("[automatic] could not read the next step in {}: {}", folder.display(), e);
                unread = Some(format!("{}: {}", repository.name, e));
                steps.push(RepositoryStep { name: repository.name.clone(), unread: true, step: NextStep::none(folder, in_set) });
                continue;
            }
        };
        // In the project folder, a repository the session left alone is
        // the user's own business, whatever branch it is on.
        if in_set || step.uncommitted_files > 0 || step.session_commits.is_some_and(|commits| commits > 0) {
            steps.push(RepositoryStep { name: repository.name.clone(), unread: false, step });
        } else if step.branch.is_some() || step.head.is_some() {
            // Without either, git read nothing there, so its files from
            // before the session are not known to be none.
            left_alone.insert(repository.name.clone(), step.before_session_files);
        }
    }
    if let Some(error) = unread.filter(|_| steps.iter().all(|r| r.step.state == NextStepState::None)) {
        return Err(error);
    }
    let same = |field: fn(&NextStep) -> &Option<String>| {
        let first = steps.first().and_then(|r| field(&r.step).clone());
        first.filter(|value| steps.iter().all(|r| field(&r.step).as_ref() == Some(value)))
    };
    Ok(NextStep {
        state: combined_state(&steps.iter().map(|r| r.step.state).collect::<Vec<_>>()),
        in_worktree: in_set,
        branch: same(|step| &step.branch),
        main_branch: same(|step| &step.main_branch),
        uncommitted_files: steps.iter().map(|r| r.step.uncommitted_files).sum(),
        ahead_of_main: steps.iter().filter_map(|r| r.step.ahead_of_main).reduce(|a, b| a + b),
        session_commits: steps.iter().filter_map(|r| r.step.session_commits).reduce(|a, b| a + b),
        repositories: steps,
        left_alone,
        ..NextStep::none(Path::new(&record.folder), in_set)
    })
}

/// One state for a session whose repositories are in `states`: the most
/// urgent one. It is `Finished` only when every repository is, and `Merged`
/// only when none can hold work that is not. An unknown state (`None`) hides
/// both, since that repository may hold some. No repositories is `Clean`:
/// the session changed none. Pure.
pub fn combined_state(states: &[NextStepState]) -> NextStepState {
    use NextStepState::{Clean, Finished, Merged, None, Uncommitted, Unmerged, Untouched};
    let any = |state| states.contains(&state);
    if let Some(urgent) = [Uncommitted, Unmerged, None].into_iter().find(|state| any(*state)) {
        return urgent;
    }
    if !states.is_empty() && states.iter().all(|state| *state == Finished) {
        return Finished;
    }
    if any(Merged) || any(Finished) {
        return Merged;
    }
    if any(Untouched) { Untouched } else { Clean }
}

/// Refuse, with the reason, when `record`'s project has a "Merge into"
/// setting naming a branch the repository of `folder` does not have.
/// `Ok` otherwise, including when git cannot read `folder`. Blocks.
pub fn check_merge_setting(record: &SessionRecord, folder: &Path) -> Result<(), String> {
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    check_merge_setting_in(&project, folder)
}

/// [`check_merge_setting`] for a project already read.
fn check_merge_setting_in(project: &Project, folder: &Path) -> Result<(), String> {
    let (Some(setting), Some(install)) = (project.merge_branch.as_deref(), git_install()) else {
        return Ok(());
    };
    if !folder.is_dir() {
        return Ok(());
    }
    GuardedGit::open(install, folder, PURPOSE)?.merge_branch(MergeHints::setting(Some(setting)))?.into_result().map(|_| ())
}

/// [`session_next_step`] for a project already read.
pub(super) fn next_step_for(record: &SessionRecord, project: &Project) -> Result<NextStep, String> {
    if !record.repositories.is_empty() {
        return repositories_next_step(record, project);
    }
    let session_folder = PathBuf::from(&record.folder);
    let dirty = record.dirty_at_start.as_ref();
    if let Some(branch) = &record.worktree_branch {
        if !session_folder.exists() || crate::sync::holds_only_ds_store(&session_folder) {
            return removed_worktree_step(record, branch, project);
        }
        return read_next_step(&session_folder, true, project, StartRecord { head: None, dirty, branch: record.worktree_start_branch.as_deref() });
    }
    match newest_new_worktree(record, &session_folder)? {
        Some(worktree) => read_next_step(&worktree, true, project, StartRecord::default()),
        None => {
            let start = StartRecord { head: record.head_at_start.as_deref(), dirty, branch: None };
            read_next_step(&session_folder, false, project, start)
        }
    }
}

/// The worktree made since the session started with the latest HEAD
/// commit, leaving out those of other sessions. `None` for a record saved
/// before the snapshot existed, since every worktree would look new.
fn newest_new_worktree(
    record: &SessionRecord,
    session_folder: &Path,
) -> Result<Option<PathBuf>, String> {
    let found = new_worktrees_of(record, session_folder)?;
    if found.len() <= 1 {
        return Ok(found.into_iter().next());
    }
    let Some(install) = git_install() else {
        return Ok(None);
    };
    let mut newest: Option<(Option<chrono::DateTime<chrono::FixedOffset>>, PathBuf)> = None;
    for worktree in found {
        let at = GuardedGit::open(install, &worktree, PURPOSE)?.head_commit_time()?;
        if newest.as_ref().is_none_or(|(best, _)| at >= *best) {
            newest = Some((at, worktree));
        }
    }
    Ok(newest.map(|(_, path)| path))
}

/// The worktrees made since the session started, leaving out those of other
/// sessions. Empty for a record saved before the snapshot existed.
pub(crate) fn new_worktrees_of(record: &SessionRecord, session_folder: &Path) -> Result<Vec<PathBuf>, String> {
    let Some(at_start) = &record.worktrees_at_start else {
        return Ok(Vec::new());
    };
    let mut found = new_worktrees(at_start, &crate::sync::linked_worktrees(session_folder));
    // The transcript can be large, so it is read only when a subagent's
    // worktree needs its owner checked.
    let own_subagents = match found.iter().any(|worktree| subagent_of(worktree).is_some()) {
        true => subagents_started(&record.id)?,
        false => HashSet::new(),
    };
    found.retain(|worktree| !made_by_another_session(worktree, &own_subagents));
    Ok(found)
}

/// The state of `record`'s session, whose worktree, made on `branch`, is
/// gone. Finished when `branch` is gone from the project's repository too,
/// and the other branch archiving kept, if any, is gone or merged. Otherwise
/// no bar, since a branch may still hold work that is not merged.
fn removed_worktree_step(record: &SessionRecord, branch: &str, project: &Project) -> Result<NextStep, String> {
    let mut step = NextStep::none(Path::new(&record.folder), true);
    step.branch = Some(branch.to_string());
    let repo = crate::core::session_main_checkout(Path::new(&project.directory), Path::new(&record.folder));
    if !repo.is_dir() {
        return Ok(step);
    }
    let Some(install) = git_install() else {
        return Ok(step);
    };
    let git = GuardedGit::open(install, &repo, PURPOSE)?;
    if git.has_local_branch(branch)? {
        return Ok(step);
    }
    if let Some(other) = &record.worktree_other_branch {
        let hints = MergeHints { setting: project.merge_branch.as_deref(), recorded_start: record.worktree_start_branch.as_deref() };
        if git.has_local_branch(other)? && !is_merged(&git, hints, other)? {
            step.branch = Some(other.clone());
            return Ok(step);
        }
    }
    step.state = NextStepState::Finished;
    Ok(step)
}

/// Whether the branch picked with `hints` has all the commits of `branch`.
/// False when there is no such branch.
fn is_merged(git: &GuardedGit, hints: MergeHints, branch: &str) -> Result<bool, String> {
    match git.merge_branch(hints)?.found() {
        Some(main) => git.is_merged_into(branch, &main),
        None => Ok(false),
    }
}

/// The paths Automatic's managed `.gitignore` block ignores in `folder`,
/// relative to it. Read from the patterns the block is written from, which
/// are literal paths anchored at the root, so they hold no globs. The list
/// applies whether or not the project keeps the block.
pub(crate) fn agent_config_paths(folder: &Path, project: &Project) -> Vec<String> {
    crate::core::gitignore::project_patterns(folder, project)
        .iter()
        .map(|pattern| pattern.trim_start_matches('/').trim_end_matches('/').to_string())
        .filter(|path| !path.is_empty())
        .collect()
}

/// The state of `folder`. `start` is what the session's record says about
/// where it started.
fn read_next_step(folder: &Path, in_worktree: bool, project: &Project, start: StartRecord) -> Result<NextStep, String> {
    let Some(checkout) = read_git_checkout(folder)? else {
        return Ok(NextStep::none(folder, in_worktree));
    };
    let Some(install) = git_install() else {
        return Ok(NextStep::none(folder, in_worktree));
    };
    let git = GuardedGit::open(install, folder, PURPOSE)?;
    let uncommitted = git.uncommitted_paths(&agent_config_paths(folder, project))?;
    let before = before_session_paths(&git, folder, start.dirty, &uncommitted)?;
    let (session_files, before_session_files) = split_before_session(uncommitted, &before);
    let session_commits = match (start.head, checkout.repo.has_commits) {
        (Some(head), true) if !in_worktree => git.commits_since(head)?,
        _ => None,
    };
    // A setting that names a missing branch shows no bar; the merge itself
    // refuses and says why.
    let hints = MergeHints { setting: project.merge_branch.as_deref(), recorded_start: start.branch };
    let main_branch = git.merge_branch(hints)?.found();
    let ahead_of_main = match (&main_branch, checkout.repo.has_commits) {
        (Some(main), true) => git.ahead_of(main)?,
        _ => None,
    };
    // Only a worktree with nothing to merge needs to know whether its
    // branch ever moved, so the other states skip the extra git call.
    let branch_moved = match (&checkout.repo.branch, ahead_of_main) {
        (Some(branch), Some(0)) if in_worktree => git.reflog_entries(branch)? > 1,
        _ => false,
    };
    Ok(next_step_from(
        folder,
        in_worktree,
        &checkout,
        Counts { session_files: session_files.len(), before_session_files, ahead_of_main, session_commits },
        main_branch,
        branch_moved,
    ))
}

/// What [`read_next_step`] counted, for [`next_step_from`].
struct Counts {
    session_files: usize,
    before_session_files: Vec<String>,
    ahead_of_main: Option<u64>,
    session_commits: Option<u64>,
}

/// Combine what git reported into the reply.
fn next_step_from(
    folder: &Path,
    in_worktree: bool,
    checkout: &GitCheckoutState,
    counts: Counts,
    main_branch: Option<String>,
    branch_moved: bool,
) -> NextStep {
    let repo = &checkout.repo;
    let Counts { session_files: uncommitted_files, before_session_files, ahead_of_main, session_commits } = counts;
    let state = classify(&Facts {
        has_commits: repo.has_commits,
        uncommitted_files,
        branch: repo.branch.as_deref(),
        main_branch: main_branch.as_deref(),
        ahead_of_main,
        in_worktree,
        branch_moved,
    });
    NextStep {
        state,
        folder: folder.to_string_lossy().into_owned(),
        in_worktree,
        branch: repo.branch.clone(),
        main_branch,
        uncommitted_files,
        before_session_files,
        ahead_of_main,
        session_commits,
        head: checkout.head.as_ref().map(|hash| hash.chars().take(SHORT_HASH).collect()),
        repositories: Vec::new(),
        left_alone: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn facts() -> Facts<'static> {
        Facts {
            has_commits: true,
            uncommitted_files: 0,
            branch: Some("fix/scroll"),
            main_branch: Some("main"),
            ahead_of_main: Some(1),
            in_worktree: true,
            branch_moved: true,
        }
    }

    #[test]
    fn uncommitted_files_come_first() {
        let f = Facts { uncommitted_files: 3, ..facts() };
        assert_eq!(classify(&f), NextStepState::Uncommitted);
        let fresh = Facts { has_commits: false, uncommitted_files: 1, ..facts() };
        assert_eq!(classify(&fresh), NextStepState::Uncommitted);
    }

    #[test]
    fn a_branch_ahead_of_main_is_unmerged() {
        assert_eq!(classify(&facts()), NextStepState::Unmerged);
    }

    #[test]
    fn a_branch_main_already_has_is_merged_only_in_a_worktree() {
        assert_eq!(classify(&Facts { ahead_of_main: Some(0), ..facts() }), NextStepState::Merged);
        let in_folder = Facts { ahead_of_main: Some(0), in_worktree: false, ..facts() };
        assert_eq!(classify(&in_folder), NextStepState::Clean);
    }

    #[test]
    fn a_worktree_branch_that_never_moved_is_untouched() {
        let f = Facts { ahead_of_main: Some(0), branch_moved: false, ..facts() };
        assert_eq!(classify(&f), NextStepState::Untouched);
        // Outside a worktree there is nothing to delete, so it is clean.
        assert_eq!(classify(&Facts { in_worktree: false, ..f }), NextStepState::Clean);
    }

    #[test]
    fn main_itself_is_clean() {
        let f = Facts { branch: Some("main"), ahead_of_main: Some(0), in_worktree: false, ..facts() };
        assert_eq!(classify(&f), NextStepState::Clean);
    }

    #[test]
    fn no_bar_without_commits_branch_or_main() {
        assert_eq!(classify(&Facts { has_commits: false, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { branch: None, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { main_branch: None, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { ahead_of_main: None, ..facts() }), NextStepState::None);
    }

    #[test]
    fn only_a_finished_session_is_archived_and_only_with_the_setting_on() {
        assert!(auto_archive_due(NextStepState::Finished, None, true));
        assert!(auto_archive_due(NextStepState::Finished, Some(true), true));
        assert!(!auto_archive_due(NextStepState::Merged, None, true));
        assert!(!auto_archive_due(NextStepState::Unmerged, None, true));
        assert!(!auto_archive_due(NextStepState::Finished, None, false));
    }

    #[test]
    fn a_session_marked_not_complete_is_not_archived() {
        assert!(!auto_archive_due(NextStepState::Finished, Some(false), true));
    }

    #[test]
    fn sweep_takes_unarchived_unfinished_worktree_sessions_with_a_missing_folder() {
        let worktree = |id: &str| SessionRecord {
            id: id.into(),
            worktree_branch: Some("session/x".into()),
            folder: format!("/gone/{}", id),
            ..record(Path::new("/gone"), None)
        };
        let records = vec![
            worktree("a"),
            SessionRecord { archived: true, ..worktree("archived") },
            SessionRecord { work_state: Some(NextStepState::Merged), ..worktree("merged") },
            SessionRecord { work_state: Some(NextStepState::Finished), ..worktree("finished") },
            SessionRecord {
                complete_override: Some(false),
                work_state: Some(NextStepState::Finished),
                ..worktree("reopened")
            },
            SessionRecord { complete_override: Some(true), ..worktree("marked") },
            SessionRecord { worktree_branch: None, ..worktree("project-folder") },
            worktree("running"),
            SessionRecord { folder: "/still/here".into(), ..worktree("present") },
        ];
        let is_running = |id: &str| id == "running";
        let folder_exists = |folder: &str| folder == "/still/here";
        let picked: Vec<&str> = sweep_candidates(&records, is_running, folder_exists)
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(picked, vec!["a", "merged", "marked"]);
    }

    #[test]
    fn a_check_stores_a_changed_state_and_archives_only_a_newly_finished_session() {
        let saved = |work_state: Option<NextStepState>, archived: bool, complete_override: Option<bool>| SessionRecord {
            work_state,
            archived,
            complete_override,
            ..record(Path::new("/work"), None)
        };

        // Unchanged: nothing is written, even when the setting would archive.
        let finished = saved(Some(NextStepState::Finished), false, None);
        assert_eq!(
            work_state_update(&finished, NextStepState::Finished, true, false),
            WorkStateUpdate { store: false, archive: false }
        );

        // Newly finished: stored, and archived when the setting is on.
        let fresh = saved(Some(NextStepState::Merged), false, None);
        assert_eq!(
            work_state_update(&fresh, NextStepState::Finished, true, false),
            WorkStateUpdate { store: true, archive: true }
        );
        assert_eq!(
            work_state_update(&fresh, NextStepState::Finished, false, false),
            WorkStateUpdate { store: true, archive: false }
        );

        // Held back while a server runs, and due again once it ends.
        assert_eq!(
            work_state_update(&fresh, NextStepState::Finished, true, true),
            WorkStateUpdate { store: false, archive: false }
        );
        assert_eq!(
            work_state_update(&fresh, NextStepState::Finished, false, true),
            WorkStateUpdate { store: true, archive: false }
        );

        // Already archived: stored, not archived again.
        let archived = saved(Some(NextStepState::Merged), true, None);
        assert_eq!(
            work_state_update(&archived, NextStepState::Finished, true, false),
            WorkStateUpdate { store: true, archive: false }
        );

        // Marked not complete: stored, not archived.
        let reopened = saved(Some(NextStepState::Merged), false, Some(false));
        assert_eq!(
            work_state_update(&reopened, NextStepState::Finished, true, false),
            WorkStateUpdate { store: true, archive: false }
        );

        // A mark of complete does not stop the archive.
        let marked = saved(Some(NextStepState::Unmerged), false, Some(true));
        assert_eq!(
            work_state_update(&marked, NextStepState::Finished, true, false),
            WorkStateUpdate { store: true, archive: true }
        );

        // Merged is stored but never archived.
        let unmerged = saved(Some(NextStepState::Unmerged), false, None);
        assert_eq!(
            work_state_update(&unmerged, NextStepState::Merged, true, false),
            WorkStateUpdate { store: true, archive: false }
        );
        let no_state = saved(None, false, None);
        assert_eq!(
            work_state_update(&no_state, NextStepState::Unmerged, true, false),
            WorkStateUpdate { store: true, archive: false }
        );
    }

    #[test]
    fn only_worktrees_missing_from_the_snapshot_are_new() {
        let at_start = vec!["/repo/.claude/worktrees/old".to_string()];
        let now = vec![PathBuf::from("/repo/.claude/worktrees/old"), PathBuf::from("/repo/.claude/worktrees/new")];
        assert_eq!(new_worktrees(&at_start, &now), vec![PathBuf::from("/repo/.claude/worktrees/new")]);
        assert!(new_worktrees(&at_start, &now[..1]).is_empty());
    }

    // ── Against real repositories ──

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    }

    fn project(dir: &Path) -> Project {
        Project { name: "demo".into(), directory: dir.to_string_lossy().into_owned(), ..Default::default() }
    }

    /// A repository on `main` with one commit, as a canonical path.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "a").unwrap();
        // Worktrees sit inside the checkout, as Claude Code puts them, and
        // the project ignores them, as Automatic's managed block does.
        std::fs::write(root.join(".gitignore"), ".claude/\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "init"]);
        (tmp, root)
    }

    fn worktree(root: &Path, branch: &str) -> PathBuf {
        let folder = root.join(".claude/worktrees").join(branch.replace('/', "-"));
        git(root, &["worktree", "add", "-q", "-b", branch, &folder.to_string_lossy()]);
        std::fs::canonicalize(folder).unwrap()
    }

    fn record(folder: &Path, at_start: Option<Vec<String>>) -> SessionRecord {
        let mut record = SessionRecord::new(
            "00000000-0000-4000-8000-000000000000",
            crate::agent_sessions::AgentKind::Claude,
            "demo",
            &folder.to_string_lossy(),
            &Default::default(),
            Default::default(),
            "2026-12-11T00:00:00Z",
        );
        record.worktrees_at_start = at_start;
        record
    }

    /// The bar names HEAD itself, not the newest commit of the Summary's
    /// recent history, whose line counts take seconds in a busy repository.
    #[test]
    fn names_head_however_old_its_commit_is() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let wt = worktree(&root, "fix/old");
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(["commit", "-q", "--allow-empty", "-m", "old"])
            .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
            .current_dir(&wt)
            .output()
            .expect("git");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let step = read_next_step(&wt, true, &project(&root), StartRecord::default()).unwrap();
        assert_eq!(step.state, NextStepState::Unmerged);
        assert_eq!(step.head.as_deref(), Some(&head(&wt)[..SHORT_HASH]));
    }

    #[test]
    fn reads_each_state_in_a_worktree() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "fix/scroll");

        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!(step.state, NextStepState::Untouched);
        assert_eq!(step.main_branch.as_deref(), Some("main"));


        std::fs::write(wt.join("b.txt"), "b").unwrap();
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 1));

        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-q", "-m", "b"]);
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.ahead_of_main), (NextStepState::Unmerged, Some(1)));
        assert_eq!(step.branch.as_deref(), Some("fix/scroll"));
        assert_eq!(step.head.as_ref().map(String::len), Some(SHORT_HASH));

        git(&root, &["merge", "-q", "--ff-only", "fix/scroll"]);
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!(step.state, NextStepState::Merged);
        assert_eq!(read_next_step(&root, false, &p, StartRecord::default()).unwrap().state, NextStepState::Clean);
    }

    /// A project with Claude Code, whose config the repository does not
    /// ignore.
    fn claude_project(dir: &Path) -> Project {
        Project { agents: vec!["claude".into()], ..project(dir) }
    }

    /// A repository on `main` with one commit that ignores nothing, like a
    /// project without Automatic's managed `.gitignore` block.
    fn unignored_repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "a").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "init"]);
        (tmp, root)
    }

    /// A worktree beside the checkout, so its own files are all it holds.
    fn plain_worktree(root: &Path, branch: &str) -> PathBuf {
        let folder = root.parent().unwrap().join(branch.replace('/', "-"));
        git(root, &["worktree", "add", "-q", "-b", branch, &folder.to_string_lossy()]);
        std::fs::canonicalize(folder).unwrap()
    }

    fn write_agent_config(dir: &Path) {
        std::fs::create_dir_all(dir.join(".claude/rules")).unwrap();
        std::fs::write(dir.join(".claude/rules/style.md"), "rule").unwrap();
        std::fs::write(dir.join(".claude/settings.json"), "{}").unwrap();
        std::fs::write(dir.join("CLAUDE.md"), "# Agent").unwrap();
        std::fs::write(dir.join(".mcp.json"), "{}").unwrap();
    }

    #[test]
    fn untracked_agent_config_is_not_work_to_commit() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        let p = claude_project(&root);
        let wt = plain_worktree(&root, "fix/scroll");
        write_agent_config(&wt);
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Untouched, 0));

        // Files beside the config still count, one by one, as does an agent
        // file for an agent the project does not use.
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(wt.join("src/b.txt"), "b").unwrap();
        std::fs::write(wt.join("AGENTS.md"), "# Codex").unwrap();
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 2));
    }

    #[test]
    fn a_detached_worktree_with_only_agent_config_has_no_bar() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        let folder = root.parent().unwrap().join("detached");
        git(&root, &["worktree", "add", "-q", "--detach", &folder.to_string_lossy()]);
        let wt = std::fs::canonicalize(folder).unwrap();
        write_agent_config(&wt);
        let step = read_next_step(&wt, true, &claude_project(&root), StartRecord::default()).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::None, 0));
    }

    #[test]
    fn a_tracked_agent_config_change_still_counts() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        std::fs::write(root.join("CLAUDE.md"), "# Agent").unwrap();
        git(&root, &["add", "CLAUDE.md"]);
        git(&root, &["commit", "-q", "-m", "agent"]);
        let p = claude_project(&root);
        assert_eq!(read_next_step(&root, false, &p, StartRecord::default()).unwrap().uncommitted_files, 0);
        std::fs::write(root.join("CLAUDE.md"), "# Edited").unwrap();
        let step = read_next_step(&root, false, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 1));
    }

    fn head(dir: &Path) -> String {
        let output = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(dir).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn dirty(dir: &Path, p: &Project) -> FileFingerprints {
        let git = GuardedGit::open(git_install().unwrap(), dir, PURPOSE).unwrap();
        crate::agent_sessions::before_session::read_dirty(&git, dir, p).unwrap().unwrap()
    }

    #[test]
    fn files_uncommitted_before_the_session_are_not_its_work() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        // The user's own edits, before the session starts.
        std::fs::write(root.join(".gitignore"), ".claude/\ntarget/\n").unwrap();
        std::fs::write(root.join("todo.txt"), "mine").unwrap();
        let at_start = dirty(&root, &p);
        let start_head = head(&root);
        let start = StartRecord { head: Some(&start_head), dirty: Some(&at_start), branch: None };

        // The session commits its work on main.
        std::fs::write(root.join("b.txt"), "b").unwrap();
        git(&root, &["add", "b.txt"]);
        git(&root, &["commit", "-q", "-m", "b"]);
        let step = read_next_step(&root, false, &p, start).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Clean, 0));
        assert_eq!(step.before_session_files, vec![".gitignore", "todo.txt"]);
        assert_eq!(step.session_commits, Some(1));

        // Without the record, every uncommitted file counts, as before.
        let legacy = StartRecord { head: Some(&start_head), dirty: None, branch: None };
        let step = read_next_step(&root, false, &p, legacy).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 2));

        // The session edits one of the user's files: that one is its work.
        std::fs::write(root.join("todo.txt"), "mine, and the session's").unwrap();
        let step = read_next_step(&root, false, &p, start).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 1));
        assert_eq!(step.before_session_files, vec![".gitignore"]);
    }

    #[test]
    fn a_session_record_carries_its_start_into_the_bar() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        std::fs::write(root.join("todo.txt"), "mine").unwrap();
        let mut saved = record(&root, Some(Vec::new()));
        saved.head_at_start = Some(head(&root));
        saved.dirty_at_start = crate::agent_sessions::before_session::dirty_in(&root, &p).unwrap();
        std::fs::write(root.join("b.txt"), "b").unwrap();
        git(&root, &["add", "b.txt"]);
        git(&root, &["commit", "-q", "-m", "b"]);

        let step = next_step_for(&saved, &p).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Clean, 0));
        assert_eq!(step.before_session_files, vec!["todo.txt"]);
        assert_eq!(step.session_commits, Some(1));

        // A session in a worktree Automatic made: the record's files apply,
        // and commits are measured against main.
        let wt = worktree(&root, "session/one");
        std::fs::write(wt.join("mine.txt"), "mine").unwrap();
        let mut in_worktree = record(&wt, None);
        in_worktree.worktree_branch = Some("session/one".into());
        in_worktree.head_at_start = Some(head(&wt));
        in_worktree.dirty_at_start = crate::agent_sessions::before_session::dirty_in(&wt, &p).unwrap();
        let step = next_step_for(&in_worktree, &p).unwrap();
        assert_eq!(step.before_session_files, vec!["mine.txt"]);
        assert_eq!((step.uncommitted_files, step.session_commits), (0, None));
    }

    /// A session saved before the uncommitted-file record existed still
    /// counts its commits, so committed work on main shows as done.
    #[test]
    fn an_older_session_without_the_file_record_still_counts_its_commits() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let mut saved = record(&root, Some(Vec::new()));
        saved.head_at_start = Some(head(&root));
        assert_eq!(saved.dirty_at_start, None);
        std::fs::write(root.join("b.txt"), "b").unwrap();
        git(&root, &["add", "b.txt"]);
        git(&root, &["commit", "-q", "-m", "b"]);

        let step = next_step_for(&saved, &p).unwrap();
        assert_eq!((step.state, step.branch.as_deref()), (NextStepState::Clean, Some("main")));
        assert_eq!(step.session_commits, Some(1));
        assert!(step.before_session_files.is_empty());
    }

    #[test]
    fn session_commits_count_only_from_a_start_still_in_history() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let start_head = head(&root);
        let start = StartRecord { head: Some(&start_head), dirty: None, branch: None };
        assert_eq!(read_next_step(&root, false, &p, start).unwrap().session_commits, Some(0));
        for name in ["b", "c"] {
            std::fs::write(root.join(name), name).unwrap();
            git(&root, &["add", name]);
            git(&root, &["commit", "-q", "-m", name]);
        }
        assert_eq!(read_next_step(&root, false, &p, start).unwrap().session_commits, Some(2));

        // A start commit HEAD no longer has in its history, or one that is gone.
        git(&root, &["checkout", "-q", "--orphan", "other"]);
        git(&root, &["commit", "-q", "-m", "other"]);
        assert_eq!(read_next_step(&root, false, &p, start).unwrap().session_commits, None);
        let gone = "0".repeat(40);
        let start = StartRecord { head: Some(&gone), dirty: None, branch: None };
        assert_eq!(read_next_step(&root, false, &p, start).unwrap().session_commits, None);

        // A worktree is measured against main instead.
        let wt = worktree(&root, "fix/scroll");
        let start = StartRecord { head: Some(&start_head), dirty: None, branch: None };
        assert_eq!(read_next_step(&wt, true, &p, start).unwrap().session_commits, None);
    }

    #[test]
    fn main_moving_on_leaves_a_new_worktree_untouched() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "fix/scroll");
        std::fs::write(root.join("m.txt"), "m").unwrap();
        git(&root, &["add", "m.txt"]);
        git(&root, &["commit", "-q", "-m", "m"]);
        assert_eq!(read_next_step(&wt, true, &p, StartRecord::default()).unwrap().state, NextStepState::Untouched);
    }

    #[test]
    fn a_removed_worktree_is_finished_once_its_branch_is_gone() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "session/one");
        git(&root, &["worktree", "remove", &wt.to_string_lossy()]);

        let mut record = SessionRecord { worktree_branch: Some("session/one".into()), ..record(&wt, None) };

        // The branch may still hold work, so there is no bar yet.
        let step = next_step_for(&record, &p).unwrap();
        assert_eq!(step.state, NextStepState::None);

        git(&root, &["branch", "-d", "session/one"]);
        let step = next_step_for(&record, &p).unwrap();
        assert_eq!((step.state, step.branch.as_deref()), (NextStepState::Finished, Some("session/one")));

        // A folder Finder made again for its own file is still a gone one.
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(wt.join(".DS_Store"), "finder").unwrap();
        assert_eq!(next_step_for(&record, &p).unwrap().state, NextStepState::Finished);

        // The other branch the worktree was on still holds work, until it is merged.
        git(&root, &["checkout", "-q", "-b", "feature/y"]);
        std::fs::write(root.join("y.txt"), "y").unwrap();
        git(&root, &["add", "y.txt"]);
        git(&root, &["commit", "-q", "-m", "y"]);
        git(&root, &["checkout", "-q", "-"]);
        record.worktree_other_branch = Some("feature/y".into());
        let step = next_step_for(&record, &p).unwrap();
        assert_eq!((step.state, step.branch.as_deref()), (NextStepState::None, Some("feature/y")));
        git(&root, &["merge", "-q", "--ff-only", "feature/y"]);
        assert_eq!(next_step_for(&record, &p).unwrap().state, NextStepState::Finished);
    }

    #[test]
    fn a_removed_worktree_of_a_nested_repository_is_finished_once_its_branch_is_gone() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let holder = root.parent().unwrap();
        let wt = holder.join(".automatic/worktrees/app/session-one");
        git(&root, &["worktree", "add", "-q", "-b", "session/one", &wt.to_string_lossy()]);
        git(&root, &["worktree", "remove", &wt.to_string_lossy()]);
        let record = SessionRecord { worktree_branch: Some("session/one".into()), ..record(&wt, None) };
        let p = project(holder);
        assert_eq!(next_step_for(&record, &p).unwrap().state, NextStepState::None);
        git(&root, &["branch", "-d", "session/one"]);
        assert_eq!(next_step_for(&record, &p).unwrap().state, NextStepState::Finished);
    }

    #[test]
    fn a_folder_outside_a_repository_has_no_bar() {
        let tmp = tempfile::tempdir().unwrap();
        let step = read_next_step(tmp.path(), false, &project(tmp.path()), StartRecord::default()).unwrap();
        assert_eq!(step.state, NextStepState::None);
    }

    #[test]
    fn master_is_the_main_branch_when_there_is_no_main() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        git(&root, &["branch", "-m", "main", "master"]);
        let step = read_next_step(&root, false, &project(&root), StartRecord::default()).unwrap();
        assert_eq!((step.state, step.main_branch.as_deref()), (NextStepState::Clean, Some("master")));
    }

    #[test]
    fn the_bar_compares_with_the_setting_then_the_recorded_start_branch() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        git(&root, &["branch", "dev"]);
        let wt = worktree(&root, "session/one");
        let mut p = project(&root);
        git(&root, &["config", "--local", "branch.session/one.automaticBase", "dev"]);
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!(step.main_branch.as_deref(), Some("dev"));
        p.merge_branch = Some("main".into());
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!(step.main_branch.as_deref(), Some("main"));
        // A configured branch that is missing shows no branch, not a guess.
        p.merge_branch = Some("gone".into());
        let step = read_next_step(&wt, true, &p, StartRecord::default()).unwrap();
        assert_eq!((step.state, step.main_branch), (NextStepState::None, None));
    }

    #[test]
    fn a_missing_merge_into_branch_is_refused_with_its_name() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let wt = worktree(&root, "session/one");
        let mut p = project(&root);
        assert_eq!(check_merge_setting_in(&p, &wt), Ok(()));
        p.merge_branch = Some("main".into());
        assert_eq!(check_merge_setting_in(&p, &wt), Ok(()));
        p.merge_branch = Some("dev".into());
        let err = check_merge_setting_in(&p, &wt).unwrap_err();
        assert!(err.contains("names the branch dev"), "{err}");
    }

    #[test]
    fn the_bar_uses_the_recorded_start_branch_over_the_repository_config() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        git(&root, &["branch", "dev"]);
        let wt = worktree(&root, "session/one");
        git(&root, &["config", "--local", "branch.session/one.automaticBase", "dev"]);
        let start = StartRecord { branch: Some("main"), ..StartRecord::default() };
        let step = read_next_step(&wt, true, &project(&root), start).unwrap();
        assert_eq!(step.main_branch.as_deref(), Some("main"));
    }

    #[test]
    fn finds_the_worktree_the_agent_made_during_the_session() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let old = worktree(&root, "old");
        let at_start = worktrees_now(&root);
        assert_eq!(at_start, vec![old.to_string_lossy().into_owned()]);
        let made = worktree(&root, "fix/scroll");

        let found = newest_new_worktree(&record(&root, Some(at_start)), &root).unwrap();
        assert_eq!(found, Some(made));
        // A record saved before the snapshot existed does not guess.
        assert_eq!(newest_new_worktree(&record(&root, None), &root).unwrap(), None);
    }

    #[test]
    fn only_a_worktree_no_other_session_made_can_be_the_sessions() {
        let own = HashSet::from(["a1".to_string()]);
        for (path, another) in [
            ("/repo/.automatic/worktrees/session-one", true),
            ("/repo/.automatic/worktrees/crm/session-one", true),
            ("/repo/.automatic/worktrees/.sets/one/crm", true),
            ("/repo/.claude/worktrees/agent-b2", true),
            ("/repo/.claude/worktrees/agent-a1", false),
            ("/repo/.claude/worktrees/fix-scroll", false),
            ("/elsewhere/agent-b2", false),
        ] {
            assert_eq!(made_by_another_session(Path::new(path), &own), another, "{path}");
        }
    }

    /// A session in the main checkout, while another session works in its
    /// own worktree and starts a subagent in a third.
    #[test]
    fn a_session_in_main_ignores_the_worktrees_of_other_sessions() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let mut in_main = record(&root, Some(Vec::new()));
        in_main.id = uuid::Uuid::new_v4().to_string();
        let session = root.join(".automatic/worktrees/session-one");
        git(&root, &["worktree", "add", "-q", "-b", "session/one", &session.to_string_lossy()]);
        let subagent = worktree(&root, "agent-b2");
        std::fs::write(session.join("b.txt"), "b").unwrap();
        std::fs::write(subagent.join("b.txt"), "b").unwrap();
        // The managed .gitignore block keeps Automatic's worktrees out.
        std::fs::write(root.join(".git/info/exclude"), ".automatic/\n").unwrap();

        let step = next_step_for(&in_main, &p).unwrap();
        assert_eq!((step.state, step.in_worktree), (NextStepState::Clean, false));
        assert_eq!(step.folder, root.to_string_lossy());

        // The same worktree is the session's once its own subagent has it.
        let started: SessionEvent = serde_json::from_value(serde_json::json!({
            "type": "subagentUpdated", "subagentId": "b2", "status": "running", "atMs": 1,
        }))
        .unwrap();
        let store = TranscriptStore::default_location().unwrap();
        store.save_record(&in_main).unwrap();
        store.append_event(&in_main.id, &crate::agent_sessions::transcript::SavedEvent { seq: 1, event: started }).unwrap();
        let step = next_step_for(&in_main, &p).unwrap();
        store.delete(&in_main.id).unwrap();
        assert_eq!((step.state, step.in_worktree), (NextStepState::Uncommitted, true));
        assert_eq!(step.folder, subagent.to_string_lossy());
    }

    #[test]
    fn of_several_new_worktrees_the_one_with_the_latest_commit_wins() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let first = worktree(&root, "first");
        let second = worktree(&root, "second");
        let later = |dir: &Path, date: &str| {
            std::fs::write(dir.join("c.txt"), date).unwrap();
            git(dir, &["add", "."]);
            let output = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
                .args(["commit", "-q", "-m", "c"])
                .env("GIT_COMMITTER_DATE", date)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(output.status.success());
        };
        later(&first, "2030-01-02T00:00:00Z");
        later(&second, "2030-01-01T00:00:00Z");
        let found = newest_new_worktree(&record(&root, Some(Vec::new())), &root).unwrap();
        assert_eq!(found, Some(first));
    }

    #[test]
    fn a_session_over_several_repositories_shows_the_most_urgent_state() {
        use NextStepState::{Clean, Finished, Merged, None, Uncommitted, Unmerged, Untouched};
        for (states, expected) in [
            (vec![], Clean),
            (vec![Clean, Clean], Clean),
            (vec![Clean, Untouched], Untouched),
            (vec![Merged, Unmerged, Uncommitted], Uncommitted),
            (vec![Merged, Unmerged, None], Unmerged),
            (vec![Merged, Untouched], Merged),
            (vec![Finished, Finished], Finished),
            (vec![Finished, Untouched], Merged),
            // One that cannot be read may hold work, so the session is not
            // shown as done.
            (vec![Finished, None], None),
            (vec![Merged, None], None),
        ] {
            assert_eq!(combined_state(&states), expected, "{states:?}");
        }
    }

    #[test]
    fn a_session_in_the_project_folder_tells_which_files_were_there_before() {
        use crate::sync::session_sets::tests::SetProject;
        let f = SetProject::new("next-step-before");
        std::fs::write(f.root.join("crm/mine.txt"), "the user's\n").unwrap();
        let root = f.root.to_string_lossy().into_owned();
        let id = "00000000-0000-4000-8000-000000000000";
        let kind = crate::agent_sessions::AgentKind::Claude;
        let mut record = SessionRecord::new(id, kind, &f.name, &root, &Default::default(), Default::default(), "t0");
        let started = |name: &str| {
            let folder = f.root.join(name);
            serde_json::from_value(serde_json::json!({
                "name": name, "folder": folder,
                "headAtStart": crate::agent_sessions::changes::head_now(&folder),
                "dirtyAtStart": crate::agent_sessions::before_session::dirty_now(&folder, &f.name),
            }))
            .unwrap()
        };
        record.repositories = vec![started("crm"), started("web")];

        let step = session_next_step(&record).unwrap();
        assert!(step.repositories.is_empty(), "the session changed none: {step:?}");
        assert_eq!(step.left_alone["crm"], ["mine.txt"]);
        assert!(step.left_alone["web"].is_empty());

        // One repository git cannot read does not hide the others.
        std::fs::write(f.root.join("web/new.txt"), "the agent's\n").unwrap();
        std::fs::write(f.root.join("api/.git/HEAD"), "broken").unwrap();
        record.repositories.push(started("api"));
        let step = session_next_step(&record).unwrap();
        assert!(step.repositories.iter().any(|r| r.name == "web" && r.step.state == NextStepState::Uncommitted), "{step:?}");
        assert!(!step.left_alone.contains_key("api"), "its files are not known to be none: {step:?}");
        let web = serde_json::to_value(step.repositories.iter().find(|r| r.name == "web").unwrap()).unwrap();
        assert!(web.get("unread").is_none());

        // A file from before the session that cannot be read fails the read.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(f.root.join("crm/mine.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
            let step = session_next_step(&record).unwrap();
            assert!(step.repositories.iter().any(|r| r.name == "crm" && r.unread), "{step:?}");
            assert!(step.repositories.iter().any(|r| r.name == "web" && !r.unread), "{step:?}");
        }
    }

    #[test]
    fn a_session_in_a_set_adds_up_its_repositories() {
        use crate::sync::session_sets::tests::{commit, SetProject};
        let f = SetProject::new("next-step-set");
        let set = f.create(&["crm", "web"], "session/one").unwrap();
        let mut record = SessionRecord::new(
            "00000000-0000-4000-8000-000000000000",
            crate::agent_sessions::AgentKind::Claude,
            &f.name,
            &set.folder,
            &Default::default(),
            Default::default(),
            "t0",
        );
        record.repositories = set
            .repositories
            .iter()
            .map(|made| {
                serde_json::from_value(serde_json::json!({
                    "name": made.name, "folder": made.folder, "branch": "session/one", "startBranch": made.start_branch,
                    "headAtStart": crate::agent_sessions::changes::head_now(Path::new(&made.folder)),
                }))
                .unwrap()
            })
            .collect();
        let step = |record: &SessionRecord| next_step_for(record, &f.project()).unwrap();
        assert!(matches!(step(&record).state, NextStepState::Untouched | NextStepState::Clean), "{:?}", step(&record));

        let web = Path::new(&set.folder).join("web");
        std::fs::write(web.join("new.txt"), "new").unwrap();
        commit(&web, "work");
        std::fs::write(Path::new(&set.folder).join("crm/a.txt"), "changed").unwrap();
        let both = step(&record);
        assert_eq!(both.state, NextStepState::Uncommitted);
        assert_eq!((both.uncommitted_files, both.ahead_of_main), (1, Some(1)));
        assert_eq!((both.branch.as_deref(), both.main_branch.as_deref()), (Some("session/one"), Some("main")));
        let named: Vec<_> = both.repositories.iter().map(|r| (r.name.as_str(), r.step.state)).collect();
        assert_eq!(named, [("crm", NextStepState::Uncommitted), ("web", NextStepState::Unmerged)]);
        let sent = serde_json::to_value(&both).unwrap();
        assert_eq!(sent["repositories"][1]["name"], "web");
        assert_eq!(sent["repositories"][1]["state"], "unmerged");

        // In the project folder, only what the session changed is shown.
        for (repository, main) in record.repositories.iter_mut().zip(["crm", "web"]) {
            repository.branch = None;
            repository.start_branch = None;
            repository.folder = f.root.join(main).to_string_lossy().into_owned();
        }
        record.folder = f.root.to_string_lossy().into_owned();
        assert!(step(&record).repositories.is_empty());
        std::fs::write(f.root.join("crm/a.txt"), "changed").unwrap();
        let own = step(&record);
        assert_eq!(own.repositories.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["crm"]);
        assert!(!own.in_worktree);
    }

    #[test]
    fn the_sweep_takes_a_set_only_when_every_worktree_is_gone() {
        let mut record = SessionRecord::new(
            "one", crate::agent_sessions::AgentKind::Claude, "p", "/set", &Default::default(), Default::default(), "t0",
        );
        record.repositories = ["crm", "web"]
            .iter()
            .map(|name| serde_json::from_value(serde_json::json!({ "name": name, "folder": format!("/set/{name}"), "branch": "b" })).unwrap())
            .collect();
        let records = [record];
        assert_eq!(sweep_candidates(&records, |_| false, |folder| folder == "/set/web").len(), 0);
        assert_eq!(sweep_candidates(&records, |_| false, |folder| folder == "/set").len(), 1);
        assert_eq!(sweep_candidates(&records, |_| true, |_| false).len(), 0);
    }
}
