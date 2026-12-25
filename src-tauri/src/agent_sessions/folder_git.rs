//! What git would run in a folder the user is asked to trust.
//!
//! A folder's review shows its agent settings and, from here, its git
//! repository, so one answer covers both (see [`super::trust`]). A problem
//! with git never blocks a session: the review then says why git could not
//! be checked, and accepting it trusts the folder for sessions only.
//!
//! [`read_folder_git`] runs git, so never call it with the trust list's
//! lock held. [`ShownFolder::check`] is pure.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::git_guard::{git_install, GitInstall};
use crate::core::git_ops::fingerprint::GitTrustScan;
use crate::core::git_ops::GitRepo;

/// A folder's git repository, as a review of the folder shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum FolderGit {
    /// The folder is not in a git repository, so there is nothing to trust.
    NoRepository,
    /// What git actions would run. The scan is one that can be trusted.
    Scanned { scan: Box<GitTrustScan> },
    /// Git could not be checked, or found something Automatic cannot check.
    /// Git actions stay read-only here.
    Unavailable { reason: String },
}

/// Which [`FolderGit`] the user was shown, as the page sends it back.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum ShownGit {
    NoRepository,
    /// [`GitTrustScan::fingerprint`] of the scan shown.
    Scanned { fingerprint: String },
    Unavailable,
}

/// The review of one folder the user accepted, as the page sends it back.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownFolder {
    /// `FolderTrust::fingerprint` of the agent settings shown.
    pub fingerprint: String,
    /// The git state shown. `None` when the page had none to show, which
    /// matches nothing, so the user reviews the folder again.
    pub git: Option<ShownGit>,
}

pub(super) const SETTINGS_CHANGED: &str = "The folder's agent settings changed while you were reviewing them. Review them again.";
const GIT_CHANGED: &str = "The repository's git settings or hooks changed while you were reviewing them. Review them again.";

impl ShownFolder {
    /// Whether the folder is still what the user was shown: its agent
    /// settings have the fingerprint `settings_now`, and git shows `git_now`.
    /// Returns the git fingerprint to trust, or `None` when there is no git
    /// to trust. Any difference is an error that asks for another review.
    pub fn check(&self, settings_now: &str, git_now: &FolderGit) -> Result<Option<String>, String> {
        if self.fingerprint != settings_now {
            return Err(SETTINGS_CHANGED.to_string());
        }
        match (&self.git, git_now) {
            (Some(ShownGit::Scanned { fingerprint }), FolderGit::Scanned { scan }) if *fingerprint == scan.fingerprint => {
                Ok(Some(scan.fingerprint.clone()))
            }
            (Some(ShownGit::NoRepository), FolderGit::NoRepository) => Ok(None),
            // The reason may differ. Git actions stay read-only either way,
            // which is what the user was told.
            (Some(ShownGit::Unavailable), FolderGit::Unavailable { .. }) => Ok(None),
            _ => Err(GIT_CHANGED.to_string()),
        }
    }
}

/// What git would run in `folder` now. Runs git, but no program from the
/// repository.
pub fn read_folder_git(folder: &Path) -> FolderGit {
    read_folder_git_with(folder, git_install())
}

/// [`read_folder_git`] with `git`, the install to run, or `None` when there
/// is no usable git.
fn read_folder_git_with(folder: &Path, git: Option<&GitInstall>) -> FolderGit {
    // Every checkout has a `.git`, so one that git does not see, or cannot be
    // asked about, is told apart from no repository. A dangling link counts.
    let marked = folder.ancestors().find(|dir| dir.join(".git").symlink_metadata().is_ok());
    if git.is_none() {
        return match marked {
            Some(_) => FolderGit::Unavailable { reason: "Git is not installed, or Automatic cannot use it.".to_string() },
            None => FolderGit::NoRepository,
        };
    }
    let scan = GitRepo::open_with(folder, git, "use git actions")
        .and_then(|repo| repo.map(|repo| repo.trust_scan()).transpose());
    match scan {
        Ok(None) => match marked {
            Some(dir) => FolderGit::Unavailable {
                reason: format!("Git does not recognise {} as a repository. It may be damaged.", dir.join(".git").display()),
            },
            None => FolderGit::NoRepository,
        },
        Ok(Some(scan)) => match scan.untrustable {
            Some(reason) => FolderGit::Unavailable { reason },
            None => FolderGit::Scanned { scan: Box::new(scan) },
        },
        Err(reason) => FolderGit::Unavailable { reason },
    }
}

#[cfg(test)]
impl ShownFolder {
    /// What the page sends back for `trust`.
    pub(crate) fn of(trust: &super::trust::FolderTrust) -> Self {
        let git = trust.git.as_ref().map(|git| match git {
            FolderGit::NoRepository => ShownGit::NoRepository,
            FolderGit::Scanned { scan } => ShownGit::Scanned { fingerprint: scan.fingerprint.clone() },
            FolderGit::Unavailable { .. } => ShownGit::Unavailable,
        });
        Self { fingerprint: trust.fingerprint.clone(), git }
    }
}

#[cfg(test)]
#[path = "folder_git_tests.rs"]
pub(crate) mod tests;
