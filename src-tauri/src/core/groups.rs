use std::fs;
use std::path::PathBuf;

use super::*;

// ── Project Groups ────────────────────────────────────────────────────────────
//
// Group configs are stored as individual JSON files at:
//   ~/.automatic/groups/{name}.json
//
// Each file contains a full `ProjectGroup` value.  The group name is the
// file stem; it must pass `is_valid_name`.
//
// Membership is stored by project `id` (stage 3b step 2 of the project
// identity plan), so a rename touches no group file and every checkout of a
// project shares its groups. The public API speaks checkout keys (stage 6):
// `read_group` returns each member `id` as the `local_key` of every checkout
// of that project, and `save_group` accepts `local_key`s (or ids) and stores
// ids. Names are never translated, because two projects may share one.
// `project_store_keys::group_members_for_display` and
// `group_members_for_storage` do the translation. A member no registered
// project claims is kept as stored in both directions, so a legacy name
// that the startup migration has not converted, or the id of a deleted
// project, never silently disappears: the UI shows it as it is. The raw
// helpers below (`*_in_dir`), `groups_listing` and `groups_for_project` work
// on stored values.

fn group_path(groups_dir: &PathBuf, name: &str) -> PathBuf {
    groups_dir.join(format!("{}.json", name))
}

pub fn list_groups() -> Result<Vec<String>, String> {
    let groups_dir = get_groups_dir()?;

    if !groups_dir.exists() {
        return Ok(Vec::new());
    }

    let mut groups = Vec::new();
    let entries = fs::read_dir(&groups_dir).map_err(|e| e.to_string())?;

    for entry in entries.flatten() {
        let path = entry.path();
        // A link whose target is missing stays listed, so it can be deleted.
        let may_be_group = fs::metadata(&path).map_or(true, |meta| meta.is_file());
        if may_be_group && path.extension().is_some_and(|ext| ext == "json") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if is_valid_name(stem) {
                    groups.push(stem.to_string());
                }
            }
        }
    }

    groups.sort();
    Ok(groups)
}

/// Whether a group named `name` is saved. An invalid name is an error, not a
/// group that is missing, so a caller can skip the one and fail on the other.
pub fn group_exists(name: &str) -> Result<bool, String> {
    if !is_valid_name(name) {
        return Err("Invalid group name".into());
    }
    Ok(group_path(&get_groups_dir()?, name).exists())
}

pub fn read_group(name: &str) -> Result<String, String> {
    if !is_valid_name(name) {
        return Err("Invalid group name".into());
    }
    let groups_dir = get_groups_dir()?;
    let path = group_path(&groups_dir, name);

    if !path.exists() {
        return Err(format!("Group '{}' not found", name));
    }

    let group = read_group_for_display(&ProjectKeyIndex::load()?, &path, name)?;
    serde_json::to_string_pretty(&group).map_err(|e| e.to_string())
}

/// Read the group file at `path` with its members translated to the keys
/// the UI uses.
fn read_group_for_display(
    index: &ProjectKeyIndex,
    path: &std::path::Path,
    name: &str,
) -> Result<ProjectGroup, String> {
    let mut group = read_stored_group(path, name)?;
    group.projects = group_members_for_display(index, &group.projects);
    Ok(group)
}

/// Read the group file at `path` with its members as stored.
///
/// A file that cannot be parsed is an error. An empty stand-in would look
/// like a group with no members: every project would release what the group
/// provides, and a read-edit-save would overwrite the damaged file.
fn read_stored_group(path: &std::path::Path, name: &str) -> Result<ProjectGroup, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Group '{}' could not be read: {}", name, e))?;
    // Round-trip through the struct to ensure forward-compatibility: unknown
    // fields are silently dropped and defaults are applied.
    serde_json::from_str::<ProjectGroup>(&raw).map_err(|e| {
        // This message reaches the UI and agents, and a parse error can quote
        // the file, so the detail stays in stderr.
        eprintln!("Group '{}' could not be parsed: {}", name, e);
        format!("Group '{}' could not be parsed (line {}, column {})", name, e.line(), e.column())
    })
}

