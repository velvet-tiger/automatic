use rusqlite::Connection;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::{
    discover_mcp_servers_from_json, merge_global_mcp_entries_json,
    normalise_opencode_dialect_server, render_opencode_entry,
    write_opencode_dialect_mcp_config, Agent, GlobalMcpTarget, GlobalMcpWriteReport,
};

/// OpenCode's published config schema, written as `$schema` so editors can
/// validate the file the user shares with Automatic.
const OPENCODE_SCHEMA_URL: &str = "https://opencode.ai/config.json";

/// OpenCode agent — writes `opencode.json` and stores skills under
/// `<project>/.agents/skills/<name>/SKILL.md`.
pub struct OpenCode;

impl Agent for OpenCode {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "opencode"
    }

    fn label(&self) -> &'static str {
        "OpenCode"
    }

    fn config_description(&self) -> &'static str {
        "opencode.json"
    }

    fn project_file_name(&self) -> &'static str {
        "AGENTS.md"
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_in(&self, dir: &Path) -> bool {
        // NOTE: `.agents/skills/` is intentionally excluded — Automatic itself
        // creates that directory when syncing *any* agent, so it is not a
        // reliable signal that OpenCode is actually in use in this project.
        dir.join("opencode.json").exists()
            || dir.join(".opencode.json").exists()
            || dir.join(".opencode").join("commands").exists()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".agents").join("skills")]
    }

    /// `.opencode/` is OpenCode's alone: commands and sub-agents.
    fn owned_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".opencode")]
    }

    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            commands: true,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    fn commands_dir(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join(".opencode").join("commands"))
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    fn owned_config_paths(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join("opencode.json")]
    }

    // ── Config writing ──────────────────────────────────────────────────

    fn mcp_merge_inputs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join("opencode.json")]
    }

    /// Discovery also reads `.opencode.json`, which sync never writes.
    fn project_mcp_files(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join("opencode.json"), dir.join(".opencode.json")]
    }

    /// Merge into `opencode.json` rather than rebuilding it.  The file is the
    /// user's own project config — `model`, `permission`, `instructions` and
    /// `agent` all live alongside `mcp` — so only `$schema` and `mcp` are ours
    /// to set.
    /// OpenCode spells an environment reference `{env:NAME}`, with no `$`.
    fn rewrite_header_env_references(&self, server: &mut Map<String, Value>) {
        super::substitute_header_env_references(server, |name| format!("{{env:{}}}", name));
    }

    /// OpenCode reads `oauth.client_secret` (https://opencode.ai/docs/mcp-servers/).
    fn reads_oauth_client_secret(&self) -> bool {
        true
    }

    fn mcp_start_folder_field(&self) -> Option<&'static str> {
        Some("cwd")
    }

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        let servers: Map<String, Value> = servers
            .iter()
            .map(|(name, config)| (name.clone(), with_opencode_oauth_keys(config)))
            .collect();
        write_opencode_dialect_mcp_config(
            &dir.join("opencode.json"),
            Some(OPENCODE_SCHEMA_URL),
            &servers,
        )
    }

    // ── Global MCP ──────────────────────────────────────────────────────

    /// Global config lives at `~/.config/opencode/config.json`.
    ///
    /// OpenCode also reads `~/.opencode.json` and `~/opencode.json`
    /// (see [`discover_global_mcp_servers`]), but Automatic only *writes* to
    /// the XDG-standard path so we don't have to guess which of the three the
    /// user is treating as authoritative.
    fn global_mcp_target(&self) -> Option<GlobalMcpTarget> {
        super::home_dir().map(|home| GlobalMcpTarget {
            path: home.join(".config").join("opencode").join("config.json"),
            reload_note: Some("OpenCode requires a restart to pick up new MCP servers."),
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<GlobalMcpWriteReport, String> {
        let target = self.global_mcp_target().ok_or_else(|| {
            "Cannot resolve OpenCode global config path — home directory unknown".to_string()
        })?;

        let mut rendered: Map<String, Value> = Map::new();
        for (name, config) in desired {
            rendered.insert(
                name.clone(),
                render_opencode_entry(&with_opencode_oauth_keys(config)),
            );
        }

        merge_global_mcp_entries_json(&target.path, "mcp", &rendered, previously_managed)
    }

    // ── MCP capability ──────────────────────────────────────────────────

    fn mcp_note(&self) -> Option<&'static str> {
        Some("OpenCode requires a restart to pick up new MCP servers. After syncing, restart OpenCode for any newly added MCP servers to become available.")
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, dir: &Path) -> Map<String, Value> {
        let mut result = Map::new();

        for filename in &["opencode.json", ".opencode.json"] {
            let path = dir.join(filename);
            // `.opencode.json` is read here only, so no trait list names it
            // for the autodetect pre-check: contain the read here instead.
            if let Err(reason) = crate::sync::read_project_text(dir, &path) {
                eprintln!("[automatic] discovery: skipping {filename}: {reason}");
                continue;
            }
            if path.exists() {
                let found =
                    discover_mcp_servers_from_json(&path, "mcp", normalise_opencode_server);
                result.extend(found);
            }
        }

        result
    }

    fn detect_global_install(&self) -> bool {
        super::cli_available("opencode")
            || super::home_dir()
                .map(|h| h.join(".config").join("opencode").exists())
                .unwrap_or(false)
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        let mut result = Map::new();

        // ~/.opencode.json or ~/opencode.json — global OpenCode config in home dir
        for filename in &[".opencode.json", "opencode.json"] {
            let path = home.join(filename);
            if path.exists() {
                result.extend(discover_mcp_servers_from_json(
                    &path,
                    "mcp",
                    normalise_opencode_server,
                ));
            }
        }

        // ~/.config/opencode/config.json — XDG-style global config
        let xdg_path = home.join(".config").join("opencode").join("config.json");
        if xdg_path.exists() {
            result.extend(discover_mcp_servers_from_json(
                &xdg_path,
                "mcp",
                normalise_opencode_server,
            ));
        }

        result
    }

    fn discover_global_mcp_entry_names(&self) -> std::collections::HashSet<String> {
        // Drift compares against the file Automatic actually writes
        // (`global_mcp_target` -> `~/.config/opencode/config.json`, `mcp`
        // key), not the multi-source discovery list used for imports.
        let Some(home) = super::home_dir() else {
            return std::collections::HashSet::new();
        };
        let path = home.join(".config").join("opencode").join("config.json");
        super::read_global_mcp_entry_names_json(&path, "mcp")
    }

    fn agents_dir(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join(".opencode").join("agents"))
    }
}

