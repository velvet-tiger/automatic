use crate::core;

use super::project_sweeps::{
    ensure_not_being_deleted, queue_sweep, run_delete_and_wait, SweepProgress,
};
use super::projects::{sync_projects_referencing_skill, sync_projects_referencing_skills};

// ── Skills ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_skills() -> Result<Vec<core::SkillEntry>, String> {
    core::list_skills()
}

#[tauri::command]
pub fn list_skill_directories() -> Result<Vec<core::SkillSourceDir>, String> {
    Ok(core::get_all_skill_sources())
}

#[tauri::command]
pub fn read_skill(name: &str) -> Result<String, String> {
    core::read_skill(name)
}

/// The text, folder and scan verdict of a skill, for an agent session to
/// run it without the skill being synced into the project.
#[tauri::command]
pub fn get_skill_run_brief(name: &str) -> Result<core::SkillRunBrief, String> {
    core::skill_run_brief(name)
}

#[tauri::command]
pub fn get_skill_scan_state(name: &str) -> Result<Option<core::AssetSecurityScanRecord>, String> {
    core::get_skill_scan_state(name)
}

#[tauri::command]
pub fn save_skill(name: &str, content: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("skill:{name}"), name)?;
    core::user_writes::save_skill(name, content)?;
    queue_skill_sweep(name);
    Ok(())
}

/// Queue a re-sync of every project that uses a skill just written to the
/// library.
pub(crate) fn queue_skill_sweep(name: &str) {
    let skill = name.to_string();
    queue_sweep(
        Some(format!("skill:{skill}")),
        format!("skill {skill}"),
        move |progress| sync_projects_referencing_skill(&skill, progress),
    );
}

#[tauri::command(async)]
pub fn delete_skill(name: &str) -> Result<(), String> {
    core::ensure_deletable(core::LibraryAssetKind::Skill, name)?;
    let skill = name.to_string();
    run_delete_and_wait(
        format!("skill:{skill}"),
        format!("deleted skill {skill}"),
        move |progress| {
            core::user_writes::delete_skill(&skill)?;
            prune_skill_references(&skill, progress);
            Ok(())
        },
    )
}

/// Take a deleted skill out of every profile and project, and re-sync the
/// projects that changed. Run after the skill is deleted.
pub(crate) fn prune_skill_references(name: &str, progress: &SweepProgress) {
    super::projects::prune_from_profiles(core::ProfileResourceKind::Skill, name, progress);
    super::projects::prune_skill_from_projects(name, progress);
}

/// Import a skill from an external scan directory (e.g. `~/.agents/skills/`
/// from an independent `npx skills add` install) into Automatic's managed
/// library. No-op if already in the library.
#[tauri::command]
pub fn sync_skill(name: &str) -> Result<(), String> {
    core::sync_skill(name)
}

/// Import every skill visible in external scan directories that isn't yet
/// in the managed library. Returns the names imported.
#[tauri::command]
pub fn sync_all_skills() -> Result<Vec<String>, String> {
    core::sync_all_skills()
}

#[tauri::command]
pub fn get_skill_resources(name: &str) -> Result<core::SkillResources, String> {
    core::list_skill_resources(name)
}

/// Reinstall all bundled default skills, overwriting existing on-disk copies.
/// Useful for recovering after accidental edits or upgrading bundled skill content.
///
/// After rewriting the library copies, every configured project is re-synced so
/// project skill files pick up the restored content immediately. Without that
/// step the library is current but project copies stay stale, and the next
/// drift check reports every referencing project as modified.
#[tauri::command]
pub fn reinstall_default_skills() -> Result<(), String> {
    core::install_default_skills_inner(true)?;
    queue_sweep(
        Some("all-projects".to_string()),
        "reinstalled defaults".to_string(),
        super::projects::resync_all_projects,
    );
    Ok(())
}

// ── Skill Import ─────────────────────────────────────────────────────────────

/// Record each imported skill, then queue one re-sync for all of them.
fn queue_imported_skills(names: Vec<String>) {
    for name in &names {
        core::record_recently_added("skills", name);
    }
    let label = match names.as_slice() {
        [name] => format!("skill {name}"),
        _ => format!("{} imported skills", names.len()),
    };
    queue_sweep(None, label, move |progress| {
        sync_projects_referencing_skills(&names, progress)
    });
}

