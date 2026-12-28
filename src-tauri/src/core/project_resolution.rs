//! Which project an MCP tool call acts on.
//!
//! Stage 5 of the project identity plan
//! (`automatic-meta/general/plans/projects/project-identity.md`).
//!
//! `mcp-serve` works out a *current project* once at startup with
//! [`resolve_current_project`]. Tools that take a `project` argument then
//! call [`resolve_project_target`]: an explicit argument wins, and an
//! omitted one falls back to the current project.
//!
//! Sync writes the project `id` into each agent config's
//! `AUTOMATIC_PROJECT`. The id is committed, so it is right on every
//! machine and in every clone. Several checkouts can share an id (git
//! worktrees, a second clone), so the server's working directory picks
//! between them. Older builds wrote the project name there, and a
//! `local_key` is accepted too.
//!
//! Both resolvers are pure functions over the registry summaries. The only
//! I/O is in [`detect_current_project`], which reads the environment, the
//! working directory and the registry.

use std::path::{Component, Path, PathBuf};

use super::*;

/// The project a `mcp-serve` process defaults to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CurrentProject {
    /// Nothing identified a project. Tools need an explicit `project`.
    #[default]
    None,
    /// One checkout.
    Checkout(ProjectSummary),
    /// A project `id` with several checkouts, none of which contains the
    /// working directory. Memory and feature tools can still use the id.
    /// Tools that act on one checkout need an explicit `project`.
    Project {
        id: String,
        checkouts: Vec<ProjectSummary>,
    },
}

impl CurrentProject {
    /// Whether `summary` is the current project, or one of its checkouts
    /// when the checkout is not known.
    pub fn includes(&self, summary: &ProjectSummary) -> bool {
        match self {
            CurrentProject::None => false,
            CurrentProject::Checkout(current) => same_checkout(current, summary),
            CurrentProject::Project { id, .. } => !id.is_empty() && summary.id == *id,
        }
    }

    /// One line for the startup log.
    pub fn describe(&self) -> String {
        match self {
            CurrentProject::None => "none".to_string(),
            CurrentProject::Checkout(s) => format!("{}", CandidateLine(s)),
            CurrentProject::Project { id, checkouts } => format!(
                "project id {} with {} checkouts, none containing the working directory",
                id,
                checkouts.len()
            ),
        }
    }
}

/// What a tool call acts on after resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectTarget {
    /// One checkout.
    Checkout(ProjectSummary),
    /// Every checkout of one project `id`. Enough for id-keyed stores
    /// (memory, features). Not enough for a tool that reads or writes one
    /// checkout's configuration.
    Project {
        id: String,
        checkouts: Vec<ProjectSummary>,
    },
}

impl ProjectTarget {
    /// The single checkout this target names, or an error listing every
    /// candidate so the agent can pass one `local_key`.
    pub fn into_checkout(self) -> Result<ProjectSummary, String> {
        match self {
            ProjectTarget::Checkout(summary) => Ok(summary),
            ProjectTarget::Project { id, checkouts } => Err(format!(
                "Project id '{}' has {} checkouts on this machine, and the working directory \
                 is in none of them. Pass `project` with the local_key of the one you mean:\n{}",
                id,
                checkouts.len(),
                candidate_lines(&checkouts)
            )),
        }
    }

    /// A checkout to read project settings from. For a project with
    /// several checkouts this is the first in registry order, which is the
    /// choice `project_store_keys` makes for an `id`.
    pub fn representative(&self) -> &ProjectSummary {
        match self {
            ProjectTarget::Checkout(summary) => summary,
            // `resolve_project_target` never builds an empty list.
            ProjectTarget::Project { checkouts, .. } => &checkouts[0],
        }
    }

    /// Keys for the per-project stores. For a project with several
    /// checkouts, `id` is shared and `name`/`local_key` come from
    /// [`ProjectTarget::representative`].
    pub fn store_keys(&self) -> ProjectStoreKeys {
        ProjectStoreKeys::of_summary(self.representative())
    }
}

/// The identifier to pass to registry functions (`read_project`,
/// `save_project`) for one checkout: its `local_key`, or its name while it
/// has no key. A `local_key` stays unique when names repeat.
pub fn checkout_ident(summary: &ProjectSummary) -> &str {
    if summary.local_key.is_empty() {
        &summary.name
    } else {
        &summary.local_key
    }
}

/// Work out the current project of a `mcp-serve` process.
///
/// - `env_value` is `AUTOMATIC_PROJECT`. It is tried as a project `id`,
///   then a `local_key`, then a name (legacy configs hold the name).
/// - `cwd` is the process working directory, already canonicalised. It
///   picks between checkouts that share an id or a name. When
///   `env_value` is unset, empty or matches nothing, the deepest
///   registered directory containing `cwd` is used.
/// - `canonical` turns a registered directory into the form `cwd` is in.
///   Pass the identity in tests.
pub fn resolve_current_project<F>(
    env_value: Option<&str>,
    cwd: Option<&Path>,
    summaries: &[ProjectSummary],
    canonical: F,
) -> CurrentProject
where
    F: Fn(&str) -> PathBuf,
{
    if let Some(value) = env_value.map(str::trim).filter(|v| !v.is_empty()) {
        if let Some(found) = resolve_env_value(value, cwd, summaries, &canonical) {
            return found;
        }
    }
    match cwd.and_then(|cwd| deepest_containing(cwd, summaries.iter(), &canonical)) {
        Some(summary) => CurrentProject::Checkout(summary.clone()),
        None => CurrentProject::None,
    }
}

fn resolve_env_value<F>(
    value: &str,
    cwd: Option<&Path>,
    summaries: &[ProjectSummary],
    canonical: &F,
) -> Option<CurrentProject>
where
    F: Fn(&str) -> PathBuf,
{
    let by_id: Vec<&ProjectSummary> = summaries.iter().filter(|s| s.id == value).collect();
    if !by_id.is_empty() {
        return Some(pick_checkout(value, &by_id, cwd, canonical));
    }
    if let Some(summary) = summaries.iter().find(|s| s.local_key == value) {
        return Some(CurrentProject::Checkout(summary.clone()));
    }
    let named: Vec<&ProjectSummary> = summaries
        .iter()
        .filter(|s| same_project_name(&s.name, value))
        .collect();
    match named.as_slice() {
        [] => None,
        [only] => Some(CurrentProject::Checkout((*only).clone())),
        many => match shared_id(many) {
            Some(id) => Some(pick_checkout(id, many, cwd, canonical)),
            // Different projects share the name. Only the working directory
            // can tell them apart; without it there is no safe default.
            None => Some(
                cwd.and_then(|cwd| deepest_containing(cwd, many.iter().copied(), canonical))
                    .map_or(CurrentProject::None, |s| CurrentProject::Checkout(s.clone())),
            ),
        },
    }
}