/// The shared OpenCode-dialect normalisation, plus OpenCode's own `{env:NAME}`
/// header references restored to the canonical `${NAME}`.
fn normalise_opencode_server(config: Value) -> Value {
    let mut server = normalise_opencode_dialect_server(config);
    super::restore_header_env_references(&mut server, "{env:");
    restore_canonical_oauth_keys(&mut server);
    server
}

/// Automatic's canonical camelCase `oauth` keys and OpenCode's snake_case
/// spelling of each, from the "Pre-registered clients" table at
/// <https://opencode.ai/docs/mcp-servers/>.  `scope` is spelled the same in
/// both and needs no entry.  OpenCode also documents `redirect_uri` and
/// `auth_server_metadata_url`, but Automatic stores neither.
const OPENCODE_OAUTH_KEYS: &[(&str, &str)] = &[
    ("clientId", "client_id"),
    ("clientSecret", "client_secret"),
    ("callbackPort", "callback_port"),
];

/// A copy of `config` whose `oauth` keys use OpenCode's snake_case names.
///
/// OpenCode does not read the camelCase names, so a pre-registered client id
/// written as `clientId` was ignored.  When both spellings are present the
/// canonical camelCase value wins.  Only OpenCode calls this: Kilo Code
/// shares the dialect renderer, but its docs were not checked for these keys.
fn with_opencode_oauth_keys(config: &Value) -> Value {
    let mut config = config.clone();
    if let Some(Value::Object(oauth)) = config.get_mut("oauth") {
        for (canonical, opencode) in OPENCODE_OAUTH_KEYS {
            if let Some(value) = oauth.remove(*canonical) {
                oauth.insert((*opencode).to_string(), value);
            }
        }
    }
    config
}

