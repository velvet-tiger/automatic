//! Fetch, pull, push and tag pushes: the Git area's network actions.
//!
//! Each runs through [`WriteRepo::run_network`], so only the plain
//! transports are used, nothing asks for a password, the user can cancel,
//! and every URL in what comes back has lost its credentials. Remotes are
//! passed by name, never as an address, so no credential is ever an
//! argument. Submodules are never fetched or pushed: their settings are
//! the submodule's own business, and these actions are the repository's.
//!
//! - Pull fast-forwards by default. A branch that has commits of its own
//!   as well is reported as [`PullOutcome::Diverged`] unless the user
//!   chose to merge or rebase ([`PullMode`]).
//! - Push never forces. A push the remote refuses because it has commits
//!   the branch lacks comes back as [`PushOutcome::Rejected`], naming those
//!   commits. Pushing again with that outcome's `expected` hash replaces
//!   them only if the remote still holds exactly that commit
//!   (`--force-with-lease=<ref>:<hash>`).

use std::sync::Arc;

use serde::Serialize;

use super::undo::{MoveAction, Recorded};
use crate::core::git_ops::remotes::{push_block, PushBlock};
use super::progress::ProgressSink;
use super::{args, Kind, NetRun, WriteRepo};
use crate::core::git_ops::validate::{check_branch, check_hash, check_remote_name, check_tag};
use crate::core::git_ops::GitRepo;

/// The most overwritten commits a rejected push lists.
pub const MAX_LISTED_COMMITS: usize = 50;

/// What to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchTarget {
    /// Every remote.
    All,
    /// One remote, by name.
    Remote(String),
}

impl FetchTarget {
    /// `None` for every remote, or a remote's name.
    pub fn parse(remote: Option<&str>) -> Result<Self, String> {
        match remote {
            None => Ok(Self::All),
            Some(name) => {
                check_remote_name(name)?;
                Ok(Self::Remote(name.to_string()))
            }
        }
    }
}

/// What a pull did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PullOutcome {
    /// The branch moved forward to its upstream.
    Updated {
        from: String,
        to: String,
        commits: u64,
    },
    /// The upstream has nothing the branch lacks.
    UpToDate,
    /// Both sides had commits, and the upstream's were merged in with a
    /// merge commit.
    Merged { from: String, to: String },
    /// Both sides had commits, and the branch's own were replayed on top
    /// of the upstream's.
    Rebased { from: String, to: String },
    /// The merge or rebase stopped on conflicts in these files. The
    /// conflict view continues or aborts it.
    Stopped {
        operation: crate::core::git_ops::status::Operation,
        conflicts: Vec<String>,
    },
    /// Both sides have commits the other lacks, so a fast-forward cannot
    /// bring them together. Nothing changed here.
    #[serde(rename_all = "camelCase")]
    Diverged {
        upstream: String,
        ahead: u64,
        behind: u64,
    },
    /// A rebase would rewrite commits that other local branches point at,
    /// such as a session branch merged into this one. Those branches would
    /// then show as not merged, though their changes stay in this branch.
    /// Nothing changed here. Pull again with `strand_ok` to rebase anyway.
    #[serde(rename_all = "camelCase")]
    WouldStrand {
        /// The branches, sorted, up to [`MAX_STRANDED_LISTED`].
        branches: Vec<String>,
        /// How many there are in all.
        total: u64,
    },
}

/// The most branches a rebase warning names.
pub const MAX_STRANDED_LISTED: usize = 20;

/// How a pull brings in commits when both sides have some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullMode {
    /// Only fast-forward. Diverged branches are left alone.
    FastForward,
    /// Merge the upstream in.
    Merge,
    /// Replay the branch's own commits on top of the upstream.
    Rebase,
}

impl PullMode {
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("fastForward") => Ok(Self::FastForward),
            Some("merge") => Ok(Self::Merge),
            Some("rebase") => Ok(Self::Rebase),
            Some(other) => Err(format!("'{other}' is not a way to pull")),
        }
    }
}

/// One commit on the remote that a forced push would remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCommit {
    pub hash: String,
    pub subject: String,
    pub author: String,
}

/// What a push did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PushOutcome {
    /// git pushed, or the remote already had it. `target` is the branch or
    /// tag on the remote.
    #[serde(rename_all = "camelCase")]
    Pushed {
        remote: String,
        target: String,
        set_upstream: bool,
    },
    /// No remote was named and there is no default to use. Nothing was
    /// pushed; ask the user which.
    ChooseRemote { remotes: Vec<String> },
    /// The remote has commits the branch lacks. `expected` is the remote
    /// branch's commit now, for a push that replaces it only if it has not
    /// moved since. `commits` lists up to [`MAX_LISTED_COMMITS`] of the
    /// `total` commits that would go.
    Rejected {
        remote: String,
        target: String,
        expected: String,
        commits: Vec<RemoteCommit>,
        total: u64,
    },
}

/// Whether a push may go to a remote that is a folder on this computer.
/// The caller chooses: the desktop app always refuses, because the target
/// repository's receive-side hooks would run as the user; tests that push
/// to a bare repository in a temporary folder allow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushPolicy {
    /// Refuse any push whose address git treats as local.
    RefuseLocal,
    /// Push to local folders too.
    AllowLocal,
}