/// One checkout of `id` from `checkouts` (never empty): the only one, or
/// the one containing `cwd`, or the whole project when neither applies.
fn pick_checkout<F>(
    id: &str,
    checkouts: &[&ProjectSummary],
    cwd: Option<&Path>,
    canonical: &F,
) -> CurrentProject
where
    F: Fn(&str) -> PathBuf,
{
    if let [only] = checkouts {
        return CurrentProject::Checkout((*only).clone());
    }
    match cwd.and_then(|cwd| deepest_containing(cwd, checkouts.iter().copied(), canonical)) {
        Some(summary) => CurrentProject::Checkout(summary.clone()),
        None => CurrentProject::Project {
            id: id.to_string(),
            checkouts: checkouts.iter().map(|s| (*s).clone()).collect(),
        },
    }
}

/// The checkout a tool may read for: the deepest registered folder containing
/// `folder`, the server's working directory. `AUTOMATIC_PROJECT` plays no part,
/// because a repository commits it in `.mcp.json`, and neither does a tool's
/// `project` argument, because the agent chooses it. A repository nested inside
/// the registered folder is its own project, so a boundary between the two
/// gives no reading checkout.
pub fn resolve_reading_checkout<F>(
    folder: Option<&Path>,
    summaries: &[ProjectSummary],
    canonical: F,
) -> Option<ProjectSummary>
where
    F: Fn(&str) -> PathBuf,
{
    let folder = folder?;
    deepest_containing(folder, summaries.iter(), &canonical)
        .filter(|summary| !repository_boundary_between(folder, &canonical(&summary.directory)))
        .cloned()
}

/// Where Automatic creates worktrees for agent sessions, relative to the
/// project folder.
pub(crate) const SESSION_WORKTREE_DIR: &str = ".automatic/worktrees";

/// Whether a folder from `folder` up to, but not including, `root` starts
/// another repository. `root`'s own linked worktrees do not count, and
/// neither do session worktrees of the repositories inside `root` (see
/// [`is_nested_session_worktree`]).
fn repository_boundary_between(folder: &Path, root: &Path) -> bool {
    let common = git_common_dir(root);
    folder
        .ancestors()
        .take_while(|dir| *dir != root)
        .any(|dir| starts_a_repository(dir, root, common.as_deref()))
}

/// Whether `dir` holds a `.git` or an `.automatic.json` of its own. Anything
/// that cannot be checked counts. A worktree of `common` carries the project's
/// committed `.automatic.json`, so it is settled by its `.git` file alone. A
/// session worktree of a repository nested in `root` belongs to `root`'s
/// project unless its branch commits an `.automatic.json`, which makes that
/// repository a project of its own.
fn starts_a_repository(dir: &Path, root: &Path, common: Option<&Path>) -> bool {
    let absent = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    match std::fs::symlink_metadata(dir.join(".git")) {
        Ok(meta) if meta.is_file() => {
            if is_linked_worktree(dir, common) {
                return false;
            }
            if !is_nested_session_worktree(root, dir) && !is_session_set_worktree(root, dir) {
                return true;
            }
        }
        Ok(_) => return true,
        Err(e) if absent(&e) => {}
        Err(_) => return true,
    }
    !matches!(std::fs::symlink_metadata(dir.join(".automatic.json")), Err(e) if absent(&e))
}

/// The git repositories directly inside `project_dir`, for a project folder
/// that holds several repositories but is not one itself. Each is a real
/// folder (not a link) with a `.git` folder of its own, so it is a main
/// checkout. Hidden folders are skipped. Sorted by path. Empty when the
/// folder cannot be read.
pub(crate) fn nested_repositories(project_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(project_dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .filter(|dir| is_main_checkout(dir))
        .collect();
    found.sort();
    found
}

/// The folder names of [`nested_repositories`], sorted. A name that is not
/// valid text is left out, since no command could name it.
pub(crate) fn nested_repository_names(project_dir: &Path) -> Vec<String> {
    nested_repositories(project_dir).iter().filter_map(|dir| dir.file_name()?.to_str().map(str::to_string)).collect()
}

/// The folder git commands run in for a project at `project_dir`: the
/// folder itself, or with `repository` the repository of that name directly
/// inside it. The name is matched against [`nested_repositories`], so it
/// cannot name a path, a link or a folder that is not a repository.
pub(crate) fn project_repository(project_dir: &Path, repository: Option<&str>) -> Result<PathBuf, String> {
    let Some(name) = repository else {
        return Ok(project_dir.to_path_buf());
    };
    if is_main_checkout(project_dir) {
        return Err(format!("{} is a git repository itself, so no repository inside it can be chosen.", project_dir.display()));
    }
    nested_repositories(project_dir)
        .into_iter()
        .find(|dir| dir.file_name().and_then(|n| n.to_str()) == Some(name))
        .ok_or_else(|| format!("{:?} is not a git repository in {}.", name, project_dir.display()))
}

/// Whether `dir` is a real folder with a real `.git` folder in it.
fn is_main_checkout(dir: &Path) -> bool {
    let real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    real_dir(dir) && real_dir(&dir.join(".git"))
}

/// Whether `dir` is a session worktree Automatic made for a repository
/// nested in the project folder `root`: a linked worktree at
/// `<root>/.automatic/worktrees/<repo>/<name>` of the main checkout
/// `<root>/<repo>`, which git's own record confirms. `root` and `dir` must
/// be canonical paths.
pub(crate) fn is_nested_session_worktree(root: &Path, dir: &Path) -> bool {
    let Some(repo_folder) = dir.parent() else {
        return false;
    };
    if repo_folder.parent() != Some(root.join(SESSION_WORKTREE_DIR).as_path()) {
        return false;
    }
    repo_folder.file_name().is_some_and(|repo| is_worktree_of_nested(root, repo, dir))
}

/// The folder below [`SESSION_WORKTREE_DIR`] that holds session sets. It
/// starts with a dot, and a hidden folder is never a nested repository, so
/// it cannot take a repository's place.
pub(crate) const SESSION_SETS: &str = ".sets";

/// Whether `dir` is a worktree in a session set of the project folder
/// `root`: a linked worktree at
/// `<root>/.automatic/worktrees/.sets/<set>/<repo>` of the main checkout
/// `<root>/<repo>`, which git's own record confirms. `root` and `dir` must
/// be canonical paths.
pub(crate) fn is_session_set_worktree(root: &Path, dir: &Path) -> bool {
    let (Some(set), Some(repo)) = (dir.parent(), dir.file_name()) else {
        return false;
    };
    is_session_set_folder(root, set) && is_worktree_of_nested(root, repo, dir)
}

/// Whether `set` is where a session set of the project folder `root` goes:
/// `<root>/.automatic/worktrees/.sets/<name>`. Compares paths only.
pub(crate) fn is_session_set_folder(root: &Path, set: &Path) -> bool {
    set.parent() == Some(root.join(SESSION_WORKTREE_DIR).join(SESSION_SETS).as_path())
}

/// Whether `dir` is a linked worktree of the main checkout `<root>/<repo>`.
fn is_worktree_of_nested(root: &Path, repo: &std::ffi::OsStr, dir: &Path) -> bool {
    let main = root.join(repo);
    if repo.to_string_lossy().starts_with('.') || !is_main_checkout(&main) {
        return false;
    }
    let Ok(common) = std::fs::canonicalize(main.join(".git")) else {
        return false;
    };
    is_linked_worktree(dir, Some(&common))
}

/// The main checkout the session worktree at `worktree` was made from, for
/// the project folder `project_dir`: a repository directly inside it when
/// the folder is not one itself and `worktree` is at
/// `.automatic/worktrees/<repo>/<name>` or, in a session set, at
/// `.automatic/worktrees/.sets/<set>/<repo>`, else `project_dir`.
///
/// `worktree` is the folder Automatic recorded. The answer comes from that
/// path and never from the worktree's `.git` file, which an agent can
/// rewrite, so it also works once the worktree is gone. It does not prove
/// the folder is still a worktree of that repository: check that with git
/// before relying on it.
pub(crate) fn session_main_checkout(project_dir: &Path, worktree: &Path) -> PathBuf {
    nested_session_main_checkout(project_dir, worktree).unwrap_or_else(|| project_dir.to_path_buf())
}

/// The nested repository of [`session_main_checkout`], when there is one.
fn nested_session_main_checkout(project_dir: &Path, worktree: &Path) -> Option<PathBuf> {
    if is_main_checkout(project_dir) {
        return None;
    }
    // The record holds a canonical path, and the registry may not.
    let relative = worktree.strip_prefix(project_dir).ok().map(Path::to_path_buf).or_else(|| {
        let root = std::fs::canonicalize(project_dir).ok()?;
        worktree.strip_prefix(root).ok().map(Path::to_path_buf)
    })?;
    let mut parts = relative.strip_prefix(SESSION_WORKTREE_DIR).ok()?.components();
    let repo = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Component::Normal(repo)), Some(Component::Normal(_)), None, None) => repo,
        (Some(Component::Normal(sets)), Some(Component::Normal(_)), Some(Component::Normal(repo)), None) if sets == SESSION_SETS => repo,
        _ => return None,
    };
    let main = project_dir.join(repo);
    (!repo.to_string_lossy().starts_with('.') && is_main_checkout(&main)).then_some(main)
}