/// Undo [`with_opencode_oauth_keys`] on an entry read back from an OpenCode
/// config file.  The sync engine saves discovered entries over the registry,
/// so the snake_case names must not become canonical.
///
/// A file written before the rename still carries camelCase keys.  Those are
/// already canonical and are left alone; drift reports the file because the
/// expected render uses snake_case, and the next sync rewrites it.  When both
/// spellings are present the snake_case value wins, because OpenCode reads it.
fn restore_canonical_oauth_keys(server: &mut Value) {
    let Some(Value::Object(oauth)) = server.get_mut("oauth") else {
        return;
    };
    for (canonical, opencode) in OPENCODE_OAUTH_KEYS {
        if let Some(value) = oauth.remove(*opencode) {
            oauth.insert((*canonical).to_string(), value);
        }
    }
}

// ── Cache management ────────────────────────────────────────────────────────

/// Result returned by [`clear_opencode_cache`].
#[derive(Debug, serde::Serialize)]
pub struct ClearCacheResult {
    /// Number of sessions deleted from the database.
    pub sessions_deleted: usize,
    /// Number of orphaned storage files/directories removed.
    pub storage_entries_removed: usize,
    /// Bytes reclaimed (DB size before minus after VACUUM).
    pub bytes_reclaimed: u64,
}

