//! Commands and steps for agent sessions that work on several repositories
//! of one project folder. Such a session runs in a session set
//! ([`crate::sync::create_session_set`]), with a worktree per repository.
//!
//! Each repository goes through the code for a session with one worktree, by
//! way of [`SessionRecord::for_repository`], so its checks for lost work and
//! its trust are the same. Trust is kept per folder: the set folder, each
//! worktree and each main checkout have their own, and trusting one
//! repository says nothing about another.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::agent_sessions::{
    change_record_if_saved, blocking, change_saved_record, folder_in_use_now, load_saved_record, other_branch_notice, project_folder,
    record_saved_event, refuse_pull_request_branch, remove_checkout_of, repository_now, take_restored_worktree, review_needed, worktree_gone,
    ArchiveCleanup,
};
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::folder_git::{read_folder_git, FolderGit, ShownFolder, ShownGit};
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session_git::GitCheckout;
use crate::agent_sessions::transcript::{SessionRecord, SessionRepository, TranscriptStore};
use crate::agent_sessions::trust::{differing_settings_files, FolderTrust, TrustStore};
use crate::agent_sessions::AgentKind;
use crate::core::Project;
use crate::orchestrators::Hub;
use crate::sync::{CreatedSet, SetFolderRemoval};

/// Held while a repository joins a session and while a session in a set
/// starts, so an agent never starts beside a worktree nobody reviewed.
pub(super) static CHANGING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The trust of one folder of a set, for the review before a session starts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetFolderTrust {
    /// The repository, or `None` for the set folder itself.
    pub repository: Option<String>,
    pub trust: FolderTrust,
}

/// A set made for a session, and whether a session may start there.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSet {
    #[serde(flatten)]
    created: CreatedSet,
    /// One for the set folder, then one per repository it was made with.
    trust: Vec<SetFolderTrust>,
}

/// The review of one folder of a set the user accepted.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownSetFolder {
    repository: Option<String>,
    shown: ShownFolder,
    /// The review of the folder it was made from, when that was shown.
    shown_project: Option<ShownFolder>,
}

/// The set a session starts in, as [`agent_session_create_set`] returned it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartSet {
    folder: String,
    branch: String,
    repositories: Vec<StartSetRepository>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartSetRepository {
    name: String,
    #[serde(default)]
    start_branch: Option<String>,
}

impl StartSet {
    /// The set folder and its repositories as they are now, before the agent
    /// starts. Every folder is worked out from the names here and checked to
    /// be a worktree of `project`, whose folder is `project_dir`. Blocks.
    pub(super) fn read(self, project_dir: &Path, project: &str) -> Result<(PathBuf, Vec<SessionRepository>), String> {
        let set = crate::sync::session_set_of(project_dir, Path::new(&self.folder))?;
        if self.repositories.is_empty() {
            return Err("Choose at least one repository.".to_string());
        }
        let repositories = self
            .repositories
            .into_iter()
            .map(|repository| {
                let (folder, _) = set_worktree(project_dir, &set, &repository.name)?;
                let worktree = Some((self.branch.clone(), repository.start_branch));
                Ok(repository_now(repository.name, &folder, worktree, project))
            })
            .collect::<Result<_, String>>()?;
        Ok((set, repositories))
    }
}

/// The worktree of repository `name` in `set`, and that repository's main
/// checkout. Refused for a name that is not a repository in `project_dir`,
/// and for a folder that is not its worktree. The project folder may have
/// become a repository since the set was made.
fn set_worktree(project_dir: &Path, set: &Path, name: &str) -> Result<(PathBuf, PathBuf), String> {
    let root = canonical(project_dir)?;
    let plain = matches!(Path::new(name).components().collect::<Vec<_>>()[..], [std::path::Component::Normal(part)] if part == name);
    if !plain {
        return Err(format!("{} is not the name of a repository", crate::sync::shown_path(name)));
    }
    let main = root.join(name);
    let worktree = canonical(&set.join(name))?;
    if canonical(&main)? != main || worktree != set.join(name) || !crate::core::is_session_set_worktree(&root, &worktree) {
        return Err(format!("{} is not a worktree of {}", worktree.display(), crate::sync::shown_path(name)));
    }
    Ok((worktree, main))
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| format!("Could not find the folder {}: {}", path.display(), e))
}