/// The folder a `.git` file in `dir` points at.
fn linked_git_dir(dir: &Path) -> Option<PathBuf> {
    let raw = std::fs::read_to_string(dir.join(".git")).ok()?;
    let target = raw.trim().strip_prefix("gitdir:")?.trim();
    std::fs::canonicalize(dir.join(target)).ok()
}

/// The `.git` folder shared by `root` and its linked worktrees. `root` may be
/// a linked worktree itself.
pub(crate) fn git_common_dir(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if dot_git.is_dir() {
        return std::fs::canonicalize(dot_git).ok();
    }
    let git_dir = linked_git_dir(root)?;
    let common = std::fs::read_to_string(git_dir.join("commondir")).ok()?;
    std::fs::canonicalize(git_dir.join(common.trim())).ok()
}

/// Whether `dir` is a linked worktree of `common`: its `.git` file points into
/// `common/worktrees`, and git's record there points back at it. A `.git` file
/// alone proves nothing, because anything that can write a folder can write one.
pub(crate) fn is_linked_worktree(dir: &Path, common: Option<&Path>) -> bool {
    let (Some(common), Some(git_dir)) = (common, linked_git_dir(dir)) else {
        return false;
    };
    if !git_dir.starts_with(common.join("worktrees")) {
        return false;
    }
    // Git can write the record relative to its own folder.
    let recorded = std::fs::read_to_string(git_dir.join("gitdir"))
        .ok()
        .and_then(|path| std::fs::canonicalize(git_dir.join(path.trim())).ok());
    recorded.is_some() && recorded == std::fs::canonicalize(dir.join(".git")).ok()
}

/// The checkout a tool may read for, given the client's `roots`. A working
/// directory inside a registered folder decides alone, and one stopped by a
/// repository boundary is refused. An unknown working directory is refused.
/// Roots count only for a directory inside no registered folder, and then
/// every root must resolve to the same checkout: one that does not refuses the
/// whole list, because nothing here can tell which root is the real one.
pub fn choose_reading_checkout<F>(
    folder: Option<&Path>,
    roots: &[PathBuf],
    summaries: &[ProjectSummary],
    canonical: F,
) -> Option<ProjectSummary>
where
    F: Fn(&str) -> PathBuf,
{
    if !roots_can_decide(folder, summaries, &canonical) {
        return resolve_reading_checkout(folder, summaries, &canonical);
    }
    let mut chosen: Option<ProjectSummary> = None;
    for root in roots {
        let found = resolve_reading_checkout(Some(root), summaries, &canonical)?;
        match &chosen {
            Some(existing) if !same_checkout(existing, &found) => return None,
            _ => chosen = Some(found),
        }
    }
    chosen
}

fn roots_can_decide<F>(folder: Option<&Path>, summaries: &[ProjectSummary], canonical: &F) -> bool
where
    F: Fn(&str) -> PathBuf,
{
    folder.is_some_and(|cwd| deepest_containing(cwd, summaries.iter(), canonical).is_none())
}

/// Whether the client's roots could decide the reading checkout. When they
/// cannot, there is no reason to ask for them.
pub fn reading_needs_roots(folder: Option<&Path>, summaries: &[ProjectSummary]) -> bool {
    roots_can_decide(folder, summaries, &canonical_or_raw)
}

/// [`choose_reading_checkout`] against registered directories on disk.
pub fn reading_checkout_with_roots(
    folder: Option<&Path>,
    roots: &[PathBuf],
    summaries: &[ProjectSummary],
) -> Option<ProjectSummary> {
    choose_reading_checkout(folder, roots, summaries, canonical_or_raw)
}

