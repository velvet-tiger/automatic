use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::project_registry::RegistryEntry;
use super::remote_sources::fold_name;
use super::tasks::{StoredTaskTracker, TaskError, TaskTracker};
use super::*;

// ── Profile confirmation ─────────────────────────────────────────────────────
//
// `profiles` arrives in a committed `.automatic.json`, so a repository can
// name any profile in this machine's library. A name is applied only once this
// checkout has confirmed it, or a group this checkout joined provides it.
// Until then it is pending, and reconcile treats it like a missing profile:
// nothing is added, removed or rewritten.
//
// The decisions live only in the registry pointer, like `local_read_only`, so
// no file in a repository can grant one. Group members are stored by project
// `id`, and a repository chooses its committed `id`, so listing a checkout is
// not enough: it must have joined on this machine. A group record is no proof
// either, because a repository can commit `.automatic/project.json`.

const CONFIRMED_FIELD: &str = "local_confirmed_profiles";
const IGNORED_FIELD: &str = "local_ignored_profiles";
const GROUPS_FIELD: &str = "local_confirmed_groups";
const DEPARTED_FIELD: &str = "local_departed_groups";
const RELEASING_FIELD: &str = "local_releasing_profiles";
const CONFIRMED_CONTEXTS_FIELD: &str = "local_confirmed_contexts";
const IGNORED_CONTEXTS_FIELD: &str = "local_ignored_contexts";
const CONFIRMED_INTEGRATIONS_FIELD: &str = "local_confirmed_integrations";
const IGNORED_INTEGRATIONS_FIELD: &str = "local_ignored_integrations";
const INTEGRATION_ACCOUNTS_FIELD: &str = "local_integration_accounts";
const AWAITING_FIELD: &str = "local_awaiting_confirmation";
const WRITABLE_FOLDERS_FIELD: &str = "local_writable_folders";
const WRITABLE_NOTICE_FIELD: &str = "local_writable_folders_notice_hidden";
const AUTO_COMMIT_FIELD: &str = "local_auto_commit";
const TASK_TRACKER_FIELD: &str = "local_task_tracker";
/// Whether this checkout is archived. Changed only by
/// `core::set_project_archived`; kept here so every pointer write keeps it.
const ARCHIVED_FIELD: &str = "local_archived";
const PROJECT_SERVERS_FIELD: &str = "local_confirmed_project_servers_id";
const IGNORED_PROJECT_SERVERS_FIELD: &str = "local_ignored_project_servers_id";
const MIGRATION_MARKER: &str = "profiles_confirmed_migrated";
const CONTEXT_MIGRATION_MARKER: &str = "contexts_confirmed_migrated";

/// What this checkout has decided about the profile names it was given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProfileDecisions {
    confirmed: Vec<String>,
    ignored: Vec<String>,
    groups: Vec<String>,
    departed: Vec<String>,
    releasing: Vec<String>,
    confirmed_contexts: Vec<String>,
    ignored_contexts: Vec<String>,
    confirmed_integrations: Vec<String>,
    ignored_integrations: Vec<String>,
    /// Integration id to connection id.
    integration_accounts: BTreeMap<String, String>,
    awaiting_confirmation: bool,
    writable_folders: Vec<String>,
    writable_notice_hidden: bool,
    auto_commit: Option<bool>,
    task_tracker: Option<StoredTaskTracker>,
    project_servers_id: Option<String>,
    ignored_project_servers_id: Option<String>,
    archived: bool,
}

impl ProfileDecisions {
    fn of_pointer(pointer: &serde_json::Value) -> Self {
        Self {
            confirmed: pointer_names(pointer, CONFIRMED_FIELD),
            ignored: pointer_names(pointer, IGNORED_FIELD),
            groups: pointer_names(pointer, GROUPS_FIELD),
            departed: pointer_names(pointer, DEPARTED_FIELD),
            releasing: pointer_names(pointer, RELEASING_FIELD),
            confirmed_contexts: pointer_names(pointer, CONFIRMED_CONTEXTS_FIELD),
            ignored_contexts: pointer_names(pointer, IGNORED_CONTEXTS_FIELD),
            confirmed_integrations: pointer_names(pointer, CONFIRMED_INTEGRATIONS_FIELD),
            ignored_integrations: pointer_names(pointer, IGNORED_INTEGRATIONS_FIELD),
            integration_accounts: pointer_map(pointer, INTEGRATION_ACCOUNTS_FIELD),
            awaiting_confirmation: pointer
                .get(AWAITING_FIELD)
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            writable_folders: pointer_names(pointer, WRITABLE_FOLDERS_FIELD),
            writable_notice_hidden: pointer
                .get(WRITABLE_NOTICE_FIELD)
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            auto_commit: pointer.get(AUTO_COMMIT_FIELD).and_then(|v| v.as_bool()),
            task_tracker: StoredTaskTracker::of_value(pointer.get(TASK_TRACKER_FIELD)),
            project_servers_id: pointer_id(pointer, PROJECT_SERVERS_FIELD),
            ignored_project_servers_id: pointer_id(pointer, IGNORED_PROJECT_SERVERS_FIELD),
            archived: pointer_is_archived(pointer),
        }
    }

    /// The decisions in a pointer file, read afresh so a writer keeps a change
    /// another process made after it read the project. `None` for a missing
    /// or unparseable file.
    fn of_file(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        let pointer: serde_json::Value = serde_json::from_str(&raw).ok()?;
        Some(Self::of_pointer(&pointer))
    }

    fn of_entry(entry: &RegistryEntry) -> Self {
        entry.contents.as_ref().map(Self::of_pointer).unwrap_or_default()
    }

    pub(crate) fn of_project(project: &Project) -> Self {
        Self {
            confirmed: project.local_confirmed_profiles.clone(),
            ignored: project.local_ignored_profiles.clone(),
            groups: project.local_confirmed_groups.clone(),
            departed: project.local_departed_groups.clone(),
            releasing: project.local_releasing_profiles.clone(),
            confirmed_contexts: project.local_confirmed_contexts.clone(),
            ignored_contexts: project.local_ignored_contexts.clone(),
            confirmed_integrations: project.local_confirmed_integrations.clone(),
            ignored_integrations: project.local_ignored_integrations.clone(),
            integration_accounts: project.local_integration_accounts.clone(),
            awaiting_confirmation: project.local_awaiting_confirmation,
            writable_folders: project.local_writable_folders.clone(),
            writable_notice_hidden: project.local_writable_folders_notice_hidden,
            auto_commit: project.local_auto_commit,
            task_tracker: project.local_task_tracker.clone(),
            project_servers_id: project.local_confirmed_project_servers_id.clone(),
            ignored_project_servers_id: project.local_ignored_project_servers_id.clone(),
            archived: project.local_archived,
        }
    }

    pub(crate) fn apply_to(self, project: &mut Project) {
        project.local_confirmed_profiles = self.confirmed;
        project.local_ignored_profiles = self.ignored;
        project.local_confirmed_groups = self.groups;
        project.local_departed_groups = self.departed;
        project.local_releasing_profiles = self.releasing;
        project.local_confirmed_contexts = self.confirmed_contexts;
        project.local_ignored_contexts = self.ignored_contexts;
        project.local_confirmed_integrations = self.confirmed_integrations;
        project.local_ignored_integrations = self.ignored_integrations;
        project.local_integration_accounts = self.integration_accounts;
        project.local_awaiting_confirmation = self.awaiting_confirmation;
        project.local_writable_folders = self.writable_folders;
        project.local_writable_folders_notice_hidden = self.writable_notice_hidden;
        project.local_auto_commit = self.auto_commit;
        project.local_task_tracker = self.task_tracker;
        project.local_confirmed_project_servers_id = self.project_servers_id;
        project.local_ignored_project_servers_id = self.ignored_project_servers_id;
        project.local_archived = self.archived;
    }

