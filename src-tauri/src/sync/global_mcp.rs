//! Global (user-level) MCP writer orchestration.
//!
//! Connects three pieces:
//! - Persisted per-agent selection + ownership state (`core::global_mcp`).
//! - The MCP server registry and shared payload transforms
//!   (`sync::helpers::build_global_selected_servers`, `strip_internal_fields`,
//!   OAuth proxy-stub substitution).
//! - The per-agent global writer (`Agent::write_global_mcp_config`) via the
//!   shared entry-level merge (`agent::merge_global_mcp_entries_json`).
//!
//! Callers should use these entry points, not touch the state store directly,
//! so that the write pipeline and the ownership record stay in step.

use serde::Serialize;
use serde_json::{Map, Value};
use std::path::PathBuf;

use super::helpers::{build_global_selected_servers, load_mcp_server_configs};
use crate::agent::{self, GlobalMcpWriteReport};
use crate::core::global_mcp::{
    global_mcp_state_key, load_global_mcp_state, save_global_mcp_state, AgentGlobalMcp,
};

// ── Public shapes ────────────────────────────────────────────────────────────

/// One server the caller asked for that could not be written verbatim, tagged
/// with the reason so the UI can explain why.
#[derive(Debug, Clone, Serialize)]
pub struct RejectedServer {
    pub name: String,
    pub reason: String,
}

/// Full apply result the frontend renders as a toast/inline status.
#[derive(Debug, Serialize)]
pub struct GlobalMcpApplyReport {
    /// The underlying merge report. `unchanged` is the "in sync, no-op" case.
    #[serde(flatten)]
    pub write: GlobalMcpWriteReport,
    /// Servers the user asked for that were dropped before the write step,
    /// e.g. because they reference `${workspaceFolder}` or were absent from
    /// the registry.
    pub rejected: Vec<RejectedServer>,
    /// Reload semantics the UI should surface (verbatim from the target).
    pub reload_note: Option<&'static str>,
}

/// Classification the frontend uses to confirm changes before writing.
#[derive(Debug, Serialize)]
pub struct GlobalMcpPreview {
    pub target_path: String,
    pub target_exists: bool,
    /// Names of foreign entries already in the target file, in `servers_key`
    /// order.  Used for the "first-write-into-populated-file" confirmation.
    pub foreign_entries: Vec<String>,
    /// Names that would be created or updated.
    pub would_write: Vec<String>,
    /// Names that would be left untouched because a foreign entry exists.
    pub would_skip: Vec<String>,
    /// Names that would be deleted (were managed, no longer selected).
    pub would_remove: Vec<String>,
    /// Selected servers rejected before the write step.
    pub rejected: Vec<RejectedServer>,
}

/// Read-only status of one agent's global MCP file, for the tab header.
#[derive(Debug, Serialize)]
pub struct GlobalMcpStatus {
    /// True iff the agent implements a global writer.
    pub supported: bool,
    /// `mcp_note` for unsupported agents.
    pub note: Option<String>,
    /// Absent when `supported = false` or the home directory is unresolved.
    pub target_path: Option<String>,
    pub target_exists: bool,
    pub reload_note: Option<&'static str>,
    /// True iff the current selection would leave the target file unchanged.
    /// False when a re-apply would write, remove, or skip anything.
    pub in_sync: bool,
    /// Names in the current selection that would be created or updated by a
    /// re-apply — i.e. entries missing or drifted from what Automatic last
    /// wrote.
    pub missing: Vec<String>,
    /// Names in the current selection that would be skipped by a re-apply
    /// (foreign collision).
    pub skipped: Vec<String>,
}

// ── Public orchestration ─────────────────────────────────────────────────────

/// Persist a new selection for `agent_id` and apply it immediately.
///
/// `selection` replaces the agent's `selected` set atomically — callers pass
/// the full desired list, not a diff.  Ownership (`managed`) is updated to
/// exactly the entries written this apply (plus any previously-managed names
/// that survived because they were still desired but rendered unchanged).
pub fn apply_global_mcp(
    agent_id: &str,
    selection: Vec<String>,
) -> Result<GlobalMcpApplyReport, String> {
    let _writes = crate::core::hold_library_writes();
    let target_path = target_path_of(agent_id)?;
    let agent_instance = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let key = global_mcp_state_key(agent_id);
    let mut state = load_global_mcp_state()?;
    let entry = state.agents.entry(key.clone()).or_default();
    entry.selected = dedupe_preserving_order(selection);
    let selection = entry.selected.clone();
    entry.managed = entry.managed_for(agent_instance);
    entry.target_path = Some(target_path);
    let previously_managed = entry.managed.clone();
    // Drop the borrow before the apply pass takes another mut borrow.
    let _ = entry;
    let result = run_apply(agent_id, &selection, &previously_managed)?;
    let entry = state.agents.entry(key).or_default();
    apply_result_to_state(entry, &result, &selection);
    save_global_mcp_state(&state)?;
    Ok(result)
}

