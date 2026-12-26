use crate::core;

use super::project_sweeps::{
    ensure_not_being_deleted, hold_library_writes, queue_sweep, run_delete_and_wait,
    run_sweep_and_wait, SweepProgress,
};
use super::project_profiles::save_project_profile;
use super::projects::{
    ensure_writable, sync_project_if_configured, with_each_project_mut,
    prune_mcp_server_from_projects, rename_mcp_server_in_projects,
    rename_mcp_server_in_templates, sync_projects_referencing_mcp_server,
};

// ── MCP Servers ──────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_mcp_servers() -> Result<String, String> {
    core::list_mcp_servers()
}

#[tauri::command]
pub fn list_mcp_server_configs() -> Result<Vec<String>, String> {
    core::list_mcp_server_configs()
}

#[tauri::command]
pub fn read_mcp_server_config(name: &str) -> Result<String, String> {
    core::read_mcp_server_config(name)
}

#[tauri::command]
pub fn save_mcp_server_config(name: &str, data: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("mcp:{name}"), name)?;
    core::user_writes::save_mcp_server(name, data)?;
    queue_mcp_server_sweep(name);
    Ok(())
}

/// Every project server in the library: server name to the id of the
/// project it belongs to. Global servers are not listed.
#[tauri::command]
pub fn list_mcp_server_scopes() -> Result<std::collections::BTreeMap<String, String>, String> {
    core::list_mcp_server_scopes()
}

/// Create a new library server that only the project of the checkout
/// `project_name` can see. Refused while another checkout with the same id
/// owns project servers this one has not accepted. The caller attaches it to
/// the project with a project save.
#[tauri::command]
pub fn create_project_mcp_server(project_name: &str, name: &str, data: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("mcp:{name}"), name)?;
    let _writes = hold_library_writes();
    core::create_project_mcp_server(&core::canonical_project_ident(project_name)?, name, data)
}

/// Create `name` as a copy of the project server `source`, limited to the
/// same project.
#[tauri::command]
pub fn duplicate_project_mcp_server(source: &str, name: &str, data: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("mcp:{name}"), name)?;
    let _writes = hold_library_writes();
    core::duplicate_project_mcp_server(source, name, data)
}

/// Limit a server to the project of the checkout `project_name`, or make it
/// available to every project when that is `None`, then re-sync its users.
#[tauri::command]
pub fn set_mcp_server_scope(name: &str, project_name: Option<String>) -> Result<(), String> {
    ensure_not_being_deleted(&format!("mcp:{name}"), name)?;
    {
        let _writes = hold_library_writes();
        let checkout = match project_name.as_deref() {
            Some(ident) => Some(core::canonical_project_ident(ident)?),
            None => None,
        };
        core::set_mcp_server_scope(name, checkout.as_deref())?;
    }
    queue_mcp_server_sweep(name);
    Ok(())
}

/// Every checkout that accepted its id's project MCP servers: `local_key` to
/// that id. Read-only, for the library page's labels and picker.
#[tauri::command]
pub fn list_accepted_mcp_scope_ids() -> Result<std::collections::BTreeMap<String, String>, String> {
    core::list_accepted_mcp_scope_ids()
}

/// Accept the project MCP servers of `project_id` on the checkout
/// `project_name`. `project_id` is the id the user was shown. Not reachable
/// from MCP: an agent must not grant itself another project's secrets.
#[tauri::command(async)]
pub fn confirm_project_mcp_servers(project_name: &str, project_id: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    core::confirm_project_mcp_servers(&core::canonical_project_ident(project_name)?, project_id)
}

/// Hide the notice about pending project MCP servers on this checkout. They
/// stay hidden from it.
#[tauri::command(async)]
pub fn ignore_project_mcp_servers(project_name: &str, project_id: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    core::ignore_project_mcp_servers(&core::canonical_project_ident(project_name)?, project_id)
}

/// What every stored server connects to, for matching it to the Discover
/// catalogue. Reads the files raw, so nothing is decrypted.
#[tauri::command(async)]
pub fn list_mcp_server_connections(
) -> Result<std::collections::BTreeMap<String, core::McpServerConnection>, String> {
    core::list_mcp_server_connections()
}

/// Where `name` is used: every project that lists it, with the profiles that
/// provide it there, and every profile that lists it. Read-only.
#[tauri::command(async)]
pub fn get_mcp_server_usage(name: &str) -> Result<core::McpServerUsage, String> {
    let mut usage = core::McpServerUsage::default();
    with_each_project_mut(|_, project| {
        if let Some(found) = core::mcp_server_use_in_project(project, name, core::local_key_of(project)) {
            usage.projects.push(found);
        }
    });
    usage.projects.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for profile_name in core::list_project_profiles()? {
        let profile = core::read_project_profile_parsed(&profile_name)?;
        if core::profile_lists_mcp_server(&profile, name) {
            usage.profiles.push(profile_name);
        }
    }
    usage.profiles.sort_by_key(|p| p.to_lowercase());
    Ok(usage)
}