pub fn save_group(name: &str, data: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Invalid group name".into());
    }

    let mut group: ProjectGroup =
        serde_json::from_str(data).map_err(|e| format!("Invalid group data: {}", e))?;
    let groups_dir = get_groups_dir()?;
    // A caller that does not know the writable-folders switch (the group
    // editor before it gained the control) sends no value. That keeps the
    // stored one rather than turning it off.
    if !sends_field(data, "agents_edit_across_group") && group_path(&groups_dir, name).exists() {
        group.agents_edit_across_group = read_group_from_dir(&groups_dir, name)
            .map_err(|e| format!("Group '{}' could not be read: {}", name, e))?
            .agents_edit_across_group;
    }
    // Members arrive as `local_key`s (or ids); store them by project id.
    group.projects = group_members_for_storage(&ProjectKeyIndex::load()?, &group.projects);
    let pretty = serde_json::to_string_pretty(&group).map_err(|e| e.to_string())?;

    if !groups_dir.exists() {
        fs::create_dir_all(&groups_dir).map_err(|e| e.to_string())?;
    }

    fs::write(group_path(&groups_dir, name), &pretty).map_err(|e| e.to_string())
}

/// Whether the JSON object in `data` has the top-level key `field`.
fn sends_field(data: &str, field: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(data)
        .ok()
        .is_some_and(|value| value.get(field).is_some())
}

/// Record that the checkouts in `joining` are joining group `name`, ahead of
/// the save of `data` that lists them. An extra join is harmless until the
/// group lists the checkout. An explicit list is the only source of joins: a
/// checkout that shares an `id` with a member shows as listed, and the editor
/// sends it back on every save.
pub fn record_group_joins(name: &str, data: &str, joining: &[String]) -> Result<(), String> {
    if joining.is_empty() {
        return Ok(());
    }
    serde_json::from_str::<ProjectGroup>(data).map_err(|e| format!("Invalid group data: {}", e))?;
    let groups_dir = get_groups_dir()?;
    if group_path(&groups_dir, name).exists() {
        read_group_from_dir(&groups_dir, name)
            .map_err(|e| format!("Group '{}' could not be read: {}", name, e))?;
    }
    for ident in joining {
        confirm_project_group(ident, name)?;
    }
    Ok(())
}

pub fn delete_group(name: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Invalid group name".into());
    }
    let groups_dir = get_groups_dir()?;
    let path = group_path(&groups_dir, name);

    // `symlink_metadata`, so a link whose target is missing is removed too.
    if fs::symlink_metadata(&path).is_ok() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Whether `name` can be given to a group by a rename: ASCII letters, digits,
/// spaces, hyphens and underscores, starting with a letter or digit and not
/// ending in a space. This is the rule the group editor applies on create.
/// ASCII only, so the case-insensitive clash check in [`rename_group`] finds
/// every name a case-folding filesystem would treat as the same file.
pub fn is_valid_new_group_name(name: &str) -> bool {
    let mut chars = name.chars();
    let starts_well = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    starts_well
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        && !name.ends_with(' ')
}

/// Rename group `old` to `new`: its file, and every checkout's record that
/// it joined the group. Group members are stored by project `id`, so the
/// member list does not change. The group-provided records inside each
/// project are moved by [`rename_group_in_project`], which the caller runs
/// over the projects afterwards.
///
/// Refused for a name that fails [`is_valid_new_group_name`], and for a name
/// another group already has, ignoring case. A case-only rename of the group
/// itself is allowed. If any step fails, the joins are moved back and the
/// old group file is left as it was.
pub fn rename_group(old: &str, new: &str) -> Result<(), String> {
    if !is_valid_name(old) {
        return Err("Invalid group name".into());
    }
    if new.trim().is_empty() {
        return Err("Enter a name for the group.".into());
    }
    if !is_valid_new_group_name(new) {
        return Err(
            "A group name may only contain letters, numbers, spaces, hyphens and underscores, \
             and must start with a letter or number."
                .into(),
        );
    }
    if old == new {
        return Ok(());
    }

    let _writes = super::hold_library_writes();
    let groups_dir = get_groups_dir()?;
    let old_path = group_path(&groups_dir, old);
    if fs::symlink_metadata(&old_path).is_err() {
        return Err(format!("Group '{}' not found", old));
    }
    // Members stay as stored (project ids), not as display keys.
    let mut group = read_stored_group(&old_path, old)?;
    if let Some(existing) = list_groups()?
        .into_iter()
        .find(|name| name != old && name.eq_ignore_ascii_case(new))
    {
        return Err(format!("A group named '{}' already exists", existing));
    }
    group.name = new.to_string();
    group.updated_at = chrono::Utc::now().to_rfc3339();

    let failures = rename_group_decisions(old, new);
    if !failures.is_empty() {
        undo_group_decisions(old, new);
        let failed: Vec<String> =
            failures.iter().map(|(project, error)| format!("'{}': {}", project, error)).collect();
        return Err(format!(
            "Group '{}' was not renamed. Could not update the group joins of {}",
            old,
            failed.join("; ")
        ));
    }
    if let Err(e) = move_group_file(&groups_dir, old, &group) {
        undo_group_decisions(old, new);
        return Err(format!("Group '{}' was not renamed: {}", old, e));
    }
    Ok(())
}