fn read_parsed(project: &str) -> Result<Project, String> {
    crate::agent_sessions::rail::read_project(&crate::core::canonical_project_ident(project)?)
}

/// Create a session set on the new branch `branch` with a worktree of each
/// of `repositories`, names `agent_session_worktree_repositories` listed. A
/// folder is trusted without asking only when it adds nothing to the trusted
/// folder it was made from. `trust` is what the user must review otherwise.
#[tauri::command]
pub async fn agent_session_create_set(
    project: String,
    branch: String,
    repositories: Vec<String>,
    agent: Option<String>,
) -> Result<SessionSet, String> {
    let kind = agent.as_deref().map(AgentKind::parse).transpose()?;
    blocking(move || create_set(&project, &branch, &repositories, kind, &TrustStore::default_location()?)).await
}

fn create_set(
    project: &str,
    branch: &str,
    repositories: &[String],
    kind: Option<AgentKind>,
    trust: &TrustStore,
) -> Result<SessionSet, String> {
    refuse_pull_request_branch(branch)?;
    let project_dir = project_folder(project)?;
    let parsed = read_parsed(project)?;
    let created = crate::sync::create_session_set(&parsed, repositories, branch)?;
    let set = PathBuf::from(&created.folder);
    let names: Vec<&str> = created.repositories.iter().map(|r| r.name.as_str()).collect();
    let review = || {
        // Trust is keyed by path, and an earlier set may have been here.
        trust.forget(&set)?;
        trust.trust_matching_worktree(&project_dir, &set)?;
        trust_matching(trust, &project_dir, &set, &names)?;
        set_review(trust, &project_dir, &set, &names, kind)
    };
    match review() {
        Ok(trust) => Ok(SessionSet { created, trust }),
        Err(error) => Err(with_left(error, crate::sync::undo_session_set(&parsed, &created))),
    }
}

/// `error`, followed by what undoing the work left behind.
fn with_left(error: String, left: Vec<String>) -> String {
    std::iter::once(error.trim_end_matches('.').to_string()).chain(left).collect::<Vec<_>>().join(". ")
}

/// Whether what git would run in `checkout` is what the user trusted. One
/// that cannot be checked passes only without a git trust record of its own:
/// the user was then told so and accepted it ([`accept`]). With a record, it
/// could be checked before, so it changed. Runs git.
fn git_is_current(trust: &TrustStore, checkout: &GitCheckout) -> Result<bool, String> {
    checkout.carry_over_trust(trust)?;
    match read_folder_git(checkout.dir()) {
        FolderGit::Scanned { scan } => checkout.git_trusted(trust, &scan),
        FolderGit::NoRepository | FolderGit::Unavailable { .. } => Ok(!trust.git_recorded(checkout.dir())?),
    }
}

/// Trust the reviewed `folders` as shown: all of them, or none when one
/// changed. A folder whose git could not be checked loses the git trust it
/// had, so [`git_is_current`] knows the user accepted it that way.
fn accept(trust: &TrustStore, folders: &[(&Path, &ShownFolder)]) -> Result<(), String> {
    trust.accept(folders)?;
    folders
        .iter()
        .filter(|(_, shown)| !matches!(shown.git, Some(ShownGit::Scanned { .. })))
        .try_for_each(|(folder, _)| trust.forget_git(folder))
}