/// Import a skill from a local file path or directory.
/// Accepts:
/// - Path to a SKILL.md file
/// - Path to a directory containing skill.json
/// - Path to a directory to scan for SKILL.md files (up to 3 levels deep)
///
/// Returns the list of imported skills as JSON.
#[tauri::command]
pub fn import_skill_from_local_path(path: String) -> Result<String, String> {
    let imported = core::import_skill_from_local_path(&path)?;
    queue_imported_skills(imported.iter().map(|skill| skill.name.clone()).collect());
    serde_json::to_string_pretty(&imported).map_err(|e| e.to_string())
}

/// Import skills from a GitHub repository URL.
/// Accepts URLs in formats:
/// - https://github.com/owner/repo
/// - github.com/owner/repo
/// - owner/repo
///
/// Returns the list of imported skills as JSON.
#[tauri::command]
pub async fn import_skill_from_repository(
    repo_url: String,
    skill_name: Option<String>,
) -> Result<String, String> {
    let imported = core::import_skill_from_repository(&repo_url, skill_name.as_deref()).await?;
    queue_imported_skills(imported.iter().map(|skill| skill.name.clone()).collect());
    serde_json::to_string_pretty(&imported).map_err(|e| e.to_string())
}

/// Import a skill from a Claude .skill package (zip file).
/// Accepts a path to a .skill file and extracts it to the skills directory.
///
/// Returns the list of imported skills as JSON.
#[tauri::command]
pub fn import_skill_from_package(path: String) -> Result<String, String> {
    let imported = core::import_skill_from_package(&path)?;
    queue_imported_skills(imported.iter().map(|skill| skill.name.clone()).collect());
    serde_json::to_string_pretty(&imported).map_err(|e| e.to_string())
}

// ── Skill Collections ─────────────────────────────────────────────────────

/// Return all skill collections with their member skill names.
#[tauri::command]
pub fn get_skill_collections() -> Result<Vec<core::SkillCollection>, String> {
    core::list_skill_collections()
}

/// Assign a skill to a collection.
#[tauri::command]
pub fn set_skill_collection(skill_name: String, collection: String) -> Result<(), String> {
    core::set_skill_collection(&skill_name, &collection)
}

/// Remove a skill from its collection.
#[tauri::command]
pub fn remove_skill_collection(skill_name: String) -> Result<(), String> {
    core::remove_skill_collection(&skill_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync;
    use std::fs;
    use tempfile::tempdir;

    fn with_temp_home<T>(test: impl FnOnce(&std::path::Path) -> T) -> T {
        let home = tempdir().expect("temp home");
        let home_path = home.path().to_path_buf();
        crate::core::with_test_home(home_path.clone(), || test(&home_path))
    }

    /// Reinstalling bundled skills must rewrite stale project copies, not leave
    /// them for drift detection to flag. Regression for "Updating built-in
    /// skills causes drift".
    #[test]
    fn reinstall_default_skills_restores_stale_project_copies() {
        with_temp_home(|_| {
            core::install_default_skills_inner(true).expect("install bundled skills");

            let skill_name = "automatic-debugging";
            let library_content =
                core::read_skill_raw(skill_name).expect("read library skill");
            assert!(
                !library_content.is_empty(),
                "bundled skill should be present in the library after install"
            );

            let project_dir = tempdir().expect("project dir");
            let mut project = core::Project {
                name: "skill-resync".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                skills: vec![skill_name.to_string()],
                ..Default::default()
            };
            let json = serde_json::to_string_pretty(&project).expect("project json");
            core::save_project("skill-resync", &json).expect("save project");
            sync::sync_project_without_autodetect(&mut project).expect("initial sync");

            let project_skill = project_dir
                .path()
                .join(".agents")
                .join("skills")
                .join(skill_name)
                .join("SKILL.md");
            assert!(
                project_skill.exists(),
                "project should have received the skill on sync"
            );

            // Simulate a stale project copy left behind after a library update
            // that did not propagate.
            fs::write(&project_skill, "# STALE PROJECT COPY\n").expect("corrupt project skill");
            assert_ne!(
                fs::read_to_string(&project_skill).unwrap(),
                library_content,
                "precondition: project copy must diverge from library"
            );

            reinstall_default_skills().expect("reinstall default skills");

            let restored = fs::read_to_string(&project_skill).expect("read restored skill");
            let library_after =
                core::read_skill_raw(skill_name).expect("read library after reinstall");
            assert_eq!(
                restored, library_after,
                "reinstall must sync the project copy back to the library content"
            );
            assert!(
                !restored.contains("STALE PROJECT COPY"),
                "stale project content must not survive reinstall"
            );
        });
    }
}
