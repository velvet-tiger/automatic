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

use super::helpers::{account_servers, build_global_selected_servers, load_mcp_server_configs};
use crate::agent::{self, GlobalMcpWriteReport};
use crate::core::global_mcp::{
    global_mcp_state_key, load_global_mcp_state, save_global_mcp_state, AgentGlobalMcp,
    PlanGlobalMcp,
};
use super::plain_text_values::values_in_global_file;
use super::plan_homes;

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
    /// What the apply did in each extra plan's folder. Empty for agents
    /// without plans.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plans: Vec<PlanApplyResult>,
}

/// What an apply did in one extra plan's folder.
#[derive(Debug, Clone, Serialize)]
pub struct PlanApplyResult {
    pub plan: String,
    pub label: String,
    /// Names left alone because the plan's file has its own entry.
    pub skipped: Vec<String>,
    /// Why the plan's folder could not be brought up to date.
    pub error: Option<String>,
}

/// One extra plan whose folder is out of sync, for the status.
#[derive(Debug, Clone, Serialize)]
pub struct PlanDrift {
    pub plan: String,
    pub label: String,
    /// What differs, one sentence each.
    pub problems: Vec<String>,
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
    /// Servers whose values the file still holds in plain text, as an
    /// earlier version wrote them. A re-apply replaces them. Any entry makes
    /// `in_sync` false.
    pub plain_text_values: Vec<String>,
    /// Extra plans of the agent whose folders are out of sync. Any entry
    /// makes `in_sync` false.
    pub plans: Vec<PlanDrift>,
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
    let (mut result, desired) = run_apply(agent_id, &selection, &previously_managed)?;
    let entry = state.agents.entry(key).or_default();
    apply_result_to_state(entry, &result, &selection);
    result.plans = apply_to_plans(agent_instance, agent_id, &desired, &selection, entry, None);
    save_global_mcp_state(&state)?;
    Ok(result)
}

