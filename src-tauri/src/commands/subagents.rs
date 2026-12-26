use crate::core;

use super::project_sweeps::{
    ensure_not_being_deleted, queue_sweep, run_delete_and_wait, SweepProgress,
};
use super::projects::{reconcile_projects_referencing_profile, sync_projects_referencing_subagent};

// ── Sub-Agents (global registry) ─────────────────────────────────────────────

#[tauri::command]
pub fn get_subagents() -> Result<Vec<core::SubagentEntry>, String> {
    core::list_all_subagents()
}

#[tauri::command]
pub fn read_subagent(machine_name: String) -> Result<String, String> {
    core::read_subagent(&machine_name)
}

#[tauri::command]
pub fn save_subagent(machine_name: String, name: String, content: String) -> Result<(), String> {
    ensure_not_being_deleted(&format!("subagent:{machine_name}"), &name)?;

    // Codex agents are read-only.
    if machine_name.starts_with("codex-") && machine_name.ends_with("-openai") {
        return Err("Cannot modify Codex OpenAI agents. Duplicate to create a local copy.".into());
    }

    // Bundled agents are reinstalled and refreshed by Automatic, so a user
    // write would be lost. Matched by the bundled library, not by name prefix.
    if core::is_bundled_agent(&machine_name) {
        return Err(format!(
            "'{machine_name}' is a bundled agent provided by Automatic and cannot be modified. Duplicate to create a local copy."
        ));
    }

    if !core::is_valid_agent_machine_name(&machine_name) {
        return Err(
            "Invalid sub-agent machine name. Use lowercase letters, digits, and hyphens only."
                .into(),
        );
    }

    if !content.trim().starts_with("---\n") {
        return Err("Sub-agent content must start with YAML frontmatter (---)".into());
    }

    core::user_writes::save_subagent(&machine_name, &name, &content)?;
    queue_sweep(
        Some(format!("subagent:{machine_name}")),
        format!("sub-agent {machine_name}"),
        move |progress| sync_projects_referencing_subagent(&machine_name, progress),
    );
    Ok(())
}

#[tauri::command(async)]
pub fn delete_subagent(machine_name: String) -> Result<(), String> {
    core::ensure_deletable(core::LibraryAssetKind::Subagent, &machine_name)?;
    run_delete_and_wait(
        format!("subagent:{machine_name}"),
        format!("deleted sub-agent {machine_name}"),
        move |progress| {
            core::user_writes::delete_subagent(&machine_name)?;
            prune_subagent_references(&machine_name, progress);
            Ok(())
        },
    )
}

/// Take a deleted sub-agent out of every profile, and bring the projects
/// that use those profiles back in step. Run after the sub-agent is deleted.
///
/// Projects are not pruned for sub-agents (sync skips a missing one), but
/// profiles must stop listing it or the next reconcile would re-add it.
pub(crate) fn prune_subagent_references(machine_name: &str, progress: &SweepProgress) {
    for profile in
        super::projects::prune_from_profiles(core::ProfileResourceKind::UserAgent, machine_name, progress)
    {
        reconcile_projects_referencing_profile(&profile, progress);
    }
}

/// Return all projects that reference a sub-agent. For project-local sub-agents
/// this returns projects that have the agent in their `custom_agents` list.
#[tauri::command(async)]
pub fn get_projects_referencing_subagent(
    agent_machine_name: String,
) -> Result<Vec<core::ProjectRef>, String> {
    let projects = core::list_project_idents()?;
    let mut referencing = Vec::new();

    for ident in projects {
        // One project that fails to load, for example over an invalid custom
        // asset name, must not hide the projects that do load.
        let raw = match core::read_project(&ident) {
            Ok(raw) => raw,
            Err(e) => {
                eprintln!("get_projects_referencing_subagent: skipping '{ident}': {e}");
                continue;
            }
        };
        if let Ok(project) = serde_json::from_str::<core::Project>(&raw) {
            let has_agent = project
                .custom_agents
                .as_ref()
                .map(|agents| {
                    agents.iter().any(|a| {
                        let content_machine = core::extract_agent_machine_name(&a.content);
                        content_machine.as_deref() == Some(agent_machine_name.as_str())
                            || a.name.to_lowercase().replace(' ', "-") == agent_machine_name
                    })
                })
                .unwrap_or(false);

            if has_agent {
                referencing.push(core::ProjectRef {
                    name: project.name.clone(),
                    local_key: core::local_key_of(&project),
                    directory: project.directory,
                });
            }
        }
    }

    Ok(referencing)
}
