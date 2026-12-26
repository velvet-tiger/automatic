//! Which Automatic projects hold which github.com repositories.
//!
//! A project folder is either a repository itself or holds several (see
//! `core::nested_repositories`). Each repository's `origin` URL is read
//! through `core::git_guard`, because the repository may be one the user
//! downloaded and its config is not trusted. Results are kept in memory
//! until the repository's `.git/config` changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use super::remote_url::parse_github_remote;
use super::types::ProjectTag;
use super::validate::RepoSlug;
use crate::core::git_guard::{self, GitInstall};
use crate::core::ProjectSummary;

/// Ends the "Update git to ..." sentence of a refusal.
const GIT_PURPOSE: &str = "match its pull requests to projects";
/// A local `git config` read. Slower than this counts as unreadable.
const GIT_READ_LIMIT: Duration = Duration::from_secs(10);

/// The most repositories one load of a project's pull requests reads. A
/// folder can hold any number of them, and each costs part of the user's
/// hourly GitHub limit.
pub(crate) const MAX_PROJECT_REPOS: usize = 50;

/// One repository of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectRepo {
    pub tag: ProjectTag,
    pub slug: RepoSlug,
}

/// The tags of every project holding `repo` (`owner/name`). Pure.
pub(crate) fn tags_for(repos: &[ProjectRepo], repo: &str) -> Vec<ProjectTag> {
    let Ok(wanted) = RepoSlug::parse_full(repo) else {
        return Vec::new();
    };
    repos
        .iter()
        .filter(|r| r.slug.same_repo(&wanted))
        .map(|r| r.tag.clone())
        .collect()
}

/// Every project tag, each project and repository once, sorted by name.
/// Pure.
pub(crate) fn distinct_tags(repos: &[ProjectRepo]) -> Vec<ProjectTag> {
    let mut tags: Vec<ProjectTag> = Vec::new();
    for repo in repos {
        if !tags.contains(&repo.tag) {
            tags.push(repo.tag.clone());
        }
    }
    tags.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.key.cmp(&b.key)));
    tags
}

/// The git repositories of a project folder: the folder itself when it is
/// a main checkout, else the repositories directly inside it, by folder
/// name.
pub(crate) fn repository_folders(project_dir: &Path) -> Vec<(Option<String>, PathBuf)> {
    if project_dir.join(".git").is_dir() {
        return vec![(None, project_dir.to_path_buf())];
    }
    crate::core::nested_repositories(project_dir)
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?.to_string();
            Some((Some(name), dir))
        })
        .collect()
}

/// The key of a project's tag: its `local_key`, or its name while it has none.
fn tag_key(summary: &ProjectSummary) -> &str {
    if summary.local_key.is_empty() { &summary.name } else { &summary.local_key }
}

/// One project's repositories on github.com, and what could not be read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ProjectRepos {
    pub repos: Vec<ProjectRepo>,
    /// The folder names of repositories whose `origin` could not be read.
    pub unreadable: Vec<String>,
}

/// The github.com repositories in the folder of `summary`. Blocks: it runs
/// git. A repository that cannot be read is logged and named in
/// `unreadable`.
fn read_project(install: &GitInstall, summary: &ProjectSummary) -> ProjectRepos {
    let mut found = ProjectRepos::default();
    if summary.directory.is_empty() {
        return found;
    }
    for (repository, dir) in repository_folders(Path::new(&summary.directory)) {
        match cached_origin(install, &dir) {
            Ok(Some(slug)) => found.repos.push(ProjectRepo {
                tag: ProjectTag {
                    key: tag_key(summary).to_string(),
                    name: summary.name.clone(),
                    repository,
                    read_only: summary.read_only,
                    owner: slug.owner().to_string(),
                },
                slug,
            }),
            Ok(None) => {}
            Err(e) => {
                eprintln!("[github] cannot read the origin of {}: {}", dir.display(), e);
                found.unreadable.push(repository.unwrap_or_else(|| summary.name.clone()));
            }
        }
    }
    found
}

/// Every registered project's github.com repositories. Blocks: it runs git.
/// A project or repository that cannot be read is logged and skipped.
pub(crate) fn project_repositories() -> Vec<ProjectRepo> {
    let summaries = match crate::core::get_project_summaries() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[github] cannot list projects: {}", e);
            return Vec::new();
        }
    };
    let Some(install) = git_guard::git_install() else {
        return Vec::new();
    };
    summaries.iter().flat_map(|summary| read_project(install, summary).repos).collect()
}

/// The github.com repositories of the project whose tag key is `key`,
/// without running git for the others. Blocks. An unknown key, a folder
/// that cannot be listed and a missing git are errors, so that none of them
/// looks like a project without repositories.
pub(crate) fn repositories_of(key: &str) -> Result<ProjectRepos, String> {
    repositories_in(&crate::core::get_project_summaries()?, key)
}