    fn write_to(&self, map: &mut serde_json::Map<String, serde_json::Value>) {
        for (field, names) in [
            (CONFIRMED_FIELD, &self.confirmed),
            (IGNORED_FIELD, &self.ignored),
            (GROUPS_FIELD, &self.groups),
            (DEPARTED_FIELD, &self.departed),
            (RELEASING_FIELD, &self.releasing),
            (CONFIRMED_CONTEXTS_FIELD, &self.confirmed_contexts),
            (IGNORED_CONTEXTS_FIELD, &self.ignored_contexts),
            (CONFIRMED_INTEGRATIONS_FIELD, &self.confirmed_integrations),
            (IGNORED_INTEGRATIONS_FIELD, &self.ignored_integrations),
            (WRITABLE_FOLDERS_FIELD, &self.writable_folders),
        ] {
            if names.is_empty() {
                map.remove(field);
            } else {
                map.insert(field.into(), names.clone().into());
            }
        }
        if self.integration_accounts.is_empty() {
            map.remove(INTEGRATION_ACCOUNTS_FIELD);
        } else {
            map.insert(
                INTEGRATION_ACCOUNTS_FIELD.into(),
                serde_json::json!(self.integration_accounts),
            );
        }
        for (field, on) in [
            (AWAITING_FIELD, self.awaiting_confirmation),
            (WRITABLE_NOTICE_FIELD, self.writable_notice_hidden),
            (ARCHIVED_FIELD, self.archived),
        ] {
            if on {
                map.insert(field.into(), true.into());
            } else {
                map.remove(field);
            }
        }
        match self.auto_commit {
            Some(on) => {
                map.insert(AUTO_COMMIT_FIELD.into(), on.into());
            }
            None => {
                map.remove(AUTO_COMMIT_FIELD);
            }
        }
        match &self.task_tracker {
            Some(tracker) => {
                map.insert(TASK_TRACKER_FIELD.into(), tracker.to_value());
            }
            None => {
                map.remove(TASK_TRACKER_FIELD);
            }
        }
        for (field, id) in [
            (PROJECT_SERVERS_FIELD, &self.project_servers_id),
            (IGNORED_PROJECT_SERVERS_FIELD, &self.ignored_project_servers_id),
        ] {
            match id {
                Some(id) => {
                    map.insert(field.into(), id.clone().into());
                }
                None => {
                    map.remove(field);
                }
            }
        }
    }
}