/// Move the joins back after a rename step failed. A pointer that cannot be
/// moved back names a group that does not exist, which grants nothing.
fn undo_group_decisions(old: &str, new: &str) {
    for (project, error) in rename_group_decisions(new, old) {
        eprintln!("groups rename: could not restore the group joins of '{}': {}", project, error);
    }
}

/// Write `group` under its new name and remove the file for `old`. The new
/// file is created only if nothing is at its path, so a name a case-folding
/// filesystem treats as an existing file is refused, not overwritten. A
/// case-only rename of the same group renames the file in place instead.
fn move_group_file(groups_dir: &PathBuf, old: &str, group: &ProjectGroup) -> Result<(), String> {
    use std::io::Write;

    let old_path = group_path(groups_dir, old);
    let new_path = group_path(groups_dir, &group.name);
    let pretty = serde_json::to_string_pretty(group).map_err(|e| e.to_string())?;

    if old.eq_ignore_ascii_case(&group.name) {
        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("Could not rename the group file: {}", e))?;
        if let Err(e) = fs::write(&new_path, &pretty) {
            if let Err(back) = fs::rename(&new_path, &old_path) {
                eprintln!("groups rename: could not move '{}' back: {}", old, back);
            }
            return Err(format!("Could not write the group file: {}", e));
        }
        return Ok(());
    }

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&new_path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                format!("A group named '{}' already exists", group.name)
            }
            _ => format!("Could not create the group file: {}", e),
        })?;
    let written = file.write_all(pretty.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        remove_new_group_file(&new_path);
        return Err(format!("Could not write the group file: {}", e));
    }
    if let Err(e) = fs::remove_file(&old_path) {
        remove_new_group_file(&new_path);
        return Err(format!("Could not remove the old group file: {}", e));
    }
    Ok(())
}

fn remove_new_group_file(path: &std::path::Path) {
    if let Err(e) = fs::remove_file(path) {
        eprintln!("groups rename: could not remove {}: {}", path.display(), e);
    }
}

/// Move what `project` records under group `old` to `new`: the contexts and
/// profiles the group provides. An entry `new` already records is kept once.
/// Only touches the in-memory project. Returns `true` when anything changed.
pub fn rename_group_in_project(project: &mut Project, old: &str, new: &str) -> bool {
    if old == new {
        return false;
    }
    let mut changed = false;
    for records in [
        &mut project.group_context_contributions,
        &mut project.group_profile_contributions,
    ] {
        let Some(entries) = records.remove(old) else {
            continue;
        };
        let target = records.entry(new.to_string()).or_default();
        for entry in entries {
            if !target.contains(&entry) {
                target.push(entry);
            }
        }
        changed = true;
    }
    changed
}

/// Return all groups that contain the project `ident` names (a `local_key`,
/// an `id`, or a name only one project has), with members as stored
/// (project ids). A group lists the project when it holds its `id`, or a
/// legacy name member only this project has (see
/// [`ProjectKeyIndex::member_is`]). An identifier that names no registered
/// project matches a member equal to it, so an orphan still finds its
/// groups. The registry is read once for the whole pass.
///
/// An error means membership is unknown, because any unreadable group might
/// list the project. Anything that releases group-provided entries must use
/// this and stop on an error: a group left out reads as a group the project
/// has left.
pub(crate) fn groups_listing(ident: &str) -> Result<Vec<ProjectGroup>, String> {
    let (groups, unreadable) = read_groups_listing(ident)?;
    if unreadable.is_empty() {
        Ok(groups)
    } else {
        Err(unreadable.join("; "))
    }
}