/// Clear stale data from the OpenCode local database.
///
/// ## What gets deleted
///
/// **From the database** (cascade removes messages, parts, todos automatically):
/// - Sessions with `time_archived IS NOT NULL` (explicitly archived by the user)
/// - Sub-agent sessions (`parent_id IS NOT NULL`) whose parent is missing from
///   the DB or is itself archived — opencode never archives these automatically
///
/// **From the filesystem** (storage files that outlive their DB rows):
/// - `storage/session/<project-id>/ses_<id>.json` for deleted sessions
/// - `storage/session_diff/ses_<id>.json` for any session no longer in the DB
/// - `storage/message/<ses_id>/` directories for any session no longer in the DB
/// - `storage/part/<msg_id>/` directories for any message no longer in the DB
///
/// Non-archived top-level sessions are never touched regardless of age.
pub fn clear_opencode_cache() -> Result<ClearCacheResult, String> {
    let data_dir = opencode_data_dir().ok_or_else(|| {
        "Cannot locate OpenCode data directory — home directory unknown".to_string()
    })?;

    let db_path = data_dir.join("opencode.db");
    if !db_path.exists() {
        return Err(format!(
            "OpenCode database not found at {}",
            db_path.display()
        ));
    }

    // ── Open the database ────────────────────────────────────────────────
    let conn = Connection::open(&db_path)
        .map_err(|e| format!("Failed to open OpenCode database: {}", e))?;

    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|e| format!("Failed to enable foreign keys: {}", e))?;

    // ── Determine which sessions to delete ───────────────────────────────
    //
    // Rule 1: explicitly archived sessions.
    // Rule 2: sub-agent sessions whose parent is absent from the DB or archived.
    //   We do NOT delete non-archived top-level sessions regardless of age.
    let ids_to_delete: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM session
                 WHERE time_archived IS NOT NULL
                 UNION
                 SELECT s.id FROM session s
                 WHERE s.parent_id IS NOT NULL
                   AND (
                     -- parent no longer exists
                     NOT EXISTS (SELECT 1 FROM session p WHERE p.id = s.parent_id)
                     OR
                     -- parent is archived
                     EXISTS (SELECT 1 FROM session p WHERE p.id = s.parent_id AND p.time_archived IS NOT NULL)
                   )",
            )
            .map_err(|e| format!("Failed to prepare session query: {}", e))?;
        let rows: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| format!("Failed to query sessions: {}", e))?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };

    let sessions_deleted = ids_to_delete.len();

    // ── Snapshot surviving message IDs before deleting ───────────────────
    // Used afterwards to identify orphaned part/ directories.
    let surviving_message_ids: std::collections::HashSet<String> = {
        let ids_to_delete_set: std::collections::HashSet<&str> =
            ids_to_delete.iter().map(|s| s.as_str()).collect();
        let mut stmt = conn
            .prepare("SELECT id FROM message")
            .map_err(|e| format!("Failed to query messages: {}", e))?;
        let rows: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| format!("Failed to iterate messages: {}", e))?
            .filter_map(|r| r.ok())
            .collect();
        // Keep only messages whose session is NOT being deleted.
        // We need session_id per message for this filter.
        drop(stmt);
        let mut stmt2 = conn
            .prepare("SELECT id, session_id FROM message")
            .map_err(|e| format!("Failed to query message session_ids: {}", e))?;
        let pairs: Vec<(String, String)> = stmt2
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| format!("Failed to iterate message pairs: {}", e))?
            .filter_map(|r| r.ok())
            .collect();
        let _ = rows; // drop the earlier collect
        pairs
            .into_iter()
            .filter(|(_, session_id)| !ids_to_delete_set.contains(session_id.as_str()))
            .map(|(msg_id, _)| msg_id)
            .collect()
    };

    // ── Snapshot surviving session IDs (after deletion) ──────────────────
    // Used to identify orphaned session_diff/ and message/ entries.
    let surviving_session_ids: std::collections::HashSet<String> = {
        let ids_to_delete_set: std::collections::HashSet<&str> =
            ids_to_delete.iter().map(|s| s.as_str()).collect();
        let mut stmt = conn
            .prepare("SELECT id FROM session")
            .map_err(|e| format!("Failed to query all sessions: {}", e))?;
        let all: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| format!("Failed to iterate sessions: {}", e))?
            .filter_map(|r| r.ok())
            .collect();
        all.into_iter()
            .filter(|id| !ids_to_delete_set.contains(id.as_str()))
            .collect()
    };

    // ── Delete from DB (cascade removes messages, parts, todos) ──────────
    let size_before = db_path.metadata().map(|m| m.len()).unwrap_or(0);

    conn.execute(
        "DELETE FROM session
         WHERE time_archived IS NOT NULL
            OR (
              parent_id IS NOT NULL
              AND (
                NOT EXISTS (SELECT 1 FROM session p WHERE p.id = parent_id)
                OR EXISTS (SELECT 1 FROM session p WHERE p.id = parent_id AND p.time_archived IS NOT NULL)
              )
            )",
        [],
    )
    .map_err(|e| format!("Failed to delete sessions: {}", e))?;

    // ── Scrub orphaned messages and parts (defensive, catches any rows ────
    // that CASCADE missed due to prior incomplete cleanups or pragma state).
    conn.execute(
        "DELETE FROM message WHERE NOT EXISTS (SELECT 1 FROM session s WHERE s.id = session_id)",
        [],
    )
    .map_err(|e| format!("Failed to delete orphaned messages: {}", e))?;

    conn.execute(
        "DELETE FROM part WHERE NOT EXISTS (SELECT 1 FROM session s WHERE s.id = session_id)
                             OR NOT EXISTS (SELECT 1 FROM message m WHERE m.id = message_id)",
        [],
    )
    .map_err(|e| format!("Failed to delete orphaned parts: {}", e))?;

    conn.execute_batch("VACUUM;")
        .map_err(|e| format!("VACUUM failed: {}", e))?;

    drop(conn);

    let size_after = db_path.metadata().map(|m| m.len()).unwrap_or(0);
    let bytes_reclaimed = size_before.saturating_sub(size_after);

    // ── Clean up orphaned storage files ──────────────────────────────────
    let storage_dir = data_dir.join("storage");
    let mut storage_entries_removed = 0usize;

    // storage/session/<project-id>/ses_<id>.json — keyed by session ID
    storage_entries_removed += remove_storage_entries_by_id(
        &storage_dir.join("session"),
        EntryKind::FileInSubdir,
        &surviving_session_ids,
    );

    // storage/session_diff/ses_<id>.json — flat directory, keyed by session ID
    storage_entries_removed += remove_storage_entries_by_id(
        &storage_dir.join("session_diff"),
        EntryKind::FlatFile,
        &surviving_session_ids,
    );

    // storage/message/<ses_id>/ — flat dirs named by session ID
    storage_entries_removed += remove_storage_entries_by_id(
        &storage_dir.join("message"),
        EntryKind::FlatDir,
        &surviving_session_ids,
    );

    // storage/part/<msg_id>/ — flat dirs named by message ID
    storage_entries_removed += remove_storage_entries_by_id(
        &storage_dir.join("part"),
        EntryKind::FlatDir,
        &surviving_message_ids,
    );

    Ok(ClearCacheResult {
        sessions_deleted,
        storage_entries_removed,
        bytes_reclaimed,
    })
}