/// A non-empty string field of a pointer, or `None`.
fn pointer_id(pointer: &serde_json::Value, field: &str) -> Option<String> {
    pointer
        .get(field)
        .and_then(|v| v.as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// The string values of an object field of a pointer.
fn pointer_map(pointer: &serde_json::Value, field: &str) -> BTreeMap<String, String> {
    pointer
        .get(field)
        .and_then(|v| v.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
        .collect()
}

fn pointer_names(pointer: &serde_json::Value, field: &str) -> Vec<String> {
    pointer
        .get(field)
        .and_then(|v| v.as_array())
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Put `project`'s decisions into a pointer being built.
pub(crate) fn write_profile_decisions(project: &Project, pointer: &mut serde_json::Value) {
    if let Some(map) = pointer.as_object_mut() {
        ProfileDecisions::of_project(project).write_to(map);
    }
}

/// Keep the decisions already in the pointer file at `path`. `pointer` was
/// built from a project that may have been read before they changed, and only
/// the functions in this file change them.
pub(crate) fn keep_stored_profile_decisions(path: &Path, pointer: &mut serde_json::Value) {
    let Some(stored) = ProfileDecisions::of_file(path) else {
        return;
    };
    if let Some(map) = pointer.as_object_mut() {
        stored.write_to(map);
    }
}

/// Set `project`'s decisions and `local_key` from the stored entry for
/// `ident`, so stale or edited data cannot change them. The editor's copy can
/// lack the key, and its name may belong to another checkout.
///
/// With no entry, only a project being created keeps its names: the user chose
/// them in the app.
pub fn load_profile_decisions(
    ident: &str,
    project: &mut Project,
    creating: bool,
) -> Result<(), String> {
    match resolve_registry_entry(ident)? {
        Some(entry) => {
            ProfileDecisions::of_entry(&entry).apply_to(project);
            project.local_key = entry.local_key().unwrap_or_default().to_string();
        }
        None => {
            ProfileDecisions::default().apply_to(project);
            if creating {
                project.local_confirmed_profiles =
                    project.profiles.iter().map(|name| canonical_profile_name(name)).collect();
                project.local_confirmed_contexts = project.contexts.clone();
            }
        }
    }
    Ok(())
}

/// Set `project`'s decisions from `entry`. A new project has no entry, and
/// keeps what its creator gave it.
pub(crate) fn keep_entry_profile_decisions(entry: Option<&RegistryEntry>, project: &mut Project) {
    if let Some(entry) = entry {
        ProfileDecisions::of_entry(entry).apply_to(project);
    }
}

// ── Pending names ────────────────────────────────────────────────────────────

/// The groups `project` has joined on this machine that still list it. Group
/// files are read only for a checkout that joined one. The checkout is found
/// by its `local_key`, never by its name or committed `id`. An error means a
/// group file could not be read, so what the checkout has joined is unknown.
pub(crate) fn joined_groups(project: &Project) -> Result<Vec<ProjectGroup>, String> {
    if project.local_confirmed_groups.is_empty() || project.local_key.is_empty() {
        return Ok(Vec::new());
    }
    let mut groups = groups_listing(&project.local_key)?;
    groups.retain(|group| project.local_confirmed_groups.contains(&group.name));
    Ok(groups)
}

/// [`joined_groups`] for one project, read at most once and only when first
/// asked for. One read of a project derives several pending lists from it,
/// and each group lookup reads the whole project registry.
pub(crate) struct LazyJoinedGroups<'a> {
    project: &'a Project,
    groups: std::cell::OnceCell<Result<Vec<ProjectGroup>, String>>,
}

impl<'a> LazyJoinedGroups<'a> {
    pub(crate) fn new(project: &'a Project) -> Self {
        Self {
            project,
            groups: std::cell::OnceCell::new(),
        }
    }

    /// The joined groups, or why a group file could not be read.
    pub(crate) fn get(&self) -> &Result<Vec<ProjectGroup>, String> {
        self.groups.get_or_init(|| joined_groups(self.project))
    }
}

/// True when `a` and `b` name the same profile file on a case-insensitive filesystem.
pub(crate) fn same_profile(a: &str, b: &str) -> bool {
    fold_name(a) == fold_name(b)
}

/// The library's spelling of `name`. Profiles are files, so on a
/// case-insensitive filesystem `Base` opens `base.json`.
fn canonical_profile_name(name: &str) -> String {
    let Ok(names) = list_project_profiles() else {
        return name.to_string();
    };
    if names.iter().any(|n| n == name) {
        return name.to_string();
    }
    names
        .into_iter()
        .find(|n| same_profile(n, name))
        .unwrap_or_else(|| name.to_string())
}

pub(crate) fn is_confirmed(confirmed: &[String], name: &str) -> bool {
    confirmed.iter().any(|n| n == name) || confirmed.contains(&canonical_profile_name(name))
}

/// Names in `project.profiles` that this checkout has not confirmed and that
/// no group it joined provides.
pub(crate) fn unconfirmed_profiles(project: &Project) -> Vec<String> {
    unconfirmed_profiles_in(project, &LazyJoinedGroups::new(project))
}

/// [`unconfirmed_profiles`] with the joined groups read through `joined`.
pub(crate) fn unconfirmed_profiles_in(project: &Project, joined: &LazyJoinedGroups) -> Vec<String> {
    let mut names: Vec<String> = project
        .profiles
        .iter()
        .filter(|name| !is_confirmed(&project.local_confirmed_profiles, name))
        .cloned()
        .collect();
    if names.is_empty() {
        return names;
    }
    // With a group file unreadable, every name stays pending. The stored group
    // records cannot vouch for one: a repository can forge them, and pending
    // only holds a name back, it releases nothing.
    if let Ok(groups) = joined.get() {
        names.retain(|name| !groups.iter().any(|group| group.profiles.contains(name)));
    }
    names
}

/// Accept `profile` on the in-memory `project`, for the reconcile of an
/// attach. [`confirm_project_profile`] records it once the attach is saved, so
/// a failure in between leaves the name pending.
pub fn accept_profile(project: &mut Project, profile: &str) {
    add_name(&mut project.local_confirmed_profiles, &canonical_profile_name(profile));
}

/// Whether `name` is listed by `project` but not applied on this checkout.
pub fn profile_is_unconfirmed(project: &Project, name: &str) -> bool {
    project.profiles.iter().any(|p| p == name)
        && unconfirmed_profiles(project).iter().any(|p| p == name)
}

/// Unconfirmed names this machine has a profile for. A name with no profile
/// is left out: it is reported as missing, and there is nothing to attach.
///
/// `joined` reads the project's joined groups, so a caller deriving several
/// lists reads them once.
pub(crate) fn pending_profile_names(project: &Project, joined: &LazyJoinedGroups) -> Vec<String> {
    unconfirmed_profiles_in(project, joined)
        .into_iter()
        .filter(|name| read_project_profile_parsed(name).is_ok())
        .collect()
}

/// Slugs in `project.contexts` that this checkout has not confirmed and that
/// no group it joined or profile it applies lists. Like [`unconfirmed_profiles`], this
/// reads the groups leniently, for a notice. What agents are offered comes
/// from `project_context_entries`, which fails closed.
///
/// `joined` reads the project's joined groups, so a caller deriving several
/// lists reads them once.
pub(crate) fn pending_context_slugs(project: &Project, joined: &LazyJoinedGroups) -> Vec<String> {
    let mut slugs: Vec<String> = project
        .contexts
        .iter()
        .filter(|slug| !project.local_confirmed_contexts.contains(slug))
        .cloned()
        .collect();
    if slugs.is_empty() {
        return slugs;
    }
    // Unknown groups grant nothing, so the slugs stay pending.
    let groups: &[ProjectGroup] = joined.get().as_deref().unwrap_or_default();
    slugs.retain(|slug| !groups.iter().any(|group| group.contexts.contains(slug)));
    let profiles = applied_profiles_in(project, joined);
    slugs.retain(|slug| !profiles.iter().any(|profile| profile.contexts.contains(slug)));
    slugs.retain(|slug| read_context(slug).is_ok());
    slugs
}

/// The id whose project MCP servers `project` may see and sync: its `id`,
/// when this checkout accepted that id. `None` otherwise, which offers global
/// servers only, as for a project with no id.
pub fn accepted_mcp_scope_id(project: &Project) -> Option<&str> {
    let id = project.id.as_str();
    (!id.is_empty() && project.local_confirmed_project_servers_id.as_deref() == Some(id))
        .then_some(id)
}

/// Library servers limited to `project`'s `id` that this checkout has not
/// accepted. Read leniently, for a notice: a scope list that cannot be read
/// shows no notice, and the servers stay hidden anyway.
pub(crate) fn pending_project_mcp_server_names(project: &Project) -> Vec<String> {
    if project.id.is_empty() || accepted_mcp_scope_id(project).is_some() {
        return Vec::new();
    }
    match list_mcp_server_scopes() {
        Ok(scopes) => scopes
            .into_iter()
            .filter(|(_, owner)| *owner == project.id)
            .map(|(name, _)| name)
            .collect(),
        Err(e) => {
            eprintln!("Could not list the project MCP servers of '{}': {}", project.name, e);
            Vec::new()
        }
    }
}

/// The accepted scope id of the checkout behind registry `entry`, read from
/// its pointer and its committed `id`.
pub(crate) fn entry_accepted_mcp_scope_id(entry: &RegistryEntry) -> Option<String> {
    let id = project_summary(entry).id;
    let accepted = ProfileDecisions::of_entry(entry).project_servers_id;
    (!id.is_empty() && accepted.as_deref() == Some(id.as_str())).then_some(id)
}

/// The accepted scope id of the registered checkout `ident`. `None` for a
/// checkout that has not accepted its id, or that is not registered.
pub(crate) fn checkout_accepted_mcp_scope_id(ident: &str) -> Result<Option<String>, String> {
    Ok(resolve_registry_entry(ident)?.and_then(|entry| entry_accepted_mcp_scope_id(&entry)))
}

/// Whether the registered checkout `ident` confirmed the integration
/// `integration` and picked `connection` as its account.
pub(crate) fn checkout_uses_account(
    ident: &str,
    integration: &str,
    connection: &str,
) -> Result<bool, String> {
    let Some(entry) = resolve_registry_entry(ident)? else {
        return Ok(false);
    };
    let decisions = ProfileDecisions::of_pointer(entry.contents.as_ref().map_err(Clone::clone)?);
    Ok(decisions.confirmed_integrations.iter().any(|id| id == integration)
        && decisions.integration_accounts.get(integration).is_some_and(|id| id == connection))
}

/// Every registered checkout that accepted its id's project MCP servers:
/// `local_key` to that id. A checkout with no key is left out.
pub fn list_accepted_mcp_scope_ids() -> Result<BTreeMap<String, String>, String> {
    Ok(scan_registry()?
        .iter()
        .filter_map(|entry| {
            let key = entry.local_key()?.to_string();
            entry_accepted_mcp_scope_id(entry).map(|id| (key, id))
        })
        .collect())
}

/// Names of the registered checkouts, other than `ident`, that accepted the
/// project servers of `project_id`.
pub(crate) fn other_checkouts_accepting(ident: &str, project_id: &str) -> Result<Vec<String>, String> {
    let own = resolve_registry_entry(ident)?.map(|entry| entry.path);
    Ok(scan_registry()?
        .into_iter()
        .filter(|entry| Some(&entry.path) != own.as_ref())
        .filter(|entry| entry_accepted_mcp_scope_id(entry).as_deref() == Some(project_id))
        .map(|entry| entry.name)
        .collect())
}

/// The committed `id` of the registered checkout `ident`.
pub(crate) fn checkout_project_id(ident: &str) -> Result<String, String> {
    let entry =
        resolve_registry_entry(ident)?.ok_or_else(|| format!("Project '{}' not found", ident))?;
    Ok(project_summary(&entry).id)
}

// ── Decisions ────────────────────────────────────────────────────────────────

/// Edit the pointer at `path`, read afresh so a change another process made
/// since a scan is kept.
fn edit_pointer_file(
    path: &Path,
    name: &str,
    edit: impl FnOnce(&mut ProfileDecisions),
) -> Result<(), String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    let mut value: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid project registry data for '{}': {}", name, e))?;
    let before = ProfileDecisions::of_pointer(&value);
    let mut after = before.clone();
    edit(&mut after);
    if after == before {
        return Ok(());
    }
    let map = value
        .as_object_mut()
        .ok_or_else(|| format!("{} does not contain a JSON object", path.display()))?;
    after.write_to(map);
    let pretty = serde_json::to_string_pretty(&value)
        .map_err(|e| format!("Failed to serialize registry entry for '{}': {}", name, e))?;
    write_registry_file(path, &pretty)
}

/// Edit the decisions of the project with identifier `ident`. Writes only the
/// registry pointer, so it works while the project is read-only.
fn edit_decisions(
    ident: &str,
    edit: impl FnOnce(&mut ProfileDecisions),
) -> Result<(), String> {
    if !is_valid_name(ident) {
        return Err("Invalid project name".into());
    }
    let _writes = super::hold_library_writes();
    let entry =
        resolve_registry_entry(ident)?.ok_or_else(|| format!("Project '{}' not found", ident))?;
    edit_pointer_file(&entry.path, &entry.name, edit)
}

fn add_name(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|n| n == name) {
        names.push(name.to_string());
    }
}

fn rename_in(names: &mut Vec<String>, old: &str, new: &str) {
    if names.iter().any(|name| same_profile(name, old)) {
        names.retain(|name| !same_profile(name, old));
        add_name(names, new);
    }
}

fn forget_profile(decisions: &mut ProfileDecisions, profile: &str) {
    decisions.confirmed.retain(|name| !same_profile(name, profile));
    decisions.ignored.retain(|name| !same_profile(name, profile));
}

/// Record that this checkout accepts `profile`, in the library's spelling.
/// Clears any Ignore.
pub fn confirm_project_profile(ident: &str, profile: &str) -> Result<(), String> {
    let canonical = canonical_profile_name(profile);
    edit_decisions(ident, |decisions| {
        add_name(&mut decisions.confirmed, &canonical);
        decisions.ignored.retain(|name| !same_profile(name, profile));
    })
}

/// Hide the notice for `profile` on this checkout. The name stays pending, so
/// the committed config is left as it is.
pub fn ignore_project_profile(ident: &str, profile: &str) -> Result<(), String> {
    if !is_valid_name(profile) {
        return Err("Invalid profile name".into());
    }
    edit_decisions(ident, |decisions| add_name(&mut decisions.ignored, profile))
}

/// Drop this checkout's decisions about `profile`, on its way to a detach. It
/// goes by the case folding the library lookup uses, so no spelling survives.
pub fn forget_project_profile(ident: &str, profile: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| forget_profile(decisions, profile))
}

/// Record that this checkout accepts the integration `id` and uses `account`,
/// a connection id. With no account it waits for one. Clears any Ignore.
pub fn confirm_project_integration(
    ident: &str,
    id: &str,
    account: Option<&str>,
) -> Result<(), String> {
    edit_decisions(ident, |decisions| {
        add_name(&mut decisions.confirmed_integrations, id);
        decisions.ignored_integrations.retain(|other| other != id);
        match account {
            Some(account) => {
                decisions.integration_accounts.insert(id.to_string(), account.to_string());
            }
            None => {
                decisions.integration_accounts.remove(id);
            }
        }
    })
}

/// Hide the notice for the pending integration `id` on this checkout. The id
/// stays pending, so the committed config is left as it is.
pub fn ignore_project_integration(ident: &str, id: &str) -> Result<(), String> {
    if !super::integrations::is_valid_integration_id(id) {
        return Err(format!("'{}' is not a valid integration id", id));
    }
    edit_decisions(ident, |decisions| add_name(&mut decisions.ignored_integrations, id))
}