/// The trust of `checkout` for a session of `kind`. It is untrusted, with
/// its git to review, also when its git settings or hooks are no longer the
/// ones the user trusted: an agent in a set runs git in it. Runs git.
fn checkout_review(trust: &TrustStore, checkout: &GitCheckout, kind: Option<AgentKind>) -> Result<FolderTrust, String> {
    let mut review = trust.review(checkout.dir(), kind)?;
    if review.trusted && !git_is_current(trust, checkout)? {
        review.trusted = false;
        review.git = Some(read_folder_git(checkout.dir()));
    }
    Ok(review)
}

/// [`checkout_review`] of the `worktree` of the main checkout `main`, with
/// the main checkout's when that needs one too, so one answer covers both.
/// A pull request's worktree never brings in the main checkout.
fn repository_review(trust: &TrustStore, worktree: PathBuf, main: PathBuf, kind: Option<AgentKind>) -> Result<FolderTrust, String> {
    let checkout = GitCheckout::SessionWorktree { worktree, project: main };
    let (worktree, main) = (checkout.dir(), checkout.project_dir());
    let mut review = checkout_review(trust, &checkout, kind)?;
    if review.trusted || crate::sync::is_pull_request_worktree(worktree) {
        return Ok(review);
    }
    let project = checkout_review(trust, &GitCheckout::Own(main.to_path_buf()), kind)?;
    if !project.trusted {
        review.project_differs = differing_settings_files(worktree, main);
        review.project = Some(Box::new(project));
    }
    Ok(review)
}

/// Trust the new worktrees `names` in `set` that add nothing to their own
/// trusted main checkout, whose git must still be what the user trusted.
/// Trust left from an earlier worktree there goes first.
fn trust_matching(trust: &TrustStore, project_dir: &Path, set: &Path, names: &[&str]) -> Result<(), String> {
    for name in names {
        let (worktree, main) = set_worktree(project_dir, set, name)?;
        trust.forget(&worktree)?;
        trust_if_matching(trust, &main, &worktree)?;
    }
    Ok(())
}

/// Trust `worktree` when it adds nothing to the trusted main checkout `main`
/// and what git would run in both is still what the user trusted. The
/// worktree gets a git trust record of its own, so a later change that keeps
/// git from being checked shows ([`git_is_current`]). Returns whether it is
/// trusted now.
fn trust_if_matching(trust: &TrustStore, main: &Path, worktree: &Path) -> Result<bool, String> {
    if !git_is_current(trust, &GitCheckout::Own(main.to_path_buf()))? {
        return Ok(false);
    }
    let watched = trust.watch(worktree)?;
    let checkout = GitCheckout::SessionWorktree { worktree: worktree.to_path_buf(), project: main.to_path_buf() };
    match read_folder_git(worktree) {
        FolderGit::Scanned { scan } => {
            let matches = checkout.git_trusted(trust, &scan)? && trust.trust_matching_worktree(main, worktree)?;
            if matches {
                trust.trust_git_watched(&watched, None, &scan.fingerprint)?;
            }
            Ok(matches)
        }
        // The user accepted the main checkout with the same problem.
        FolderGit::Unavailable { .. } => {
            Ok(matches!(read_folder_git(main), FolderGit::Unavailable { .. }) && trust.trust_matching_worktree(main, worktree)?)
        }
        FolderGit::NoRepository => Ok(false),
    }
}

/// The trust of `set` and of its worktrees `names`, each with the folder it
/// was made from when that is not trusted either.
fn set_review(
    trust: &TrustStore,
    project_dir: &Path,
    set: &Path,
    names: &[&str],
    kind: Option<AgentKind>,
) -> Result<Vec<SetFolderTrust>, String> {
    let mut own = trust.review(set, kind)?;
    if !own.trusted {
        let project = trust.review(project_dir, kind)?;
        if !project.trusted {
            own.project_differs = differing_settings_files(set, project_dir);
            own.project = Some(Box::new(project));
        }
    }
    let mut reviews = vec![SetFolderTrust { repository: None, trust: own }];
    for name in names {
        let (worktree, main) = set_worktree(project_dir, set, name)?;
        let trust = repository_review(trust, worktree, main, kind)?;
        reviews.push(SetFolderTrust { repository: Some(name.to_string()), trust });
    }
    Ok(reviews)
}