/// [`repositories_of`], among `summaries`.
fn repositories_in(summaries: &[ProjectSummary], key: &str) -> Result<ProjectRepos, String> {
    let summary = find_project(summaries, key)?;
    if !summary.directory.is_empty() {
        std::fs::read_dir(&summary.directory)
            .map_err(|e| format!("Cannot read the folder of {} ({}): {}", summary.name, summary.directory, e))?;
    }
    let install = git_guard::git_install().ok_or("Git was not found, so the project's repositories cannot be read")?;
    Ok(read_project(install, summary))
}

/// The project whose tag key is `key`. Pure.
fn find_project<'a>(summaries: &'a [ProjectSummary], key: &str) -> Result<&'a ProjectSummary, String> {
    summaries
        .iter()
        .find(|summary| tag_key(summary) == key)
        .ok_or_else(|| "The project was not found".to_string())
}

/// Each repository of `repos` once, in order. Two folders can hold the same
/// one. Pure.
pub(crate) fn distinct_slugs(repos: &[ProjectRepo]) -> Vec<RepoSlug> {
    let mut slugs: Vec<RepoSlug> = Vec::new();
    for repo in repos {
        if !slugs.iter().any(|slug| slug.same_repo(&repo.slug)) {
            slugs.push(repo.slug.clone());
        }
    }
    slugs
}

/// A remembered origin, and the config file time it was read at.
#[derive(Clone)]
struct CachedOrigin {
    stamp: SystemTime,
    slug: Option<RepoSlug>,
}

fn origin_cache() -> &'static Mutex<HashMap<PathBuf, CachedOrigin>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedOrigin>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The modified time of `<dir>/.git/config`, when it can be read.
fn config_stamp(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir.join(".git").join("config")).and_then(|m| m.modified()).ok()
}

/// [`read_origin_slug`], remembered until `.git/config` changes.
fn cached_origin(install: &GitInstall, dir: &Path) -> Result<Option<RepoSlug>, String> {
    let stamp = config_stamp(dir);
    if let Some(stamp) = stamp {
        let cache = origin_cache().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hit) = cache.get(dir).filter(|c| c.stamp == stamp) {
            return Ok(hit.slug.clone());
        }
    }
    let slug = read_origin_slug(install, dir)?;
    if let Some(stamp) = stamp {
        origin_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(dir.to_path_buf(), CachedOrigin { stamp, slug: slug.clone() });
    }
    Ok(slug)
}

