use crate::core;

use super::project_sweeps::ensure_not_being_deleted;
use super::skills::queue_skill_sweep;

// ── Skills Store ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn search_remote_skills(query: String) -> Result<Vec<core::RemoteSkillResult>, String> {
    core::search_remote_skills(&query).await
}

#[tauri::command]
pub async fn fetch_remote_skill_content(source: String, name: String) -> Result<String, String> {
    core::fetch_remote_skill_content(&source, &name).await
}

/// Import a skill from its GitHub source as a whole folder (SKILL.md and
/// every companion file) and record its remote origin with install
/// metadata, so the UI can later check whether the upstream has moved on.
///
/// `previewed` is the SKILL.md the user saw, when the UI showed a preview.
/// The install is refused when the fetched SKILL.md differs from it.
///
/// Returns the security scan of every file. When `blocked` is set nothing
/// was written; otherwise any findings are warnings to show the user.
#[tauri::command]
pub async fn import_remote_skill(
    source: String,
    id: String,
    name: String,
    previewed: Option<String>,
) -> Result<core::AssetSecurityScanResult, String> {
    ensure_not_being_deleted(&format!("skill:{name}"), &name)?;
    let scan = core::import_remote_skill(&source, &id, &name, previewed.as_deref()).await?;
    if !scan.blocked {
        queue_skill_sweep(&name);
    }
    Ok(scan)
}

/// Return all entries from ~/.automatic/skills.json as a JSON object.
#[tauri::command]
pub fn get_skill_sources() -> Result<String, String> {
    let registry = core::read_skill_sources()?;
    serde_json::to_string(&registry).map_err(|e| e.to_string())
}

/// Check whether a remote (GitHub-sourced) skill has a newer upstream version
/// than what is installed locally. Network-bound: the call may take a few
/// seconds and the frontend should surface a "checking…" state.
#[tauri::command]
pub async fn check_skill_update(name: String) -> Result<core::SkillUpdateStatus, String> {
    core::check_skill_update(&name).await
}

/// Re-fetch a remote skill from its recorded source, overwrite the local
/// copy, refresh install metadata, and sync every project that references
/// the skill so the new content propagates immediately.
#[tauri::command]
pub async fn update_skill_from_source(name: String) -> Result<core::SkillUpdateStatus, String> {
    let status = core::update_skill_from_source(&name).await?;
    queue_skill_sweep(&name);
    Ok(status)
}
