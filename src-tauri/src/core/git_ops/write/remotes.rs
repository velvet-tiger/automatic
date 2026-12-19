//! Adding, changing, renaming and removing remotes. The query is the
//! Remotes tab's read, [`crate::core::git_ops::GitRepo::remotes`].
//!
//! A remote's addresses are in the trust fingerprint, because a fetch or
//! push goes wherever they point. So a change here changes the
//! fingerprint, and the folder would need trust again after the user's own
//! edit. Each change returns a [`RemoteChange`]: when the scan after the
//! change differs from the trusted scan before it only in the addresses of
//! the remotes this change touched, it carries the new fingerprint for the
//! caller to record in place of the old one. Anything else that changed
//! meanwhile, such as a new hook, leaves the folder needing trust again.

use super::{args, Kind, WriteRepo};
use crate::core::git_ops::fingerprint::ChangedRemote;
use crate::core::git_ops::validate::{check_remote_name, check_remote_url};

/// The fingerprints around a remote change, for the caller to keep the
/// folder's trust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteChange {
    /// The fingerprint the user trusted, which matched right before the
    /// change.
    pub before: String,
    /// The fingerprint now, when the change touched nothing but the
    /// addresses of the remotes it named. `None` otherwise: the folder then
    /// needs trust again.
    pub after: Option<String>,
}

impl WriteRepo<'_> {
    /// Add remote `name` at `url`. Nothing is fetched.
    pub fn add_remote(&self, name: &str, url: &str) -> Result<RemoteChange, String> {
        check_remote_name(name)?;
        let url = check_remote_url(url)?;
        if self.repo.remote_list()?.iter().any(|r| r.name == name) {
            return Err(format!("This repository already has a remote named {name}"));
        }
        let a = args(["remote", "add", "--", name, &url]);
        self.run(&a, "remote add", Kind::Refs)?;
        self.remote_change(ChangedRemote::Addresses {
            name,
            url: &url,
            push_url: None,
        })
    }

    /// Set remote `name`'s fetch address to `url`, and its push address to
    /// `push_url`. A `push_url` of `None` removes a separate push address,
    /// so it pushes where it fetches.
    pub fn set_remote_urls(
        &self,
        name: &str,
        url: &str,
        push_url: Option<&str>,
    ) -> Result<RemoteChange, String> {
        check_remote_name(name)?;
        let url = check_remote_url(url)?;
        let push_url = push_url.map(check_remote_url).transpose()?;
        self.check_remote_exists(name)?;
        self.run(
            &args(["remote", "set-url", "--", name, &url]),
            "remote set-url",
            Kind::Refs,
        )?;
        let key = format!("remote.{name}.pushurl");
        match &push_url {
            Some(push) => {
                self.run(
                    &args(["config", "--replace-all", &key, push]),
                    "config",
                    Kind::Refs,
                )?;
            }
            None => {
                // Nothing to remove is not a failure: `git config` exits 5.
                let had =
                    self.repo
                        .output_allowing(&["config", "--get-all", &key], "config", Some(1))?;
                if !had.is_empty() {
                    self.run(&args(["config", "--unset-all", &key]), "config", Kind::Refs)?;
                }
            }
        }
        self.remote_change(ChangedRemote::Addresses {
            name,
            url: &url,
            push_url: push_url.as_deref(),
        })
    }

    /// Rename remote `from` to `to`. git moves its branches and settings.
    pub fn rename_remote(&self, from: &str, to: &str) -> Result<RemoteChange, String> {
        check_remote_name(from)?;
        check_remote_name(to)?;
        self.check_remote_exists(from)?;
        if self.repo.remote_list()?.iter().any(|r| r.name == to) {
            return Err(format!("This repository already has a remote named {to}"));
        }
        let a = args(["remote", "rename", "--", from, to]);
        self.run(&a, "remote rename", Kind::Refs)?;
        self.remote_change(ChangedRemote::Renamed { from, to })
    }

    /// Remove remote `name`, with its remote branches here and the upstream
    /// of every branch that tracked it. Nothing on the remote changes.
    pub fn remove_remote(&self, name: &str) -> Result<RemoteChange, String> {
        check_remote_name(name)?;
        self.check_remote_exists(name)?;
        self.run(
            &args(["remote", "remove", "--", name]),
            "remote remove",
            Kind::Refs,
        )?;
        self.remote_change(ChangedRemote::Removed(name))
    }

    fn check_remote_exists(&self, name: &str) -> Result<(), String> {
        if self.repo.remote_list()?.iter().any(|r| r.name == name) {
            return Ok(());
        }
        Err(format!("This repository has no remote named {name}"))
    }

    /// The fingerprints around the change just made. See [`RemoteChange`].
    fn remote_change(&self, changed: ChangedRemote<'_>) -> Result<RemoteChange, String> {
        let after = self.repo.trust_scan()?;
        let only_ours = self.scan.same_except_remote(&after, changed);
        Ok(RemoteChange {
            before: self.scan.fingerprint.clone(),
            after: only_ours.then_some(after.fingerprint),
        })
    }
}