/// The github.com repository the `origin` remote of the repository at `dir`
/// names, or `None` when there is no origin or it is elsewhere. Every git
/// call goes through `git_guard`.
pub(crate) fn read_origin_slug(install: &GitInstall, dir: &Path) -> Result<Option<RepoSlug>, String> {
    let config = git_guard::read_checked_repo_config(install, dir, GIT_PURPOSE)?;
    let mut command = git_guard::isolated_git_command(install, dir, &config)?;
    command.args(["config", "--get", "remote.origin.url"]);
    let output = crate::core::remote_sources::run_git_limited(
        &mut command,
        GIT_READ_LIMIT,
        "config",
        &dir.display().to_string(),
    )?;
    match output.status.code() {
        Some(0) => Ok(parse_github_remote(&String::from_utf8_lossy(&output.stdout))),
        // `git config --get` exits 1 when the key is not set.
        Some(1) => Ok(None),
        _ => Err(format!(
            "git config failed in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(key: &str, slug: &str, repository: Option<&str>) -> ProjectRepo {
        ProjectRepo {
            tag: ProjectTag {
                key: key.into(),
                name: key.to_uppercase(),
                repository: repository.map(str::to_string),
                read_only: false,
                owner: slug.split('/').next().unwrap().into(),
            },
            slug: RepoSlug::parse_full(slug).unwrap(),
        }
    }

    #[test]
    fn tags_match_repositories_without_case() {
        let repos = [repo("a", "acme/web", None), repo("b", "acme/api", Some("api")), repo("c", "Acme/Web", None)];
        let keys: Vec<String> = tags_for(&repos, "ACME/web").into_iter().map(|t| t.key).collect();
        assert_eq!(keys, vec!["a", "c"]);
        assert!(tags_for(&repos, "other/repo").is_empty());
        assert!(tags_for(&repos, "not a slug").is_empty());
    }

    #[test]
    fn distinct_tags_lists_each_once_by_name() {
        let repos = [repo("b", "acme/web", None), repo("a", "acme/api", None), repo("b", "acme/web", None)];
        let keys: Vec<String> = distinct_tags(&repos).into_iter().map(|t| t.key).collect();
        assert_eq!(keys, vec!["a", "b"]);
    }

    #[test]
    fn distinct_slugs_lists_a_repository_once_whatever_its_case() {
        let repos = [repo("a", "acme/web", None), repo("a", "Acme/WEB", Some("copy")), repo("a", "acme/api", None)];
        let slugs: Vec<String> = distinct_slugs(&repos).iter().map(RepoSlug::full).collect();
        assert_eq!(slugs, vec!["acme/web", "acme/api"]);
        assert!(distinct_slugs(&[]).is_empty());
    }

    fn project(local_key: &str, name: &str, directory: &str) -> ProjectSummary {
        ProjectSummary {
            local_key: local_key.into(),
            id: String::new(),
            name: name.into(),
            directory: directory.into(),
            read_only: false,
            archived: false,
            awaiting_confirmation: false,
        }
    }

    #[test]
    fn a_project_is_found_by_its_tag_key_and_an_unknown_key_is_an_error() {
        let summaries = [project("k-web", "Web", "/web"), project("", "Old", "/old")];
        assert_eq!(find_project(&summaries, "k-web").unwrap().name, "Web");
        // Without a local key, the name is the tag key.
        assert_eq!(find_project(&summaries, "Old").unwrap().directory, "/old");
        assert!(find_project(&summaries, "Web").is_err());
        assert!(find_project(&summaries, "").is_err());
    }

    #[test]
    fn a_project_without_a_github_repository_has_none_and_nothing_unreadable() {
        let Some(install) = git_guard::git_install() else {
            return;
        };
        assert_eq!(read_project(install, &project("k", "None", "")), ProjectRepos::default());
        let tmp = tempfile::tempdir().unwrap();
        let summary = project("k", "Plain", tmp.path().to_str().unwrap());
        assert_eq!(read_project(install, &summary), ProjectRepos::default());
        git(tmp.path(), &["init", "-q"]);
        git(tmp.path(), &["remote", "add", "origin", "https://gitlab.com/acme/api.git"]);
        assert_eq!(read_project(install, &summary), ProjectRepos::default());
    }

    #[test]
    fn a_project_folder_that_cannot_be_listed_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        std::fs::write(&file, "").unwrap();
        for path in [tmp.path().join("missing"), file] {
            let summaries = [project("k", "Gone", path.to_str().unwrap())];
            let error = repositories_in(&summaries, "k").unwrap_err();
            assert!(error.starts_with("Cannot read the folder of Gone"), "{error}");
        }
        assert_eq!(repositories_in(&[], "k").unwrap_err(), "The project was not found");
    }

    #[test]
    fn a_linked_worktree_holds_no_known_repository() {
        if git_guard::git_install().is_none() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
        let summaries = [project("k", "Worktree", tmp.path().to_str().unwrap())];
        assert_eq!(repositories_in(&summaries, "k").unwrap(), ProjectRepos::default());
    }

    #[test]
    fn a_repository_whose_origin_cannot_be_read_is_named() {
        let Some(install) = git_guard::git_install() else {
            return;
        };
        let holder = tempfile::tempdir().unwrap();
        for name in ["api", "broken"] {
            let dir = holder.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            git(&dir, &["init", "-q"]);
            git(&dir, &["remote", "add", "origin", &format!("https://github.com/acme/{name}.git")]);
        }
        std::fs::write(holder.path().join("broken/.git/config"), "[remote \"origin\"\n").unwrap();
        let found = read_project(install, &project("k", "Two", holder.path().to_str().unwrap()));
        assert_eq!(found.repos.iter().map(|r| r.slug.full()).collect::<Vec<_>>(), vec!["acme/api"]);
        assert_eq!(found.unreadable, vec!["broken"]);
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn reads_origin_from_a_repository_and_from_nested_ones() {
        let Some(install) = git_guard::git_install() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        git(root, &["remote", "add", "origin", "git@github.com:acme/web.git"]);
        assert_eq!(repository_folders(root), vec![(None, root.to_path_buf())]);
        assert_eq!(read_origin_slug(install, root).unwrap().map(|s| s.full()).as_deref(), Some("acme/web"));
        // Cached, then re-read after the config changes.
        assert_eq!(cached_origin(install, root).unwrap().map(|s| s.full()).as_deref(), Some("acme/web"));

        let holder = tempfile::tempdir().unwrap();
        let inner = holder.path().join("api");
        std::fs::create_dir(&inner).unwrap();
        git(&inner, &["init", "-q"]);
        assert_eq!(repository_folders(holder.path()), vec![(Some("api".to_string()), inner.clone())]);
        assert_eq!(read_origin_slug(install, &inner).unwrap(), None);
        git(&inner, &["remote", "add", "origin", "https://gitlab.com/acme/api.git"]);
        assert_eq!(read_origin_slug(install, &inner).unwrap(), None);
    }
}