/// The trust of the set `folder` of `project` and of its worktrees
/// `repositories` now, for a review that must be read again.
#[tauri::command]
pub async fn agent_session_set_trust(
    project: String,
    folder: String,
    repositories: Vec<String>,
    agent: Option<String>,
) -> Result<Vec<SetFolderTrust>, String> {
    let kind = agent.as_deref().map(AgentKind::parse).transpose()?;
    blocking(move || {
        let project_dir = project_folder(&project)?;
        let set = crate::sync::session_set_of(&project_dir, Path::new(&folder))?;
        let names: Vec<&str> = repositories.iter().map(String::as_str).collect();
        set_review(&TrustStore::default_location()?, &project_dir, &set, &names, kind)
    })
    .await
}

/// Trust the folders `accepted` of the set `folder` of `project`, each as
/// the user was shown it. All of them are saved, or none when one changed.
#[tauri::command]
pub async fn agent_session_trust_set(project: String, folder: String, accepted: Vec<ShownSetFolder>) -> Result<(), String> {
    blocking(move || trust_set(&TrustStore::default_location()?, &project_folder(&project)?, Path::new(&folder), &accepted)).await
}

fn trust_set(trust: &TrustStore, project_dir: &Path, folder: &Path, accepted: &[ShownSetFolder]) -> Result<(), String> {
    let set = crate::sync::session_set_of(project_dir, folder)?;
    let mut folders = Vec::new();
    for review in accepted {
        let (own, made_from) = match &review.repository {
            Some(name) => set_worktree(project_dir, &set, name)?,
            None => (set.clone(), project_dir.to_path_buf()),
        };
        if let Some(shown) = &review.shown_project {
            if review.repository.is_some() && crate::sync::is_pull_request_worktree(&own) {
                return Err(format!("{} holds a pull request, so trusting it cannot trust its main checkout", own.display()));
            }
            folders.push((made_from, shown));
        }
        folders.push((own, &review.shown));
    }
    let folders: Vec<(&Path, &ShownFolder)> = folders.iter().map(|(folder, shown)| (folder.as_path(), *shown)).collect();
    accept(trust, &folders)
}

/// Refuse to launch `record`'s session while a repository of its set is not
/// trusted as it is now: its agent runs git there, and with it that
/// repository's own hooks. A worktree in the set that the session does not
/// list had no review at all, so it stops the launch too. The set folder has
/// the launch's own check. Blocks.
pub(super) fn check_set_trusted(record: &SessionRecord, trust: &TrustStore) -> Result<(), String> {
    if !record.runs_in_set() {
        return Ok(());
    }
    let project_dir = project_folder(&record.project)?;
    let set = crate::sync::session_set_of(&project_dir, Path::new(&record.folder))?;
    // One may have joined after the caller read the record.
    let saved = TranscriptStore::default_location()?.list_records()?.into_iter().find(|saved| saved.id == record.id);
    if saved.is_some_and(|saved| saved.repositories.len() > record.repositories.len()) {
        return Err("A repository was added to this session a moment ago. Resume the session again.".to_string());
    }
    let listed = |name: &String| record.repositories.iter().any(|repository| repository.name == *name);
    if let Some(other) = crate::sync::worktrees_in_set(&project_dir, &set)?.into_iter().find(|name| !listed(name)) {
        return Err(format!(
            "The session's folder holds a worktree of {} that is not part of this session. Save any work in {}, \
             remove it with git worktree remove, then resume the session. To add the repository again afterwards, first \
             delete or rename its branch {}.",
            crate::sync::shown_path(&other),
            set.join(&other).display(),
            crate::sync::shown_path(set_branch(record).unwrap_or("of this session"))
        ));
    }
    for repository in &record.repositories {
        let (worktree, main) = set_worktree(&project_dir, &set, &repository.name)?;
        if !repository_review(trust, worktree, main, Some(record.agent))?.trusted {
            return Err(format!(
                "Trust the folder '{}' before this session starts. Press Resume to review {}.",
                repository.folder, repository.name
            ));
        }
    }
    Ok(())
}