/// The library's own spelling of `name`, or an error when it is not stored.
fn stored_server_name(name: &str) -> Result<String, String> {
    core::list_mcp_server_configs()?
        .into_iter()
        .find(|stored| stored.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| format!("MCP server '{}' is not in the library", name))
}

fn read_project_for_update(project_name: &str) -> Result<core::Project, String> {
    let raw = core::read_project(project_name)?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))
}

fn save_and_sync_project(project_name: &str, project: &mut core::Project) -> Result<(), String> {
    project.updated_at = chrono::Utc::now().to_rfc3339();
    let json = serde_json::to_string_pretty(project)
        .map_err(|e| format!("Failed to serialise project: {}", e))?;
    core::save_project(project_name, &json)?;
    sync_project_if_configured(project_name, project);
    Ok(())
}

/// Add a library server to one project and re-sync it. A server limited to
/// a project is accepted only by the checkout that accepted that project's
/// servers.
#[tauri::command(async)]
pub fn attach_mcp_server_to_project(project_name: &str, server_name: &str) -> Result<(), String> {
    let server = stored_server_name(server_name)?;
    ensure_not_being_deleted(&format!("mcp:{server}"), &server)?;
    let _writes = hold_library_writes();
    let project_name = &core::canonical_project_ident(project_name)?;
    ensure_writable(project_name)?;
    let scope = core::read_mcp_server_scope(&server)?;
    let accepted = core::checkout_accepted_mcp_scope_id(project_name)?;
    let mut project = read_project_for_update(project_name)?;
    if core::attach_mcp_server_to_project(&mut project, &server, scope.as_deref(), accepted.as_deref())? {
        save_and_sync_project(project_name, &mut project)?;
    }
    Ok(())
}

/// Remove a server the project added itself, then re-sync it. A server a
/// profile provides is refused.
#[tauri::command(async)]
pub fn detach_mcp_server_from_project(project_name: &str, server_name: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    let project_name = &core::canonical_project_ident(project_name)?;
    ensure_writable(project_name)?;
    let mut project = read_project_for_update(project_name)?;
    if core::detach_mcp_server_from_project(&mut project, server_name)? {
        save_and_sync_project(project_name, &mut project)?;
    }
    Ok(())
}

/// Add a library server to a profile. The profile save brings every
/// attached project in step. A server limited to one project is refused.
#[tauri::command(async)]
pub fn add_mcp_server_to_profile(profile_name: &str, server_name: &str) -> Result<(), String> {
    let server = stored_server_name(server_name)?;
    ensure_not_being_deleted(&format!("mcp:{server}"), &server)?;
    let mut profile = core::read_project_profile_parsed(profile_name)?;
    if core::add_mcp_server_to_profile(&mut profile, &server)? {
        let json = serde_json::to_string_pretty(&profile)
            .map_err(|e| format!("Failed to serialise profile: {}", e))?;
        save_project_profile(profile_name, &json)?;
    }
    Ok(())
}

/// Remove a server from a profile. The profile save removes it from every
/// attached project that does not list it some other way.
#[tauri::command(async)]
pub fn remove_mcp_server_from_profile(profile_name: &str, server_name: &str) -> Result<(), String> {
    let mut profile = core::read_project_profile_parsed(profile_name)?;
    if core::remove_mcp_server_from_profile(&mut profile, server_name)? {
        let json = serde_json::to_string_pretty(&profile)
            .map_err(|e| format!("Failed to serialise profile: {}", e))?;
        save_project_profile(profile_name, &json)?;
    }
    Ok(())
}

/// Queue a re-sync of every project and global assignment that uses a server.
/// Global assignments render the same registry entry per agent, so a change
/// should propagate to every agent that has this server assigned globally
/// too.  Best-effort — individual failures are logged in the orchestrator,
/// not propagated.
pub(crate) fn queue_mcp_server_sweep(name: &str) {
    let server = name.to_string();
    queue_sweep(
        Some(format!("mcp:{server}")),
        format!("MCP server {server}"),
        move |progress| {
            sync_projects_referencing_mcp_server(&server, progress);
            crate::sync::global_mcp::reapply_agents_referencing(&server);
        },
    );
}