/// The canonical folder a `file:` root names. Any other URI, a malformed one,
/// a remote host, or a path that does not exist gives `None`. `Url` percent-decodes the path.
pub fn file_root_path(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "file" || !matches!(url.host_str(), None | Some("" | "localhost")) {
        return None;
    }
    std::fs::canonicalize(url.to_file_path().ok()?).ok()
}

/// [`resolve_reading_checkout`] against registered directories on disk.
pub fn reading_checkout_of(
    folder: Option<&Path>,
    summaries: &[ProjectSummary],
) -> Option<ProjectSummary> {
    resolve_reading_checkout(folder, summaries, canonical_or_raw)
}

/// The canonical working directory, which `reading_checkout_of` resolves on
/// each call so that a folder registered after startup is seen.
pub fn detect_reading_folder() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    Some(std::fs::canonicalize(&cwd).unwrap_or(cwd))
}

/// The candidate whose directory contains `cwd` with the most path
/// components. `Path::starts_with` compares whole components, so `/a/web`
/// does not contain `/a/website`. The first candidate wins a tie.
fn deepest_containing<'a, F>(
    cwd: &Path,
    candidates: impl Iterator<Item = &'a ProjectSummary>,
    canonical: &F,
) -> Option<&'a ProjectSummary>
where
    F: Fn(&str) -> PathBuf,
{
    let mut best: Option<(usize, &ProjectSummary)> = None;
    for summary in candidates {
        if summary.directory.is_empty() {
            continue;
        }
        let dir = canonical(&summary.directory);
        if !cwd.starts_with(&dir) {
            continue;
        }
        let depth = dir.components().count();
        if best.is_none_or(|(best_depth, _)| depth > best_depth) {
            best = Some((depth, summary));
        }
    }
    best.map(|(_, summary)| summary)
}

/// The `id` every summary carries, when they all carry the same non-empty
/// one.
fn shared_id<'a>(summaries: &[&'a ProjectSummary]) -> Option<&'a str> {
    let first = summaries.first()?.id.as_str();
    (!first.is_empty() && summaries.iter().all(|s| s.id == first)).then_some(first)
}

fn same_checkout(a: &ProjectSummary, b: &ProjectSummary) -> bool {
    if a.local_key.is_empty() || b.local_key.is_empty() {
        a.name == b.name && a.directory == b.directory
    } else {
        a.local_key == b.local_key
    }
}

/// Resolve a tool's `project` argument.
///
/// An explicit value is matched as a `local_key`, then a name (ignoring
/// case), then a project `id`. An omitted or blank value uses `current`.
/// A name or id shared by several checkouts of one project resolves to the
/// current checkout when it is one of them, else to the whole project.
/// A name shared by different projects is an error listing each one.
pub fn resolve_project_target(
    explicit: Option<&str>,
    current: &CurrentProject,
    summaries: &[ProjectSummary],
) -> Result<ProjectTarget, String> {
    if let Some(ident) = explicit.map(str::trim).filter(|v| !v.is_empty()) {
        return resolve_ident(ident, current, summaries)?
            .ok_or_else(|| unknown_project_error(ident, summaries));
    }
    let ident = match current {
        CurrentProject::None => return Err(NO_CURRENT_PROJECT.to_string()),
        CurrentProject::Checkout(summary) => checkout_ident(summary),
        CurrentProject::Project { id, .. } => id.as_str(),
    };
    // The registry is read again on every call, so a rename or a removed
    // checkout since startup is picked up here.
    resolve_ident(ident, current, summaries)?.ok_or_else(|| {
        format!(
            "The current project ({}) is no longer registered in Automatic. Pass `project`, \
             and call automatic_list_projects to see the registered projects.",
            current.describe()
        )
    })
}

const NO_CURRENT_PROJECT: &str = "No current project: Automatic could not tell which project \
     this agent is working in. Pass `project` (a name, local_key or id). Call \
     automatic_list_projects to see the registered projects.";

fn resolve_ident(
    ident: &str,
    current: &CurrentProject,
    summaries: &[ProjectSummary],
) -> Result<Option<ProjectTarget>, String> {
    if let Some(summary) = summaries.iter().find(|s| s.local_key == ident) {
        return Ok(Some(ProjectTarget::Checkout(summary.clone())));
    }
    let named: Vec<&ProjectSummary> = summaries
        .iter()
        .filter(|s| same_project_name(&s.name, ident))
        .collect();
    match named.as_slice() {
        [] => {}
        [only] => return Ok(Some(ProjectTarget::Checkout((*only).clone()))),
        many => {
            return match shared_id(many) {
                Some(id) => Ok(Some(target_for_checkouts(id, many, current))),
                None => Err(ambiguous_name_error(
                    ident,
                    &many.iter().map(|s| (*s).clone()).collect::<Vec<_>>(),
                )),
            }
        }
    }
    let by_id: Vec<&ProjectSummary> = summaries.iter().filter(|s| s.id == ident).collect();
    if by_id.is_empty() {
        return Ok(None);
    }
    Ok(Some(target_for_checkouts(ident, &by_id, current)))
}

fn target_for_checkouts(
    id: &str,
    checkouts: &[&ProjectSummary],
    current: &CurrentProject,
) -> ProjectTarget {
    if let [only] = checkouts {
        return ProjectTarget::Checkout((*only).clone());
    }
    if let CurrentProject::Checkout(current) = current {
        if let Some(found) = checkouts.iter().find(|s| same_checkout(current, s)) {
            return ProjectTarget::Checkout((*found).clone());
        }
    }
    ProjectTarget::Project {
        id: id.to_string(),
        checkouts: checkouts.iter().map(|s| (*s).clone()).collect(),
    }
}

fn unknown_project_error(ident: &str, summaries: &[ProjectSummary]) -> String {
    let mut names: Vec<&str> = summaries.iter().map(|s| s.name.as_str()).collect();
    names.dedup();
    let list = if names.is_empty() {
        "no projects registered yet".to_string()
    } else {
        names.join(", ")
    };
    format!(
        "Unknown project '{}'. Valid project names are: {}. \
         Call automatic_list_projects to confirm the correct name before retrying.",
        ident, list
    )
}

/// The error for a name that several different projects share. Lists each
/// candidate as `name — directory (local_key)` so the caller can name the
/// one it means by its `local_key`. Shared by every by-name lookup: the
/// registry resolver, the store-key resolver and MCP tool arguments.
pub(crate) fn ambiguous_name_error(name: &str, candidates: &[ProjectSummary]) -> String {
    format!(
        "More than one project is named '{}'. Use the local_key of the one you mean:\n{}",
        name,
        candidate_lines(candidates)
    )
}