/// [`groups_listing`] for callers that only show or describe groups: what
/// cannot be read is logged and left out. Never reconcile from this list.
pub fn groups_for_project(ident: &str) -> Vec<ProjectGroup> {
    match read_groups_listing(ident) {
        Ok((groups, unreadable)) => {
            for problem in unreadable {
                eprintln!("groups_for_project: {}", problem);
            }
            groups
        }
        Err(e) => {
            eprintln!("groups_for_project: {}", e);
            Vec::new()
        }
    }
}

/// The readable groups that list `ident`, and a message for each group file
/// that could not be read.
fn read_groups_listing(ident: &str) -> Result<(Vec<ProjectGroup>, Vec<String>), String> {
    let groups_dir = get_groups_dir()?;
    let (names, mut unreadable) = scan_group_names(&groups_dir)?;
    let index = ProjectKeyIndex::load()
        .map_err(|e| format!("Could not read the project registry: {}", e))?;
    let project = index.resolve_for_group(ident).cloned();

    let mut groups = Vec::new();
    for name in names {
        match read_stored_group(&group_path(&groups_dir, &name), &name) {
            Ok(group) => {
                let listed = group.projects.iter().any(|member| match &project {
                    Some(summary) => index.member_is(member, summary),
                    None => member == ident,
                });
                if listed {
                    groups.push(group);
                }
            }
            Err(e) => unreadable.push(e),
        }
    }
    Ok((groups, unreadable))
}

/// Every name that may be a group, and a message for each directory entry
/// that could not be read. A file it cannot inspect, such as a link whose
/// target is missing, is kept so the read that follows reports it. Only a
/// groups folder that does not exist means no groups.
fn scan_group_names(groups_dir: &PathBuf) -> Result<(Vec<String>, Vec<String>), String> {
    let read_failure = |e: std::io::Error| format!("The groups folder could not be read: {}", e);
    match fs::symlink_metadata(groups_dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(e) => return Err(read_failure(e)),
    }

    let mut names = Vec::new();
    let mut unreadable = Vec::new();
    for entry in fs::read_dir(groups_dir).map_err(read_failure)? {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                unreadable.push(read_failure(e));
                continue;
            }
        };
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_valid_name(stem) {
            continue;
        }
        // Never read something that is not a file: a FIFO would hang the
        // caller, which may be holding the library write lock.
        if fs::metadata(&path).is_ok_and(|meta| !meta.is_file()) {
            unreadable.push(format!("Group '{}' could not be read: not a file", stem));
            continue;
        }
        names.push(stem.to_string());
    }
    names.sort();
    Ok((names, unreadable))
}

/// Put back what `stored` records as group-provided, for a save that cannot
/// reconcile because group membership is unknown. The reconcile is what stops
/// a stale editor copy dropping a group's entries, so without it the stored
/// records decide. Entries the copy added are left alone. This only keeps
/// what `stored` already holds: it confirms nothing.
pub(crate) fn keep_group_provided_entries(incoming: &mut Project, stored: &Project) {
    incoming.group_profile_contributions = stored.group_profile_contributions.clone();
    incoming.group_context_contributions = stored.group_context_contributions.clone();
    for profile in stored.group_profile_contributions.values().flatten() {
        if !incoming.profiles.contains(profile) {
            incoming.profiles.push(profile.clone());
        }
        restore_profile_items(incoming, stored, profile);
    }
    for context in stored.group_context_contributions.values().flatten() {
        if !incoming.contexts.contains(context) {
            incoming.contexts.push(context.clone());
        }
    }
}

/// Names of the groups that list the project with `local_key`, like
/// [`groups_for_project`]. A group file that cannot be read counts as listing
/// it. A group list or registry that cannot be read is an error, not an empty
/// result.
pub(crate) fn group_names_listing(local_key: &str) -> Result<Vec<String>, String> {
    let groups_dir = get_groups_dir()?;
    let index = ProjectKeyIndex::load()?;
    let project = index.resolve_for_group(local_key).cloned();
    let mut listing = Vec::new();
    for name in list_groups()? {
        // A group that cannot be read might list the project, so it counts.
        let listed = match read_group_from_dir(&groups_dir, &name) {
            Ok(group) => group.projects.iter().any(|member| match &project {
                Some(summary) => index.member_is(member, summary),
                None => member == local_key,
            }),
            Err(e) => {
                eprintln!("Group '{}' could not be read: {}", name, e);
                true
            }
        };
        if listed {
            listing.push(name);
        }
    }
    Ok(listing)
}