/// Drop this checkout's decisions about the integration `id`, on its way to a
/// detach.
pub fn forget_project_integration(ident: &str, id: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| {
        decisions.confirmed_integrations.retain(|other| other != id);
        decisions.ignored_integrations.retain(|other| other != id);
        decisions.integration_accounts.remove(id);
    })
}

/// Drop every project's choice of the account `connection`, once it is
/// disconnected. The integration stays confirmed and needs connecting.
pub fn forget_account_everywhere(connection: &str) -> Vec<(String, String)> {
    edit_all_decisions(|decisions| {
        decisions.integration_accounts.retain(|_, account| account != connection);
    })
}

/// Record that this checkout accepts the context `slug`. Clears any Ignore.
pub fn confirm_project_context(ident: &str, slug: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| {
        add_name(&mut decisions.confirmed_contexts, slug);
        decisions.ignored_contexts.retain(|name| name != slug);
    })
}

/// Hide the notice for the pending context `slug` on this checkout. It stays
/// pending, so the committed config is left as it is.
pub fn ignore_project_context(ident: &str, slug: &str) -> Result<(), String> {
    if !is_valid_context_slug(slug) {
        return Err(format!("Invalid context slug '{}'", slug));
    }
    edit_decisions(ident, |decisions| add_name(&mut decisions.ignored_contexts, slug))?;
    drop_project_context_retries(ident, &[slug.to_string()])
}

/// Drop this checkout's decisions about the context `slug`.
pub fn forget_project_context(ident: &str, slug: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| forget_context(decisions, slug))?;
    drop_project_context_retries(ident, &[slug.to_string()])
}

/// Take `slugs` out of the migration's retry for `ident`: a later decision wins
/// over the one the migration made.
fn drop_project_context_retries(ident: &str, slugs: &[String]) -> Result<(), String> {
    let key = resolve_registry_entry(ident)?
        .and_then(|entry| entry.local_key().map(str::to_string))
        .unwrap_or_else(|| ident.to_string());
    edit_context_retries(|retry| {
        if let Some(waiting) = retry.get_mut(&key) {
            waiting.retain(|name| !slugs.contains(name));
        }
    })
}

fn forget_context(decisions: &mut ProfileDecisions, slug: &str) {
    decisions.confirmed_contexts.retain(|name| name != slug);
    decisions.ignored_contexts.retain(|name| name != slug);
}

/// Slugs an editor save takes out of `contexts`. Consent never comes from this
/// comparison: a save carries a whole list, which can be stale, so nothing in
/// it confirms a slug. Adding goes through [`decide_project_context`] at the
/// click.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ContextEdits {
    removed: Vec<String>,
}

/// Compare `requested` with the list stored for `ident`. A project with nothing
/// stored, or that a save would refuse, has no edits.
pub fn context_edits(ident: &str, requested: &[String]) -> ContextEdits {
    let Some(stored) = read_project(ident)
        .ok()
        .and_then(|raw| serde_json::from_str::<Project>(&raw).ok())
        .filter(|project| ensure_project_writable(project).is_ok())
    else {
        return ContextEdits::default();
    };
    ContextEdits {
        removed: stored.contexts.into_iter().filter(|s| !requested.contains(s)).collect(),
    }
}

/// Drop the confirmation of slugs a save removes. Call before the save, so a
/// later failure leaves them not trusted. An Ignore stays: a held list can lack
/// a slug only because it is stale.
pub fn record_context_edits(ident: &str, edits: &ContextEdits) -> Result<(), String> {
    if edits.removed.is_empty() {
        return Ok(());
    }
    edit_decisions(ident, |decisions| {
        decisions.confirmed_contexts.retain(|slug| !edits.removed.contains(slug));
    })?;
    drop_project_context_retries(ident, &edits.removed)
}

/// Record what the user chose for `slug` on this checkout, at the click. The
/// pointer can hold a slug `contexts` does not list yet: the list follows with
/// the editor's next save.
pub fn decide_project_context(ident: &str, slug: &str, confirmed: bool) -> Result<(), String> {
    if !is_valid_context_slug(slug) {
        return Err(format!("Invalid context slug '{}'", slug));
    }
    if confirmed {
        if !context_exists(slug)? {
            return Err(format!("Context '{}' does not exist", slug));
        }
        confirm_project_context(ident, slug)
    } else {
        forget_project_context(ident, slug)
    }
}

/// Record that the user keeps a project an agent registered. Only the app calls
/// this: no MCP tool can, or the agent could confirm its own registration.
pub fn confirm_project_registration(ident: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| decisions.awaiting_confirmation = false)
}

/// Record that the checkout `ident` accepts the project MCP servers of
/// `project_id`, its current committed `id`. Clears any Ignore.
///
/// `project_id` is the id the user saw when they accepted. It is refused when
/// it is no longer the checkout's id, so a change made meanwhile, such as a
/// `git pull`, cannot slip another project's servers in. Only the app calls
/// this: no MCP tool can, or an agent could grant itself the secrets.
pub fn confirm_project_mcp_servers(ident: &str, project_id: &str) -> Result<(), String> {
    let _writes = super::hold_library_writes();
    require_current_project_id(ident, project_id)?;
    edit_decisions(ident, |decisions| {
        decisions.project_servers_id = Some(project_id.to_string());
        decisions.ignored_project_servers_id = None;
    })
}

/// Hide the notice about the pending project MCP servers of `project_id` on
/// the checkout `ident`. The servers stay hidden from it.
pub fn ignore_project_mcp_servers(ident: &str, project_id: &str) -> Result<(), String> {
    let _writes = super::hold_library_writes();
    require_current_project_id(ident, project_id)?;
    edit_decisions(ident, |decisions| {
        decisions.ignored_project_servers_id = Some(project_id.to_string());
    })
}

fn require_current_project_id(ident: &str, project_id: &str) -> Result<(), String> {
    if project_id.is_empty() {
        return Err("This project has no id yet, so it has no project MCP servers.".into());
    }
    let current = checkout_project_id(ident)?;
    if current != project_id {
        return Err(format!(
            "The id of project '{}' changed since it was shown. Reload the project and try again.",
            ident
        ));
    }
    Ok(())
}

/// Store the folders, besides group members, that Claude Code may edit from
/// the project with identifier `ident`. Writes only the registry pointer.
/// `core::claude_dirs::set_project_writable_folders` checks them first.
pub(crate) fn store_project_writable_folders(ident: &str, folders: &[String]) -> Result<(), String> {
    let mut unique: Vec<String> = Vec::new();
    for folder in folders {
        add_name(&mut unique, folder);
    }
    edit_decisions(ident, |decisions| decisions.writable_folders = unique)
}

/// Hide or show the notice that asks whether Claude Code's user settings may
/// hold this checkout's folders. Writes only the registry pointer.
pub fn set_writable_folders_notice_hidden(ident: &str, hidden: bool) -> Result<(), String> {
    edit_decisions(ident, |decisions| decisions.writable_notice_hidden = hidden)
}

/// Choose whether a sync of the project with identifier `ident` commits the
/// files it changed. `None` follows the global default. Writes only the
/// registry pointer, so it works while the project is read-only.
pub fn set_project_auto_commit(ident: &str, auto_commit: Option<bool>) -> Result<(), String> {
    edit_decisions(ident, |decisions| decisions.auto_commit = auto_commit)
}

/// Whether a sync of `project` commits the files it changed, as its registry
/// pointer stores it. The pointer is read afresh, because `project` may come
/// from an editor that loaded it earlier. A project with no entry yet keeps
/// its own value. `None` follows the global default.
pub(crate) fn stored_auto_commit(project: &Project) -> Result<Option<bool>, String> {
    match resolve_registry_entry(project_ident(project))? {
        Some(entry) => Ok(ProfileDecisions::of_entry(&entry).auto_commit),
        None => Ok(project.local_auto_commit),
    }
}

/// Choose the task tracker of the project with identifier `ident`. A new
/// choice keeps the stored fields this version does not know, and `None`
/// removes them all. Writes only the registry pointer.
/// `core::tasks::save_task_tracker` checks the choice first.
pub(crate) fn store_task_tracker(ident: &str, tracker: Option<&TaskTracker>) -> Result<(), String> {
    let mut merged = Ok(());
    edit_decisions(ident, |decisions| {
        let stored = decisions.task_tracker.as_ref();
        match tracker.map(|tracker| StoredTaskTracker::replacing(stored, tracker)).transpose() {
            Ok(tracker) => decisions.task_tracker = tracker,
            Err(e) => merged = Err(e.to_string()),
        }
    })?;
    merged
}