/// One candidate per line: `name — directory (local_key)`.
fn candidate_lines(summaries: &[ProjectSummary]) -> String {
    summaries
        .iter()
        .map(|s| format!("- {}", CandidateLine(s)))
        .collect::<Vec<_>>()
        .join("\n")
}

struct CandidateLine<'a>(&'a ProjectSummary);

impl std::fmt::Display for CandidateLine<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.0;
        let directory = if s.directory.is_empty() {
            "no folder"
        } else {
            s.directory.as_str()
        };
        let key = if s.local_key.is_empty() {
            "no local_key"
        } else {
            s.local_key.as_str()
        };
        write!(f, "{} — {} ({})", s.name, directory, key)
    }
}

/// A registered directory in canonical form, or as written when it cannot
/// be canonicalised (it was moved or deleted).
fn canonical_or_raw(directory: &str) -> PathBuf {
    std::fs::canonicalize(directory).unwrap_or_else(|_| PathBuf::from(directory))
}

/// Read `AUTOMATIC_PROJECT`, the working directory and the registry, and
/// resolve the current project. Logs the result to stderr: stdout carries
/// the MCP protocol.
pub fn detect_current_project() -> CurrentProject {
    let env_value = std::env::var("AUTOMATIC_PROJECT").ok();
    let cwd = std::env::current_dir()
        .ok()
        .map(|dir| std::fs::canonicalize(&dir).unwrap_or(dir));
    let summaries = match get_project_summaries() {
        Ok(summaries) => summaries,
        Err(e) => {
            eprintln!(
                "[automatic] mcp-serve: could not read the project registry, so there is no \
                 current project: {}",
                e
            );
            return CurrentProject::None;
        }
    };
    let current =
        resolve_current_project(env_value.as_deref(), cwd.as_deref(), &summaries, canonical_or_raw);
    eprintln!(
        "[automatic] mcp-serve: current project: {} (AUTOMATIC_PROJECT={:?}, cwd={})",
        current.describe(),
        env_value.unwrap_or_default(),
        cwd.map_or_else(|| "unknown".to_string(), |d| d.display().to_string())
    );
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID_A: &str = "11111111-1111-4111-8111-111111111111";
    const ID_B: &str = "22222222-2222-4222-8222-222222222222";
    const KEY_A1: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const KEY_A2: &str = "aaaaaaaa-0000-4000-8000-000000000002";
    const KEY_B: &str = "bbbbbbbb-0000-4000-8000-000000000001";

    fn summary(name: &str, id: &str, local_key: &str, directory: &str) -> ProjectSummary {
        ProjectSummary {
            local_key: local_key.into(),
            id: id.into(),
            name: name.into(),
            directory: directory.into(),
            read_only: false,
            archived: false,
            awaiting_confirmation: false,
        }
    }

    /// `site` has two checkouts (a main folder and a worktree); `api` has one.
    fn registry() -> Vec<ProjectSummary> {
        vec![
            summary("api", ID_B, KEY_B, "/work/api"),
            summary("site", ID_A, KEY_A1, "/work/site"),
            summary("site-wt", ID_A, KEY_A2, "/work/trees/site-wt"),
        ]
    }

    fn identity(dir: &str) -> PathBuf {
        PathBuf::from(dir)
    }

    fn current(env: Option<&str>, cwd: Option<&str>) -> CurrentProject {
        resolve_current_project(env, cwd.map(Path::new), &registry(), identity)
    }

    fn checkout_key(current: &CurrentProject) -> Option<&str> {
        match current {
            CurrentProject::Checkout(s) => Some(s.local_key.as_str()),
            _ => None,
        }
    }

    fn reading(cwd: Option<&str>) -> Option<String> {
        resolve_reading_checkout(cwd.map(Path::new), &registry(), identity)
            .map(|summary| summary.local_key)
    }

    fn chosen(cwd: Option<&str>, roots: &[&str]) -> Option<String> {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        choose_reading_checkout(cwd.map(Path::new), &roots, &registry(), identity)
            .map(|summary| summary.local_key)
    }

    #[test]
    fn the_working_directory_wins_over_a_root() {
        assert_eq!(chosen(Some("/work/api"), &["/work/site"]).as_deref(), Some(KEY_B));
    }

    #[test]
    fn a_root_inside_a_checkout_chooses_it() {
        assert_eq!(chosen(Some("/elsewhere"), &["/work/site/src"]).as_deref(), Some(KEY_A1));
        assert_eq!(chosen(None, &["/work/api"]), None, "an unknown cwd refuses");
    }

    #[test]
    fn roots_in_two_checkouts_choose_neither() {
        assert_eq!(chosen(Some("/elsewhere"), &["/work/site", "/work/api"]), None);
        assert_eq!(chosen(Some("/elsewhere"), &["/work/site", "/work/trees/site-wt"]), None);
    }

    #[test]
    fn a_root_that_resolves_nowhere_refuses_the_list() {
        assert_eq!(chosen(Some("/elsewhere"), &["/nowhere", "/work/api"]), None);
        assert_eq!(chosen(Some("/elsewhere"), &["/work/api", "/nowhere"]), None);
        assert_eq!(chosen(Some("/elsewhere"), &["/work/api", "/work/api/src"]).as_deref(), Some(KEY_B));
        assert_eq!(chosen(Some("/elsewhere"), &[]), None);
    }

    #[test]
    fn a_root_in_a_nested_repository_chooses_nothing() {
        let (_tmp, root, _worktree) = repository_with_worktree();
        let cloned = root.join("vendor/clone");
        std::fs::create_dir_all(cloned.join(".git")).expect("mkdir");
        let registered = [summary("app", ID_A, KEY_A1, root.to_str().unwrap())];
        let elsewhere = Path::new("/elsewhere");
        let chosen = choose_reading_checkout(Some(elsewhere), &[cloned], &registered, identity);
        assert_eq!(chosen, None);
    }

    #[test]
    fn a_nested_working_directory_refuses_and_no_root_lifts_it() {
        let (_tmp, root, _worktree) = repository_with_worktree();
        let cloned = root.join("vendor/clone");
        std::fs::create_dir_all(cloned.join(".git")).expect("mkdir");
        let registered = [summary("app", ID_A, KEY_A1, root.to_str().unwrap())];

        let chosen = choose_reading_checkout(Some(&cloned), std::slice::from_ref(&root), &registered, identity);
        assert_eq!(chosen, None);

        let elsewhere = Path::new("/elsewhere");
        assert!(choose_reading_checkout(Some(elsewhere), &[root], &registered, identity).is_some());
    }

    #[test]
    fn only_a_well_formed_file_uri_names_a_root() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = std::fs::canonicalize(tmp.path()).expect("canonical").join("with space");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let uri = url::Url::from_directory_path(&dir).expect("uri").to_string();
        assert!(uri.contains("%20"), "{uri}");
        assert_eq!(file_root_path(&uri), Some(dir.clone()));

        assert_eq!(file_root_path("https://example.com/repo"), None);
        assert_eq!(file_root_path("not a uri"), None);
        assert_eq!(file_root_path("file://remote.example/repo"), None);
        assert_eq!(file_root_path(&format!("file://127.0.0.1{}", dir.display()).replace(' ', "%20")), None);
        let local = format!("file://localhost{}", dir.display()).replace(' ', "%20");
        assert_eq!(file_root_path(&local), Some(dir.clone()));
        assert_eq!(file_root_path(&format!("file://{}/gone", dir.display())), None);
    }

    #[test]
    fn the_reading_checkout_comes_from_the_folder_alone() {
        assert_eq!(reading(Some("/work/site/src")).as_deref(), Some(KEY_A1));
        assert_eq!(reading(Some("/unregistered")), None);
        assert_eq!(reading(None), None);
    }

    /// A registered folder with a real `.git` folder, and a worktree of it at
    /// `.claude/worktrees/wt` that carries the committed `.automatic.json`.
    fn repository_with_worktree() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(tmp.path()).expect("canonical");
        let worktree = root.join(".claude/worktrees/wt");
        let git_dir = root.join(".git/worktrees/wt");
        std::fs::create_dir_all(worktree.join("src")).expect("mkdir");
        std::fs::create_dir_all(&git_dir).expect("mkdir");
        std::fs::write(worktree.join(".automatic.json"), "{}").expect("config");
        std::fs::write(worktree.join(".git"), format!("gitdir: {}\n", git_dir.display()))
            .expect("link");
        std::fs::write(git_dir.join("gitdir"), format!("{}\n", worktree.join(".git").display()))
            .expect("record");
        (tmp, root, worktree)
    }

    fn reads_as_root(root: &Path, folder: &Path) -> bool {
        let registered = [summary("app", ID_A, KEY_A1, root.to_str().unwrap())];
        resolve_reading_checkout(Some(folder), &registered, identity).is_some()
    }

    #[test]
    fn the_parents_own_worktree_reads_as_the_parent() {
        let (_tmp, root, worktree) = repository_with_worktree();
        assert!(reads_as_root(&root, &root));
        assert!(reads_as_root(&root, &worktree));
        assert!(reads_as_root(&root, &worktree.join("src")));
    }

    #[test]
    fn a_nested_repository_is_not_read_as_the_parent() {
        let (_tmp, root, _worktree) = repository_with_worktree();

        let cloned = root.join("vendor/clone");
        std::fs::create_dir_all(cloned.join(".git")).expect("mkdir");
        std::fs::create_dir_all(cloned.join("src")).expect("mkdir");
        assert!(!reads_as_root(&root, &cloned));
        assert!(!reads_as_root(&root, &cloned.join("src")));

        let config_only = root.join("vendor/config");
        std::fs::create_dir_all(&config_only).expect("mkdir");
        std::fs::write(config_only.join(".automatic.json"), "{}").expect("config");
        assert!(!reads_as_root(&root, &config_only));

        assert!(reads_as_root(&root, &root.join("vendor")), "a plain folder is part of the parent");
    }

    #[test]
    fn a_git_file_must_be_a_worktree_git_knows() {
        let (_tmp, root, worktree) = repository_with_worktree();

        // Points into the parent, with no record pointing back.
        let forged = root.join("forged");
        std::fs::create_dir_all(&forged).expect("mkdir");
        std::fs::write(
            forged.join(".git"),
            format!("gitdir: {}\n", root.join(".git/worktrees/wt").display()),
        )
        .expect("link");
        assert!(!reads_as_root(&root, &forged));

        // A submodule's `.git` file points elsewhere in the parent's `.git`.
        let module_dir = root.join(".git/modules/lib");
        std::fs::create_dir_all(&module_dir).expect("mkdir");
        let submodule = root.join("lib");
        std::fs::create_dir_all(&submodule).expect("mkdir");
        std::fs::write(submodule.join(".git"), format!("gitdir: {}\n", module_dir.display()))
            .expect("link");
        assert!(!reads_as_root(&root, &submodule));

        // A worktree of another repository.
        let other = tempfile::tempdir().expect("tempdir");
        let other_git = std::fs::canonicalize(other.path()).expect("canonical").join(".git/worktrees/x");
        std::fs::create_dir_all(&other_git).expect("mkdir");
        let foreign = root.join("foreign");
        std::fs::create_dir_all(&foreign).expect("mkdir");
        std::fs::write(foreign.join(".git"), format!("gitdir: {}\n", other_git.display()))
            .expect("link");
        std::fs::write(other_git.join("gitdir"), foreign.join(".git").display().to_string())
            .expect("record");
        assert!(!reads_as_root(&root, &foreign));
        assert!(reads_as_root(&root, &worktree));
    }

    /// A project folder that is not a repository, holding the repository
    /// `crm` and a hand-made worktree of it at `worktree_at` (relative to
    /// the project folder) with git's record pointing back at it.
    fn folder_of_repositories(worktree_at: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(tmp.path()).expect("canonical");
        let git_dir = root.join("crm/.git/worktrees/wt");
        std::fs::create_dir_all(&git_dir).expect("mkdir");
        let worktree = root.join(worktree_at);
        std::fs::create_dir_all(worktree.join("src")).expect("mkdir");
        std::fs::write(worktree.join(".git"), format!("gitdir: {}\n", git_dir.display()))
            .expect("link");
        std::fs::write(git_dir.join("gitdir"), format!("{}\n", worktree.join(".git").display()))
            .expect("record");
        (tmp, root, worktree)
    }

    #[test]
    fn a_session_worktree_of_a_nested_repository_reads_as_the_parent() {
        let (_tmp, root, worktree) = folder_of_repositories(".automatic/worktrees/crm/wt");
        assert!(is_nested_session_worktree(&root, &worktree));
        assert!(reads_as_root(&root, &worktree));
        assert!(reads_as_root(&root, &worktree.join("src")));
        // The repository's own main checkout is still its own.
        assert!(!reads_as_root(&root, &root.join("crm")));
        assert_eq!(nested_repositories(&root), vec![root.join("crm")]);

        // A branch that commits its own config makes it a project of its own.
        std::fs::write(worktree.join(".automatic.json"), "{}").expect("config");
        assert!(!reads_as_root(&root, &worktree));
    }

    #[test]
    fn a_nested_repository_worktree_elsewhere_is_not_the_parents() {
        // Not under `.automatic/worktrees/<repo>/`.
        let (_tmp, root, worktree) = folder_of_repositories("wt");
        assert!(!is_nested_session_worktree(&root, &worktree));
        assert!(!reads_as_root(&root, &worktree));

        // Under the folder of a different repository name.
        let (_tmp, root, worktree) = folder_of_repositories(".automatic/worktrees/other/wt");
        assert!(!is_nested_session_worktree(&root, &worktree));
        assert!(!reads_as_root(&root, &worktree));
    }

    #[test]
    fn a_project_repository_is_chosen_by_a_listed_name_only() {
        let (_tmp, root, _worktree) = folder_of_repositories(".automatic/worktrees/crm/wt");
        std::fs::create_dir_all(root.join("plain")).expect("mkdir");
        assert_eq!(project_repository(&root, None).unwrap(), root);
        assert_eq!(project_repository(&root, Some("crm")).unwrap(), root.join("crm"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("crm"), root.join("linked")).expect("symlink");
        for name in ["", ".", "..", "gone", "plain", "linked", "./crm", "crm/", "plain/../crm", ".automatic/worktrees/crm/wt"] {
            let err = project_repository(&root, Some(name)).unwrap_err();
            assert!(err.contains("is not a git repository in"), "{name}: {err}");
        }
        std::fs::create_dir_all(root.join(".git")).expect("mkdir");
        assert!(project_repository(&root, Some("crm")).unwrap_err().contains("is a git repository itself"));
    }

    #[test]
    fn a_session_main_checkout_comes_from_the_recorded_path_alone() {
        let (_tmp, root, worktree) = folder_of_repositories(".automatic/worktrees/crm/wt");
        assert_eq!(session_main_checkout(&root, &worktree), root.join("crm"));
        std::fs::remove_dir_all(&worktree).expect("remove");
        assert_eq!(session_main_checkout(&root, &worktree), root.join("crm"), "it outlives the worktree");
        // Anything else is answered with the project folder.
        for other in [
            ".automatic/worktrees/gone/wt",
            ".automatic/worktrees/crm",
            ".automatic/worktrees/crm/wt/src",
            ".automatic/worktrees/../crm/wt",
            "crm/wt",
        ] {
            assert_eq!(session_main_checkout(&root, &root.join(other)), root, "{other}");
        }
        // A linked repository folder is not one of the project's.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("crm"), root.join("linked")).expect("symlink");
            assert_eq!(session_main_checkout(&root, &root.join(".automatic/worktrees/linked/wt")), root);
        }
        // A project that is a repository never means one inside it.
        std::fs::create_dir_all(root.join(".git")).expect("mkdir");
        assert_eq!(session_main_checkout(&root, &worktree), root);
    }

    #[test]
    fn nested_repositories_skips_hidden_folders_links_and_plain_folders() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(tmp.path()).expect("canonical");
        for dir in ["b/.git", "a/.git", ".hidden/.git", "plain"] {
            std::fs::create_dir_all(root.join(dir)).expect("mkdir");
        }
        // A `.git` file is a worktree or submodule, not a main checkout.
        std::fs::create_dir_all(root.join("filed")).expect("mkdir");
        std::fs::write(root.join("filed/.git"), "gitdir: /elsewhere\n").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("a"), root.join("linked")).expect("symlink");
        assert_eq!(nested_repositories(&root), vec![root.join("a"), root.join("b")]);
    }

    #[test]
    fn an_id_with_one_checkout_needs_no_cwd() {
        assert_eq!(checkout_key(&current(Some(ID_B), None)), Some(KEY_B));
        assert_eq!(checkout_key(&current(Some(ID_B), Some("/elsewhere"))), Some(KEY_B));
    }

    #[test]
    fn a_shared_id_picks_the_checkout_containing_cwd() {
        assert_eq!(checkout_key(&current(Some(ID_A), Some("/work/site/src"))), Some(KEY_A1));
        assert_eq!(checkout_key(&current(Some(ID_A), Some("/work/trees/site-wt"))), Some(KEY_A2));
    }

    #[test]
    fn a_shared_id_picks_the_deepest_checkout() {
        let nested = vec![
            summary("outer", ID_A, KEY_A1, "/work/site"),
            summary("inner", ID_A, KEY_A2, "/work/site/.worktrees/feature"),
        ];
        let found = resolve_current_project(
            Some(ID_A),
            Some(Path::new("/work/site/.worktrees/feature/src")),
            &nested,
            identity,
        );
        assert_eq!(checkout_key(&found), Some(KEY_A2));
    }

    #[test]
    fn a_shared_id_outside_every_checkout_keeps_only_the_id() {
        match current(Some(ID_A), Some("/tmp")) {
            CurrentProject::Project { id, checkouts } => {
                assert_eq!(id, ID_A);
                assert_eq!(checkouts.len(), 2);
            }
            other => panic!("expected the id alone, got {other:?}"),
        }
        assert!(matches!(current(Some(ID_A), None), CurrentProject::Project { .. }));
    }

    #[test]
    fn a_legacy_name_resolves() {
        assert_eq!(checkout_key(&current(Some("API"), None)), Some(KEY_B), "ignoring case");
    }

    #[test]
    fn a_local_key_resolves() {
        assert_eq!(checkout_key(&current(Some(KEY_A2), Some("/work/site"))), Some(KEY_A2));
    }

    #[test]
    fn no_env_falls_back_to_cwd() {
        assert_eq!(checkout_key(&current(None, Some("/work/api/src/lib"))), Some(KEY_B));
        assert_eq!(checkout_key(&current(Some("  "), Some("/work/api"))), Some(KEY_B));
    }

    #[test]
    fn an_unknown_env_value_falls_back_to_cwd() {
        assert_eq!(checkout_key(&current(Some("ghost"), Some("/work/api"))), Some(KEY_B));
    }

    #[test]
    fn nothing_matching_is_no_current_project() {
        assert_eq!(current(None, Some("/tmp")), CurrentProject::None);
        assert_eq!(current(Some("ghost"), None), CurrentProject::None);
        assert_eq!(current(None, None), CurrentProject::None);
    }

    #[test]
    fn a_directory_prefix_only_matches_whole_components() {
        let summaries = vec![summary("web", ID_B, KEY_B, "/a/web")];
        let found = resolve_current_project(None, Some(Path::new("/a/website")), &summaries, identity);
        assert_eq!(found, CurrentProject::None);
        let found =
            resolve_current_project(None, Some(Path::new("/a/web/src")), &summaries, identity);
        assert_eq!(checkout_key(&found), Some(KEY_B));
    }

    #[test]
    fn a_name_shared_by_different_projects_needs_cwd() {
        let summaries = vec![
            summary("site", ID_A, KEY_A1, "/one/site"),
            summary("site", ID_B, KEY_B, "/two/site"),
        ];
        let none = resolve_current_project(Some("site"), None, &summaries, identity);
        assert_eq!(none, CurrentProject::None);
        let found =
            resolve_current_project(Some("site"), Some(Path::new("/two/site")), &summaries, identity);
        assert_eq!(checkout_key(&found), Some(KEY_B));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_directory_matches_its_canonical_cwd() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let real = tmp.path().join("real");
        std::fs::create_dir_all(real.join("src")).expect("mkdir");
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");

        let summaries = vec![summary("site", ID_A, KEY_A1, link.to_str().unwrap())];
        let cwd = std::fs::canonicalize(real.join("src")).expect("canonicalize");
        let found = resolve_current_project(None, Some(&cwd), &summaries, canonical_or_raw);
        assert_eq!(checkout_key(&found), Some(KEY_A1));
        let raw = resolve_current_project(None, Some(&cwd), &summaries, identity);
        assert_eq!(raw, CurrentProject::None, "without canonicalising, the link does not match");
    }

    // ── tool targets ────────────────────────────────────────────────────

    fn target(explicit: Option<&str>, current: &CurrentProject) -> Result<ProjectTarget, String> {
        resolve_project_target(explicit, current, &registry())
    }

    fn target_key(target: &ProjectTarget) -> Option<&str> {
        match target {
            ProjectTarget::Checkout(s) => Some(s.local_key.as_str()),
            ProjectTarget::Project { .. } => None,
        }
    }

    #[test]
    fn an_omitted_project_uses_the_current_one() {
        let api = current(Some(ID_B), None);
        assert_eq!(target_key(&target(None, &api).unwrap()), Some(KEY_B));
        assert_eq!(target_key(&target(Some(""), &api).unwrap()), Some(KEY_B));
    }

    #[test]
    fn an_explicit_key_name_or_id_wins() {
        let api = current(Some(ID_B), None);
        assert_eq!(target_key(&target(Some(KEY_A2), &api).unwrap()), Some(KEY_A2));
        assert_eq!(target_key(&target(Some("Site"), &api).unwrap()), Some(KEY_A1));
        assert_eq!(target_key(&target(Some(ID_B), &CurrentProject::None).unwrap()), Some(KEY_B));
    }

    #[test]
    fn a_shared_id_prefers_the_current_checkout() {
        let worktree = current(Some(KEY_A2), None);
        assert_eq!(target_key(&target(Some(ID_A), &worktree).unwrap()), Some(KEY_A2));
        let found = target(Some(ID_A), &CurrentProject::None).unwrap();
        assert!(matches!(found, ProjectTarget::Project { .. }));
        assert_eq!(found.store_keys().id, ID_A, "id-keyed stores still work");
    }

    #[test]
    fn a_checkout_tool_on_an_ambiguous_id_lists_the_candidates() {
        let id_only = current(Some(ID_A), Some("/tmp"));
        let err = target(None, &id_only).unwrap().into_checkout().unwrap_err();
        assert!(err.contains(&format!("site — /work/site ({})", KEY_A1)), "{err}");
        assert!(err.contains(&format!("site-wt — /work/trees/site-wt ({})", KEY_A2)), "{err}");
    }

    #[test]
    fn a_name_shared_by_different_projects_is_an_error() {
        let summaries = vec![
            summary("site", ID_A, KEY_A1, "/one/site"),
            summary("site", ID_B, KEY_B, "/two/site"),
        ];
        let err =
            resolve_project_target(Some("site"), &CurrentProject::None, &summaries).unwrap_err();
        assert!(err.contains("More than one project is named 'site'"), "{err}");
        assert!(err.contains(KEY_A1) && err.contains(KEY_B), "{err}");
    }

    #[test]
    fn no_current_project_and_no_argument_explains_what_to_do() {
        let err = target(None, &CurrentProject::None).unwrap_err();
        assert!(err.contains("Pass `project`"), "{err}");
        assert!(err.contains("automatic_list_projects"), "{err}");
    }

    #[test]
    fn an_unknown_project_lists_the_names() {
        let err = target(Some("ghost"), &CurrentProject::None).unwrap_err();
        assert!(err.contains("Unknown project 'ghost'"), "{err}");
        assert!(err.contains("api, site, site-wt"), "{err}");
    }

    #[test]
    fn a_current_project_removed_since_startup_is_reported() {
        let gone = CurrentProject::Checkout(summary("old", ID_A, "cccccccc-0000-4000-8000-000000000001", "/x"));
        let err = target(None, &gone).unwrap_err();
        assert!(err.contains("no longer registered"), "{err}");
    }

    #[test]
    fn includes_marks_the_checkout_or_every_checkout_of_the_id() {
        let summaries = registry();
        let worktree = current(Some(KEY_A2), None);
        let marked: Vec<bool> = summaries.iter().map(|s| worktree.includes(s)).collect();
        assert_eq!(marked, vec![false, false, true]);
        let id_only = current(Some(ID_A), None);
        let marked: Vec<bool> = summaries.iter().map(|s| id_only.includes(s)).collect();
        assert_eq!(marked, vec![false, true, true]);
    }

    #[test]
    fn a_session_set_path_names_its_repositorys_main_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        for repository in ["crm", ".hidden"] {
            std::fs::create_dir_all(root.join(repository).join(".git/objects")).unwrap();
            std::fs::create_dir_all(root.join(repository).join(".git/refs")).unwrap();
            std::fs::write(root.join(repository).join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        let main_of = |path: &str| session_main_checkout(&root, &root.join(path));
        assert_eq!(main_of(".automatic/worktrees/.sets/one/crm"), root.join("crm"));
        for other in [
            ".automatic/worktrees/.sets/one",
            ".automatic/worktrees/.sets/one/web",
            ".automatic/worktrees/.sets/one/.hidden",
            ".automatic/worktrees/.sets/one/crm/src",
            ".automatic/worktrees/sets/one/crm",
        ] {
            assert_eq!(main_of(other), root, "{other}");
        }
        assert!(is_session_set_folder(&root, &root.join(".automatic/worktrees/.sets/one")));
        assert!(!is_session_set_folder(&root, &root.join(".automatic/worktrees/one")));
        // Nothing there is a worktree that git knows.
        let planted = root.join(".automatic/worktrees/.sets/one/crm");
        std::fs::create_dir_all(planted.join(".git")).unwrap();
        assert!(!is_session_set_worktree(&root, &planted));
    }
}