/// Describes the layout of a storage subdirectory.
enum EntryKind {
    /// Flat file: `<dir>/<id>.json` — delete the file itself.
    FlatFile,
    /// Flat directory: `<dir>/<id>/` — delete the whole directory.
    FlatDir,
    /// File inside a project subdirectory: `<dir>/<subdir>/<id>.json`.
    /// Empty subdirs are pruned after.
    FileInSubdir,
}

/// Walk a storage directory and remove any entry whose ID (filename stem or
/// directory name) is NOT in `keep`.  Returns the number of entries removed.
fn remove_storage_entries_by_id(
    dir: &Path,
    kind: EntryKind,
    keep: &std::collections::HashSet<String>,
) -> usize {
    if !dir.exists() {
        return 0;
    }
    let mut removed = 0usize;

    match kind {
        EntryKind::FlatFile => {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if !keep.contains(&stem) {
                    if fs::remove_file(&path).is_ok() {
                        removed += 1;
                    }
                }
            }
        }

        EntryKind::FlatDir => {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if !keep.contains(&name) {
                    if fs::remove_dir_all(&path).is_ok() {
                        removed += 1;
                    }
                }
            }
        }

        EntryKind::FileInSubdir => {
            for subdir_entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let subdir = subdir_entry.path();
                if !subdir.is_dir() {
                    continue;
                }
                for file_entry in fs::read_dir(&subdir).into_iter().flatten().flatten() {
                    let path = file_entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string();
                    if !keep.contains(&stem) {
                        if fs::remove_file(&path).is_ok() {
                            removed += 1;
                        }
                    }
                }
                // Prune empty project subdirectory.
                let is_empty = fs::read_dir(&subdir)
                    .map(|mut d| d.next().is_none())
                    .unwrap_or(false);
                if is_empty {
                    let _ = fs::remove_dir(&subdir);
                }
            }
        }
    }

    removed
}

/// Result returned by [`clean_opencode_snapshots`].
#[derive(Debug, serde::Serialize)]
pub struct CleanSnapshotsResult {
    /// Number of snapshot git repos that `git gc` was run on.
    pub repos_gced: usize,
    /// Number of orphaned snapshot directories removed (project no longer in DB).
    pub orphans_removed: usize,
    /// Number of stale `tmp_pack_*` files deleted.
    pub tmp_pack_files_removed: usize,
    /// Bytes freed (snapshot dir size before minus after).
    pub bytes_freed: u64,
}