/// Preview what an apply of `selection` would do without touching disk.
pub fn preview_global_mcp(
    agent_id: &str,
    selection: &[String],
) -> Result<GlobalMcpPreview, String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let target = agent
        .global_mcp_target()
        .ok_or_else(|| format!("{} does not support global MCP writes", agent.label()))?;

    let state = load_global_mcp_state()?;
    let previously_managed = state
        .record(agent_id)
        .map(|a| a.managed_for(agent))
        .unwrap_or_default();

    // Snapshot raw entry names on disk.  Uses
    // `discover_global_mcp_entry_names` rather than
    // `discover_global_mcp_servers` because the latter filters out
    // Automatic-generated `mcp-proxy` stubs (to protect the registry-import
    // path) — but for drift comparisons a stub for a managed remote server
    // is a valid on-disk entry that must count toward `on_disk`, otherwise
    // every managed remote/OAuth server reports as permanently missing and
    // the tab sticks on "Out of sync".
    let existing_names = agent.discover_global_mcp_entry_names();
    let foreign_entries: Vec<String> = existing_names
        .iter()
        .filter(|name| !previously_managed.contains(name))
        .cloned()
        .collect();

    let mcp_config = load_mcp_server_configs(selection)?;
    let (desired_map, rejected) = build_prepared_desired(agent, selection, &mcp_config)?;

    let previously_managed_set: std::collections::HashSet<&String> =
        previously_managed.iter().collect();
    let mut would_write = Vec::new();
    let mut would_skip = Vec::new();
    for name in desired_map.keys() {
        let is_managed = previously_managed_set.contains(name);
        let on_disk = existing_names.contains(name);
        if on_disk && !is_managed {
            // Foreign entry with the same name — left alone.
            would_skip.push(name.clone());
        } else if !on_disk {
            // Truly missing — a re-apply will create it.
            would_write.push(name.clone());
        }
        // else: managed AND on disk — Automatic already wrote it and the
        // registry render is deterministic per server, so treat as in sync.
        // Changes to the registry entry itself go through
        // `reapply_agents_referencing`, not through this classification.
    }
    let would_remove: Vec<String> = previously_managed
        .iter()
        .filter(|name| !desired_map.contains_key(*name))
        .cloned()
        .collect();

    Ok(GlobalMcpPreview {
        target_path: target.path.display().to_string(),
        target_exists: target.path.exists(),
        foreign_entries,
        would_write,
        would_skip,
        would_remove,
        rejected,
    })
}

/// Re-apply every agent whose current selection references `server_name`.
///
/// Called after a registry save/edit or OAuth authorise — the server's
/// rendered config changed, so agents that assigned it globally need to see
/// the new bytes.  Best-effort: individual failures are logged, never
/// propagated (mirrors `sync_projects_referencing_mcp_server`).
pub fn reapply_agents_referencing(server_name: &str) {
    let _writes = crate::core::hold_library_writes();
    let state = match load_global_mcp_state() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("global_mcp: load state failed during reapply: {}", e);
            return;
        }
    };
    for (agent_id, agent_state) in &state.agents {
        if !agent_state.selected.iter().any(|n| n == server_name) {
            continue;
        }
        if let Err(e) = apply_global_mcp(agent_id, agent_state.selected.clone()) {
            eprintln!(
                "global_mcp: reapply for {} after '{}' change failed: {}",
                agent_id, server_name, e
            );
        }
    }
}