/// The trust of the main checkouts of `repositories`, which the user wants
/// to add to the session `session_id`. The user reviews the untrusted ones
/// before anything of them is put in the folder its agent works in.
#[tauri::command]
pub async fn agent_session_review_added(session_id: String, repositories: Vec<String>) -> Result<Vec<SetFolderTrust>, String> {
    let record = load_saved_record(&session_id).await?;
    blocking(move || review_added(&record, &repositories, &TrustStore::default_location()?)).await
}

fn review_added(record: &SessionRecord, names: &[String], trust: &TrustStore) -> Result<Vec<SetFolderTrust>, String> {
    addable_branch(record)?;
    let root = canonical(&project_folder(&record.project)?)?;
    names
        .iter()
        .map(|name| {
            let main = crate::core::project_repository(&root, Some(name))?;
            let trust = checkout_review(trust, &GitCheckout::Own(main), Some(record.agent))?;
            Ok(SetFolderTrust { repository: Some(name.clone()), trust })
        })
        .collect()
}

/// The branch new worktrees of `record`'s session go on, or why it cannot
/// take another repository.
fn addable_branch(record: &SessionRecord) -> Result<&str, String> {
    let branch = set_branch(record).ok_or("Only a session that runs in its own folder of worktrees can take another repository.")?;
    if record.archived {
        return Err("Unarchive the session before you add a repository to it.".to_string());
    }
    Ok(branch)
}

/// Add a worktree of each of `repositories` to the session `session_id`,
/// which must run in a set. `accepted` holds the reviews of their main
/// checkouts the user accepted ([`agent_session_review_added`]). The session
/// may be running: its agent finds them as folders beside the others, so an
/// untrusted repository is refused. Returns them with their trust. All are
/// added, or none.
#[tauri::command]
pub async fn agent_session_add_repositories(
    app: AppHandle,
    session_id: String,
    repositories: Vec<String>,
    accepted: Vec<ShownSetFolder>,
) -> Result<SessionSet, String> {
    let _adding = CHANGING.lock().await;
    let record = load_saved_record(&session_id).await?;
    let (project, handle, id) = (record.project.clone(), app.clone(), session_id.clone());
    let (mut added, entries) = blocking(move || {
        let running = || handle.state::<SessionRegistry>().is_running(&id);
        add_to_set(&record, &repositories, &accepted, &running, &TrustStore::default_location()?)
    })
    .await?;
    let event = SessionEvent::RepositoriesAdded { repositories: entries.clone() };
    // A running session keeps its own copy of the record, so the event
    // changes it there.
    if let Some(event) = app.state::<Hub>().record_if_live(&session_id, event) {
        if let Err(error) = change_saved_record(&session_id, move |record| record.with_added(&entries)).await {
            let created = added.created;
            return Err(blocking(move || Ok(undo_added(&TrustStore::default_location()?, &project, &created, error))).await?);
        }
        // The session has them now, so only its chat lacks a line.
        if let Err(e) = record_saved_event(&app, &session_id, event).await {
            added.created.warnings.push(format!("The repositories were added, but the chat could not say so: {}", e));
        }
    }
    super::agent_sessions::announce_sessions_changed(&app);
    Ok(added)
}

/// Remove the worktrees `created` that were just added to a set of
/// `project`, with their trust. Returns `error`, with what is left of them.
fn undo_added(trust: &TrustStore, project: &str, created: &CreatedSet, error: String) -> String {
    let mut left = match read_parsed(project) {
        Ok(project) => crate::sync::undo_added_repositories(&project, created),
        Err(e) => vec![format!("The new worktrees were kept: {}", e)],
    };
    for repository in &created.repositories {
        if let Err(e) = trust.forget(Path::new(&repository.folder)) {
            left.push(format!("Automatic could not forget the trust of {}: {}", repository.folder, e));
        }
    }
    with_left(error, left)
}