/// A push of a local branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushRequest {
    /// The local branch. `None` for the current one.
    pub branch: Option<String>,
    /// The remote. `None` for the branch's upstream or push remote, or the
    /// default remote.
    pub remote: Option<String>,
    /// Make the pushed branch the local branch's upstream, as "Push and
    /// track" does. A branch with no upstream always gets one.
    pub track: bool,
    /// Replace the remote branch only if it is still at this commit, from a
    /// [`PushOutcome::Rejected`].
    pub expected: Option<String>,
}

/// Where a push goes, worked out before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PushPlan {
    branch: String,
    remote: String,
    /// The full ref on the remote, `refs/heads/<name>`.
    target: String,
    set_upstream: bool,
}

/// A local branch's upstream from its config.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Upstream {
    remote: String,
    /// The full ref on the remote, `refs/heads/<name>`.
    merge: String,
}

impl GitRepo {
    /// One config value, or `None` when it is not set.
    pub(crate) fn config_value(&self, key: &str) -> Result<Option<String>, String> {
        let out = self.output_allowing(&["config", "--get", key], "config", Some(1))?;
        let value = String::from_utf8_lossy(&out)
            .trim_end_matches(['\n', '\r'])
            .to_string();
        Ok((!value.is_empty()).then_some(value))
    }

    /// The names of every remote with an address.
    pub fn remote_names(&self) -> Result<Vec<String>, String> {
        Ok(self.remote_list()?.into_iter().map(|r| r.name).collect())
    }

    /// The current branch. An error when HEAD is detached.
    pub(crate) fn current_branch(&self) -> Result<String, String> {
        let out = self.output_allowing(
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
            "symbolic-ref",
            Some(1),
        )?;
        let name = String::from_utf8_lossy(&out).trim().to_string();
        if name.is_empty() {
            return Err("HEAD is not on a branch. Switch to a branch first.".into());
        }
        Ok(name)
    }

    /// `branch`'s upstream, when its config names one on a remote (not
    /// `.`, a local branch).
    fn upstream_of(&self, branch: &str) -> Result<Option<Upstream>, String> {
        let remote = self.config_value(&format!("branch.{branch}.remote"))?;
        let merge = self.config_value(&format!("branch.{branch}.merge"))?;
        match (remote, merge) {
            (Some(remote), Some(merge)) if remote != "." && merge.starts_with("refs/heads/") => {
                // The remote can be an address, with a credential in it, so
                // the error never repeats it.
                if check_remote_name(&remote).is_err()
                    || check_branch(&merge["refs/heads/".len()..]).is_err()
                {
                    return Err(format!(
                        "{branch}'s upstream is not a branch on a named remote. Change it in a terminal, \
                         or push with Push and track."
                    ));
                }
                Ok(Some(Upstream { remote, merge }))
            }
            _ => Ok(None),
        }
    }

    /// The remote to push `branch` to when the user named none: its
    /// `pushRemote`, then `remote.pushDefault`, then its upstream's remote,
    /// then `origin`, then the only remote. `None` when there are several
    /// and none of these says which.
    fn default_push_remote(
        &self,
        branch: Option<&str>,
        remotes: &[String],
    ) -> Result<Option<String>, String> {
        let keys = push_remote_keys(branch);
        let mut values = Vec::new();
        for key in keys {
            values.push(self.config_value(&key)?);
        }
        Ok(choose_push_remote(values, remotes))
    }

    /// Where `request` pushes, or the remotes to choose from when it names
    /// none and there is no default.
    fn push_plan(&self, request: &PushRequest) -> Result<Result<PushPlan, Vec<String>>, String> {
        let branch = match &request.branch {
            Some(branch) => {
                check_branch(branch)?;
                branch.clone()
            }
            None => self.current_branch()?,
        };
        let remotes = self.remote_names()?;
        if remotes.is_empty() {
            return Err("This repository has no remotes. Add one in the Remotes tab first.".into());
        }
        // An upstream git cannot use only matters when the push would
        // follow it: a named remote or "track" sets a new one.
        let upstream = match self.upstream_of(&branch) {
            Ok(upstream) => upstream,
            Err(_) if request.track || request.remote.is_some() => None,
            Err(e) => return Err(e),
        };
        let remote = match &request.remote {
            Some(remote) => {
                check_remote_name(remote)?;
                if !remotes.contains(remote) {
                    return Err(format!("This repository has no remote named {remote}"));
                }
                remote.clone()
            }
            None => match self.default_push_remote(Some(&branch), &remotes)? {
                Some(remote) => remote,
                None => return Ok(Err(remotes)),
            },
        };
        // As git's default `push.default=simple`: always to a branch of the
        // same name, so a branch made from origin/main never lands on
        // origin/main. The outcome names the branch it went to.
        let target = format!("refs/heads/{branch}");
        // A branch whose upstream has another name (one made from
        // origin/main) now tracks the branch it was pushed to, so its
        // "to push" count is about that branch.
        let renamed = upstream.as_ref().is_some_and(|up| up.merge != target);
        let set_upstream = request.track || upstream.is_none() || renamed;
        Ok(Ok(PushPlan {
            branch,
            remote,
            target,
            set_upstream,
        }))
    }