/// Re-apply every agent's saved selection. Returns the agents that failed,
/// and one entry for each server an agent's apply rejected, each with its
/// error.
pub fn reapply_all_agents() -> Vec<(String, String)> {
    let _writes = crate::core::hold_library_writes();
    let state = match load_global_mcp_state() {
        Ok(state) => state,
        Err(e) => return vec![("Global MCP".to_string(), e)],
    };
    let mut failures = Vec::new();
    for (agent_id, agent_state) in &state.agents {
        match apply_global_mcp(agent_id, agent_state.selected.clone()) {
            Ok(report) => failures.extend(report.rejected.iter().map(|server| {
                let error = format!("Server '{}' was not applied: {}", server.name, server.reason);
                (agent_id.clone(), error)
            })),
            Err(e) => failures.push((agent_id.clone(), e)),
        }
    }
    failures
}

/// Registry rename: rewrite every agent's selection so `old_name` becomes
/// `new_name`, then re-apply so the change lands in whatever file each agent
/// manages the entry in. Best-effort, matches `prune_server_from_global`.
pub fn rename_server_in_global(old_name: &str, new_name: &str) {
    let _writes = crate::core::hold_library_writes();
    if old_name == new_name {
        return;
    }
    let state = match load_global_mcp_state() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("global_mcp: load state failed during rename: {}", e);
            return;
        }
    };
    for (agent_id, agent_state) in &state.agents {
        if !agent_state.selected.iter().any(|n| n == old_name) {
            continue;
        }
        let next: Vec<String> = agent_state
            .selected
            .iter()
            .map(|n| {
                if n == old_name {
                    new_name.to_string()
                } else {
                    n.clone()
                }
            })
            .collect();
        if let Err(e) = apply_global_mcp(agent_id, next) {
            eprintln!(
                "global_mcp: rename of '{}' to '{}' in {} failed: {}",
                old_name, new_name, agent_id, e
            );
        }
    }
}

/// Registry deletion: drop `server_name` from every agent's selection and
/// re-apply so the entry disappears from any file where it is managed.
pub fn prune_server_from_global(server_name: &str) {
    let _writes = crate::core::hold_library_writes();
    let state = match load_global_mcp_state() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("global_mcp: load state failed during prune: {}", e);
            return;
        }
    };
    for (agent_id, agent_state) in &state.agents {
        if !agent_state.selected.iter().any(|n| n == server_name) {
            continue;
        }
        let next: Vec<String> = agent_state
            .selected
            .iter()
            .filter(|n| n.as_str() != server_name)
            .cloned()
            .collect();
        if let Err(e) = apply_global_mcp(agent_id, next) {
            eprintln!(
                "global_mcp: prune of '{}' from {} failed: {}",
                server_name, agent_id, e
            );
        }
    }
}

/// Compute read-only status of one agent's global MCP file.
pub fn global_mcp_status(agent_id: &str) -> Result<GlobalMcpStatus, String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let Some(target) = agent.global_mcp_target() else {
        return Ok(GlobalMcpStatus {
            supported: false,
            note: agent.mcp_note().map(|s| s.to_string()),
            target_path: None,
            target_exists: false,
            reload_note: None,
            in_sync: true,
            missing: vec![],
            skipped: vec![],
        });
    };

    let state = load_global_mcp_state()?;
    let selection = state
        .record(agent_id)
        .map(|a| a.selected.clone())
        .unwrap_or_default();

    let preview = preview_global_mcp(agent_id, &selection)?;
    let in_sync = preview.would_write.is_empty()
        && preview.would_remove.is_empty()
        && preview.would_skip.is_empty()
        && preview.rejected.is_empty();

    Ok(GlobalMcpStatus {
        supported: true,
        note: agent.mcp_note().map(|s| s.to_string()),
        target_path: Some(target.path.display().to_string()),
        target_exists: target.path.exists(),
        reload_note: target.reload_note,
        in_sync,
        missing: preview.would_write,
        skipped: preview.would_skip,
    })
}

// ── Internals ────────────────────────────────────────────────────────────────

fn target_path_of(agent_id: &str) -> Result<String, String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let target = agent
        .global_mcp_target()
        .ok_or_else(|| format!("{} does not support global MCP writes", agent.label()))?;
    Ok(target.path.display().to_string())
}

