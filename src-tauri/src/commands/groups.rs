use crate::core;

use super::project_sweeps::{
    ensure_not_being_deleted, hold_library_writes, queue_sweep, run_delete_and_wait,
    run_sweep_and_wait,
};
use super::projects::{reconcile_group_profiles_for_projects, rename_group_in_projects};
use super::writable_folders::refresh_writable_folders;

// ── Project Groups ────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_groups() -> Result<Vec<String>, String> {
    core::list_groups()
}

/// Read a group. `projects` lists each member project as the `local_key` of
/// every checkout of it (stage 6). A stored member no registered project
/// claims (a legacy name, or a deleted project's id) is returned as stored,
/// so the UI can still show and remove it. Display names come from
/// `get_project_summaries`, not from the group.
#[tauri::command]
pub fn read_group(name: &str) -> Result<String, String> {
    core::read_group(name)
}

/// Save a group and bring the contexts and profiles of its old and new
/// members in step. Members whose profiles changed are re-synced.
/// `projects` holds `local_key`s (ids are accepted too); they are stored as
/// project ids. Any other value is stored unchanged. `joining` names the
/// checkouts being added, the only ones that join.
/// Queue a reconcile of `members`. It has no merge key: each save names its
/// own old and new members, and merging two would drop one set.
fn queue_group_reconcile(group_name: &str, members: Vec<String>) {
    queue_group_reconcile_and_refresh(group_name, members.clone(), members);
}

/// [`queue_group_reconcile`] of `members`, then a refresh of the folders
/// Claude Code may edit in `refresh`. Joining, leaving or changing a group
/// changes those folders in every member, whether or not its profiles changed.
fn queue_group_reconcile_and_refresh(group_name: &str, members: Vec<String>, refresh: Vec<String>) {
    queue_sweep(None, format!("group {group_name}"), move |progress| {
        reconcile_group_profiles_for_projects(&members, progress);
        refresh_writable_folders(&refresh, progress);
    });
}

#[tauri::command(async)]
pub fn save_group(name: &str, data: &str, joining: Option<Vec<String>>) -> Result<(), String> {
    ensure_not_being_deleted(&format!("group:{name}"), name)?;
    let mut affected = core::group_member_idents(name);
    // Saving a group writes its contexts into the member projects.
    let writes = hold_library_writes();
    core::record_group_joins(name, data, joining.as_deref().unwrap_or_default())?;
    core::save_group_reconciling_contexts(name, data)?;
    drop(writes);
    affected.extend(core::group_member_idents(name));
    queue_group_reconcile(name, affected);
    Ok(())
}

/// Delete a group and release the contexts and profiles it provided to its
/// members. Members that lose a profile are re-synced.
#[tauri::command(async)]
pub fn delete_group(name: &str) -> Result<(), String> {
    let group = name.to_string();
    run_delete_and_wait(
        format!("group:{group}"),
        format!("deleted group {group}"),
        move |progress| {
            let members = core::group_member_idents(&group);
            let writes = hold_library_writes();
            core::delete_group_reconciling_contexts(&group)?;
            drop(writes);
            reconcile_group_profiles_for_projects(&members, progress);
            for (project, error) in core::settle_all_group_joins() {
                progress.report_failure(&project, error);
            }
            refresh_writable_folders(&members, progress);
            Ok(())
        },
    )
}

/// Rename a group. Every checkout that joined it stays joined, and the
/// contexts and profiles it provides stay with its members. Refused for an
/// empty name or one another group has, ignoring case. A failure before the
/// group file moves leaves the old group as it was.
#[tauri::command(async)]
pub fn rename_group(old_name: &str, new_name: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("group:{old_name}"), old_name)?;
    let (old, new) = (old_name.to_string(), new_name.to_string());
    run_sweep_and_wait(format!("renamed group {new}"), move |progress| {
        let members = core::group_member_idents(&old);
        core::rename_group(&old, &new)?;
        rename_group_in_projects(&old, &new, progress);
        // The records already moved, so these change nothing unless a member
        // was out of step before the rename.
        let writes = hold_library_writes();
        if let Err(e) = core::reconcile_group_contexts_for_projects(&members) {
            progress.report_failure(&format!("group {new}"), e);
        }
        drop(writes);
        reconcile_group_profiles_for_projects(&members, progress);
        refresh_writable_folders(&members, progress);
        Ok(())
    })
}

/// Join a group that already lists this checkout through a shared `id`, so
/// its contexts and profiles apply here.
#[tauri::command(async)]
pub fn join_group(group_name: &str, project_name: &str) -> Result<(), String> {
    let writes = hold_library_writes();
    let ident = core::canonical_project_ident(project_name)?;
    core::join_listed_group(&ident, group_name)?;
    core::reconcile_group_contexts_for_projects(std::slice::from_ref(&ident))?;
    drop(writes);
    // Only the joiner's profiles change, but every member gains its folder.
    let members = core::group_member_idents(group_name);
    queue_group_reconcile_and_refresh(group_name, vec![ident], members);
    Ok(())
}

// ── Group profiles ───────────────────────────────────────────────────────────

/// Attach a profile to a group, then give it to every member project and
/// re-sync the ones that changed. Fails when the profile or the group does
/// not exist. Returns `false` when the group already listed the profile;
/// members are brought in step either way.
pub(crate) fn attach_group_profile(group_name: &str, profile_name: &str) -> Result<bool, String> {
    let changed = core::add_profile_to_group(group_name, profile_name)?;
    queue_group_reconcile(group_name, core::group_member_idents(group_name));
    Ok(changed)
}

/// Detach a profile from a group, then take it from every member project no
/// other group provides it to, and re-sync the ones that changed. Fails when
/// the group does not exist. Returns `false` when the group did not list the
/// profile; members are brought in step either way.
pub(crate) fn detach_group_profile(group_name: &str, profile_name: &str) -> Result<bool, String> {
    // Held across both steps: a settle between them would clear the mark.
    let writes = hold_library_writes();
    core::mark_group_profile_releasing(group_name, profile_name)?;
    let changed = core::remove_profile_from_group(group_name, profile_name)?;
    drop(writes);
    queue_group_reconcile(group_name, core::group_member_idents(group_name));
    Ok(changed)
}

/// Attach a profile to a group. Every member project receives it and is
/// re-synced. Idempotent.
#[tauri::command(async)]
pub fn attach_profile_to_group(group_name: &str, profile_name: &str) -> Result<(), String> {
    attach_group_profile(group_name, profile_name).map(|_| ())
}

/// Detach a profile from a group. Member projects lose it, unless another
/// of their groups provides it, and are re-synced. Idempotent.
#[tauri::command(async)]
pub fn detach_profile_from_group(group_name: &str, profile_name: &str) -> Result<(), String> {
    detach_group_profile(group_name, profile_name).map(|_| ())
}

/// Names of the groups that list the profile, sorted.
#[tauri::command]
pub fn get_groups_referencing_profile(profile_name: &str) -> Result<Vec<String>, String> {
    core::groups_referencing_profile(profile_name)
}

/// Return the names of all groups that contain the given project.
/// `project_name` is an identifier: a `local_key`, an `id`, or a name only
/// one project has (a shared name is an ambiguity error). An unknown one
/// matches a member stored under it. An unreadable group is an error, which
/// is how the editor tells the user about a damaged group file.
#[tauri::command]
pub fn groups_for_project(project_name: &str) -> Result<Vec<String>, String> {
    let keys = crate::core::project_store_keys(project_name)?;
    let groups = core::groups_listing(&keys.local_key)?;
    Ok(groups.into_iter().map(|g| g.name).collect())
}