    /// A commit's full hash, or `None` when `rev` names none.
    pub(crate) fn resolve(&self, rev: &str) -> Result<Option<String>, String> {
        let out = self.output_allowing(
            &["rev-parse", "--verify", "--quiet", "--end-of-options", rev],
            "rev-parse",
            Some(1),
        )?;
        let hash = String::from_utf8_lossy(&out).trim().to_string();
        Ok((!hash.is_empty()).then_some(hash))
    }

    /// Commits in `theirs` that `ours` lacks, newest first: up to
    /// [`MAX_LISTED_COMMITS`] of them, and how many in all.
    pub(crate) fn commits_missing_from(
        &self,
        ours: &str,
        theirs: &str,
    ) -> Result<(Vec<RemoteCommit>, u64), String> {
        let range = format!("{ours}..{theirs}");
        let count = self.output(
            &["rev-list", "--count", "--end-of-options", &range],
            "rev-list",
        )?;
        let total = parse_count(&String::from_utf8_lossy(&count))?;
        let limit = format!("--max-count={MAX_LISTED_COMMITS}");
        let out = self.output(
            &[
                "log",
                "--no-show-signature",
                "--format=%H%x1f%s%x1f%an%x1e",
                &limit,
                "--end-of-options",
                &range,
            ],
            "log",
        )?;
        let commits = String::from_utf8_lossy(&out)
            .split('\u{1e}')
            .filter_map(|record| {
                let mut parts = record.trim_start_matches('\n').splitn(3, '\u{1f}');
                let hash = parts.next()?.trim();
                if hash.is_empty() {
                    return None;
                }
                Some(RemoteCommit {
                    hash: hash.to_string(),
                    subject: parts.next().unwrap_or("").to_string(),
                    author: parts.next().unwrap_or("").trim_end().to_string(),
                })
            })
            .collect();
        Ok((commits, total))
    }

    /// Commits `a` has that `b` lacks, and the other way round.
    pub(crate) fn ahead_behind(&self, a: &str, b: &str) -> Result<(u64, u64), String> {
        let range = format!("{a}...{b}");
        let out = self.output(
            &[
                "rev-list",
                "--left-right",
                "--count",
                "--end-of-options",
                &range,
            ],
            "rev-list",
        )?;
        let text = String::from_utf8_lossy(&out);
        match text.split_whitespace().collect::<Vec<_>>().as_slice() {
            [a, b] => Ok((parse_count(a)?, parse_count(b)?)),
            _ => Err(format!(
                "git rev-list printed '{}', which is not two counts",
                text.trim()
            )),
        }
    }

    /// The local branches, other than `rebased`, whose tips are in
    /// `base..tip`. A rebase of `rebased` onto `base` copies those commits,
    /// so these branches would stop being part of it and show as not
    /// merged. Sorted, up to [`MAX_STRANDED_LISTED`], with the full count.
    /// A branch at `base` or behind it is not counted: the rebase keeps it.
    pub(crate) fn stranded_branches(&self, base: &str, tip: &str, rebased: &str) -> Result<(Vec<String>, u64), String> {
        let merged = format!("--merged={}", check_hash(tip)?);
        let not_merged = format!("--no-merged={}", check_hash(base)?);
        let out = self.output(
            &["for-each-ref", "--format=%(refname)", &merged, &not_merged, "refs/heads/"],
            "for-each-ref",
        )?;
        let mut names: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|line| line.strip_prefix("refs/heads/"))
            .filter(|name| *name != rebased)
            .map(str::to_string)
            .collect();
        names.sort();
        let total = names.len() as u64;
        names.truncate(MAX_STRANDED_LISTED);
        Ok((names, total))
    }

    /// Refuse to fetch from `remotes` when a fetch refspec of one writes
    /// anywhere but its own remote branches (`refs/remotes/<name>/`) or
    /// tags, or the remote is a mirror. Such a refspec would let a fetch,
    /// with prune, overwrite or delete local branches.
    pub(crate) fn check_fetch_refspecs(&self, remotes: &[String]) -> Result<(), String> {
        for name in remotes {
            if self
                .config_value(&format!("remote.{name}.mirror"))?
                .is_some_and(|v| v != "false")
            {
                return Err(format!(
                    "The remote {name} is set up as a mirror, so a fetch could replace local branches. Fetch it in a terminal."
                ));
            }
            let key = format!("remote.{name}.fetch");
            let out = self.output_allowing(&["config", "--get-all", &key], "config", Some(1))?;
            for refspec in String::from_utf8_lossy(&out).lines() {
                if !refspec_stays_in_remote(refspec, name) {
                    return Err(format!(
                        "The remote {name} fetches with '{refspec}', which writes outside refs/remotes/{name}/, \
                         so a fetch could overwrite or delete local branches. Fix remote.{name}.fetch in a terminal."
                    ));
                }
            }
        }
        Ok(())
    }

    /// Where the header's Push would go for `branch`, and whether its
    /// upstream has its own name. For the status read: any failure reads
    /// as no remote.
    ///
    /// One `git config` call reads every setting it needs.
    pub(crate) fn push_view(&self, branch: &str) -> (Option<String>, bool) {
        match self.output_allowing(&PUSH_VIEW_ARGS, "config", Some(1)) {
            Ok(out) => push_view_from(&parse_config_list(&out), branch),
            Err(_) => (None, false),
        }
    }
}