/// Rename an MCP server and rewrite every reference to it. Returns warnings
/// about parts of the rename that did not complete, such as moving the
/// server's source ownership. The rename itself succeeded when this returns
/// `Ok`, so every reference is rewritten whatever the warnings say.
#[tauri::command(async)]
pub fn rename_mcp_server_config(old_name: &str, new_name: &str) -> Result<Vec<String>, String> {
    if old_name == new_name {
        return Ok(Vec::new());
    }
    if core::is_builtin_mcp_server(old_name) {
        return Err(format!("Cannot rename built-in MCP server '{}'", old_name));
    }
    // An account's server may be renamed.
    let _changed = super::integrations::IntegrationsChanged::on_finish();
    let (old_name, new_name) = (old_name.to_string(), new_name.to_string());
    run_sweep_and_wait(format!("renamed MCP server {new_name}"), move |progress| {
        // The rename can rewrite projects that reference the server.
        let writes = hold_library_writes();
        let warnings = core::rename_mcp_server_config(&old_name, &new_name)?;
        drop(writes);

        // Rewrite every project and template that referenced the old name so no
        // dangling references remain. Projects are re-synced from within the
        // project helper so on-disk agent config reflects the new name.
        core::rename_asset_in_profiles(core::ProfileResourceKind::McpServer, &old_name, &new_name);
        rename_mcp_server_in_projects(&old_name, &new_name, progress);
        rename_mcp_server_in_templates(&old_name, &new_name);

        // Rewrite global-MCP selections and re-apply for every agent that had
        // this server assigned globally, then reapply for the new name in case
        // any downstream renderer needs the freshly-named entry propagated.
        crate::sync::global_mcp::rename_server_in_global(&old_name, &new_name);
        crate::sync::global_mcp::reapply_agents_referencing(&new_name);

        Ok(warnings)
    })
}

#[tauri::command(async)]
pub fn delete_mcp_server_config(name: &str) -> Result<(), String> {
    core::ensure_deletable(core::LibraryAssetKind::McpServer, name)?;
    // An account with no usable definition goes with its server.
    let _changed = super::integrations::IntegrationsChanged::on_finish();
    let server = name.to_string();
    run_delete_and_wait(
        format!("mcp:{server}"),
        format!("deleted MCP server {server}"),
        move |progress| {
            core::user_writes::delete_mcp_server(&server)?;
            prune_mcp_server_references(&server, progress);
            Ok(())
        },
    )
}

/// Take a deleted MCP server out of every profile, project and global
/// selection, and re-sync what changed. Run after the server's config is
/// deleted.
pub(crate) fn prune_mcp_server_references(name: &str, progress: &SweepProgress) {
    super::projects::prune_from_profiles(core::ProfileResourceKind::McpServer, name, progress);
    prune_mcp_server_from_projects(name, progress);
    // Drop the server from every agent's global selection and rewrite the
    // affected files so the entry disappears from any place Automatic
    // manages it.
    let _writes = hold_library_writes();
    if progress.still_applies() {
        crate::sync::global_mcp::prune_server_from_global(name);
    }
}

#[tauri::command]
pub async fn check_mcp_server_status(name: String) -> Result<core::McpServerAvailability, String> {
    core::check_mcp_server_status(&name).await
}

/// Check whether a raw stdio command string resolves to an executable —
/// used by the MCP server editor to warn the user while they type that
/// their configured command (e.g. `npx`, `uvx`) isn't installed on the
/// system.  Trimmed and empty-checked here so the frontend can pass the
/// input value straight through.
#[tauri::command]
pub fn check_mcp_command_available(command: String) -> core::McpServerAvailability {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return core::McpServerAvailability {
            available: false,
            message: None,
        };
    }
    core::check_mcp_command_available(trimmed)
}

/// Validate an MCP server config before it is saved.  `data` is the config
/// JSON as the editor would save it.  Returns the findings, whether the
/// one-click Docker fix applies, and any official remote equivalent.
#[tauri::command]
pub fn validate_mcp_server_config(data: &str) -> Result<core::McpConfigValidation, String> {
    let config: serde_json::Value =
        serde_json::from_str(data).map_err(|e| format!("Invalid MCP server config JSON: {}", e))?;
    Ok(core::validate_mcp_config(&config))
}

/// Validate every stored MCP server config.  Returns only the servers that
/// have findings, keyed by server name.  Nothing is rewritten.
#[tauri::command]
pub fn validate_stored_mcp_server_configs(
) -> Result<std::collections::BTreeMap<String, core::McpConfigValidation>, String> {
    let mut results = std::collections::BTreeMap::new();
    for name in core::list_mcp_server_configs()? {
        let raw = core::read_mcp_server_config(&name)?;
        let config: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid config for MCP server '{}': {}", name, e))?;
        let validation = core::validate_mcp_config(&config);
        if !validation.findings.is_empty() {
            results.insert(name, validation);
        }
    }
    Ok(results)
}

