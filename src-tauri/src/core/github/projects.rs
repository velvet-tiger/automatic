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

/// Ends the "Update git to ..." sentence of a refusal.
const GIT_PURPOSE: &str = "match its pull requests to projects";
/// A local `git config` read. Slower than this counts as unreadable.
const GIT_READ_LIMIT: Duration = Duration::from_secs(10);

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
    let mut repos = Vec::new();
    for summary in summaries.iter().filter(|s| !s.directory.is_empty()) {
        let key = if summary.local_key.is_empty() { summary.name.clone() } else { summary.local_key.clone() };
        for (repository, dir) in repository_folders(Path::new(&summary.directory)) {
            match cached_origin(install, &dir) {
                Ok(Some(slug)) => repos.push(ProjectRepo {
                    tag: ProjectTag {
                        key: key.clone(),
                        name: summary.name.clone(),
                        repository,
                        read_only: summary.read_only,
                        owner: slug.owner().to_string(),
                    },
                    slug,
                }),
                Ok(None) => {}
                Err(e) => eprintln!("[github] cannot read the origin of {}: {}", dir.display(), e),
            }
        }
    }
    repos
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