/// The `git config` arguments [`GitRepo::push_view`] reads: every branch's
/// upstream and push remote, the default push remote, and every remote's
/// addresses. Exits 1 when nothing matches.
const PUSH_VIEW_ARGS: [&str; 4] = [
    "config",
    "-z",
    "--get-regexp",
    r"^(branch\..+\.(remote|merge|pushremote)|remote\.pushdefault|remote\..+\.(url|pushurl))$",
];

/// `git config -z --get-regexp` output as `(key, value)` pairs, in order.
/// git prints section and variable names in lower case and keeps the
/// branch or remote name as it is.
fn parse_config_list(output: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(output)
        .split('\0')
        .filter(|r| !r.is_empty())
        .map(|record| {
            let (key, value) = record.split_once('\n').unwrap_or((record, ""));
            (key.to_string(), value.to_string())
        })
        .collect()
}

/// [`GitRepo::push_view`] from settings already read. The last value of a
/// key wins, as for `git config --get`.
fn push_view_from(settings: &[(String, String)], branch: &str) -> (Option<String>, bool) {
    let get = |key: &str| {
        settings
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let merge = get(&format!("branch.{branch}.merge"));
    let upstream_remote = get(&format!("branch.{branch}.remote"));
    let same_name = upstream_remote.is_some_and(|r| r != ".")
        && merge.as_deref() == Some(format!("refs/heads/{branch}").as_str());
    let mut remotes: Vec<String> = Vec::new();
    for (key, value) in settings {
        let name = key
            .strip_prefix("remote.")
            .and_then(|rest| rest.strip_suffix(".url").or_else(|| rest.strip_suffix(".pushurl")));
        if let Some(name) = name.filter(|n| !n.is_empty() && !value.is_empty()) {
            if !remotes.iter().any(|r| r == name) {
                remotes.push(name.to_string());
            }
        }
    }
    let values = push_remote_keys(Some(branch)).iter().map(|k| get(&lower_names(k))).collect::<Vec<_>>();
    (choose_push_remote(values, &remotes), same_name)
}

/// `key` as `git config --get-regexp` prints it: the section and the
/// variable in lower case, a branch or remote name between them as it is.
fn lower_names(key: &str) -> String {
    match (key.find('.'), key.rfind('.')) {
        (Some(first), Some(last)) if first < last => format!(
            "{}{}{}",
            key[..first].to_ascii_lowercase(),
            &key[first..last],
            key[last..].to_ascii_lowercase()
        ),
        _ => key.to_ascii_lowercase(),
    }
}

/// The settings that name the remote a push of `branch` goes to, in the
/// order git reads them: its `pushRemote`, then `remote.pushDefault`, then
/// its upstream's remote.
fn push_remote_keys(branch: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(branch) = branch {
        keys.push(format!("branch.{branch}.pushRemote"));
    }
    keys.push("remote.pushDefault".to_string());
    if let Some(branch) = branch {
        keys.push(format!("branch.{branch}.remote"));
    }
    keys
}

/// The first of `values`, read for [`push_remote_keys`], that names one of
/// `remotes`; then `origin`; then the only remote. `None` when there are
/// several and none of these says which.
fn choose_push_remote(values: Vec<Option<String>>, remotes: &[String]) -> Option<String> {
    if let Some(name) = values.into_iter().flatten().find(|name| remotes.contains(name)) {
        return Some(name);
    }
    if remotes.iter().any(|r| r == "origin") {
        return Some("origin".to_string());
    }
    match remotes {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// A count git printed.
fn parse_count(text: &str) -> Result<u64, String> {
    text.trim().parse::<u64>().map_err(|_| {
        format!(
            "git printed '{}' where Automatic expected a count",
            text.trim()
        )
    })
}

/// Whether a fetch refspec of remote `name` writes only under
/// `refs/remotes/<name>/`. A negative refspec (`^...`) and
/// one with no destination write nothing.
pub(crate) fn refspec_stays_in_remote(refspec: &str, name: &str) -> bool {
    let refspec = refspec.trim();
    if refspec.starts_with('^') {
        return true;
    }
    let refspec = refspec.strip_prefix('+').unwrap_or(refspec);
    let Some((_, destination)) = refspec.split_once(':') else {
        return true;
    };
    // Never refs/tags/: git fetches tags anyway, and with --prune a tag
    // refspec deletes local tags the remote lacks.
    destination.is_empty() || destination.starts_with(&format!("refs/remotes/{name}/"))
}

/// A rejected ref in `git push --porcelain` output: its reason in
/// brackets after the summary, such as `fetch first` or `stale info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PushRefusal {
    /// `rejected` (the local git refused) or `remote rejected`.
    pub(crate) summary: String,
    pub(crate) reason: String,
}

/// The refusal of `target` in `git push --porcelain` output, if it was
/// refused. Lines are `flag TAB from:to TAB summary (reason)`.
pub(crate) fn push_refusal(stdout: &str, target: &str) -> Option<PushRefusal> {
    stdout.lines().find_map(|line| {
        let mut parts = line.splitn(3, '\t');
        let flag = parts.next()?;
        let refs = parts.next()?;
        let summary = parts.next()?;
        if flag != "!" || refs.rsplit(':').next() != Some(target) {
            return None;
        }
        let (summary, reason) = match summary.split_once(" (") {
            Some((s, r)) => (s, r.trim_end_matches(')')),
            None => (summary, ""),
        };
        Some(PushRefusal {
            summary: summary.trim_matches(['[', ']']).to_string(),
            reason: reason.to_string(),
        })
    })
}

/// Whether a refusal means the remote has commits the branch lacks.
fn is_not_fast_forward(refusal: &PushRefusal) -> bool {
    refusal.summary == "rejected"
        && matches!(refusal.reason.as_str(), "non-fast-forward" | "fetch first")
}

/// The error for a network action git could not finish, with what it
/// printed. When git or SSH needed to ask the user something, which the
/// Git area cannot do, it says how to answer from a terminal instead.
pub(crate) fn network_error(what: &str, remote: &str, run: &NetRun) -> String {
    let printed = run.printed();
    let lower = printed.to_ascii_lowercase();
    let prompt = [
        "terminal prompts disabled",
        "could not read username",
        "could not read password",
        "authentication failed",
        "permission denied (publickey",
        "host key verification failed",
        "enter passphrase",
        "read_passphrase",
        "can't open /dev/tty",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    let head = if prompt {
        format!(
            "git {what} could not sign in to {remote}. Automatic cannot answer a password, passphrase or host key \
             question. Use the Terminal button to run git {what} there once, or set up a credential helper or \
             ssh-agent, then try again."
        )
    } else {
        format!("git {what} failed.")
    };
    if printed.is_empty() {
        return head;
    }
    format!("{head}\n\n{printed}")
}

impl WriteRepo<'_> {
    /// Fetch `target`, removing remote branches that are gone there.
    pub fn fetch(
        &self,
        target: &FetchTarget,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<(), String> {
        let mut a = args(["fetch", "--progress", "--prune", "--no-recurse-submodules"]);
        let remotes = self.repo.remote_names()?;
        let label = match target {
            FetchTarget::All => {
                self.repo.check_fetch_refspecs(&remotes)?;
                a.extend(args(["--all"]));
                "its remotes".to_string()
            }
            FetchTarget::Remote(name) => {
                if !remotes.contains(name) {
                    return Err(format!("This repository has no remote named {name}"));
                }
                self.repo.check_fetch_refspecs(std::slice::from_ref(name))?;
                a.extend(args(["--end-of-options", name]));
                name.clone()
            }
        };
        let run = self.run_network(&a, "fetch", Kind::Refs, progress)?;
        if run.success {
            return Ok(());
        }
        Err(network_error("fetch", &label, &run))
    }

    /// Bring the current branch up to its upstream. Fetches the
    /// upstream's remote first. A branch that is only behind moves forward
    /// whatever `mode` says. When both sides have commits, `mode` says
    /// what happens: nothing, a merge or a rebase. A merge or rebase needs
    /// a clean working tree, runs with hooks off as every tree write does,
    /// and may stop on conflicts. A pull that uncommitted changes would
    /// overwrite stops before changing anything, as git does. A rebase
    /// that would rewrite commits other local branches point at stops
    /// first with [`PullOutcome::WouldStrand`], unless `strand_ok`.
    pub fn pull(&self, mode: PullMode, strand_ok: bool, progress: &Arc<dyn ProgressSink>) -> Result<PullOutcome, String> {
        let branch = self.repo.current_branch()?;
        let Some(upstream) = self.repo.upstream_of(&branch)? else {
            return Err(format!(
                "{branch} has no upstream on a remote, so there is nothing to pull. Push it first: that sets one."
            ));
        };
        // The upstream's remote must be one this repository defines, never
        // an address or a path written straight into branch.<name>.remote.
        if !self.repo.remote_names()?.contains(&upstream.remote) {
            return Err(format!(
                "{branch}'s upstream names {}, which is not one of this repository's remotes. Push with Push and track to set a new one.",
                upstream.remote
            ));
        }
        self.repo
            .check_fetch_refspecs(std::slice::from_ref(&upstream.remote))?;
        let a = args([
            "fetch",
            "--progress",
            "--no-recurse-submodules",
            "--end-of-options",
            &upstream.remote,
        ]);
        let run = self.run_network(&a, "fetch", Kind::Refs, progress)?;
        if !run.success {
            return Err(network_error("pull", &upstream.remote, &run));
        }
        let tracking = self.tracking_ref(&branch)?;
        let short = tracking
            .strip_prefix("refs/remotes/")
            .unwrap_or(&tracking)
            .to_string();
        let Some(theirs) = self.repo.resolve(&tracking)? else {
            return Err(format!(
                "{short} is not on the remote any more, so there is nothing to pull."
            ));
        };
        let Some(ours) = self.repo.resolve("HEAD")? else {
            return Err("This branch has no commits yet.".into());
        };
        let (ahead, behind) = self.repo.ahead_behind(&ours, &theirs)?;
        if behind == 0 {
            return Ok(PullOutcome::UpToDate);
        }
        if ahead > 0 {
            return match mode {
                PullMode::FastForward => Ok(PullOutcome::Diverged {
                    upstream: short,
                    ahead,
                    behind,
                }),
                PullMode::Rebase if !strand_ok => match self.repo.stranded_branches(&theirs, &ours, &branch)? {
                    (_, 0) => self.pull_diverged(mode, &branch, &short, ours, theirs, progress),
                    (branches, total) => Ok(PullOutcome::WouldStrand { branches, total }),
                },
                PullMode::Merge | PullMode::Rebase => self.pull_diverged(mode, &branch, &short, ours, theirs, progress),
            };
        }
        // With `merge.autoStash`, git puts the changes back with a stash
        // apply that prints a status, which would run git inside a submodule
        // the pull just brought in, before the trust scan could see it.
        let merge = args([
            "merge",
            "--no-autostash",
            "--ff-only",
            "--no-edit",
            "--end-of-options",
            &theirs,
        ]);
        let run = self.run_network(&merge, "pull", Kind::Tree, progress)?;
        if !run.success {
            return Err(pull_error(&run));
        }
        Ok(PullOutcome::Updated {
            from: ours,
            to: theirs,
            commits: behind,
        })
    }

    /// The merge or rebase step of a pull whose branch and upstream both
    /// have commits: `ours` and `theirs` are their commits now.
    fn pull_diverged(
        &self,
        mode: PullMode,
        branch: &str,
        upstream: &str,
        ours: String,
        theirs: String,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<PullOutcome, String> {
        if let Some(block) = self.repo.integrate_blocked()? {
            return Err(block.to_string());
        }
        let message;
        let a = match mode {
            PullMode::Merge => {
                message = super::MessageFile::new(&format!("Merge remote-tracking branch '{upstream}' into {branch}"))?;
                let mut a = args(["merge", "--no-edit"]);
                a.push(message.arg());
                a.extend(args(["--end-of-options", &theirs]));
                a
            }
            _ => {
                let mut a = super::integrate::rebase_args();
                a.extend(args(["--end-of-options", &theirs]));
                a
            }
        };
        let what = if mode == PullMode::Merge { "merge" } else { "rebase" };
        let run = self.run_network(&a, what, Kind::Tree, progress)?;
        if !run.success {
            let outcome = self.stopped_or(pull_error(&run))?;
            self.remember_start(&outcome, branch, &ours);
            return match outcome {
                super::integrate::IntegrateOutcome::Stopped { operation, conflicts } => {
                    Ok(PullOutcome::Stopped { operation, conflicts })
                }
                _ => Err(pull_error(&run)),
            };
        }
        let to = self
            .repo
            .resolve(&format!("refs/heads/{branch}"))?
            .ok_or_else(|| format!("{branch} is gone after the pull."))?;
        let action = if mode == PullMode::Merge { MoveAction::Merge } else { MoveAction::Rebase };
        let moved = Recorded::BranchMoved { action, branch: branch.to_string(), before: Some(ours.clone()), after: to.clone() };
        self.record(moved, format!("Pull into {branch} with a {what}"));
        Ok(match mode {
            PullMode::Merge => PullOutcome::Merged { from: ours, to },
            _ => PullOutcome::Rebased { from: ours, to },
        })
    }

    /// The remote-tracking ref of `branch`'s upstream, such as
    /// `refs/remotes/origin/main`.
    fn tracking_ref(&self, branch: &str) -> Result<String, String> {
        let local = format!("refs/heads/{branch}");
        let out = self.repo.output(
            &[
                "for-each-ref",
                "--format=%(upstream)",
                "--end-of-options",
                &local,
            ],
            "for-each-ref",
        )?;
        let tracking = String::from_utf8_lossy(&out).trim().to_string();
        if !tracking.starts_with("refs/remotes/") {
            return Err(format!(
                "git found no remote branch for {branch}'s upstream. Fetch, then try again."
            ));
        }
        Ok(tracking)
    }

    /// Push a local branch. See [`PushRequest`] and [`PushOutcome`].
    pub fn push(
        &self,
        request: &PushRequest,
        policy: PushPolicy,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<PushOutcome, String> {
        let plan = match self.repo.push_plan(request)? {
            Ok(plan) => plan,
            Err(remotes) => return Ok(PushOutcome::ChooseRemote { remotes }),
        };
        let expected = request.expected.as_deref().map(check_hash).transpose()?;
        let mut a = args([
            "push",
            "--progress",
            "--porcelain",
            "--recurse-submodules=no",
        ]);
        if plan.set_upstream {
            a.extend(args(["--set-upstream"]));
        }
        if let Some(expected) = &expected {
            // The lease names the exact commit the user saw, which is the
            // protection: git refuses if the remote branch is anywhere else.
            // `--force-if-includes` does nothing beside an exact-hash lease;
            // it stays so a future change to a bare lease keeps the check.
            a.extend(args([
                format!("--force-with-lease={}:{}", plan.target, expected),
                "--force-if-includes".to_string(),
            ]));
        }
        self.check_push_target(&plan.remote, policy)?;
        let refspec = format!("refs/heads/{}:{}", plan.branch, plan.target);
        a.extend(args(["--end-of-options", &plan.remote, &refspec]));
        let run = self.run_network(&a, "push", Kind::Refs, progress)?;
        let short = plan
            .target
            .strip_prefix("refs/heads/")
            .unwrap_or(&plan.target)
            .to_string();
        if run.success {
            return Ok(PushOutcome::Pushed {
                remote: plan.remote,
                target: short,
                set_upstream: plan.set_upstream,
            });
        }
        match push_refusal(&run.stdout, &plan.target) {
            Some(refusal) if expected.is_some() && refusal.reason == "stale info" => Err(format!(
                "{}/{} changed after Automatic checked it, so nothing was pushed. Push again to see what is there now.",
                plan.remote, short
            )),
            Some(refusal) if expected.is_none() && is_not_fast_forward(&refusal) => {
                self.rejected(&plan, &short, progress)
            }
            _ => Err(network_error("push", &plan.remote, &run)),
        }
    }

    /// A rejected push: fetch the remote branch to name the commits a
    /// replacing push would remove, and the commit it must still be at.
    fn rejected(
        &self,
        plan: &PushPlan,
        short: &str,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<PushOutcome, String> {
        self.repo
            .check_fetch_refspecs(std::slice::from_ref(&plan.remote))?;
        let a = args([
            "fetch",
            "--progress",
            "--no-recurse-submodules",
            "--end-of-options",
            &plan.remote,
            &plan.target,
        ]);
        let run = self.run_network(&a, "fetch", Kind::Refs, progress)?;
        if !run.success {
            return Err(network_error("fetch", &plan.remote, &run));
        }
        let fetched = std::fs::read_to_string(self.paths.git_dir.join("FETCH_HEAD"))
            .map_err(|e| format!("Could not read what git fetched: {e}"))?;
        let expected = fetched
            .lines()
            .next()
            .and_then(|line| line.split('\t').next())
            .map(check_hash)
            .transpose()?
            .ok_or_else(|| format!("git fetched nothing for {}/{short}.", plan.remote))?;
        let local = format!("refs/heads/{}", plan.branch);
        let (commits, total) = self.repo.commits_missing_from(&local, &expected)?;
        Ok(PushOutcome::Rejected {
            remote: plan.remote.clone(),
            target: short.to_string(),
            expected,
            commits,
            total,
        })
    }

    /// Push tag `name` alone, never every tag. `remote` `None` uses the
    /// default remote; with several and no default the outcome asks.
    pub fn push_tag(
        &self,
        name: &str,
        remote: Option<&str>,
        policy: PushPolicy,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<PushOutcome, String> {
        check_tag(name)?;
        let Some(remote) = self.tag_remote(remote)? else {
            return Ok(PushOutcome::ChooseRemote {
                remotes: self.repo.remote_names()?,
            });
        };
        let full = format!("refs/tags/{name}");
        if self.repo.resolve(&full)?.is_none() {
            return Err(format!("There is no tag named {name} here."));
        }
        let refspec = format!("{full}:{full}");
        let mut a = args([
            "push",
            "--progress",
            "--porcelain",
            "--recurse-submodules=no",
        ]);
        self.check_push_target(&remote, policy)?;
        a.extend(args(["--end-of-options", &remote, &refspec]));
        let run = self.run_network(&a, "push", Kind::Refs, progress)?;
        if run.success {
            return Ok(PushOutcome::Pushed {
                remote,
                target: name.to_string(),
                set_upstream: false,
            });
        }
        if push_refusal(&run.stdout, &full).is_some_and(|r| r.reason == "already exists") {
            return Err(format!(
                "{remote} already has a different tag named {name}, so nothing was pushed. Automatic does not \
                 replace tags on a remote."
            ));
        }
        Err(network_error("push", &remote, &run))
    }

    /// Delete tag `name` on `remote`. The tag here stays.
    pub fn delete_remote_tag(
        &self,
        name: &str,
        remote: &str,
        policy: PushPolicy,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<PushOutcome, String> {
        check_tag(name)?;
        check_remote_name(remote)?;
        if !self.repo.remote_names()?.iter().any(|r| r == remote) {
            return Err(format!("This repository has no remote named {remote}"));
        }
        let full = format!("refs/tags/{name}");
        let mut a = args(["push", "--porcelain", "--recurse-submodules=no", "--delete"]);
        self.check_push_target(remote, policy)?;
        a.extend(args(["--end-of-options", remote, &full]));
        let run = self.run_network(&a, "push", Kind::Refs, progress)?;
        if run.success {
            return Ok(PushOutcome::Pushed {
                remote: remote.to_string(),
                target: name.to_string(),
                set_upstream: false,
            });
        }
        Err(network_error("push", remote, &run))
    }

    /// Refuse a push to `remote` when `policy` says so and any address
    /// the push would go to, after git's `pushInsteadOf` and `insteadOf`
    /// rewrites, is a folder on this computer. Pushing to a local
    /// repository runs that repository's receive-side hooks and settings
    /// as the user, and it can be a repository shipped inside the project.
    fn check_push_target(&self, remote: &str, policy: PushPolicy) -> Result<(), String> {
        if policy == PushPolicy::AllowLocal {
            return Ok(());
        }
        match push_block(&self.repo.push_addresses(), remote) {
            None => Ok(()),
            Some(PushBlock::LocalFolder) => Err(format!(
                "The remote {remote} is a folder on this computer, and pushing there runs that repository's own hooks. \
                 Automatic does not push to local folders. Use the Terminal button to push to {remote} there."
            )),
            Some(PushBlock::Unknown { reason }) => Err(format!(
                "{reason} So Automatic does not push to {remote}. Use the Terminal button to push there."
            )),
        }
    }

    /// The remote a tag goes to: the named one, else the default.
    fn tag_remote(&self, remote: Option<&str>) -> Result<Option<String>, String> {
        let remotes = self.repo.remote_names()?;
        if remotes.is_empty() {
            return Err("This repository has no remotes. Add one in the Remotes tab first.".into());
        }
        match remote {
            Some(remote) => {
                check_remote_name(remote)?;
                if !remotes.iter().any(|r| r == remote) {
                    return Err(format!("This repository has no remote named {remote}"));
                }
                Ok(Some(remote.to_string()))
            }
            None => self.repo.default_push_remote(None, &remotes),
        }
    }
}

/// The error for the fast-forward step of a pull. Uncommitted changes that
/// would be overwritten get a plain message naming the files.
fn pull_error(run: &NetRun) -> String {
    let printed = run.printed();
    let overwritten = printed.contains("would be overwritten by merge");
    if !overwritten {
        return network_error("pull", "the upstream", run);
    }
    let files: Vec<&str> = printed
        .lines()
        .filter(|l| l.starts_with('\t'))
        .map(str::trim)
        .collect();
    let mut message = String::from(
        "Pull stopped before changing anything: it would overwrite changes you have not committed. \
         Commit or stash them, then pull again.",
    );
    if !files.is_empty() {
        message.push_str("\n\n");
        message.push_str(&files.join("\n"));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_push_view_reads_one_config_list() {
        let list = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let settings = list(&[
            ("remote.origin.url", "https://e/x"),
            ("remote.up.url", "https://e/y"),
            ("branch.Feat.remote", "origin"),
            ("branch.Feat.merge", "refs/heads/Feat"),
            ("branch.Feat.pushremote", "up"),
        ]);
        assert_eq!(push_view_from(&settings, "Feat"), (Some("up".into()), true));
        assert_eq!(lower_names("branch.Feat.pushRemote"), "branch.Feat.pushremote");
        assert_eq!(lower_names("remote.pushDefault"), "remote.pushdefault");
        let other = list(&[
            ("remote.a.url", "https://e/x"),
            ("remote.b.url", "https://e/y"),
            ("branch.main.remote", "a"),
            ("branch.main.merge", "refs/heads/trunk"),
        ]);
        assert_eq!(push_view_from(&other, "main"), (Some("a".into()), false));
        let none = list(&[("remote.a.url", "x"), ("remote.b.url", "y")]);
        assert_eq!(push_view_from(&none, "main"), (None, false));
        let default = list(&[("remote.a.url", "x"), ("remote.b.url", "y"), ("remote.pushdefault", "b")]);
        assert_eq!(push_view_from(&default, "main").0.as_deref(), Some("b"));
    }

    #[test]
    fn counts_git_cannot_be_read_are_errors_not_zero() {
        assert_eq!(parse_count(" 3\n").unwrap(), 3);
        assert!(parse_count("").is_err());
        assert!(parse_count("warning: x")
            .unwrap_err()
            .contains("warning: x"));
    }

    #[test]
    fn porcelain_refusals_name_their_reason() {
        let out =
            "To ../bare.git\n!\trefs/heads/main:refs/heads/main\t[rejected] (fetch first)\nDone\n";
        let refusal = push_refusal(out, "refs/heads/main").unwrap();
        assert_eq!(refusal.summary, "rejected");
        assert_eq!(refusal.reason, "fetch first");
        assert!(is_not_fast_forward(&refusal));
        let stale = "!\trefs/heads/main:refs/heads/main\t[rejected] (stale info)\n";
        assert_eq!(
            push_refusal(stale, "refs/heads/main").unwrap().reason,
            "stale info"
        );
        assert!(!is_not_fast_forward(
            &push_refusal(stale, "refs/heads/main").unwrap()
        ));
        let hook =
            "!\trefs/heads/main:refs/heads/main\t[remote rejected] (pre-receive hook declined)\n";
        let refusal = push_refusal(hook, "refs/heads/main").unwrap();
        assert_eq!(refusal.summary, "remote rejected");
        assert!(
            !is_not_fast_forward(&refusal),
            "a server's refusal is never forced past"
        );
        assert_eq!(
            push_refusal(
                "*\trefs/heads/x:refs/heads/x\t[new branch]\n",
                "refs/heads/x"
            ),
            None
        );
        assert_eq!(push_refusal(out, "refs/heads/other"), None);
    }

    #[test]
    fn a_question_git_could_not_ask_points_to_the_terminal() {
        let run = NetRun {
            success: false,
            stdout: String::new(),
            stderr: "fatal: could not read Username for 'https://example.com': terminal prompts disabled".into(),
        };
        let err = network_error("fetch", "origin", &run);
        assert!(
            err.starts_with("git fetch could not sign in to origin."),
            "{err}"
        );
        assert!(err.contains("Terminal button"), "{err}");
        let ssh = NetRun {
            success: false,
            stdout: String::new(),
            stderr: "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.".into(),
        };
        assert!(network_error("push", "origin", &ssh).contains("Terminal button"));
        let other = NetRun {
            success: false,
            stdout: String::new(),
            stderr: "fatal: 'nowhere' does not appear to be a git repository".into(),
        };
        assert!(!network_error("fetch", "origin", &other).contains("Terminal"));
    }

    #[test]
    fn a_pull_blocked_by_changes_names_the_files() {
        let run = NetRun {
            success: false,
            stdout: "Updating 1111..2222\n".into(),
            stderr: "error: Your local changes to the following files would be overwritten by merge:\n\ta.txt\n\tsrc/b.rs\nPlease commit your changes or stash them before you merge.\nAborting".into(),
        };
        let err = pull_error(&run);
        assert!(
            err.starts_with("Pull stopped before changing anything"),
            "{err}"
        );
        assert!(err.ends_with("a.txt\nsrc/b.rs"), "{err}");
    }
}