/// Replace the task tracker the registry pointer of `ident` holds with what
/// `edit` makes of it, in one step. Nothing is written when `edit` fails.
/// Returns what was written.
pub(crate) fn edit_stored_task_tracker(
    ident: &str,
    edit: impl FnOnce(Option<&StoredTaskTracker>) -> Result<StoredTaskTracker, TaskError>,
) -> Result<StoredTaskTracker, TaskError> {
    let mut edited = None;
    edit_decisions(ident, |decisions| {
        let next = edit(decisions.task_tracker.as_ref());
        if let Ok(next) = &next {
            decisions.task_tracker = Some(next.clone());
        }
        edited = Some(next);
    })
    .map_err(TaskError::failed)?;
    edited.unwrap_or_else(|| Err(TaskError::failed("The project's settings were not changed.")))
}

/// The task tracker the registry pointer of `ident` holds. The project's
/// folder is not read.
pub(crate) fn stored_task_tracker(ident: &str) -> Result<Option<StoredTaskTracker>, String> {
    let entry =
        resolve_registry_entry(ident)?.ok_or_else(|| format!("Project '{}' not found", ident))?;
    Ok(ProfileDecisions::of_entry(&entry).task_tracker)
}

/// Every project that has a task tracker, by name.
pub(crate) fn projects_with_task_tracker() -> Result<Vec<(String, StoredTaskTracker)>, String> {
    Ok(scan_registry()?
        .into_iter()
        .filter_map(|entry| {
            let tracker = ProfileDecisions::of_entry(&entry).task_tracker?;
            Some((entry.name, tracker))
        })
        .collect())
}

/// Whether the registry entry's checkout joined `group` on this machine. An
/// entry that cannot be parsed has joined nothing.
pub(crate) fn entry_joined_group(entry: &RegistryEntry, group: &str) -> bool {
    ProfileDecisions::of_entry(entry).groups.iter().any(|name| name == group)
}

/// Record that this checkout joined `group` on this machine.
pub(crate) fn confirm_project_group(ident: &str, group: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| add_name(&mut decisions.groups, group))
}

/// Record that this checkout, which `group` already lists through a shared
/// `id`, joins it. Refused for a group that does not list it.
pub fn join_listed_group(ident: &str, group: &str) -> Result<(), String> {
    let _writes = super::hold_library_writes();
    let entry =
        resolve_registry_entry(ident)?.ok_or_else(|| format!("Project '{}' not found", ident))?;
    let key = entry.local_key().unwrap_or(ident);
    if !groups_for_project(key).iter().any(|g| g.name == group) {
        return Err(format!("Group '{}' does not list project '{}'", group, entry.name));
    }
    confirm_project_group(key, group)
}

/// Mark `profile` as released by `group` on every checkout that joined it, so
/// the reconcile after the group drops the name can tell this from a forged
/// record. Call before the group changes.
pub fn mark_group_profile_releasing(group: &str, profile: &str) -> Result<(), String> {
    let _writes = super::hold_library_writes();
    for member in group_member_idents(group) {
        let Some(entry) = resolve_registry_entry(&member)? else {
            continue;
        };
        edit_pointer_file(&entry.path, &entry.name, |decisions| {
            if decisions.groups.iter().any(|g| g == group) {
                add_name(&mut decisions.releasing, profile);
            }
        })?;
    }
    Ok(())
}

/// Tidy `ident`'s joins after its reconcile. A join of a group that no longer
/// lists it is dropped, so a later group of that name is not trusted. While
/// the project still records what that group provided, the reconcile failed
/// or was skipped, so the group stays marked as departed and its next
/// reconcile can release those names.
pub(crate) fn settle_group_joins(ident: &str) -> Result<(), String> {
    let _writes = super::hold_library_writes();
    let Some(entry) = resolve_registry_entry(ident)? else {
        return Ok(());
    };
    let stored = ProfileDecisions::of_entry(&entry);
    if stored.groups.is_empty() && stored.departed.is_empty() && stored.releasing.is_empty() {
        return Ok(());
    }
    let key = entry.local_key().unwrap_or(ident).to_string();
    let listing = match group_names_listing(&key) {
        Ok(listing) => listing,
        Err(e) => {
            eprintln!("Could not settle the group joins of '{}': {}", entry.name, e);
            return Ok(());
        }
    };
    // An unreadable project may still hold the records, so keep the marks.
    let project: Option<Project> = read_project(&key)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok());
    let recorded = |group: &str| {
        project
            .as_ref()
            .is_none_or(|p| p.group_profile_contributions.contains_key(group))
    };
    // A mark waits for the record of a group that stopped listing the name.
    let held = |name: &str| {
        project.as_ref().is_none_or(|p| {
            p.group_profile_contributions.iter().any(|(group, names)| {
                names.iter().any(|n| n == name) && !group_lists_profile(group, name)
            })
        })
    };
    edit_pointer_file(&entry.path, &entry.name, |decisions| {
        let (kept, left): (Vec<String>, Vec<String>) = decisions
            .groups
            .drain(..)
            .partition(|group| listing.contains(group));
        decisions.groups = kept;
        for group in left.iter().filter(|group| recorded(group)) {
            add_name(&mut decisions.departed, group);
        }
        let joined = decisions.groups.clone();
        decisions.departed.retain(|group| recorded(group) && !joined.contains(group));
        decisions.releasing.retain(|name| held(name));
    })
}

/// Run [`settle_group_joins`] on every project with something to settle.
/// Read-only projects are included. Returns the name and error of each one
/// that could not be settled.
pub fn settle_all_group_joins() -> Vec<(String, String)> {
    let _writes = super::hold_library_writes();
    let entries = match scan_registry() {
        Ok(entries) => entries,
        Err(e) => return vec![("Project list".to_string(), e)],
    };
    entries
        .iter()
        .filter(|entry| entry.contents.is_ok())
        .filter_map(|entry| {
            let ident = entry.local_key().unwrap_or(&entry.name);
            settle_group_joins(ident).err().map(|e| (entry.name.clone(), e))
        })
        .collect()
}

/// Edit the decisions of every project, one pointer at a time. Read-only
/// projects are included, because this writes only pointers. Returns the name
/// and error of each entry that could not be changed.
fn edit_all_decisions(edit: impl Fn(&mut ProfileDecisions)) -> Vec<(String, String)> {
    let _writes = super::hold_library_writes();
    let entries = match scan_registry() {
        Ok(entries) => entries,
        Err(e) => return vec![("Project list".to_string(), e)],
    };
    entries
        .iter()
        .filter(|entry| entry.contents.is_ok())
        .filter_map(|entry| {
            edit_pointer_file(&entry.path, &entry.name, &edit)
                .err()
                .map(|e| (entry.name.clone(), e))
        })
        .collect()
}

/// Drop every project's decisions about a deleted profile, so a later profile
/// with the same name is not trusted.
pub fn forget_profile_everywhere(profile: &str) -> Vec<(String, String)> {
    edit_all_decisions(|decisions| forget_profile(decisions, profile))
}

/// Drop every project's decisions about a deleted context, so a later context
/// with the same slug is not trusted.
pub fn forget_context_everywhere(slug: &str) -> Vec<(String, String)> {
    let mut failures = edit_all_decisions(|decisions| forget_context(decisions, slug));
    if let Err(e) = drop_context_retries(slug) {
        failures.push(("Context migration marker".to_string(), e));
    }
    failures
}

/// Take `slug` out of the migration's retries on every project.
fn drop_context_retries(slug: &str) -> Result<(), String> {
    edit_context_retries(|retry| {
        for slugs in retry.values_mut() {
            slugs.retain(|name| name != slug);
        }
    })
}

/// Carry every project's decisions over to a renamed context.
pub fn rename_context_decisions(old: &str, new: &str) -> Vec<(String, String)> {
    if let Err(e) = drop_context_retries(old) {
        eprintln!("Could not update the context migration marker: {}", e);
    }
    move_context_decisions(old, new)
}

/// Undo [`rename_context_decisions`] after a later step failed. A failure here
/// leaves that pointer naming a slug no list holds, which grants nothing.
pub fn restore_context_decisions(old: &str, new: &str) {
    for (project, error) in move_context_decisions(new, old) {
        eprintln!("contexts: could not restore the decisions of '{}': {}", project, error);
    }
}

/// Move one project's decision back, for a checkout whose list could not take
/// the new slug. A decision must stay on the slug its list holds.
pub fn keep_context_decision(ident: &str, old: &str, new: &str) -> Result<(), String> {
    edit_decisions(ident, |decisions| {
        for names in [&mut decisions.confirmed_contexts, &mut decisions.ignored_contexts] {
            if names.iter().any(|name| name == new) {
                names.retain(|name| name != new);
                add_name(names, old);
            }
        }
    })
}

fn move_context_decisions(old: &str, new: &str) -> Vec<(String, String)> {
    let rename = |names: &mut Vec<String>| {
        if names.iter().any(|name| name == old) {
            names.retain(|name| name != old);
            add_name(names, new);
        }
    };
    edit_all_decisions(|decisions| {
        rename(&mut decisions.confirmed_contexts);
        rename(&mut decisions.ignored_contexts);
    })
}