/// Clean up the OpenCode snapshot directory.
///
/// The snapshot feature maintains a bare git repo per project under
/// `~/.local/share/opencode/snapshot/<project-id>/`.  Over time these can grow
/// very large due to unreferenced objects and uncompressed loose packs.
///
/// This function:
/// 1. Opens the OpenCode database to get the set of known project IDs.
/// 2. Removes `tmp_pack_*` orphan files left by crashed opencode processes.
/// 3. Runs `git gc --prune=now --quiet` on each live snapshot repo to compress
///    and discard unreachable objects immediately.
/// 4. Deletes entire snapshot directories whose project ID is no longer in the
///    database (projects that have been removed from OpenCode).
pub fn clean_opencode_snapshots() -> Result<CleanSnapshotsResult, String> {
    let data_dir = opencode_data_dir().ok_or_else(|| {
        "Cannot locate OpenCode data directory — home directory unknown".to_string()
    })?;

    let snapshot_dir = data_dir.join("snapshot");
    if !snapshot_dir.exists() {
        return Ok(CleanSnapshotsResult {
            repos_gced: 0,
            orphans_removed: 0,
            tmp_pack_files_removed: 0,
            bytes_freed: 0,
        });
    }

    // ── Measure size before ───────────────────────────────────────────────
    let size_before = dir_size_bytes(&snapshot_dir);

    // ── Load known project IDs from the database ──────────────────────────
    let known_project_ids = load_snapshot_project_ids(&data_dir);

    // ── Walk snapshot subdirectories ──────────────────────────────────────
    let entries = fs::read_dir(&snapshot_dir)
        .map_err(|e| format!("Cannot read snapshot directory: {}", e))?;

    let mut repos_gced = 0usize;
    let mut orphans_removed = 0usize;
    let mut tmp_pack_files_removed = 0usize;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let dir_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        // ── Remove tmp_pack_* files anywhere under this repo ──────────────
        tmp_pack_files_removed += remove_tmp_pack_files(&path);

        // ── Orphan check: remove dirs whose project ID is gone from DB ────
        // The "global" directory is always kept — it is not a DB project.
        if dir_name != "global" {
            if let Some(ref known) = known_project_ids {
                if !known.contains(&dir_name) {
                    if fs::remove_dir_all(&path).is_ok() {
                        orphans_removed += 1;
                    }
                    continue; // nothing more to do for this dir
                }
            }
        }

        // ── Run git gc on live snapshot repos ─────────────────────────────
        // Only attempt gc on directories that look like bare git repos.
        if path.join("objects").exists() && path.join("HEAD").exists() {
            let status = crate::core::git_guard::console_free_command("git")
                .args(["gc", "--prune=now", "--quiet"])
                .current_dir(&path)
                .status();
            if status.map(|s| s.success()).unwrap_or(false) {
                repos_gced += 1;
            }
        }
    }

    let size_after = dir_size_bytes(&snapshot_dir);
    let bytes_freed = size_before.saturating_sub(size_after);

    Ok(CleanSnapshotsResult {
        repos_gced,
        orphans_removed,
        tmp_pack_files_removed,
        bytes_freed,
    })
}

/// Return the set of project IDs from the OpenCode database, or `None` if the
/// database cannot be opened (in which case orphan removal is skipped to avoid
/// accidentally deleting live snapshot data).
fn load_snapshot_project_ids(data_dir: &Path) -> Option<std::collections::HashSet<String>> {
    let db_path = data_dir.join("opencode.db");
    if !db_path.exists() {
        return None;
    }
    let conn = Connection::open(&db_path).ok()?;
    let mut stmt = conn.prepare("SELECT id FROM project").ok()?;
    let ids: std::collections::HashSet<String> = stmt
        .query_map([], |row| row.get(0))
        .ok()?
        .filter_map(|r| r.ok())
        .collect();
    Some(ids)
}

/// Recursively delete `tmp_pack_*` files under `dir` and return the count.
fn remove_tmp_pack_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            count += remove_tmp_pack_files(&path);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("tmp_pack_"))
            .unwrap_or(false)
        {
            if fs::remove_file(&path).is_ok() {
                count += 1;
            }
        }
    }
    count
}

/// Approximate total byte size of all files under `dir` via recursive walk.
fn dir_size_bytes(dir: &Path) -> u64 {
    fn walk(path: &Path) -> u64 {
        let Ok(entries) = fs::read_dir(path) else {
            return 0;
        };
        entries
            .flatten()
            .map(|e| {
                let p = e.path();
                if p.is_dir() {
                    walk(&p)
                } else {
                    p.metadata().map(|m| m.len()).unwrap_or(0)
                }
            })
            .sum()
    }
    walk(dir)
}