/// Return `args` with `-i` and `--rm` inserted after `run` when missing.
/// The caller shows the result to the user; nothing is saved here.
#[tauri::command]
pub fn fix_mcp_docker_args(command: String, args: Vec<String>) -> Vec<String> {
    core::apply_docker_stdio_fix(&command, &args)
}

// ── MCP Discover ─────────────────────────────────────────────────────────────

/// Return all MCP server Discover catalogue entries matching `query` as a JSON array.
/// When `query` is blank, all entries are returned.
#[tauri::command]
pub fn search_discover_mcp(query: &str) -> Result<String, String> {
    core::search_discover_mcp(query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::projects::propagation_tests::{make_project, read_back, with_temp_home};

    // Names are unique to this test: the secret store and the token cache
    // are shared by the whole test process.
    const OLD: &str = "vel186-cmd-old";
    const NEW: &str = "vel186-cmd-new";
    const PROJECT: &str = "vel186-cmd-project";
    const PROFILE: &str = "vel186-cmd-profile";
    const MOVED_OLD: &str = "vel186-cmd-moved-old";
    const MOVED_NEW: &str = "vel186-cmd-moved-new";
    const MOVED_PROJECT: &str = "vel186-cmd-moved-project";

    #[test]
    fn a_refused_rename_leaves_every_reference_alone() {
        with_temp_home(|_home| {
            core::save_mcp_server_config(OLD, r#"{"type":"stdio","command":"npx"}"#)
                .expect("save server");
            core::remote_sources::record_provenance("mcp_server", OLD, "octocat/servers")
                .expect("record provenance");
            let profile = core::ProjectProfile {
                name: PROFILE.to_string(),
                mcp_servers: vec![OLD.to_string()],
                ..Default::default()
            };
            core::save_project_profile(
                PROFILE,
                &serde_json::to_string(&profile).expect("profile json"),
            )
            .expect("save profile");
            let (_dir, _path) = make_project(PROJECT, |p| p.mcp_servers = vec![OLD.to_string()]);

            core::remote_sources::fail_provenance_writes(true);
            let result = rename_mcp_server_config(OLD, NEW);
            core::remote_sources::fail_provenance_writes(false);

            let err = result.expect_err("the rename is refused");
            assert!(err.contains("was not renamed"), "{err}");
            assert_eq!(read_back(PROJECT).mcp_servers, vec![OLD.to_string()]);
            let profile = core::read_project_profile_parsed(PROFILE).expect("read profile");
            assert_eq!(profile.mcp_servers, vec![OLD.to_string()]);
            assert_eq!(
                core::remote_sources::get_provenance("mcp_server", OLD),
                Ok(Some("octocat/servers".to_string()))
            );
        });
    }

    #[test]
    fn a_rename_moves_references_and_provenance_together() {
        with_temp_home(|_home| {
            core::save_mcp_server_config(MOVED_OLD, r#"{"type":"stdio","command":"npx"}"#)
                .expect("save server");
            core::remote_sources::record_provenance("mcp_server", MOVED_OLD, "octocat/servers")
                .expect("record provenance");
            let (_dir, _path) = make_project(MOVED_PROJECT, |p| {
                p.mcp_servers = vec![MOVED_OLD.to_string()]
            });

            let warnings = rename_mcp_server_config(MOVED_OLD, MOVED_NEW).expect("rename");

            assert_eq!(warnings, Vec::<String>::new());
            assert_eq!(
                read_back(MOVED_PROJECT).mcp_servers,
                vec![MOVED_NEW.to_string()]
            );
            assert_eq!(
                core::remote_sources::get_provenance("mcp_server", MOVED_OLD),
                Ok(None)
            );
            assert_eq!(
                core::remote_sources::get_provenance("mcp_server", MOVED_NEW),
                Ok(Some("octocat/servers".to_string()))
            );
        });
    }

    #[test]
    fn the_editor_save_refuses_a_plain_prefixed_env_value() {
        with_temp_home(|_home| {
            let err = save_mcp_server_config(
                "vel183-editor",
                r#"{"command":"npx","env":{"API_KEY":"enc:v1:typed"}}"#,
            )
            .expect_err("the save is refused");
            assert!(err.contains("'API_KEY'"), "{err}");
            assert!(core::read_mcp_server_config_if_present("vel183-editor")
                .expect("read")
                .is_none());

            save_mcp_server_config(
                "vel183-editor",
                r#"{"command":"npx","env":{"API_KEY":"typed"}}"#,
            )
            .expect("a plain value saves");
        });
    }
}