/// Run the write pipeline for `selection` without touching persisted state.
fn run_apply(
    agent_id: &str,
    selection: &[String],
    previously_managed: &[String],
) -> Result<GlobalMcpApplyReport, String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let target = agent
        .global_mcp_target()
        .ok_or_else(|| format!("{} does not support global MCP writes", agent.label()))?;

    let mcp_config = load_mcp_server_configs(selection)?;
    let (desired, rejected) = build_prepared_desired(agent, selection, &mcp_config)?;

    let write = agent.write_global_mcp_config(&desired, previously_managed)?;
    Ok(GlobalMcpApplyReport {
        write,
        rejected,
        reload_note: target.reload_note,
    })
}

/// Build the prepared desired map plus the list of servers dropped along the
/// way (missing from the registry, or referencing `${workspaceFolder}`).
///
/// An error means the secret store could not say whether a server has an
/// OAuth token, as [`build_global_selected_servers`] explains.
fn build_prepared_desired(
    agent: &dyn agent::Agent,
    selection: &[String],
    mcp_config: &Map<String, Value>,
) -> Result<(Map<String, Value>, Vec<RejectedServer>), String> {
    let mut rejected: Vec<RejectedServer> = Vec::new();
    let mut effective_names: Vec<String> = Vec::with_capacity(selection.len());
    let mut seen = std::collections::HashSet::new();

    for name in selection {
        if !seen.insert(name.clone()) {
            continue;
        }
        if name == "automatic" {
            rejected.push(RejectedServer {
                name: name.clone(),
                reason: "The 'automatic' server is project-scoped only".to_string(),
            });
            continue;
        }
        match mcp_config.get(name) {
            None => rejected.push(RejectedServer {
                name: name.clone(),
                reason: "Server no longer exists in the registry".to_string(),
            }),
            Some(cfg) => {
                if agent::server_uses_workspace_folder(cfg) {
                    rejected.push(RejectedServer {
                        name: name.clone(),
                        reason: "Server config references ${workspaceFolder}, which has no meaning at global scope".to_string(),
                    });
                    continue;
                }
                if let Some(reason) = crate::core::mcp_sync_block_reason(cfg) {
                    rejected.push(RejectedServer {
                        name: name.clone(),
                        reason,
                    });
                    continue;
                }
                effective_names.push(name.clone());
            }
        }
    }

    let raw = build_global_selected_servers(&effective_names, mcp_config)?;
    let mut prepared = agent::prepare_global_mcp_servers(agent, &raw);
    // Checked after the render: a remote OAuth server may have become a stdio
    // stub, which the agent can load whatever the registry entry's transport.
    prepared.retain(|name, server| match agent.mcp_unsupported_reason(server) {
        Some(reason) => {
            rejected.push(RejectedServer {
                name: name.clone(),
                reason,
            });
            false
        }
        None => true,
    });
    Ok((prepared, rejected))
}

/// Update the state entry with the result of one apply.
///
/// Ownership rule from the plan:
/// `managed = written ∪ (previous ∩ still-desired)`.
/// - `written` covers new upserts.
/// - Names that were managed *and* still desired but produced no write (either
///   `unchanged` overall, or skipped because a foreign entry appeared in the
///   file since the last apply — an unusual state, but keep the record) stay
///   in the managed set so a later deselection can still delete them.
fn apply_result_to_state(
    entry: &mut AgentGlobalMcp,
    result: &GlobalMcpApplyReport,
    selection: &[String],
) {
    let desired: std::collections::HashSet<&String> = selection.iter().collect();
    let mut managed: Vec<String> = result.write.written.clone();
    for previous in &entry.managed {
        if desired.contains(previous) && !managed.iter().any(|n| n == previous) {
            managed.push(previous.clone());
        }
    }
    entry.managed = managed;
    entry.skipped = result.write.skipped.clone();
    entry.rejected = result.rejected.iter().map(|r| r.name.clone()).collect();
    entry.last_applied = Some(chrono::Utc::now().to_rfc3339());
}