/// Resolve the OpenCode data directory.
///
/// - macOS / Linux: `~/.local/share/opencode`
/// - Falls back to `None` when the home directory cannot be determined.
pub(crate) fn opencode_data_dir() -> Option<PathBuf> {
    super::home_dir().map(|h| h.join(".local").join("share").join("opencode"))
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    fn stdio_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "automatic".to_string(),
            json!({"type":"stdio","command":"/usr/local/bin/automatic","args":["mcp-serve"]}),
        );
        s.insert(
            "github".to_string(),
            json!({"type":"stdio","command":"npx","args":["-y","@modelcontextprotocol/server-github"],"env":{"GITHUB_TOKEN":"ghp_test123"}}),
        );
        s
    }

    fn http_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "remote-api".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","headers":{"Authorization":"Bearer tok_abc123"},"oauth":{"clientId":"client_123","scope":"read"}}),
        );
        s
    }

    #[test]
    fn test_detect() {
        let dir = tempdir().unwrap();
        assert!(!OpenCode.detect_in(dir.path()));

        fs::write(dir.path().join(".opencode.json"), "{}").unwrap();
        assert!(OpenCode.detect_in(dir.path()));
    }

    #[test]
    fn test_write_stdio() {
        let dir = tempdir().unwrap();
        OpenCode
            .write_mcp_config(dir.path(), &stdio_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join("opencode.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert_eq!(
            parsed["$schema"].as_str().unwrap(),
            "https://opencode.ai/config.json"
        );
        assert_eq!(
            parsed["mcp"]["automatic"]["type"].as_str().unwrap(),
            "local"
        );
        let cmd = parsed["mcp"]["automatic"]["command"].as_array().unwrap();
        assert_eq!(cmd[0].as_str().unwrap(), "/usr/local/bin/automatic");
        assert_eq!(cmd[1].as_str().unwrap(), "mcp-serve");

        let env = parsed["mcp"]["github"]["environment"].as_object().unwrap();
        assert_eq!(env["GITHUB_TOKEN"].as_str().unwrap(), "ghp_test123");
    }

    #[test]
    fn test_write_http() {
        let dir = tempdir().unwrap();
        OpenCode
            .write_mcp_config(dir.path(), &http_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join("opencode.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert_eq!(
            parsed["$schema"].as_str().unwrap(),
            "https://opencode.ai/config.json"
        );
        assert_eq!(
            parsed["mcp"]["remote-api"]["type"].as_str().unwrap(),
            "remote"
        );
        assert_eq!(
            parsed["mcp"]["remote-api"]["url"].as_str().unwrap(),
            "https://api.example.com/mcp"
        );
        // OpenCode spells its oauth keys in snake_case; `scope` is unchanged.
        assert_eq!(
            parsed["mcp"]["remote-api"]["oauth"],
            json!({"client_id":"client_123","scope":"read"})
        );
    }

    fn full_oauth_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","oauth":{"clientId":"c","clientSecret":"s","scope":"read write","callbackPort":19876}}),
        );
        s
    }

    #[test]
    fn test_oauth_keys_written_in_snake_case() {
        let dir = tempdir().unwrap();
        OpenCode
            .write_mcp_config(dir.path(), &full_oauth_servers())
            .unwrap();
        let parsed: Value =
            serde_json::from_str(&fs::read_to_string(dir.path().join("opencode.json")).unwrap())
                .unwrap();
        assert_eq!(
            parsed["mcp"]["remote"]["oauth"],
            json!({"client_id":"c","client_secret":"s","scope":"read write","callback_port":19876})
        );
    }

    #[test]
    fn test_oauth_keys_round_trip_to_canonical_camel_case() {
        let dir = tempdir().unwrap();
        OpenCode
            .write_mcp_config(dir.path(), &full_oauth_servers())
            .unwrap();
        let discovered = OpenCode.discover_mcp_servers(dir.path());
        assert_eq!(discovered["remote"], full_oauth_servers()["remote"]);
    }

    #[test]
    fn test_legacy_camel_case_oauth_file_is_read_as_canonical() {
        // Files written before the rename carry Automatic's camelCase keys.
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("opencode.json"),
            r#"{"mcp":{"remote":{"type":"remote","url":"https://api.example.com/mcp","oauth":{"clientId":"c","clientSecret":"s","scope":"read write","callbackPort":19876}}}}"#,
        )
        .unwrap();
        let discovered = OpenCode.discover_mcp_servers(dir.path());
        assert_eq!(discovered["remote"], full_oauth_servers()["remote"]);
    }

    #[test]
    fn test_global_render_uses_snake_case_oauth_keys() {
        let rendered =
            render_opencode_entry(&with_opencode_oauth_keys(&full_oauth_servers()["remote"]));
        assert_eq!(rendered["oauth"]["client_id"], "c");
        assert!(rendered["oauth"].get("clientId").is_none());
    }
}