/// The work of [`agent_session_add_repositories`] up to saving the record.
/// `running` says whether the session's agent runs. A worktree can hold
/// other settings than its main checkout, whose files may be on another
/// branch. Such a one needs a review of its own, which a running agent
/// would not wait for, so then nothing is added.
fn add_to_set(
    record: &SessionRecord,
    names: &[String],
    accepted: &[ShownSetFolder],
    running: &dyn Fn() -> bool,
    trust: &TrustStore,
) -> Result<(SessionSet, Vec<SessionRepository>), String> {
    let branch = addable_branch(record)?;
    let project_dir = project_folder(&record.project)?;
    accept_added(record, names, accepted, trust)?;
    let created = crate::sync::add_to_session_set(&read_parsed(&record.project)?, Path::new(&record.folder), branch, names)?;
    let set = PathBuf::from(&created.folder);
    let added: Vec<&str> = names.iter().map(String::as_str).collect();
    let review = || {
        trust_matching(trust, &project_dir, &set, &added)?;
        let mut review = set_review(trust, &project_dir, &set, &added, Some(record.agent))?;
        // The set folder was reviewed when the session started.
        review.retain(|folder| folder.repository.is_some());
        match review.iter().find(|folder| !folder.trust.trusted) {
            Some(SetFolderTrust { repository: Some(name), .. }) if running() => Err(format!(
                "The new worktree of {} has other agent settings, git settings or git hooks than its main checkout, so you must review it before an agent works there. \
                 Stop the session, then add the repository again.",
                name
            )),
            _ => Ok(review),
        }
    };
    let review = review().map_err(|error| undo_added(trust, &record.project, &created, error))?;
    let entries = created
        .repositories
        .iter()
        .map(|made| {
            let worktree = Some((branch.to_string(), made.start_branch.clone()));
            repository_now(made.name.clone(), Path::new(&made.folder), worktree, &record.project)
        })
        .collect();
    Ok((SessionSet { created, trust: review }, entries))
}