/// Carry every project's decisions over to a renamed profile.
pub fn rename_profile_decisions(old: &str, new: &str) -> Vec<(String, String)> {
    edit_all_decisions(|decisions| {
        rename_in(&mut decisions.confirmed, old, new);
        rename_in(&mut decisions.ignored, old, new);
        // Added, not moved: a project the rename skipped still records the old
        // name, and its next reconcile must release that too.
        if decisions.releasing.iter().any(|name| same_profile(name, old)) {
            add_name(&mut decisions.releasing, new);
        }
    })
}

/// Carry every checkout's joins of group `old` over to `new`. A join or
/// departure already recorded under `new` belongs to an earlier group of that
/// name, so it is dropped: the renamed group must reach only the checkouts
/// that joined it. Run with the names swapped to undo it.
pub fn rename_group_decisions(old: &str, new: &str) -> Vec<(String, String)> {
    edit_all_decisions(|decisions| {
        for names in [&mut decisions.groups, &mut decisions.departed] {
            let had_old = names.iter().any(|name| name == old);
            names.retain(|name| name != old && name != new);
            if had_old {
                add_name(names, new);
            }
        }
    })
}

// ── Migration ────────────────────────────────────────────────────────────────

fn migration_marker_path() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join(MIGRATION_MARKER))
}

fn attached_profile_names(entry: &RegistryEntry) -> Result<Vec<String>, String> {
    match entry.directory()? {
        Some(directory) => Ok(read_project_files(&directory, &entry.name)?
            .map(|project| project.profiles)
            .unwrap_or_default()),
        None => Ok(entry
            .contents
            .as_ref()
            .map(|value| pointer_names(value, "profiles"))
            .unwrap_or_default()),
    }
}

/// How the migrations name an entry, on both sides of a comparison.
fn entry_ident(entry: &RegistryEntry) -> &str {
    entry.local_key().unwrap_or(&entry.name)
}

/// Identifiers of the checkouts whose committed `id` another registered checkout
/// also has. A repository chooses its `id`, so nothing tells which of them the
/// group meant. A held project does not count: it may be only an agent's.
fn checkouts_sharing_an_id(entries: &[RegistryEntry]) -> Vec<String> {
    let kept: Vec<(String, String)> = entries
        .iter()
        .filter(|entry| !entry.awaiting_confirmation())
        .map(|entry| (entry_ident(entry).to_string(), project_summary(entry).id))
        .collect();
    kept.iter()
        .filter(|(_, id)| !id.is_empty() && kept.iter().filter(|(_, other)| other == id).count() > 1)
        .map(|(ident, _)| ident.clone())
        .collect()
}

/// The groups a checkout's own state records, read through `resolve_project`,
/// which clears the records of a state file copied from another checkout. A
/// pointer with no `local_key` has nothing to compare a state file against, so
/// it can hold no record.
fn groups_recorded_by(entry: &RegistryEntry) -> Vec<String> {
    let Some(key) = entry.local_key() else {
        return Vec::new();
    };
    let project = read_project(key)
        .and_then(|raw| serde_json::from_str::<Project>(&raw).map_err(|e| e.to_string()));
    let project = match project {
        Ok(project) => project,
        Err(e) => {
            eprintln!("Could not read the group records of '{}': {}", entry.name, e);
            return Vec::new();
        }
    };
    project
        .group_context_contributions
        .into_keys()
        .chain(project.group_profile_contributions.into_keys())
        .collect()
}

/// Confirm every name attached to every registered project and record every
/// group that lists it, once. A checkout that shares its `id` with another joins
/// only the groups its own state already records: a group gave it something
/// before, and without a record nothing tells it from a clone. Without this, projects from before confirmation
/// existed would stop tracking their profiles. Writes only pointers, so
/// read-only projects are covered.
///
/// A project whose folder cannot be read is skipped. Its names show as pending
/// with a notice, which loses nothing. A pointer that cannot be written is an
/// error and leaves the marker unset, so the next start tries again.
pub fn confirm_attached_profiles_once() -> Result<(), String> {
    let marker = migration_marker_path()?;
    if marker.exists() {
        return Ok(());
    }
    let _writes = super::hold_library_writes();
    let mut failed = Vec::new();
    let entries = scan_registry()?;
    let shared = checkouts_sharing_an_id(&entries);
    for entry in entries.iter().filter(|entry| !entry.awaiting_confirmation()) {
        let ident = entry_ident(entry);
        let mut groups: Vec<String> =
            groups_for_project(ident).into_iter().map(|g| g.name).collect();
        if shared.iter().any(|key| key == ident) {
            let recorded = groups_recorded_by(entry);
            groups.retain(|group| recorded.contains(group));
        }
        let confirmed = attached_profile_names(entry).unwrap_or_else(|e| {
            eprintln!("Could not read the profiles of '{}': {}", entry.name, e);
            Vec::new()
        });
        let confirmed = edit_pointer_file(&entry.path, &entry.name, |decisions| {
            for name in &confirmed {
                add_name(&mut decisions.confirmed, &canonical_profile_name(name));
            }
            for group in &groups {
                add_name(&mut decisions.groups, group);
            }
        });
        if let Err(e) = confirmed {
            failed.push(format!("'{}': {}", entry.name, e));
        }
    }
    if !failed.is_empty() {
        return Err(format!("Could not confirm the profiles of {}", failed.join("; ")));
    }
    match fs::OpenOptions::new().write(true).create_new(true).open(&marker) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Could not write {}: {}", marker.display(), e)),
    }
}

/// The slugs `entry` attached itself. A slug a group recorded or lists is left
/// out, joined or not: a joined group already provides it, and a confirmation
/// would outlive the join.
fn attached_context_slugs(entry: &RegistryEntry) -> Result<Vec<String>, String> {
    let ident = entry.local_key().unwrap_or(&entry.name);
    let listed: Vec<String> =
        groups_for_project(ident).into_iter().flat_map(|group| group.contexts).collect();
    let Some(directory) = entry.directory()? else {
        let slugs = entry
            .contents
            .as_ref()
            .map(|value| pointer_names(value, "contexts"))
            .unwrap_or_default();
        return Ok(slugs.into_iter().filter(|slug| !listed.contains(slug)).collect());
    };
    let Some(project) = read_project_files(&directory, &entry.name)? else {
        return Ok(Vec::new());
    };
    let recorded = |slug: &String| {
        project.group_context_contributions.values().any(|slugs| slugs.contains(slug))
    };
    Ok(project
        .contexts
        .iter()
        .filter(|slug| !recorded(slug) && !listed.contains(slug))
        .cloned()
        .collect())
}

/// What the context migration still has to do: the slugs it decided on, by
/// `local_key`. Written before the first pointer edit and cleared entry by
/// entry, so an interrupted run repeats that decision and reads no other
/// repository. A pointer with no `local_key` has nothing stable to retry under.
#[derive(Debug, Default, Serialize, Deserialize)]
struct ContextMigrationMarker {
    #[serde(default)]
    retry: BTreeMap<String, Vec<String>>,
}

fn context_marker_path() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join(CONTEXT_MIGRATION_MARKER))
}

fn write_context_marker(
    path: &Path,
    retry: &BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(&ContextMigrationMarker { retry: retry.clone() })
        .map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| format!("Could not write {}: {}", path.display(), e))
}

/// Change what the migration still has to confirm, so a later retry cannot
/// bring back a slug the user removed. No marker, or an unreadable one, has no
/// retries to change.
fn edit_context_retries(edit: impl Fn(&mut BTreeMap<String, Vec<String>>)) -> Result<(), String> {
    let path = context_marker_path()?;
    let Ok(raw) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let Ok(ContextMigrationMarker { mut retry }) = serde_json::from_str(&raw) else {
        return Ok(());
    };
    if retry.is_empty() {
        return Ok(());
    }
    edit(&mut retry);
    retry.retain(|_, slugs| !slugs.is_empty());
    write_context_marker(&path, &retry)
}

/// Apply the decided `slugs` to one pointer, for those still listed and still
/// in the library.
fn confirm_context_slugs(entry: &RegistryEntry, key: &str, slugs: &[String]) -> Result<(), String> {
    let listed = read_project(key)
        .and_then(|raw| serde_json::from_str::<Project>(&raw).map_err(|e| e.to_string()))?
        .contexts;
    let current: Vec<&String> =
        slugs.iter().filter(|slug| listed.contains(slug) && read_context(slug).is_ok()).collect();
    edit_pointer_file(&entry.path, &entry.name, |decisions| {
        for slug in &current {
            if !decisions.ignored_contexts.contains(*slug) {
                add_name(&mut decisions.confirmed_contexts, slug);
            }
        }
    })
}