fn dedupe_preserving_order(input: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(input.len());
    for name in input {
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    out
}

/// Diagnostics-friendly getter used by the tab header and drift refinement in
/// `sync/drift.rs`: which entry names does Automatic currently manage for
/// `agent_id`?  Always returns an empty vec if no state exists.
pub fn managed_entries_for(agent_id: &str) -> Vec<String> {
    let Some(agent_instance) = agent::from_id(agent_id) else {
        return Vec::new();
    };
    load_global_mcp_state()
        .ok()
        .and_then(|s| s.record(agent_id).map(|a| a.managed_for(agent_instance)))
        .unwrap_or_default()
}

// Suppress unused-import warnings until a caller in the same crate lands.
#[allow(dead_code)]
fn _keep_pathbuf_used(_: PathBuf) {}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::with_test_home;
    use tempfile::TempDir;

    /// Seed a minimal MCP registry with `<name>` as a stdio server so
    /// `build_global_selected_servers` can find it.
    fn seed_registry(name: &str) {
        let raw = serde_json::to_string(&serde_json::json!({
            "type": "stdio",
            "command": "echo",
            "args": [name],
        }))
        .unwrap();
        crate::core::save_mcp_server_config(name, &raw).unwrap();
    }

    #[test]
    fn pi_and_thinkrail_share_one_record_for_their_one_file() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            apply_global_mcp("pi", vec!["alpha".to_string()]).expect("apply");

            let status = global_mcp_status("thinkrail").expect("status");
            assert!(status.in_sync, "skipped={:?}", status.skipped);
            assert_eq!(managed_entries_for("thinkrail"), vec!["alpha"]);

            apply_global_mcp("thinkrail", vec![]).expect("deselect");
            let written =
                std::fs::read_to_string(tmp.path().join(".pi/agent/mcp.json")).expect("mcp.json");
            assert!(!written.contains("alpha"), "{written}");
            assert!(!load_global_mcp_state().unwrap().agents.contains_key("thinkrail"));
        });
    }

    #[test]
    fn a_moved_target_owns_nothing_in_the_new_file() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            apply_global_mcp("pi", vec!["alpha".to_string()]).expect("apply");

            // The record now describes a file that is no longer the target.
            let mut state = load_global_mcp_state().unwrap();
            state.agents.get_mut("pi").unwrap().target_path = Some("/elsewhere/mcp.json".into());
            save_global_mcp_state(&state).unwrap();

            // The same name in the current file is the user's, so it stays.
            assert!(managed_entries_for("pi").is_empty());
            let report = apply_global_mcp("pi", vec!["alpha".to_string()]).expect("apply");
            assert_eq!(report.write.skipped, vec!["alpha"]);
        });
    }

    #[test]
    fn sse_server_is_rejected_for_pi_with_a_reason() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let raw = serde_json::json!({ "type": "sse", "url": "https://example.com/sse" });
            crate::core::save_mcp_server_config("legacy", &raw.to_string()).unwrap();

            let report = apply_global_mcp("pi", vec!["legacy".to_string()]).expect("apply");

            assert!(report.write.written.is_empty());
            assert_eq!(report.rejected.len(), 1);
            assert!(report.rejected[0].reason.contains("SSE"));
            let status = global_mcp_status("pi").expect("status");
            assert!(!status.in_sync, "a rejected server must not read as in sync");
        });
    }

    #[test]
    fn sse_server_is_rejected_for_antigravity_with_a_reason() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let raw = serde_json::json!({ "type": "sse", "url": "https://example.com/sse" });
            crate::core::save_mcp_server_config("legacy", &raw.to_string()).unwrap();

            let report =
                apply_global_mcp("antigravity", vec!["legacy".to_string()]).expect("apply");

            assert!(report.write.written.is_empty());
            assert_eq!(report.rejected.len(), 1);
            assert!(report.rejected[0].reason.contains("SSE"));
            let status = global_mcp_status("antigravity").expect("status");
            assert!(status.missing.is_empty(), "a rejected server is not missing");
            assert!(!status.in_sync, "a rejected server must not read as in sync");
        });
    }

    #[test]
    fn apply_persists_selection_and_populates_managed() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            let report =
                apply_global_mcp("cursor", vec!["alpha".to_string()]).expect("apply");
            assert!(report.write.written.contains(&"alpha".to_string()));

            let state = load_global_mcp_state().unwrap();
            let cursor = state.agents.get("cursor").expect("state entry");
            assert_eq!(cursor.selected, vec!["alpha"]);
            assert_eq!(cursor.managed, vec!["alpha"]);
        });
    }

    #[test]
    fn deselect_removes_only_managed_entries() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            apply_global_mcp("cursor", vec!["alpha".to_string()]).unwrap();
            let report = apply_global_mcp("cursor", Vec::new()).expect("apply empty");
            assert!(report.write.removed.contains(&"alpha".to_string()));

            let state = load_global_mcp_state().unwrap();
            let cursor = state.agents.get("cursor").expect("state entry");
            assert!(cursor.selected.is_empty());
            assert!(cursor.managed.is_empty());
        });
    }

    #[test]
    fn prune_drops_deleted_server_from_every_agent() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("shared");
            apply_global_mcp("cursor", vec!["shared".to_string()]).unwrap();
            apply_global_mcp("kiro", vec!["shared".to_string()]).unwrap();

            prune_server_from_global("shared");
            let state = load_global_mcp_state().unwrap();
            for agent_id in ["cursor", "kiro"] {
                let entry = state.agents.get(agent_id).expect(agent_id);
                assert!(
                    !entry.selected.contains(&"shared".to_string()),
                    "{}: selection kept 'shared'",
                    agent_id
                );
                assert!(
                    !entry.managed.contains(&"shared".to_string()),
                    "{}: managed kept 'shared'",
                    agent_id
                );
            }
        });
    }

    #[test]
    fn preview_classifies_writes_and_removes() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            seed_registry("beta");
            apply_global_mcp("cursor", vec!["alpha".to_string()]).unwrap();

            let preview =
                preview_global_mcp("cursor", &["beta".to_string()]).expect("preview");
            assert_eq!(preview.would_write, vec!["beta".to_string()]);
            assert_eq!(preview.would_remove, vec!["alpha".to_string()]);
        });
    }

    /// The whole saved state document, for before-and-after comparison.
    fn saved_state() -> serde_json::Value {
        serde_json::to_value(load_global_mcp_state().expect("load state")).expect("state as JSON")
    }

    #[test]
    fn preview_fails_when_a_selected_server_cannot_be_read() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("preview-good");
            crate::core::write_undecryptable_mcp_server_config("preview-locked");

            let selection = vec!["preview-good".to_string(), "preview-locked".to_string()];
            let err = preview_global_mcp("cursor", &selection)
                .expect_err("a selected server that cannot be read must stop the preview");
            assert!(
                err.contains("preview-locked"),
                "error names the server: {}",
                err
            );

            // An unreadable server outside the selection does not block it.
            let preview =
                preview_global_mcp("cursor", &["preview-good".to_string()]).expect("preview");
            assert_eq!(preview.would_write, vec!["preview-good".to_string()]);
        });
    }

    /// Without the error, the apply would treat the unreadable server as
    /// gone from the registry and leave it out of the agent's file.
    #[test]
    fn apply_fails_and_changes_nothing_when_a_selected_server_cannot_be_read() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("apply-good");
            seed_registry("apply-later-locked");
            let selection = vec!["apply-good".to_string(), "apply-later-locked".to_string()];
            apply_global_mcp("cursor", selection.clone()).expect("first apply");

            let agent_file = agent::from_id("cursor")
                .and_then(|cursor| cursor.global_mcp_target())
                .expect("cursor global target")
                .path;
            assert!(
                agent_file.starts_with(tmp.path()),
                "the agent file must sit under the test home: {}",
                agent_file.display()
            );
            let file_before = std::fs::read(&agent_file).expect("agent file after first apply");
            let state_before = saved_state();

            crate::core::write_undecryptable_mcp_server_config("apply-later-locked");

            // Deselecting `apply-good` would remove it from the agent file
            // and from the saved state if the apply went ahead.
            let err = apply_global_mcp("cursor", vec!["apply-later-locked".to_string()])
                .expect_err("a selected server that cannot be read must stop the apply");
            assert!(
                err.contains("apply-later-locked"),
                "error names the server: {}",
                err
            );

            assert_eq!(
                std::fs::read(&agent_file).expect("agent file after failed apply"),
                file_before,
                "the agent file must be left untouched"
            );
            assert_eq!(
                saved_state(),
                state_before,
                "the saved state must be left untouched"
            );
            let state = load_global_mcp_state().unwrap();
            let cursor = state.agents.get("cursor").expect("state entry");
            assert_eq!(cursor.selected, selection);
            assert_eq!(cursor.managed, selection);
        });
    }

    /// Without the error, the apply would count the token as missing and
    /// write the server's own URL where its proxy stub belongs.
    #[test]
    fn apply_fails_and_changes_nothing_when_a_token_cannot_be_read() {
        use crate::core::secret_store::{set_test_fault, TestFault};

        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let server = "apply-token-locked";
            let url = "https://mcp.example.com/mcp";
            seed_registry("apply-token-good");
            apply_global_mcp("cursor", vec!["apply-token-good".to_string()]).expect("first apply");
            let agent_file = agent::from_id("cursor")
                .and_then(|cursor| cursor.global_mcp_target())
                .expect("cursor global target")
                .path;
            let file_before = std::fs::read(&agent_file).expect("agent file after first apply");
            let state_before = saved_state();
            let entry = crate::proxy::leave_signed_in_server(server, url);
            let selection = vec!["apply-token-good".to_string(), server.to_string()];

            set_test_fault(&entry, Some(TestFault::Unreadable));
            let preview = preview_global_mcp("cursor", &selection);
            let applied = apply_global_mcp("cursor", selection.clone());
            set_test_fault(&entry, None);

            assert!(preview.is_err(), "a token that cannot be read must stop the preview");
            let err = applied.expect_err("a token that cannot be read must stop the apply");
            assert!(err.contains(server), "error names the server: {}", err);
            assert_eq!(
                std::fs::read(&agent_file).expect("agent file after failed apply"),
                file_before,
                "the agent file must be left untouched"
            );
            assert_eq!(saved_state(), state_before, "the saved state must be left untouched");

            // The failed read was not remembered as "no token".
            apply_global_mcp("cursor", selection).expect("apply once the store can be read");
            let written = std::fs::read_to_string(&agent_file).expect("agent file");
            assert!(written.contains("mcp-proxy"), "the stub is written: {}", written);
            assert!(!written.contains(url), "the server's URL is not: {}", written);
        });
    }

    #[test]
    fn status_reflects_in_sync_after_apply() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            seed_registry("alpha");
            apply_global_mcp("cursor", vec!["alpha".to_string()]).unwrap();
            let status = global_mcp_status("cursor").expect("status");
            assert!(status.supported);
            assert!(status.in_sync);
            assert!(status.missing.is_empty());
        });
    }

    /// Regression: a managed remote OAuth server is written to disk as an
    /// `mcp-proxy` stub, and drift/status must not treat that stub as a
    /// "missing" entry.  Before the fix, `discover_global_mcp_servers`
    /// filtered stubs to protect the registry-import path, which made every
    /// managed remote server show as permanently out of sync — clicking
    /// Re-apply was a no-op because the bytes already matched.
    #[test]
    fn managed_remote_proxy_stub_reports_in_sync() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            // Seed a remote HTTP server, mirroring how a user-added Linear
            // MCP entry actually looks in the registry.
            let raw = serde_json::to_string(&serde_json::json!({
                "type": "http",
                "url": "https://mcp.example.com/mcp",
            }))
            .unwrap();
            crate::core::save_mcp_server_config("oauth-remote-fixture", &raw).unwrap();
            // A stored OAuth token is what turns a remote server into a
            // proxy stub. The secret store is shared by the whole test
            // process, so the server name is one no other test uses.
            crate::proxy::store_oauth_token(
                "oauth-remote-fixture",
                "https://mcp.example.com/mcp",
                "test-token",
            )
            .unwrap();

            apply_global_mcp("cursor", vec!["oauth-remote-fixture".to_string()])
                .expect("apply managed remote");

            // The file now contains an mcp-proxy stub for the server.
            let target = tmp.path().join(".cursor").join("mcp.json");
            let contents = std::fs::read_to_string(&target).expect("cursor mcp.json exists");
            assert!(
                contents.contains("mcp-proxy") && contents.contains("oauth-remote-fixture"),
                "expected an mcp-proxy stub, got:\n{contents}"
            );

            // Status must report in-sync — not missing/skipped/rejected.
            let status = global_mcp_status("cursor").expect("status");
            assert!(
                status.in_sync,
                "managed remote reports out of sync (missing={:?}, skipped={:?})",
                status.missing, status.skipped
            );
            assert!(status.missing.is_empty(), "missing={:?}", status.missing);
            assert!(status.skipped.is_empty(), "skipped={:?}", status.skipped);
        });
    }

    #[test]
    fn unsupported_agent_status_carries_the_mcp_note() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            // Goose is the deferred (unsupported) agent in v1.
            let status = global_mcp_status("goose").expect("status");
            assert!(!status.supported);
            assert!(status.target_path.is_none());
            assert!(status.note.is_some());
        });
    }
}