/// Trust the main checkouts `accepted` names as the user was shown them,
/// then refuse unless every one of `names` is trusted as it is now.
fn accept_added(record: &SessionRecord, names: &[String], accepted: &[ShownSetFolder], trust: &TrustStore) -> Result<(), String> {
    let root = canonical(&project_folder(&record.project)?)?;
    let folders = accepted
        .iter()
        .map(|review| match &review.repository {
            Some(name) if names.contains(name) => Ok((crate::core::project_repository(&root, Some(name))?, &review.shown)),
            _ => Err("A review does not belong to a repository you are adding.".to_string()),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let folders: Vec<(&Path, &ShownFolder)> = folders.iter().map(|(folder, shown)| (folder.as_path(), *shown)).collect();
    accept(trust, &folders)?;
    let reviews = review_added(record, names, trust)?;
    match reviews.iter().find(|folder| !folder.trust.trusted).and_then(|folder| folder.repository.as_deref()) {
        Some(name) => Err(format!("Review {} before you add it to the session.", crate::sync::shown_path(name))),
        None => Ok(()),
    }
}

/// The branch every worktree of `record`'s set is on, if it runs in one.
pub(super) fn set_branch(record: &SessionRecord) -> Option<&str> {
    record.repositories.iter().find_map(|repository| repository.branch.as_deref())
}

/// Make the set of `record`'s session again, or the parts of it that are
/// gone, so the session can resume where it ran. Returns the events that
/// tell the user. As for a session with one worktree: a branch that is gone
/// starts again, a worktree comes back on the branch it was removed on, and
/// one whose settings add nothing to its trusted main checkout is trusted.
/// Otherwise the error asks for a review, and the next resume finds the
/// folders there. Blocks.
pub(super) fn restore_set(record: &mut SessionRecord) -> Result<Vec<SessionEvent>, String> {
    let Some(branch) = set_branch(record).map(str::to_string) else { return Ok(Vec::new()) };
    let (project, project_dir) = (read_parsed(&record.project)?, project_folder(&record.project)?);
    let (store, trust) = (TranscriptStore::default_location()?, TrustStore::default_location()?);
    let set = PathBuf::from(&record.folder);
    if worktree_gone(&set) {
        trust.forget(&set)?;
    }
    let made = crate::sync::restore_session_set_folder(&project, &set, &branch)
        .map_err(|e| format!("Could not make this session's folder again: {}", e))?;
    let mut events = Vec::new();
    if let Some(warnings) = made {
        trust.trust_matching_worktree(&project_dir, &set)?;
        events.extend(warnings.into_iter().map(|message| SessionEvent::LaunchNotice { message }));
    }
    let mut to_review = Vec::new();
    for repository in record.repositories.clone() {
        let mut view = record.for_repository(&repository);
        let (event, trusted) = match restore_repository(&mut view, &repository, &project, &project_dir, &store, &trust)? {
            Some(restored) => restored,
            None => continue,
        };
        if !trusted {
            to_review.push(format!("{}: {}", repository.name, review_needed(&event)));
        }
        *record = record.clone().with_repository(&repository.name, |saved| {
            saved.start_branch = view.worktree_start_branch.clone();
            saved.other_branch = view.worktree_other_branch.clone();
        });
        events.push(event.in_repository(Some(&repository.name)));
    }
    match to_review.is_empty() {
        true => Ok(events),
        false => Err(to_review.join(" ")),
    }
}

/// Restore the worktree of `repository`, which `view` is the session's view
/// of. Returns the event for the user and whether the worktree is trusted, or
/// `None` when it was there and needs no word.
fn restore_repository(
    view: &mut SessionRecord,
    repository: &SessionRepository,
    project: &Project,
    project_dir: &Path,
    store: &TranscriptStore,
    trust: &TrustStore,
) -> Result<Option<(SessionEvent, bool)>, String> {
    let (name, folder) = (&repository.name, PathBuf::from(&repository.folder));
    let Some(branch) = &repository.branch else { return Ok(None) };
    if !worktree_gone(&folder) {
        if crate::sync::lost_git_record(&folder) {
            return Err(format!(
                "{} is no longer a git worktree, so this session cannot start. Removing it may have stopped part way. \
                 Move or delete that folder, then resume the session, and Automatic makes the worktree again.",
                folder.display()
            ));
        }
        // Already trusted or not, that has not changed. The launch checks it.
        return Ok(other_branch_notice(view, &folder)?.map(|event| (event, true)));
    }
    trust.forget(&folder)?;
    let remember = |other: Option<&str>| remember_set_branch(store, &view.id, name, other);
    let restored = crate::sync::restore_session_worktree(project, &folder, branch, repository.other_branch.as_deref(), &remember)
        .map_err(|e| format!("Could not make this session's removed worktree of {} again: {}", name, e))?;
    let main = crate::core::project_repository(&canonical(project_dir)?, Some(name))?;
    let trusted = if restored.pull_request {
        trust.pull_request_worktree_trust(&folder)?.trusted
    } else {
        trust_if_matching(trust, &main, &folder)?
    };
    let recreated = restored.branch_recreated;
    let event = take_restored_worktree(view, restored);
    if recreated {
        // Saved now, since the new start holds even if the session does not
        // start.
        let start = view.worktree_start_branch.clone();
        store.update_record(&view.id, |saved| Some(saved.with_repository(name, |r| r.start_branch = start)))?;
    }
    Ok(Some((event, trusted)))
}

/// Save `other` as the branch the worktree of repository `name` in session
/// `id` is removed on, or clear it.
fn remember_set_branch(store: &TranscriptStore, id: &str, name: &str, other: Option<&str>) -> Result<(), String> {
    change_record_if_saved(store, id, |record| {
        record.with_repository(name, |repository| repository.other_branch = other.map(str::to_string))
    })
}

/// After archiving session `session_id`, remove the worktree of each of its
/// repositories that holds no work, with the checks and the setting that a
/// single worktree has, and then the set folder. A repository that holds
/// work is kept, and so is the set folder around it. Empty for a session
/// that runs in no set. Blocks.
pub(super) fn archive_set_cleanup(sessions: &SessionRegistry, session_id: &str) -> Vec<ArchiveCleanup> {
    let store = TranscriptStore::default_location();
    let record = match store.as_ref().map_err(String::clone).and_then(|store| store.load_record(session_id)) {
        Ok(record) => record,
        Err(e) => {
            // Nothing was removed, so nothing is lost. The archive stands.
            eprintln!("[automatic] could not read archived session {} to remove its folder: {}", session_id, e);
            return Vec::new();
        }
    };
    if !record.runs_in_set() || record.orchestrator_run.is_some() || record.orchestrator_id.is_some() {
        return Vec::new();
    }
    let setting = crate::core::read_settings().map(|s| s.agent_sessions_archive_removes_worktree);
    if setting == Ok(false) {
        return Vec::new();
    }
    let in_use = || folder_in_use_now(&record, sessions);
    let blocked = match setting {
        Err(e) => Some(crate::sync::SessionWorktreeRemoval::failed(format!("Could not read your settings: {}", e))),
        Ok(_) if in_use() => Some(crate::sync::SessionWorktreeRemoval::new(
            crate::sync::WorktreeRemoval::KeptInUse,
            crate::sync::BranchRemoval::KeptWithWorktree,
        )),
        Ok(_) => None,
    };
    let mut cleanups: Vec<ArchiveCleanup> = record
        .repositories
        .iter()
        .filter_map(|repository| {
            let branch = repository.branch.clone()?;
            let removal = blocked.clone().unwrap_or_else(|| {
                let remember = |other: Option<&str>| {
                    let store = TranscriptStore::default_location()?;
                    remember_set_branch(&store, &record.id, &repository.name, other)
                };
                remove_checkout_of(&record.for_repository(repository), &branch, None, &in_use, &remember)
                    .unwrap_or_else(crate::sync::SessionWorktreeRemoval::failed)
            });
            Some(ArchiveCleanup { repository: Some(repository.name.clone()), folder: repository.folder.clone(), branch_name: branch, removal })
        })
        .collect();
    let all_gone = record.repositories.iter().all(|r| std::fs::symlink_metadata(&r.folder).is_err());
    if blocked.is_none() && all_gone && !in_use() {
        if let (Some(problem), Some(last)) = (remove_set_folder(&record), cleanups.last_mut()) {
            last.removal.add_problem(problem);
        }
    }
    cleanups
}

/// Remove the set folder of `record`, whose worktrees are gone, and forget
/// its trust. Returns why it was kept, for the user.
fn remove_set_folder(record: &SessionRecord) -> Option<String> {
    let set = Path::new(&record.folder);
    let removed = read_parsed(&record.project).and_then(|project| crate::sync::remove_session_set_folder(&project, set));
    match removed {
        Ok(SetFolderRemoval::Removed) => TrustStore::default_location()
            .and_then(|trust| trust.forget(set))
            .err()
            .map(|e| format!("Automatic could not forget that you trusted the session's folder: {}", e)),
        Ok(SetFolderRemoval::Kept { files, count }) => {
            let more = if count > files.len() { format!(" and {} more", count - files.len()) } else { String::new() };
            Some(format!(
                "The session's folder {} was kept, because it holds files outside the repositories: {}{}.",
                set.display(),
                files.join(", "),
                more
            ))
        }
        Err(e) => Some(format!("The session's folder {} was not removed: {}", set.display(), e)),
    }
}

#[cfg(test)]
#[path = "session_sets_tests.rs"]
mod tests;