/// Remove each of `stored_values` (a project `id`, or a legacy name) from
/// every group's stored `projects` list and persist the changes. Returns the
/// names of groups that were modified.
///
/// Per-group failures are logged and skipped rather than aborting the whole
/// pass — callers (typically `delete_project`) treat this as best-effort
/// cleanup since the project file is already gone.
pub fn remove_project_from_all_groups(stored_values: &[String]) -> Result<Vec<String>, String> {
    let groups_dir = get_groups_dir()?;
    remove_project_from_all_groups_in_dir(&groups_dir, stored_values)
}

/// Replace the stored member `old_value` with `new_value` in every group's
/// `projects` list. If a group already contains `new_value`, the stale
/// `old_value` entry is dropped (deduplication) rather than producing a
/// duplicate. Returns the names of groups that were modified.
///
/// Members are stored by `id`, which a rename does not change. A rename
/// uses this only to convert a legacy name member the startup migration
/// has not reached yet: `old_value` is the old name and `new_value` the
/// project's `id` (or its new name when it has no `id` yet).
pub fn rename_project_in_all_groups(old_value: &str, new_value: &str) -> Result<Vec<String>, String> {
    let groups_dir = get_groups_dir()?;
    rename_project_in_all_groups_in_dir(&groups_dir, old_value, new_value)
}

/// Drop every member that is a well-formed project key but belongs to no
/// registered project. Returns the names of groups that were modified.
///
/// Heals references to deleted projects. It never removes a member it
/// cannot classify: any other string (a legacy name the migration has not
/// converted, or a hand-edited value) is left alone. When some registered
/// project has no `id`, an unknown key might be that project's, so the
/// scrub is skipped and an empty list returned. Idempotent.
pub fn scrub_orphan_project_references() -> Result<Vec<String>, String> {
    let index = ProjectKeyIndex::load()?;
    if !index.every_project_has_an_id() {
        eprintln!(
            "[automatic] group scrub skipped: a registered project has no id yet, so orphaned members cannot be told apart"
        );
        return Ok(Vec::new());
    }
    let groups_dir = get_groups_dir()?;
    scrub_orphan_project_references_in_dir(&groups_dir, &|member| index.is_known_key(member))
}

// ── Group-provided lists ─────────────────────────────────────────────────────

/// Bring one project list in step with what its groups provide.
///
/// `list` is the project's own list (contexts or profiles), `contributions`
/// records which entries each group provides, and `provided` picks the
/// matching list off a group. `member_groups` must be exactly the groups
/// that list the project. The rules:
/// - A recorded group that is no longer in `member_groups` releases every
///   entry it provided.
/// - A member group releases entries it no longer lists, and records every
///   entry it lists: added when missing, adopted when the project already
///   had it.
/// - An entry another member group already records stays with that group.
///   A released entry that another member group still lists is kept, and
///   its record moves to that group.
/// - A released entry in `held` stays, because another kind of provider
///   (a profile, for contexts) still holds it.
///
/// Only touches the values passed in. Returns `true` when anything changed.
pub(crate) fn reconcile_group_provided(
    list: &mut Vec<String>,
    contributions: &mut std::collections::BTreeMap<String, Vec<String>>,
    member_groups: &[ProjectGroup],
    provided: fn(&ProjectGroup) -> &[String],
    held: &[String],
) -> bool {
    let mut changed = false;

    let departed: Vec<String> = contributions
        .keys()
        .filter(|name| !member_groups.iter().any(|g| &g.name == *name))
        .cloned()
        .collect();
    for name in departed {
        let Some(entries) = contributions.remove(&name) else {
            continue;
        };
        for entry in entries {
            release_group_provided(list, contributions, member_groups, provided, held, &entry, &name);
        }
        changed = true;
    }

    for group in member_groups {
        let wanted = provided(group);
        let prev = contributions.get(&group.name).cloned().unwrap_or_default();
        let mut next: Vec<String> = Vec::new();

        for entry in &prev {
            if !wanted.contains(entry) {
                release_group_provided(list, contributions, member_groups, provided, held, entry, &group.name);
                changed = true;
            }
        }

        for entry in wanted {
            if next.contains(entry) {
                continue;
            }
            if !list.contains(entry) {
                list.push(entry.clone());
                next.push(entry.clone());
                changed = true;
                continue;
            }
            let owned_elsewhere = contributions
                .iter()
                .any(|(name, entries)| name != &group.name && entries.contains(entry));
            if !owned_elsewhere {
                next.push(entry.clone());
            }
        }

        if next != prev {
            changed = true;
        }
        if next.is_empty() {
            contributions.remove(&group.name);
        } else {
            contributions.insert(group.name.clone(), next);
        }
    }

    changed
}