/// Bring the extra plan `plan_id` of `agent_id` up to date with the
/// agent's saved selection, as an apply would. For a plan that was just
/// added. Does nothing for an agent with no saved selection.
pub fn apply_global_mcp_to_plan(agent_id: &str, plan_id: &str) -> Result<(), String> {
    let _writes = crate::core::hold_library_writes();
    let agent_instance = agent::from_id(agent_id).ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let key = global_mcp_state_key(agent_id);
    let mut state = load_global_mcp_state()?;
    let Some(entry) = state.agents.get_mut(&key) else { return Ok(()) };
    let selection = entry.selected.clone();
    let mcp_config = load_mcp_server_configs(&selection)?;
    let (desired, _) = build_prepared_desired(agent_instance, &selection, &mcp_config)?;
    let results = apply_to_plans(agent_instance, agent_id, &desired, &selection, entry, Some(plan_id));
    save_global_mcp_state(&state)?;
    match results.into_iter().find_map(|r| r.error.map(|e| format!("{}: {}", r.label, e))) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Write `desired` into each extra plan's file of `agent_id` (only
/// `only` when given), with the same merge and ownership rules as the
/// default file, and keep each plan's ownership in `entry.plans`. Codex
/// plans also get the default rules and hooks mirrored, and Claude Code
/// plans the default instructions and rules linked. A plan whose folder
/// is missing is skipped and logged. Failures are reported per plan.
fn apply_to_plans(
    agent: &dyn agent::Agent,
    agent_id: &str,
    desired: &Map<String, Value>,
    selection: &[String],
    entry: &mut AgentGlobalMcp,
    only: Option<&str>,
) -> Vec<PlanApplyResult> {
    let Some(kind) = plan_homes::plan_kind(agent_id) else { return Vec::new() };
    let homes = plan_homes::plan_homes(kind);
    // A removed plan's ownership record goes with it.
    if only.is_none() {
        let settings_plans = crate::core::read_settings()
            .map(|s| crate::agent_sessions::setup::cli_settings(&s, kind).plans.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
        if let Ok(ids) = settings_plans {
            entry.plans.retain(|id, _| ids.contains(id));
        }
    }
    let wanted: std::collections::HashSet<&String> = selection.iter().collect();
    let mut results = Vec::new();
    for (plan, home) in homes.iter().filter(|(p, _)| only.is_none_or(|id| p.id == id)) {
        let mut result = PlanApplyResult { plan: plan.id.clone(), label: plan.label.clone(), skipped: Vec::new(), error: None };
        let Some(path) = agent.plan_global_mcp_path(home) else { continue };
        let shown = path.display().to_string();
        let record = entry.plans.get(&plan.id).cloned().unwrap_or_default();
        let before = record.managed_in(&shown);
        // Checked again just before the write: the folder must still be the
        // one Automatic made, not a link something swapped in since.
        let written = match crate::agent_sessions::setup::check_plan_folder(kind, plan) {
            Err(e) => Err(e),
            Ok(()) => match super::helpers::project_write_refusal(home, &path) {
                Some(reason) => Err(format!("Refused to write {}: {}", shown, reason)),
                None => agent.write_global_mcp_config_at(&path, desired, &before),
            },
        };
        match written {
            Ok(report) => {
                let mut managed = report.written.clone();
                managed.extend(before.into_iter().filter(|n| wanted.contains(n) && !report.written.contains(n)));
                result.skipped = report.skipped.clone();
                entry.plans.insert(plan.id.clone(), PlanGlobalMcp { managed, skipped: report.skipped, target_path: Some(shown) });
            }
            Err(e) => result.error = Some(e),
        }
        let defaults = match kind {
            crate::agent_sessions::AgentKind::Codex => plan_homes::mirror_codex_plan(plan),
            crate::agent_sessions::AgentKind::Claude => plan_homes::link_claude_plan(plan),
            crate::agent_sessions::AgentKind::Cursor => Err("Cursor has only its Default plan.".to_string()),
        };
        if let Err(e) = defaults {
            result.error = Some(match result.error.take() {
                Some(first) => format!("{} {}", first, e),
                None => e,
            });
        }
        if let Some(e) = &result.error {
            eprintln!("global_mcp: plan {} of {}: {}", plan.label, agent_id, e);
        }
        results.push(result);
    }
    results
}

/// What each extra plan's folder of `agent_id` lacks or holds beyond the
/// saved selection, by plan, and the MCP values its file still holds. Reads only. A plan whose folder is missing is
/// left out, as sync skips it.
fn plan_drift(agent: &dyn agent::Agent, agent_id: &str, desired: &Map<String, Value>, record: Option<&AgentGlobalMcp>) -> Vec<PlanDrift> {
    let Some(kind) = plan_homes::plan_kind(agent_id) else { return Vec::new() };
    let mut drift = Vec::new();
    for (plan, home) in plan_homes::plan_homes(kind) {
        let mut problems = Vec::new();
        if let Some(path) = agent.plan_global_mcp_path(&home) {
            let shown = path.display().to_string();
            let managed = record.and_then(|r| r.plans.get(&plan.id)).map(|p| p.managed_in(&shown)).unwrap_or_default();
            let on_disk = agent.global_mcp_entry_names_at(&path);
            let (write, skip, remove) = classify(&on_disk, &managed, desired);
            if !write.is_empty() {
                problems.push(format!("MCP servers missing: {}", write.join(", ")));
            }
            if !skip.is_empty() {
                problems.push(format!("MCP servers it has its own entry for: {}", skip.join(", ")));
            }
            if !remove.is_empty() {
                problems.push(format!("MCP servers no longer selected: {}", remove.join(", ")));
            }
            let values = values_in_global_file(&path, &managed);
            if !values.is_empty() {
                problems.push(format!("{} holds values in plain text for: {}", shown, values.join(", ")));
            }
        }
        let default_home = match kind {
            crate::agent_sessions::AgentKind::Codex => plan_homes::codex_default_home(),
            crate::agent_sessions::AgentKind::Claude => crate::core::claude_config_dir(),
            crate::agent_sessions::AgentKind::Cursor => Err("Cursor has only its Default plan.".to_string()),
        };
        match (kind, default_home) {
            (crate::agent_sessions::AgentKind::Codex, Ok(default)) => problems.extend(plan_homes::codex_mirror_drift(&default, &home)),
            (crate::agent_sessions::AgentKind::Claude, Ok(default)) => problems.extend(plan_homes::claude_defaults_drift(&default, &home)),
            (crate::agent_sessions::AgentKind::Cursor, Ok(_)) => {}
            (_, Err(e)) => problems.push(e),
        }
        if !problems.is_empty() {
            drift.push(PlanDrift { plan: plan.id, label: plan.label, problems });
        }
    }
    drift
}

/// Which of `desired` a re-apply would write (missing) or skip (a foreign
/// entry has the name), and which managed names it would remove, given the
/// names `on_disk` and the names `managed`. Pure.
fn classify(
    on_disk: &std::collections::HashSet<String>,
    managed: &[String],
    desired: &Map<String, Value>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut would_write = Vec::new();
    let mut would_skip = Vec::new();
    for name in desired.keys() {
        let is_managed = managed.contains(name);
        let present = on_disk.contains(name);
        if present && !is_managed {
            would_skip.push(name.clone());
        } else if !present {
            would_write.push(name.clone());
        }
    }
    let would_remove = managed.iter().filter(|n| !desired.contains_key(*n)).cloned().collect();
    (would_write, would_skip, would_remove)
}

/// Preview what an apply of `selection` would do without touching disk.
pub fn preview_global_mcp(
    agent_id: &str,
    selection: &[String],
) -> Result<GlobalMcpPreview, String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let mcp_config = load_mcp_server_configs(selection)?;
    let (desired_map, rejected) = build_prepared_desired(agent, selection, &mcp_config)?;
    preview_prepared(agent, agent_id, desired_map, rejected)
}

/// [`preview_global_mcp`] for a selection already rendered as
/// `desired_map`, with the servers `rejected` on the way. Rendering can
/// read the secret store, so callers render once.
fn preview_prepared(
    agent: &dyn agent::Agent,
    agent_id: &str,
    desired_map: Map<String, Value>,
    rejected: Vec<RejectedServer>,
) -> Result<GlobalMcpPreview, String> {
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

    // Managed and on disk counts as in sync: the registry render is
    // deterministic per server, and changes to a registry entry go through
    // `reapply_agents_referencing`, not through this classification.
    let (would_write, would_skip, would_remove) = classify(&existing_names, &previously_managed, &desired_map);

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
            Ok(report) => {
                failures.extend(report.rejected.iter().map(|server| {
                    let error = format!("Server '{}' was not applied: {}", server.name, server.reason);
                    (agent_id.clone(), error)
                }));
                failures.extend(
                    report.plans.iter().filter_map(|p| p.error.as_ref().map(|e| (agent_id.clone(), format!("{}: {}", p.label, e)))),
                );
            }
            Err(e) => failures.push((agent_id.clone(), e)),
        }
    }
    // Codex plans get the Default plan's rules and hooks on every sync,
    // also when no global MCP server was ever chosen for Codex.
    if state.record("codex").is_none() {
        failures.extend(plan_homes::mirror_codex_plans().into_iter().map(|(label, e)| ("codex".to_string(), format!("{}: {}", label, e))));
    }
    // Claude Code plans load the Default plan's instructions and rules on
    // the same terms.
    if state.record("claude").is_none() {
        failures.extend(plan_homes::link_claude_plans().into_iter().map(|(label, e)| ("claude".to_string(), format!("{}: {}", label, e))));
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
            plain_text_values: vec![],
            plans: vec![],
        });
    };

    let state = load_global_mcp_state()?;
    let selection = state
        .record(agent_id)
        .map(|a| a.selected.clone())
        .unwrap_or_default();

    let mcp_config = load_mcp_server_configs(&selection)?;
    let (desired, rejected) = build_prepared_desired(agent, &selection, &mcp_config)?;
    let plans = plan_drift(agent, agent_id, &desired, state.record(agent_id));
    let preview = preview_prepared(agent, agent_id, desired, rejected)?;
    let managed = state.record(agent_id).map(|a| a.managed_for(agent)).unwrap_or_default();
    let plain_text_values = values_in_global_file(&target.path, &managed);
    let in_sync = preview.would_write.is_empty()
        && preview.would_remove.is_empty()
        && preview.would_skip.is_empty()
        && preview.rejected.is_empty()
        && plain_text_values.is_empty()
        && plans.is_empty();

    Ok(GlobalMcpStatus {
        supported: true,
        note: agent.mcp_note().map(|s| s.to_string()),
        target_path: Some(target.path.display().to_string()),
        target_exists: target.path.exists(),
        reload_note: target.reload_note,
        in_sync,
        missing: preview.would_write,
        skipped: preview.would_skip,
        plain_text_values,
        plans,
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
) -> Result<(GlobalMcpApplyReport, Map<String, Value>), String> {
    let agent = agent::from_id(agent_id)
        .ok_or_else(|| format!("Unknown agent id: {}", agent_id))?;
    let target = agent
        .global_mcp_target()
        .ok_or_else(|| format!("{} does not support global MCP writes", agent.label()))?;

    let mcp_config = load_mcp_server_configs(selection)?;
    let (desired, rejected) = build_prepared_desired(agent, selection, &mcp_config)?;

    let write = agent.write_global_mcp_config(&desired, previously_managed)?;
    let report = GlobalMcpApplyReport { write, rejected, reload_note: target.reload_note, plans: Vec::new() };
    Ok((report, desired))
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
    let accounts = account_servers(selection, mcp_config)?;

    for name in selection {
        if !seen.insert(name.clone()) {
            continue;
        }
        if accounts.contains(name) {
            rejected.push(RejectedServer {
                name: name.clone(),
                reason: "This server holds an integration's account. Attach the integration to a project instead.".to_string(),
            });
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

    // ── Extra plans ──────────────────────────────────────────────────────────

    #[cfg(unix)]
    #[test]
    fn an_apply_writes_every_plan_and_drift_names_the_plan() {
        let _home = crate::core::temp_test_home();
        use crate::agent_sessions::{setup, AgentKind};
        for (agent_id, kind, file) in [("claude", AgentKind::Claude, ".claude.json"), ("codex", AgentKind::Codex, "config.toml")] {
            seed_registry("alpha");
            let work = setup::add_plan(kind, "Work").unwrap();
            let team = setup::add_plan(kind, "Team").unwrap();
            let gone = setup::add_plan(kind, "Gone").unwrap();
            std::fs::remove_dir_all(&gone.home).unwrap();
            // The user's own entry in one plan's file, with a selected name.
            let team_file = std::path::Path::new(&team.home).join(file);
            let own = match kind {
                AgentKind::Claude => r#"{"mcpServers":{"alpha":{"command":"mine"}}}"#.to_string(),
                AgentKind::Codex => "[mcp_servers.alpha]\ncommand = \"mine\"\n".to_string(),
                AgentKind::Cursor => unreachable!("only Claude and Codex are listed"),
            };
            std::fs::write(&team_file, &own).unwrap();

            let report = apply_global_mcp(agent_id, vec!["alpha".to_string()]).expect("apply");
            let work_file = std::path::Path::new(&work.home).join(file);
            assert!(std::fs::read_to_string(&work_file).unwrap().contains("alpha"), "{}", agent_id);
            assert!(std::fs::read_to_string(&team_file).unwrap().contains("mine"), "the user's entry stays");
            let team_result = report.plans.iter().find(|p| p.plan == team.id).unwrap();
            assert_eq!(team_result.skipped, vec!["alpha"]);
            assert!(!std::path::Path::new(&gone.home).exists(), "a missing plan folder is not made again");
            assert!(report.plans.iter().all(|p| p.plan != gone.id));

            // The Team plan's own entry keeps the agent out of sync, named.
            let status = global_mcp_status(agent_id).unwrap();
            assert!(!status.in_sync);
            assert_eq!(status.plans.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), vec!["Team"], "{:?}", status.plans);

            // Re-running changes nothing in the Work plan's file.
            let before = std::fs::read(&work_file).unwrap();
            apply_global_mcp(agent_id, vec!["alpha".to_string()]).expect("apply");
            assert_eq!(std::fs::read(&work_file).unwrap(), before);

            // Deselecting removes Automatic's entry from every plan, not the user's.
            apply_global_mcp(agent_id, vec![]).expect("deselect");
            assert!(!std::fs::read_to_string(&work_file).unwrap().contains("alpha"));
            assert!(std::fs::read_to_string(&team_file).unwrap().contains("mine"));
            for plan in [work, team, gone] {
                setup::remove_plan(kind, &plan.id, true, |_| false).unwrap();
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_new_plan_gets_the_saved_selection() {
        let _home = crate::core::temp_test_home();
        use crate::agent_sessions::{setup, AgentKind};
        seed_registry("alpha");
        apply_global_mcp("claude", vec!["alpha".to_string()]).expect("apply");
        let work = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let written = std::fs::read_to_string(std::path::Path::new(&work.home).join(".claude.json")).unwrap();
        assert!(written.contains("alpha"), "{}", written);
        assert!(global_mcp_status("claude").unwrap().plans.is_empty());

        // A hand edit that drops the entry shows as drift naming the plan.
        std::fs::write(std::path::Path::new(&work.home).join(".claude.json"), "{}").unwrap();
        let status = global_mcp_status("claude").unwrap();
        assert!(!status.in_sync);
        assert_eq!(status.plans[0].label, "Work");
        assert!(status.plans[0].problems[0].contains("alpha"));
    }

    #[cfg(unix)]
    #[test]
    fn a_plan_file_that_holds_an_old_value_is_out_of_sync_until_a_re_apply() {
        let _home = crate::core::temp_test_home();
        let raw = r#"{"command":"npx","env":{"KEY":"SENTINEL"}}"#;
        crate::core::save_mcp_server_config("plan-old", raw).unwrap();
        let work = crate::agent_sessions::setup::add_plan(crate::agent_sessions::AgentKind::Claude, "Work").unwrap();
        apply_global_mcp("claude", vec!["plan-old".to_string()]).expect("apply");
        assert!(global_mcp_status("claude").unwrap().in_sync);

        let file = std::path::Path::new(&work.home).join(".claude.json");
        std::fs::write(&file, format!(r#"{{"mcpServers":{{"plan-old":{raw}}}}}"#)).unwrap();
        let status = global_mcp_status("claude").unwrap();
        assert!(!status.in_sync && status.plain_text_values.is_empty(), "{status:?}");
        let problem = status.plans[0].problems.join(" ");
        assert!(problem.contains("plan-old") && problem.contains(&file.display().to_string()), "{problem}");
        assert!(!problem.contains("SENTINEL"));

        apply_global_mcp("claude", vec!["plan-old".to_string()]).expect("re-apply");
        assert!(global_mcp_status("claude").unwrap().in_sync);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("SENTINEL"));
    }

    #[cfg(unix)]
    #[test]
    fn a_managed_remote_stub_in_a_plan_is_in_sync() {
        let _home = crate::core::temp_test_home();
        let raw = serde_json::json!({ "type": "http", "url": "https://mcp.example.com/plan" }).to_string();
        crate::core::save_mcp_server_config("oauth-plan-fixture", &raw).unwrap();
        crate::proxy::store_oauth_token("oauth-plan-fixture", "https://mcp.example.com/plan", "test-token").unwrap();
        let work = crate::agent_sessions::setup::add_plan(crate::agent_sessions::AgentKind::Claude, "Work").unwrap();
        apply_global_mcp("claude", vec!["oauth-plan-fixture".to_string()]).expect("apply");
        let written = std::fs::read_to_string(std::path::Path::new(&work.home).join(".claude.json")).unwrap();
        assert!(written.contains("mcp-proxy") && written.contains("oauth-plan-fixture"), "{}", written);
        let status = global_mcp_status("claude").unwrap();
        assert!(status.plans.is_empty(), "{:?}", status.plans);
    }

    #[cfg(unix)]
    #[test]
    fn a_global_sync_mirrors_codex_plans_without_an_mcp_record_and_reports_plan_failures() {
        let _home = crate::core::temp_test_home();
        use crate::agent_sessions::{setup, AgentKind};
        let codex = setup::add_plan(AgentKind::Codex, "Work").unwrap();
        let default = plan_homes::codex_default_home().unwrap();
        std::fs::create_dir_all(default.join("rules")).unwrap();
        std::fs::write(default.join("rules/team.rules"), "team\n").unwrap();
        assert!(load_global_mcp_state().unwrap().record("codex").is_none());

        // A Claude plan whose MCP file leads out of its folder.
        seed_registry("alpha");
        let claude = setup::add_plan(AgentKind::Claude, "Team").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path().join("x.json"), std::path::Path::new(&claude.home).join(".claude.json")).unwrap();
        apply_global_mcp("claude", vec!["alpha".to_string()]).expect("the default file still applies");

        let failures = reapply_all_agents();
        assert_eq!(
            std::fs::read_to_string(std::path::Path::new(&codex.home).join("rules/automatic-team.rules")).unwrap(),
            "team\n"
        );
        assert!(
            failures.iter().any(|(agent, e)| agent == "claude" && e.starts_with("Team: ") && e.contains("Refused")),
            "{:?}",
            failures
        );
        assert!(!outside.path().join("x.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_status_names_a_codex_plan_whose_rules_differ() {
        let _home = crate::core::temp_test_home();
        use crate::agent_sessions::{setup, AgentKind};
        let default = plan_homes::codex_default_home().unwrap();
        std::fs::create_dir_all(default.join("rules")).unwrap();
        std::fs::write(default.join("rules/team.rules"), "team\n").unwrap();
        seed_registry("alpha");
        let work = setup::add_plan(AgentKind::Codex, "Work").unwrap();
        apply_global_mcp("codex", vec!["alpha".to_string()]).expect("apply");
        assert!(global_mcp_status("codex").unwrap().in_sync);

        std::fs::write(std::path::Path::new(&work.home).join("rules/automatic-team.rules"), "edited\n").unwrap();
        let status = global_mcp_status("codex").unwrap();
        assert!(!status.in_sync);
        assert_eq!(status.plans[0].label, "Work");
        assert!(status.plans[0].problems.iter().any(|p| p.contains("rules/automatic-team.rules")), "{:?}", status.plans);
    }

    #[cfg(unix)]
    #[test]
    fn a_claude_plan_gets_the_default_instructions_on_sync_and_drift_names_them() {
        let _home = crate::core::temp_test_home();
        use crate::agent_sessions::{setup, AgentKind};
        let work = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let home = std::path::Path::new(&work.home);
        let rules_target = crate::core::claude_config_dir().unwrap().join("rules");
        let forget = || {
            std::fs::remove_file(home.join("CLAUDE.md")).unwrap();
            std::fs::remove_file(home.join("rules")).unwrap();
        };
        let linked = || {
            assert!(std::fs::read_to_string(home.join("CLAUDE.md")).unwrap().contains("CLAUDE.md"));
            assert_eq!(std::fs::read_link(home.join("rules")).unwrap(), rules_target);
        };

        // With no Claude MCP record, a global sync still links the plan.
        assert!(load_global_mcp_state().unwrap().record("claude").is_none());
        forget();
        assert!(reapply_all_agents().is_empty());
        linked();

        // With a record, an apply links it, and the status names what is missing.
        seed_registry("alpha");
        apply_global_mcp("claude", vec!["alpha".to_string()]).expect("apply");
        assert!(global_mcp_status("claude").unwrap().in_sync);
        forget();
        let status = global_mcp_status("claude").unwrap();
        assert!(!status.in_sync);
        assert_eq!(status.plans[0].label, "Work");
        let problems = &status.plans[0].problems;
        assert!(problems.iter().any(|p| p.contains("CLAUDE.md")), "{:?}", problems);
        assert!(problems.iter().any(|p| p.contains("rules")), "{:?}", problems);
        let report = apply_global_mcp("claude", vec!["alpha".to_string()]).expect("apply");
        assert!(report.plans.iter().all(|p| p.error.is_none()), "{:?}", report.plans.iter().map(|p| &p.error).collect::<Vec<_>>());
        linked();
        assert!(global_mcp_status("claude").unwrap().in_sync);
    }
}
