// ── MCP connection status commands ──────────────────────────────────────────

use std::collections::BTreeMap;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::core::{self, McpConnectionStatus};

/// Emitted once per server as its live check finishes.
const STATUS_EVENT: &str = "mcp-connection-status";
/// Emitted once when a run of live checks ends.
const DONE_EVENT: &str = "mcp-connection-status-done";

#[derive(Debug, Clone, Serialize)]
struct StatusEvent<'a> {
    name: &'a str,
    result: &'a McpConnectionStatus,
}

#[derive(Debug, Clone, Serialize)]
struct DoneEvent {
    run_id: u64,
}

/// What [`check_mcp_server_connections`] returns at once.
#[derive(Debug, Serialize)]
pub struct McpConnectionCheck {
    /// Every live result this process holds, by server name.
    pub statuses: BTreeMap<String, McpConnectionStatus>,
    /// The servers being checked now. Each gets a `mcp-connection-status`
    /// event, unless it changes while it is checked.
    pub checking: Vec<String>,
    /// The run that checks them. Its `mcp-connection-status-done` event
    /// carries this id. `None` when nothing is checked.
    pub run_id: Option<u64>,
}

/// The status of every stored server that the list can show at once.
///
/// Reads the registry raw, the cached keychain presence of OAuth tokens, and
/// `PATH`. It never touches the network.
#[tauri::command(async)]
pub fn list_mcp_server_local_status() -> Result<BTreeMap<String, McpConnectionStatus>, String> {
    core::list_mcp_server_local_status()
        .map_err(|e| format!("could not read the MCP server statuses: {}", e))
}

/// Return the cached live statuses, and start a background check of the
/// remote servers whose result is missing or stale, or of every remote
/// server when `force` is set.
///
/// Results arrive as `mcp-connection-status` events with `{ name, result }`,
/// then one `mcp-connection-status-done` with `{ run_id }`. Only one run
/// happens at a time. A call during a run asks that run to go round again,
/// forced if this call is, and gets that run's id.
#[tauri::command]
pub async fn check_mcp_server_connections(
    app: AppHandle,
    force: bool,
) -> Result<McpConnectionCheck, String> {
    let statuses = core::cached_connection_statuses();
    let due = core::connection_checks_due(force)
        .map_err(|e| format!("could not list the MCP servers to check: {}", e))?;
    if due.is_empty() {
        return Ok(McpConnectionCheck {
            statuses,
            checking: Vec::new(),
            run_id: None,
        });
    }

    let runs = core::connection_check_runs();
    let run = match core::admit_connection_check(runs, force) {
        core::CheckAdmission::Started(run) => run,
        core::CheckAdmission::Joined { run_id } => {
            return Ok(McpConnectionCheck {
                statuses,
                checking: due,
                run_id: Some(run_id),
            })
        }
    };

    let run_id = run.id();
    let checking = due.clone();
    let result_app = app.clone();
    tauri::async_runtime::spawn(core::run_connection_check_rounds(
        runs,
        run,
        due,
        core::probe_server_check(),
        core::connection_checks_due,
        move |name, result| {
            if let Err(e) = result_app.emit(STATUS_EVENT, StatusEvent { name, result }) {
                eprintln!("[automatic] could not report the status of MCP server '{name}': {e}");
            }
        },
        move |run_id| {
            if let Err(e) = app.emit(DONE_EVENT, DoneEvent { run_id }) {
                eprintln!("[automatic] could not report the end of the MCP server checks: {e}");
            }
        },
    ));

    Ok(McpConnectionCheck {
        statuses,
        checking,
        run_id: Some(run_id),
    })
}