/// Drop `entry` from `list` because group `from` no longer provides it.
/// When another member group still lists it, it stays and the record moves.
/// An entry in `held` stays too.
fn release_group_provided(
    list: &mut Vec<String>,
    contributions: &mut std::collections::BTreeMap<String, Vec<String>>,
    member_groups: &[ProjectGroup],
    provided: fn(&ProjectGroup) -> &[String],
    held: &[String],
    entry: &str,
    from: &str,
) {
    let other = member_groups
        .iter()
        .find(|g| g.name != from && provided(g).iter().any(|e| e == entry));
    if let Some(other) = other {
        let record = contributions.entry(other.name.clone()).or_default();
        if !record.iter().any(|e| e == entry) {
            record.push(entry.to_string());
        }
        return;
    }
    if held.iter().any(|e| e == entry) {
        return;
    }
    list.retain(|e| e != entry);
}

// ── Path-injectable internals (used by the public API and tests) ──────────────

fn read_group_from_dir(groups_dir: &PathBuf, name: &str) -> Result<ProjectGroup, String> {
    let path = group_path(groups_dir, name);
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str::<ProjectGroup>(&raw).map_err(|e| e.to_string())
}

fn write_group_to_dir(groups_dir: &PathBuf, group: &ProjectGroup) -> Result<(), String> {
    if !groups_dir.exists() {
        fs::create_dir_all(groups_dir).map_err(|e| e.to_string())?;
    }
    let pretty = serde_json::to_string_pretty(group).map_err(|e| e.to_string())?;
    fs::write(group_path(groups_dir, &group.name), &pretty).map_err(|e| e.to_string())
}

fn list_group_names_in_dir(groups_dir: &PathBuf) -> Result<Vec<String>, String> {
    if !groups_dir.exists() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    let entries = fs::read_dir(groups_dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if is_valid_name(stem) {
                    names.push(stem.to_string());
                }
            }
        }
    }
    names.sort();
    Ok(names)
}

fn remove_project_from_all_groups_in_dir(
    groups_dir: &PathBuf,
    stored_values: &[String],
) -> Result<Vec<String>, String> {
    let names = list_group_names_in_dir(groups_dir)?;
    let mut affected = Vec::new();
    for name in names {
        let mut group = match read_group_from_dir(groups_dir, &name) {
            Ok(g) => g,
            Err(e) => {
                eprintln!(
                    "groups cleanup: skipping unreadable group '{}': {}",
                    name, e
                );
                continue;
            }
        };
        let before = group.projects.len();
        group.projects.retain(|p| !stored_values.contains(p));
        if group.projects.len() == before {
            continue;
        }
        group.updated_at = chrono::Utc::now().to_rfc3339();
        if let Err(e) = write_group_to_dir(groups_dir, &group) {
            eprintln!("groups cleanup: failed to save group '{}': {}", name, e);
            continue;
        }
        affected.push(name);
    }
    Ok(affected)
}

fn scrub_orphan_project_references_in_dir(
    groups_dir: &PathBuf,
    is_live_key: &dyn Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let names = list_group_names_in_dir(groups_dir)?;
    let mut affected = Vec::new();
    for name in names {
        let mut group = match read_group_from_dir(groups_dir, &name) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("groups scrub: skipping unreadable group '{}': {}", name, e);
                continue;
            }
        };
        let before = group.projects.len();
        group.projects.retain(|p| !is_project_key(p) || is_live_key(p));
        if group.projects.len() == before {
            continue;
        }
        group.updated_at = chrono::Utc::now().to_rfc3339();
        if let Err(e) = write_group_to_dir(groups_dir, &group) {
            eprintln!("groups scrub: failed to save group '{}': {}", name, e);
            continue;
        }
        affected.push(name);
    }
    Ok(affected)
}