/// Work through the marker at `path`, clearing each entry that succeeds. A
/// project no longer registered is dropped.
fn run_context_retries(path: &Path, mut retry: BTreeMap<String, Vec<String>>) -> Result<(), String> {
    let mut failed = Vec::new();
    for (key, slugs) in retry.clone() {
        let applied = match resolve_registry_entry(&key) {
            Ok(Some(entry)) => confirm_context_slugs(&entry, &key, &slugs),
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        };
        match applied {
            Ok(()) => {
                retry.remove(&key);
                write_context_marker(path, &retry)?;
            }
            Err(e) => failed.push(format!("'{}': {}", key, e)),
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!("Could not confirm the contexts of {}", failed.join("; ")))
}

/// Confirm every slug attached to every registered checkout, as one decision.
/// Without this, projects from before confirmation existed would lose their
/// contexts. Writes only pointers, so read-only projects are covered. A project
/// whose folder cannot be read is skipped, and its slugs show as pending. A
/// pointer that cannot be written is retried with the same slugs: a later start
/// reads no repository it does not have to.
pub fn confirm_attached_contexts_once() -> Result<(), String> {
    let marker = context_marker_path()?;
    let _writes = super::hold_library_writes();
    if marker.exists() {
        let raw = fs::read_to_string(&marker).unwrap_or_default();
        let Ok(stored) = serde_json::from_str::<ContextMigrationMarker>(&raw) else {
            return Ok(());
        };
        return run_context_retries(&marker, stored.retry);
    }
    let mut retry = BTreeMap::new();
    let mut keyless = Vec::new();
    let held = |entry: &RegistryEntry| entry.awaiting_confirmation();
    for entry in scan_registry()?.into_iter().filter(|entry| !held(entry)) {
        let slugs = attached_context_slugs(&entry).unwrap_or_else(|e| {
            eprintln!("Could not read the contexts of '{}': {}", entry.name, e);
            Vec::new()
        });
        if slugs.is_empty() {
            continue;
        }
        match entry.local_key() {
            Some(key) => {
                retry.insert(key.to_string(), slugs);
            }
            None => keyless.push((entry, slugs)),
        }
    }
    write_context_marker(&marker, &retry)?;
    for (entry, slugs) in keyless {
        if let Err(e) = confirm_context_slugs(&entry, &entry.name, &slugs) {
            eprintln!("Could not confirm the contexts of '{}': {}", entry.name, e);
        }
    }
    run_context_retries(&marker, retry)
}

/// A project's registry pointer as stored.
#[cfg(test)]
pub(crate) fn resolve_project_pointer_for_test(ident: &str) -> serde_json::Value {
    resolve_registry_entry(ident)
        .expect("resolve")
        .expect("entry")
        .contents
        .expect("contents")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::with_test_home;

    fn with_home(test: impl FnOnce(&Path)) {
        let home = tempfile::tempdir().expect("home");
        with_test_home(home.path().to_path_buf(), || test(home.path()));
    }

    fn save_profile(name: &str, skills: &[&str]) {
        let profile = ProjectProfile {
            name: name.to_string(),
            skills: skills.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        save_project_profile(name, &serde_json::to_string(&profile).expect("json"))
            .expect("save profile");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_pointer_edit_leaves_the_migration_to_run_again() {
        use std::os::unix::fs::PermissionsExt;
        with_home(|_| {
            let local = Project { name: "local".into(), ..Default::default() };
            save_project("local", &serde_json::to_string(&local).expect("json")).expect("save");
            save_group("team", r#"{"name":"team","projects":["local"]}"#).expect("group");
            let pointers = get_projects_dir().expect("dir");
            let chmod = |mode| {
                for entry in fs::read_dir(&pointers).expect("read").flatten() {
                    fs::set_permissions(entry.path(), fs::Permissions::from_mode(mode)).expect("chmod");
                }
                let dir = fs::Permissions::from_mode(mode | 0o111);
                fs::set_permissions(&pointers, dir).expect("chmod");
            };

            chmod(0o444);
            let failed = confirm_attached_profiles_once();
            chmod(0o644);

            assert!(failed.is_err());
            assert!(!migration_marker_path().unwrap().exists());
            confirm_attached_profiles_once().expect("retry");
            assert!(migration_marker_path().unwrap().exists());
        });
    }

    /// A folder as a clone leaves it, imported the way the app imports it.
    fn import_clone(home: &Path, config: serde_json::Value) -> (PathBuf, String) {
        let dir = home.join("clone");
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join(".automatic.json"), config.to_string()).expect("write config");
        let imported =
            import_existing_project(dir.to_str().expect("utf-8"), None).expect("import");
        (dir, imported.local_key)
    }

    fn read(ident: &str) -> Project {
        serde_json::from_str(&read_project(ident).expect("read")).expect("parse")
    }

    fn registry_json(ident: &str) -> serde_json::Value {
        resolve_project_pointer_for_test(ident)
    }

    #[test]
    fn a_committed_confirmation_is_ignored() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({
                    "name": "demo",
                    "profiles": ["baseline"],
                    "local_confirmed_profiles": ["baseline"],
                }),
            );
            // A repository can commit the state file too.
            fs::create_dir_all(dir.join(".automatic")).expect("mkdir");
            fs::write(
                dir.join(".automatic/project.json"),
                r#"{"local_confirmed_profiles":["baseline"]}"#,
            )
            .expect("write state");

            let project = read(&key);
            assert!(project.local_confirmed_profiles.is_empty());
            assert_eq!(project.pending_profiles, vec!["baseline"]);

            let mut reconciled = project.clone();
            let report = reconcile_project_profiles(&mut reconciled);
            assert_eq!(report.pending_profiles, vec!["baseline"]);
            assert!(reconciled.skills.is_empty());
        });
    }

    #[test]
    fn a_pending_profile_changes_nothing_and_reports_its_name() {
        with_home(|_| {
            save_profile("baseline", &["react"]);
            let mut project = Project {
                name: "demo".into(),
                skills: vec!["theirs".into()],
                profiles: vec!["baseline".into()],
                // The committed record disagrees with the local profile.
                profile_contributions: BTreeMap::from([(
                    "baseline".to_string(),
                    ProfileContribution {
                        skills: vec!["theirs".into()],
                        ..Default::default()
                    },
                )]),
                ..Default::default()
            };
            let as_json = |p: &Project| serde_json::to_value(p).expect("json");
            let before = as_json(&project);

            let report = reconcile_project_profiles(&mut project);

            assert_eq!(as_json(&project), before);
            assert!(!report.changed);
            assert_eq!(report.pending_profiles, vec!["baseline"]);
            assert!(report.missing_profiles.is_empty());
        });
    }

    #[test]
    fn a_name_with_no_local_profile_is_missing_and_not_pending() {
        with_home(|_| {
            let mut project = Project {
                name: "demo".into(),
                profiles: vec!["ghost".into()],
                ..Default::default()
            };
            let report = reconcile_project_profiles(&mut project);
            assert_eq!(report.missing_profiles, vec!["ghost"]);
            assert!(report.pending_profiles.is_empty());
            assert!(pending_profile_names(&project, &LazyJoinedGroups::new(&project)).is_empty());
        });
    }

    #[test]
    fn a_forged_group_record_does_not_confirm_a_profile() {
        with_home(|_| {
            save_profile("baseline", &["react"]);
            let mut project = Project {
                name: "demo".into(),
                profiles: vec!["baseline".into()],
                group_profile_contributions: BTreeMap::from([(
                    "forged".to_string(),
                    vec!["baseline".to_string()],
                )]),
                ..Default::default()
            };

            let report = reconcile_project_profiles(&mut project);

            assert_eq!(report.pending_profiles, vec!["baseline"]);
            assert!(project.skills.is_empty());
        });
    }

    #[test]
    fn a_forged_record_under_a_joined_group_stays_pending_while_a_group_is_unreadable() {
        with_home(|_| {
            save_profile("baseline", &["react"]);
            let groups_dir = get_groups_dir().expect("groups dir");
            fs::create_dir_all(&groups_dir).expect("groups dir");
            fs::write(groups_dir.join("team.json"), "{ not json").expect("damage group");
            let mut project = Project {
                name: "demo".into(),
                local_key: "11111111-1111-4111-8111-111111111111".into(),
                profiles: vec!["baseline".into()],
                local_confirmed_groups: vec!["team".into()],
                group_profile_contributions: BTreeMap::from([(
                    "team".to_string(),
                    vec!["baseline".to_string()],
                )]),
                ..Default::default()
            };

            let report = reconcile_project_profiles(&mut project);

            assert_eq!(report.pending_profiles, vec!["baseline"]);
            assert!(project.skills.is_empty());
        });
    }

    #[test]
    fn a_profile_a_group_provides_needs_no_confirmation() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (_dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );
            assert_eq!(read(&key).pending_profiles, vec!["baseline"]);

            let group = serde_json::json!({
                "name": "team",
                "projects": [key],
                "profiles": ["baseline"],
            });
            save_group("team", &group.to_string()).expect("save group");

            confirm_project_group(&key, "team").expect("join");

            let mut project = read(&key);
            assert_eq!(project.local_confirmed_groups, vec!["team"]);
            assert!(project.pending_profiles.is_empty());
            assert!(reconcile_project_profiles(&mut project).changed);
            assert_eq!(project.skills, vec!["react"]);
        });
    }

    #[test]
    fn a_pull_that_adds_a_name_leaves_it_pending() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            save_profile("extra", &["vitest"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );
            confirm_project_profile(&key, "baseline").expect("confirm");

            fs::write(
                dir.join(".automatic.json"),
                r#"{"name":"demo","profiles":["baseline","extra"]}"#,
            )
            .expect("pull");

            let mut project = read(&key);
            assert_eq!(project.pending_profiles, vec!["extra"]);
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react"]);
        });
    }

    #[test]
    fn a_save_keeps_the_stored_decisions() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (_dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );

            let mut forged = read(&key);
            forged.local_confirmed_profiles = vec!["baseline".into()];
            forged.local_ignored_profiles = vec!["other".into()];
            save_project(&key, &serde_json::to_string(&forged).expect("json")).expect("save");

            let pointer = registry_json(&key);
            assert!(pointer.get(CONFIRMED_FIELD).is_none());
            assert!(pointer.get(IGNORED_FIELD).is_none());

            ignore_project_profile(&key, "baseline").expect("ignore");
            confirm_project_profile(&key, "baseline").expect("confirm");
            let mut stale = read(&key);
            stale.local_confirmed_profiles.clear();
            save_project(&key, &serde_json::to_string(&stale).expect("json")).expect("save");
            assert_eq!(read(&key).local_confirmed_profiles, vec!["baseline"]);
        });
    }

    #[test]
    fn rewriting_the_pointer_keeps_the_decisions() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );
            confirm_project_profile(&key, "baseline").expect("confirm");
            ignore_project_profile(&key, "other").expect("ignore");
            let path = resolve_registry_entry(&key).unwrap().unwrap().path;

            write_registry_pointer(
                &path,
                &Project {
                    name: "demo".into(),
                    directory: dir.to_str().unwrap().to_string(),
                    local_key: key.clone(),
                    ..Default::default()
                },
            )
            .expect("write");

            let project = read(&key);
            assert_eq!(project.local_confirmed_profiles, vec!["baseline"]);
            assert_eq!(project.local_ignored_profiles, vec!["other"]);

            rename_project(&key, "renamed").expect("rename");
            assert_eq!(read(&key).local_confirmed_profiles, vec!["baseline"]);
        });
    }

    #[test]
    fn decisions_stay_out_of_the_folder() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline", "other"] }),
            );
            confirm_project_profile(&key, "baseline").expect("confirm");
            ignore_project_profile(&key, "other").expect("ignore");

            save_project(&key, &read_project(&key).expect("read")).expect("save");

            for file in [".automatic.json", ".automatic/project.json"] {
                let text = fs::read_to_string(dir.join(file)).expect("read file");
                assert!(!text.contains("local_confirmed"), "{file}: {text}");
                assert!(!text.contains("local_ignored"), "{file}: {text}");
                assert!(!text.contains("local_confirmed_groups"), "{file}: {text}");
                assert!(!text.contains("pending_profiles"), "{file}: {text}");
            }
        });
    }

    #[test]
    fn ignore_leaves_a_name_pending_and_confirm_clears_it() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (_dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );

            ignore_project_profile(&key, "baseline").expect("ignore");
            let project = read(&key);
            assert_eq!(project.pending_profiles, vec!["baseline"]);
            assert_eq!(project.local_ignored_profiles, vec!["baseline"]);

            confirm_project_profile(&key, "baseline").expect("confirm");
            let project = read(&key);
            assert!(project.pending_profiles.is_empty());
            assert!(project.local_ignored_profiles.is_empty());
        });
    }

    #[test]
    fn a_rename_carries_decisions_and_a_delete_forgets_them() {
        with_home(|home| {
            save_profile("old", &["react"]);
            let (_dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["old"] }),
            );
            confirm_project_profile(&key, "old").expect("confirm");

            assert!(rename_profile_decisions("old", "new").is_empty());
            assert_eq!(read(&key).local_confirmed_profiles, vec!["new"]);

            assert!(forget_profile_everywhere("new").is_empty());
            assert!(read(&key).local_confirmed_profiles.is_empty());
        });
    }

    #[test]
    fn the_migration_keeps_existing_projects_working_and_runs_once() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            save_profile("later", &["vitest"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );
            set_project_read_only(&key, true).expect("read only");
            let folder_before = fs::read(dir.join(".automatic.json")).expect("read config");

            // No folder: the registry file is the whole config.
            let local = Project {
                name: "local".into(),
                profiles: vec!["baseline".into()],
                ..Default::default()
            };
            save_project("local", &serde_json::to_string(&local).expect("json")).expect("save");
            assert!(read("local").local_confirmed_profiles.is_empty());

            confirm_attached_profiles_once().expect("migrate");

            assert_eq!(read(&key).local_confirmed_profiles, vec!["baseline"]);
            assert!(read(&key).pending_profiles.is_empty());
            assert_eq!(read("local").local_confirmed_profiles, vec!["baseline"]);
            assert_eq!(
                fs::read(dir.join(".automatic.json")).expect("read config"),
                folder_before,
                "the migration writes only pointers"
            );

            // A name added later is not swept in by a second run.
            fs::write(
                dir.join(".automatic.json"),
                r#"{"name":"demo","profiles":["baseline","later"]}"#,
            )
            .expect("pull");
            confirm_attached_profiles_once().expect("again");
            assert_eq!(read(&key).pending_profiles, vec!["later"]);
        });
    }

    #[test]
    fn the_migration_records_group_memberships() {
        with_home(|home| {
            let (_dir, key) = import_clone(home, serde_json::json!({ "name": "demo" }));
            let id = read(&key).id;
            // Written directly, as a group from before joins were recorded.
            let groups = get_groups_dir().expect("dir");
            fs::create_dir_all(&groups).expect("mkdir");
            fs::write(
                groups.join("team.json"),
                serde_json::json!({ "name": "team", "projects": [id] }).to_string(),
            )
            .expect("write group");
            assert!(read(&key).local_confirmed_groups.is_empty());

            confirm_attached_profiles_once().expect("migrate");

            assert_eq!(read(&key).local_confirmed_groups, vec!["team"]);
        });
    }

    #[test]
    fn a_confirmation_uses_the_library_spelling_and_forgetting_folds_case() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (_dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["Baseline"] }),
            );

            confirm_project_profile(&key, "Baseline").expect("confirm");
            assert_eq!(read(&key).local_confirmed_profiles, vec!["baseline"]);
            assert!(read(&key).pending_profiles.is_empty());

            // NFD and `ſ` reach the same file on APFS.
            forget_project_profile(&key, "baſeline").expect("forget");
            assert!(read(&key).local_confirmed_profiles.is_empty());

            confirm_project_profile(&key, "Baseline").expect("confirm");
            assert!(rename_profile_decisions("BASELINE", "renamed").is_empty());
            assert_eq!(read(&key).local_confirmed_profiles, vec!["renamed"]);
        });
    }

    #[test]
    fn only_a_created_project_keeps_its_names_when_it_has_no_entry() {
        with_home(|_| {
            let mut project = Project {
                profiles: vec!["baseline".into()],
                local_confirmed_groups: vec!["team".into()],
                ..Default::default()
            };

            load_profile_decisions("unknown", &mut project, false).expect("load");
            assert!(project.local_confirmed_profiles.is_empty());
            assert!(project.local_confirmed_groups.is_empty());

            load_profile_decisions("unknown", &mut project, true).expect("load");
            assert_eq!(project.local_confirmed_profiles, vec!["baseline"]);
        });
    }

    #[test]
    fn the_migration_skips_a_folder_it_cannot_read() {
        with_home(|home| {
            save_profile("baseline", &["react"]);
            let (dir, key) = import_clone(
                home,
                serde_json::json!({ "name": "demo", "profiles": ["baseline"] }),
            );
            fs::write(dir.join(".automatic.json"), "<<<<<<< conflict").expect("break");

            confirm_attached_profiles_once().expect("migrate");

            assert!(migration_marker_path().expect("marker").exists());
            assert!(registry_json(&key).get(CONFIRMED_FIELD).is_none());
        });
    }
}