fn rename_project_in_all_groups_in_dir(
    groups_dir: &PathBuf,
    old_name: &str,
    new_name: &str,
) -> Result<Vec<String>, String> {
    if old_name == new_name {
        return Ok(Vec::new());
    }
    let names = list_group_names_in_dir(groups_dir)?;
    let mut affected = Vec::new();
    for name in names {
        let mut group = match read_group_from_dir(groups_dir, &name) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("groups rename: skipping unreadable group '{}': {}", name, e);
                continue;
            }
        };
        if !group.projects.iter().any(|p| p == old_name) {
            continue;
        }
        let already_has_new = group.projects.iter().any(|p| p == new_name);
        if already_has_new {
            // Collision: drop the stale old_name to avoid duplicates.
            group.projects.retain(|p| p != old_name);
        } else {
            for project in group.projects.iter_mut() {
                if project == old_name {
                    *project = new_name.to_string();
                }
            }
        }
        group.updated_at = chrono::Utc::now().to_rfc3339();
        if let Err(e) = write_group_to_dir(groups_dir, &group) {
            eprintln!("groups rename: failed to save group '{}': {}", name, e);
            continue;
        }
        affected.push(name);
    }
    Ok(affected)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup() -> (TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let groups_dir = tmp.path().join("groups");
        (tmp, groups_dir)
    }

    fn write_group(groups_dir: &PathBuf, name: &str, projects: &[&str]) {
        let group = ProjectGroup {
            name: name.to_string(),
            description: String::new(),
            projects: projects.iter().map(|p| p.to_string()).collect(),
            contexts: Vec::new(),
            profiles: Vec::new(),
            agents_edit_across_group: false,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        };
        write_group_to_dir(groups_dir, &group).expect("write group");
    }

    fn read_projects(groups_dir: &PathBuf, name: &str) -> Vec<String> {
        read_group_from_dir(groups_dir, name)
            .expect("read")
            .projects
    }

    // ── remove_project_from_all_groups ───────────────────────────────────────

    #[test]
    fn rename_in_project_moves_and_merges_group_records() {
        let mut project = Project::default();
        project.group_context_contributions.insert("old".into(), vec!["a".into(), "b".into()]);
        project.group_context_contributions.insert("new".into(), vec!["b".into()]);
        project.group_profile_contributions.insert("old".into(), vec!["p".into()]);
        project.group_profile_contributions.insert("other".into(), vec!["q".into()]);

        assert!(rename_group_in_project(&mut project, "old", "new"));

        assert_eq!(project.group_context_contributions.len(), 1);
        assert_eq!(project.group_context_contributions["new"], vec!["b", "a"]);
        assert_eq!(project.group_profile_contributions["new"], vec!["p"]);
        assert_eq!(project.group_profile_contributions["other"], vec!["q"]);
        assert!(!rename_group_in_project(&mut project, "old", "new"), "nothing left to move");
        assert!(!rename_group_in_project(&mut project, "new", "new"));
    }

    #[test]
    fn new_group_names_follow_the_editor_rule() {
        for good in ["team", "Team 2", "a-b_c", "9lives"] {
            assert!(is_valid_new_group_name(good), "{good}");
        }
        for bad in ["", " team", "team ", "-team", "a/b", "a.b", "caf\u{e9}", "po\u{17f}t"] {
            assert!(!is_valid_new_group_name(bad), "{bad}");
        }
    }

    #[test]
    fn remove_strips_project_from_every_group_that_lists_it() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a", "b"]);
        write_group(&groups_dir, "bar", &["a"]);
        write_group(&groups_dir, "baz", &["b"]);

        let mut affected = remove_project_from_all_groups_in_dir(&groups_dir, &["a".to_string()]).expect("clean");
        affected.sort();
        assert_eq!(affected, vec!["bar", "foo"]);
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["b"]);
        assert!(read_projects(&groups_dir, "bar").is_empty());
        assert_eq!(read_projects(&groups_dir, "baz"), vec!["b"]);
    }

    #[test]
    fn remove_is_no_op_when_project_absent() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a"]);
        let affected = remove_project_from_all_groups_in_dir(&groups_dir, &["ghost".to_string()]).expect("clean");
        assert!(affected.is_empty());
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["a"]);
    }

    #[test]
    fn remove_handles_missing_groups_dir() {
        let (_tmp, groups_dir) = setup();
        let affected = remove_project_from_all_groups_in_dir(&groups_dir, &["a".to_string()]).expect("clean");
        assert!(affected.is_empty());
    }

    // ── rename_project_in_all_groups ─────────────────────────────────────────

    #[test]
    fn rename_replaces_old_name_with_new() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a", "c"]);
        write_group(&groups_dir, "bar", &["a"]);

        let mut affected =
            rename_project_in_all_groups_in_dir(&groups_dir, "a", "b").expect("rename");
        affected.sort();
        assert_eq!(affected, vec!["bar", "foo"]);
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["b", "c"]);
        assert_eq!(read_projects(&groups_dir, "bar"), vec!["b"]);
    }

    #[test]
    fn rename_drops_old_name_on_collision_to_avoid_duplicate() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a", "b"]);

        let affected = rename_project_in_all_groups_in_dir(&groups_dir, "a", "b").expect("rename");
        assert_eq!(affected, vec!["foo"]);
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["b"]);
    }

    #[test]
    fn rename_is_no_op_when_old_name_absent() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a"]);
        let affected =
            rename_project_in_all_groups_in_dir(&groups_dir, "ghost", "z").expect("rename");
        assert!(affected.is_empty());
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["a"]);
    }

    #[test]
    fn rename_is_no_op_when_old_equals_new() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["a"]);
        let affected = rename_project_in_all_groups_in_dir(&groups_dir, "a", "a").expect("rename");
        assert!(affected.is_empty());
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["a"]);
    }

    // ── scrub_orphan_project_references ──────────────────────────────────────

    const LIVE: &str = "11111111-1111-4111-8111-111111111111";
    const DEAD: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn scrub_drops_only_unknown_project_keys() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &[LIVE, DEAD, "legacy-name"]);
        write_group(&groups_dir, "bar", &[LIVE]);
        write_group(&groups_dir, "baz", &[DEAD]);

        let mut affected =
            scrub_orphan_project_references_in_dir(&groups_dir, &|m| m == LIVE).expect("scrub");
        affected.sort();
        assert_eq!(affected, vec!["baz", "foo"]);
        assert_eq!(
            read_projects(&groups_dir, "foo"),
            vec![LIVE, "legacy-name"],
            "a member that is not a key cannot be classified and stays"
        );
        assert_eq!(read_projects(&groups_dir, "bar"), vec![LIVE]);
        assert!(read_projects(&groups_dir, "baz").is_empty());
    }

    #[test]
    fn scrub_never_removes_names_even_when_nothing_is_live() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &["ghost", "Other Name", "not-a-uuid-1234"]);
        let affected = scrub_orphan_project_references_in_dir(&groups_dir, &|_| false).expect("scrub");
        assert!(affected.is_empty());
        assert_eq!(read_projects(&groups_dir, "foo"), vec!["ghost", "Other Name", "not-a-uuid-1234"]);
    }

    #[test]
    fn scrub_is_idempotent_when_no_orphans() {
        let (_tmp, groups_dir) = setup();
        write_group(&groups_dir, "foo", &[LIVE]);
        let affected = scrub_orphan_project_references_in_dir(&groups_dir, &|m| m == LIVE).expect("scrub");
        assert!(affected.is_empty());
        assert_eq!(read_projects(&groups_dir, "foo"), vec![LIVE]);
    }

    #[test]
    fn scrub_handles_missing_groups_dir() {
        let (_tmp, groups_dir) = setup();
        let affected = scrub_orphan_project_references_in_dir(&groups_dir, &|_| false).expect("scrub");
        assert!(affected.is_empty());
    }

    #[test]
    fn scrub_is_skipped_while_a_project_has_no_id() {
        use crate::core::paths::with_test_home;

        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            crate::core::save_project("unkeyed", r#"{"name":"unkeyed"}"#).unwrap();
            let groups_dir = get_groups_dir().unwrap();
            write_group(&groups_dir, "g", &[DEAD]);
            assert!(scrub_orphan_project_references().unwrap().is_empty());
            assert_eq!(read_projects(&groups_dir, "g"), vec![DEAD], "an unclassifiable key stays");
        });
    }
}
