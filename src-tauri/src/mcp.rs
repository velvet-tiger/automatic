// Re-export schemars so the JsonSchema derive macro can find it
use rmcp::schemars;

use rmcp::{
    handler::server::tool::ToolRouter, handler::server::wrapper::Parameters, model::*, tool,
    tool_handler, tool_router, transport::stdio, ErrorData as McpError, ServerHandler, ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ── Tool Parameter Types ─────────────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetCredentialParams {
    /// The provider name (e.g. "anthropic", "openai", "gemini")
    pub provider: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadSkillParams {
    /// The skill name (directory name in Automatic's managed library at
    /// ~/.automatic/library/skills/, or in an external scan location such as
    /// ~/.agents/skills/ or ~/.claude/skills/)
    pub name: String,
    /// The project whose project-local skills are searched first, before the
    /// managed library and external scan locations. Omit it to use the
    /// current project, the one this agent is working in. Accepts a
    /// local_key, an id or a name.
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadProjectParams {
    /// The project to read. Omit it to use the current project, the one this
    /// agent is working in. Accepts a local_key, an id or a name.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RegisterProjectParams {
    /// The name for the new project. Another project may already use it;
    /// the new project gets its own local_key.
    pub name: String,
    /// Absolute path to the project's working directory. The directory must
    /// already exist on disk.
    pub directory: String,
    /// Optional short description of the project.
    pub description: Option<String>,
    /// Optional list of agent tool ids to configure for the project (e.g.
    /// "claude", "cursor", "codex"). When provided, agent configuration
    /// files are synced into the directory immediately.
    pub agents: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SearchSkillsParams {
    /// Search query (skill name, topic, or keyword)
    pub query: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SyncProjectParams {
    /// The project to sync configs for. Omit it to use the current project,
    /// the one this agent is working in. Accepts a local_key, an id or a
    /// name.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SetMcpServerEnabledParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The MCP server's name, as listed under `mcp_servers` by
    /// `automatic_read_project`. It must already be attached to the project.
    pub server: String,
    /// `true` to enable the server, `false` to disable it.
    pub enabled: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct StoreMemoryParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The memory key (identifier)
    pub key: String,
    /// The memory value to store
    pub value: String,
    /// Optional: identifier for the agent/tool storing this memory
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetMemoryParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The memory key to retrieve
    pub key: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListMemoriesParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// Optional: filter keys by this substring (case-insensitive)
    pub pattern: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SearchMemoriesParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// Search query to match against keys and values
    pub query: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteMemoryParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The memory key to delete
    pub key: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ClearMemoriesParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// Optional: only delete memories with keys matching this pattern (case-insensitive)
    pub pattern: Option<String>,
    /// Must be set to true to confirm deletion
    pub confirm: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadClaudeMemoryParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetRelatedProjectsParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
}

// ── Rule Tool Parameter Types ────────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadRuleParams {
    /// The rule's machine name (lowercase letters, digits, and hyphens; must
    /// start with a letter; no consecutive or trailing hyphens).
    pub machine_name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateRuleParams {
    /// The rule's machine name (lowercase letters, digits, and hyphens; must
    /// start with a letter; no consecutive or trailing hyphens). Must not
    /// already exist — use `automatic_update_rule` to modify an existing rule.
    pub machine_name: String,
    /// Human-readable display name shown in the Automatic UI.
    pub name: String,
    /// Markdown content of the rule.
    pub content: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateRuleParams {
    /// The rule's machine name. Must already exist.
    pub machine_name: String,
    /// New display name. Omit to leave the current name unchanged.
    pub name: Option<String>,
    /// New markdown content. Omit to leave the current content unchanged.
    pub content: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteRuleParams {
    /// The rule's machine name. Mandatory rules (e.g. `automatic-service`)
    /// and plugin-provided rules cannot be deleted and will return an error.
    pub machine_name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AttachRuleParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The rule's machine name. Must already exist in the library.
    pub machine_name: String,
    /// Target instruction file key. Use a filename like `"CLAUDE.md"` or
    /// `"AGENTS.md"` to attach the rule to a single agent's instruction file.
    /// Use `"_project"` to inject the rule into every agent file. Omit when
    /// the project is in unified instruction mode — `"_unified"` is used
    /// automatically. In per-agent mode the field is required.
    pub file: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DetachRuleParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The rule's machine name. Mandatory rules cannot be detached.
    pub machine_name: String,
    /// Target instruction file key. Same semantics as `automatic_attach_rule`:
    /// optional in unified mode, required in per-agent mode.
    pub file: Option<String>,
}

// ── Hook Tool Parameter Types ────────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadHookParams {
    /// The hook's machine name (lowercase letters, digits, and hyphens; must
    /// start with a letter; no consecutive or trailing hyphens).
    pub machine_name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateHookParams {
    /// The hook's machine name. Must not already exist.
    pub machine_name: String,
    /// Human-readable display name shown in the Automatic UI.
    pub name: String,
    /// Target agent id (e.g. `"claude"`, `"codex"`).
    pub agent: String,
    /// Lifecycle event name. Accepted values depend on the target agent —
    /// e.g. Claude Code supports `"SessionStart"`, `"PreToolUse"`,
    /// `"PostToolUse"`, `"Stop"`, etc.; Codex CLI supports a smaller subset.
    pub event: String,
    /// Optional matcher (e.g. tool name regex for `PreToolUse`/`PostToolUse`).
    pub matcher: Option<String>,
    /// The handler that runs when the event fires. Must be one of the
    /// `HookHandler` variants serialised with a `kind` discriminator:
    /// `{ "kind": "command", "command": "echo hi" }` or
    /// `{ "kind": "script", "interpreter": "bash", "script": "..." }`.
    pub handler: serde_json::Value,
    /// Optional timeout in seconds.
    pub timeout_sec: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateHookParams {
    /// The hook's machine name. Must already exist.
    pub machine_name: String,
    /// New display name. Omit to leave unchanged.
    pub name: Option<String>,
    /// New target agent. Omit to leave unchanged.
    pub agent: Option<String>,
    /// New event. Omit to leave unchanged.
    pub event: Option<String>,
    /// New matcher. Omit to leave unchanged. Pass `null` to clear.
    pub matcher: Option<serde_json::Value>,
    /// New handler JSON (same shape as `automatic_create_hook`). Omit to
    /// leave unchanged.
    pub handler: Option<serde_json::Value>,
    /// New timeout. Omit to leave unchanged. Pass `null` to clear.
    pub timeout_sec: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteHookParams {
    /// The hook's machine name. Plugin-provided hooks cannot be deleted.
    pub machine_name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AttachHookParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The hook's machine name. Must already exist in the library.
    pub machine_name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DetachHookParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The hook's machine name.
    pub machine_name: String,
}

// ── Profile Tool Parameter Types ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadProfileParams {
    /// The profile name (lowercase letters, digits, and hyphens).
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AttachProfileParams {
    /// Project to attach to: a local_key, an id or a name. Give `project`
    /// or `group`, not both. Give neither to use the current project, the
    /// one this agent is working in.
    #[serde(default)]
    pub project: Option<String>,
    /// Project group name to attach to. Every member project receives the
    /// profile. Give `project` or `group`, not both.
    #[serde(default)]
    pub group: Option<String>,
    /// The profile name. Must already exist in the library.
    pub profile: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DetachProfileParams {
    /// Project to detach from: a local_key, an id or a name. Give `project`
    /// or `group`, not both. Give neither to use the current project, the
    /// one this agent is working in.
    #[serde(default)]
    pub project: Option<String>,
    /// Project group name to detach from. Member projects lose the profile
    /// unless another of their groups provides it. Give `project` or
    /// `group`, not both.
    #[serde(default)]
    pub group: Option<String>,
    /// The profile name.
    pub profile: String,
}

// ── Context Tool Parameter Types ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListContextsParams {
    /// Can only name this folder's own project, which is the default.
    /// Accepts a local_key, an id or a name.
    #[serde(default)]
    pub project: Option<String>,
    /// Refused. The library cannot be listed through MCP.
    #[serde(default)]
    pub all: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadContextParams {
    /// The context slug.
    pub context: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListContextEntriesParams {
    /// The context slug.
    pub context: String,
    /// The source id, as returned by automatic_read_context.
    pub source: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadContextEntryParams {
    /// The context slug.
    pub context: String,
    /// The source id, as returned by automatic_read_context.
    pub source: String,
    /// The entry path, as returned by automatic_list_context_entries.
    pub path: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AttachContextParams {
    /// The context slug. Must already exist in the library.
    pub context: String,
    /// Project to attach to: a local_key, an id or a name. Give `project`
    /// or `group`, not both. Give neither to use the current project, the
    /// one this agent is working in.
    #[serde(default)]
    pub project: Option<String>,
    /// Project group name to attach to. Every member project receives the
    /// context. Give `project` or `group`, not both.
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateContextParams {
    /// A short name, e.g. "Coding standards". The id is derived from it.
    pub name: String,
    /// What the context holds and when an agent should read it.
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WriteContextPageParams {
    /// The context slug.
    pub context: String,
    /// Page title. The page path is derived from it and `folder`. Writing
    /// the same title in the same folder replaces that page. Give either
    /// `title` or `path`.
    #[serde(default)]
    pub title: Option<String>,
    /// Folder for a titled page, e.g. "Guides" or "Guides/Troubleshooting".
    /// Omit for the top level.
    #[serde(default)]
    pub folder: Option<String>,
    /// Exact path of an existing page to replace, as listed by
    /// automatic_list_context_entries (e.g. "guides/setup.md").
    #[serde(default)]
    pub path: Option<String>,
    /// The page body in Markdown.
    pub content: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct MoveContextPageParams {
    /// The context slug.
    pub context: String,
    /// Current page path, as listed by automatic_list_context_entries.
    pub path: String,
    /// Destination folder. Omit to stay in the current folder; "" for the top level.
    #[serde(default)]
    pub folder: Option<String>,
    /// New title. Omit to keep the current name.
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteContextPageParams {
    /// The context slug.
    pub context: String,
    /// Page path, as listed by automatic_list_context_entries.
    pub path: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddContextFolderParams {
    /// The context slug.
    pub context: String,
    /// Absolute path to a folder or file on this machine.
    pub path: String,
    /// A short name for the linked material, e.g. "Design notes".
    pub name: String,
    /// When an agent should look here.
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddContextWebPageParams {
    /// The context slug.
    pub context: String,
    /// An http or https address on the public internet.
    pub url: String,
    /// A short name for the page, e.g. "Public API reference".
    pub name: String,
    /// When an agent should look here.
    #[serde(default)]
    pub description: String,
    /// Seconds a downloaded copy is reused before the next read downloads
    /// the page again. `0` downloads on every read. Defaults to 3600.
    #[serde(default)]
    pub ttl_secs: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RemoveContextSourceParams {
    /// The context slug.
    pub context: String,
    /// The source id, as returned by automatic_read_context.
    pub source: String,
}

// ── Feature Tool Parameter Types ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListFeaturesParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// Optional state filter: backlog, todo, in_progress, review, complete, or cancelled
    pub state: Option<String>,
    /// When true, returns only archived features. Defaults to false (active features only).
    pub include_archived: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ArchiveFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID to archive
    pub feature_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UnarchiveFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID to unarchive
    pub feature_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID
    pub feature_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// Short title for the feature (required)
    pub title: String,
    /// Markdown description of the work to be done
    pub description: Option<String>,
    /// Initial state: backlog (default), todo, in_progress, review, complete, or cancelled
    pub state: Option<String>,
    /// Priority: low, medium (default), or high
    pub priority: Option<String>,
    /// Agent id or name to assign this feature to
    pub assignee: Option<String>,
    /// List of searchable tags
    pub tags: Option<Vec<String>>,
    /// List of file paths in the project this feature relates to
    pub linked_files: Option<Vec<String>>,
    /// Effort estimate: xs, s, m, l, or xl
    pub effort: Option<String>,
    /// Identifier for the agent or tool creating this feature
    pub created_by: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID
    pub feature_id: String,
    /// New title (omit to leave unchanged)
    pub title: Option<String>,
    /// New markdown description (omit to leave unchanged)
    pub description: Option<String>,
    /// New priority: low, medium, or high (omit to leave unchanged)
    pub priority: Option<String>,
    /// New assignee (omit to leave unchanged, pass null to clear)
    pub assignee: Option<String>,
    /// New tags list (omit to leave unchanged)
    pub tags: Option<Vec<String>>,
    /// New linked files list (omit to leave unchanged)
    pub linked_files: Option<Vec<String>>,
    /// New effort: xs, s, m, l, or xl (omit to leave unchanged, pass null to clear)
    pub effort: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SetFeatureStateParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID
    pub feature_id: String,
    /// New state: backlog, todo, in_progress, review, complete, or cancelled
    pub state: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteFeatureParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID to delete permanently
    pub feature_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddFeatureUpdateParams {
    /// The project to act on. Omit it to use the current project, the one
    /// this agent is working in. Accepts a local_key, an id or a name.
    pub project: Option<String>,
    /// The feature UUID to add an update to
    pub feature_id: String,
    /// Markdown content of the progress update
    pub content: String,
    /// Agent id or name authoring this update
    pub author: Option<String>,
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Read and parse one checkout's project, with error text ready for a tool
/// result.
fn load_project(checkout: &crate::core::ProjectSummary) -> Result<crate::core::Project, String> {
    let raw = crate::core::read_project(crate::core::checkout_ident(checkout))
        .map_err(|e| format!("Failed to read project '{}': {}", checkout.name, e))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("Failed to parse project '{}': {}", checkout.name, e))
}

/// Fail with a tool-ready message when no project group has this name.
fn require_known_group(group: &str) -> Result<(), String> {
    if crate::core::list_groups()?.iter().any(|g| g == group) {
        return Ok(());
    }
    Err(format!(
        "Unknown group '{}'. Call automatic_get_related_projects or ask the \
         user for the group name.",
        group
    ))
}

/// The `group` of a profile attach or detach call, checked. `None` means the
/// call targets a project. Giving both `project` and `group` is an error.
fn profile_group_target<'a>(
    project: &Option<String>,
    group: &'a Option<String>,
) -> Result<Option<&'a str>, String> {
    match (project, group) {
        (Some(_), Some(_)) => Err("Give `project` or `group`, not both.".to_string()),
        (None, Some(group)) => {
            require_known_group(group)?;
            Ok(Some(group))
        }
        (_, None) => Ok(None),
    }
}

/// Attach a profile to a known group and report it as a tool result. Member
/// projects are reconciled and synced by the command-layer sweep.
fn attach_profile_to_group_result(group: &str, profile: &str) -> CallToolResult {
    if crate::core::read_project_profile_parsed(profile).is_err() {
        return tool_error(format!(
            "Profile '{}' does not exist in the library. Call \
             automatic_list_profiles to see available profiles.",
            profile
        ));
    }
    match crate::commands::attach_group_profile(group, profile) {
        Ok(true) => tool_success(format!(
            "Attached profile '{}' to group '{}'. Every member project received it \
             and was synced.",
            profile, group
        )),
        Ok(false) => tool_success(format!(
            "Profile '{}' was already attached to group '{}'.",
            profile, group
        )),
        Err(e) => tool_error(format!(
            "Failed to attach profile '{}' to group '{}': {}",
            profile, group, e
        )),
    }
}

/// Detach a profile from a known group and report it as a tool result.
fn detach_profile_from_group_result(group: &str, profile: &str) -> CallToolResult {
    match crate::commands::detach_group_profile(group, profile) {
        Ok(true) => tool_success(format!(
            "Detached profile '{}' from group '{}'. Member projects that no other \
             group provides it to lost it and were synced.",
            profile, group
        )),
        Ok(false) => tool_success(format!(
            "Profile '{}' was not attached to group '{}'.",
            profile, group
        )),
        Err(e) => tool_error(format!(
            "Failed to detach profile '{}' from group '{}': {}",
            profile, group, e
        )),
    }
}

/// Serialise and save one checkout's project, with error text ready for a
/// tool result.
fn persist_project(
    checkout: &crate::core::ProjectSummary,
    project: &crate::core::Project,
) -> Result<(), String> {
    let json = serde_json::to_string(project)
        .map_err(|e| format!("Failed to serialise project '{}': {}", checkout.name, e))?;
    crate::core::save_project(crate::core::checkout_ident(checkout), &json)
        .map_err(|e| format!("Failed to save project '{}': {}", checkout.name, e))
}

/// One `automatic_list_projects` row.
#[derive(Debug, Serialize, PartialEq, Eq)]
struct ProjectListRow {
    name: String,
    local_key: String,
    id: String,
    directory: String,
    current: bool,
    /// Present and true for a project archived on this machine, which
    /// Automatic does not sync.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
}

fn project_list_rows(
    summaries: &[crate::core::ProjectSummary],
    current: &crate::core::CurrentProject,
) -> Vec<ProjectListRow> {
    summaries
        .iter()
        .map(|s| ProjectListRow {
            name: s.name.clone(),
            local_key: s.local_key.clone(),
            id: s.id.clone(),
            directory: s.directory.clone(),
            current: current.includes(s),
            archived: s.archived,
        })
        .collect()
}

fn tool_json<T: Serialize>(value: &T) -> CallToolResult {
    match serde_json::to_string_pretty(value) {
        Ok(json) => tool_success(json),
        Err(e) => tool_error(format!("Failed to serialise result: {}", e)),
    }
}

/// A successful tool result carrying one text block. Every tool's text
/// output goes through here and `tool_error`, so a change to rmcp's content
/// types touches only these two functions.
fn tool_success(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

/// A failed tool result (`isError: true`) carrying one text block.
fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// Resolve the `file_rules` key for a rule attach/detach operation.
///
/// Returns the explicit `file` parameter when provided; otherwise falls back
/// to `"_unified"` in unified instruction mode, or errors with a list of the
/// project's existing keys in per-agent mode so the caller can pick one.
fn resolve_file_rules_key(
    project: &crate::core::Project,
    file: Option<&str>,
) -> Result<String, String> {
    if let Some(key) = file {
        return Ok(key.to_string());
    }
    if project.instruction_mode == "unified" {
        return Ok("_unified".to_string());
    }
    let existing: Vec<&String> = project.file_rules.keys().collect();
    if existing.is_empty() {
        Err(format!(
            "Project '{}' is in per-agent instruction mode and has no \
             file_rules entries yet. Specify the `file` parameter — pass a \
             filename like \"CLAUDE.md\" or \"AGENTS.md\", or \"_project\" \
             to inject the rule into every agent file.",
            project.name
        ))
    } else {
        let keys = existing
            .iter()
            .map(|k| format!("\"{}\"", k))
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "Project '{}' is in per-agent instruction mode — specify the \
             `file` parameter. Existing keys for this project: {}.",
            project.name, keys
        ))
    }
}

/// Register a new project in Automatic. Shared body of the
/// `automatic_register_project` MCP tool, kept as a free function so tests
/// can exercise it without an MCP runtime.
///
/// Mirrors the GUI's Add Project flow: validate name, directory, and agent
/// ids; refuse directories that already belong to a registered project or
/// hold an unregistered on-disk config; persist via `core::save_project`;
/// log a `ProjectCreated` activity; and, when agents were provided, run a
/// best-effort sync so agent config files appear in the directory at once.
fn register_project_impl(params: &RegisterProjectParams) -> Result<String, String> {
    let name = params.name.trim();
    let directory = params.directory.trim();

    if !crate::core::is_valid_name(name) {
        return Err(
            "Invalid project name — it must be non-empty and must not contain '/' or '\\'."
                .to_string(),
        );
    }

    if directory.is_empty() {
        return Err("A project directory is required.".to_string());
    }
    let dir_path = std::path::PathBuf::from(directory);
    if !dir_path.is_absolute() {
        return Err(format!(
            "The directory must be an absolute path (got '{}').",
            directory
        ));
    }
    if !dir_path.is_dir() {
        return Err(format!("Directory '{}' does not exist.", directory));
    }

    // Validate agent ids before touching any state so a typo cannot leave a
    // half-registered project behind. Empty entries are skipped; duplicates
    // are collapsed.
    let mut agents: Vec<String> = Vec::new();
    for id in params.agents.iter().flatten() {
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        if crate::agent::from_id(id).is_none() {
            let valid: Vec<String> = crate::agent::all()
                .iter()
                .map(|a| a.id().to_string())
                .collect();
            return Err(format!(
                "Unknown agent '{}'. Valid agent ids are: {}.",
                id,
                valid.join(", ")
            ));
        }
        if !agents.iter().any(|a| a == id) {
            agents.push(id.to_string());
        }
    }

    // Refuse directories that already belong to a registered project or hold
    // an unregistered on-disk config — both need a human decision in the UI
    // (open the existing project, or import/discard the orphan).
    match crate::core::inspect_project_directory(directory)? {
        crate::core::DirectoryStatus::Available => {}
        crate::core::DirectoryStatus::RegisteredHere { name: existing, .. } => {
            return Err(format!(
                "This directory is already registered as project '{}'. Open that project \
                 instead of creating it again.",
                existing
            ));
        }
        crate::core::DirectoryStatus::OrphanConfig { name: orphan, .. } => {
            return Err(format!(
                "Directory '{}' contains an Automatic config (.automatic.json) that is \
                 not registered (project name '{}'). Ask the user to import it from the \
                 Automatic app, or remove it, before registering a new project here.",
                directory, orphan
            ));
        }
    }

    // Belt-and-suspenders with inspect_project_directory: validates the name
    // and refuses a directory another project owns. Another project may
    // already use the name (stage 6).
    crate::core::assert_can_create_project(name, directory)?;

    let now = chrono::Utc::now().to_rfc3339();
    let mut project = crate::core::Project {
        name: name.to_string(),
        local_awaiting_confirmation: true,
        description: params
            .description
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string(),
        directory: directory.to_string(),
        agents: agents.clone(),
        created_at: now.clone(),
        updated_at: now,
        ..Default::default()
    };
    crate::core::prepare_new_project_keys(&mut project)?;
    let data = serde_json::to_string(&project)
        .map_err(|e| format!("Failed to serialise project: {}", e))?;
    // By the fresh `local_key`: the name may belong to another project too.
    let ident = crate::core::project_ident(&project).to_string();
    crate::core::save_project(&ident, &data)?;

    crate::activity::log(
        &ident,
        crate::activity::ActivityEvent::ProjectCreated,
        "Project created",
        name,
    );

    // Sync agent configs when agents were requested. Registration has already
    // succeeded at this point, so a sync failure is reported as a warning
    // instead of failing the whole call (mirrors the GUI's new-project flow,
    // where partial success beats a hard error).
    let mut report = format!(
        "Registered project '{}'.\nDirectory: {}\nlocal_key: {}\n",
        name, directory, ident
    );
    if !agents.is_empty() {
        report.push_str(&format!("Agents: {}\n", agents.join(", ")));
        match crate::sync::sync_project(&project) {
            Ok(files) => {
                report.push_str(&format!(
                    "Synced {} agent config file{} to the directory.\n",
                    files.len(),
                    if files.len() == 1 { "" } else { "s" }
                ));
            }
            Err(e) => {
                report.push_str(&format!(
                    "Warning: the initial agent-config sync failed: {}. The project is \
                     registered; call automatic_sync_project to retry.\n",
                    e
                ));
            }
        }
    } else {
        report.push_str(
            "No agent tools configured yet — add agents in the Automatic app, then call \
             automatic_sync_project to write their config files.\n",
        );
    }
    report.push_str(
        "Agents cannot read its contexts or project details until the user keeps it in the \
         Automatic app.",
    );

    Ok(report)
}

/// One peer in `automatic_get_related_projects`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelatedPeer {
    pub name: String,
    pub directory: String,
    /// Identifier to read the peer by: its `local_key`, or the stored value
    /// for a member no registered project claims.
    pub ident: String,
}

/// The project `ident` names, then the projects that share a group it
/// joined on this machine, each once. Peers that cannot take a new session
/// are left out: those with no folder, archived or read-only. These are the projects a session of `ident` may ask to
/// start a session in.
pub(crate) fn own_and_joined_projects(ident: &str) -> Result<Vec<RelatedPeer>, String> {
    let index = crate::core::ProjectKeyIndex::load()?;
    let this = index.resolve(ident).ok_or_else(|| format!("Project '{}' is not registered", ident))?;
    let mut found = vec![RelatedPeer {
        name: this.name.clone(),
        directory: this.directory.clone(),
        ident: crate::core::checkout_ident(this).to_string(),
    }];
    for group in joined_groups_or_refuse(&load_project(this)?)? {
        for peer in joined_peers(&index, &group, this) {
            let open = match index.resolve(&peer.ident).map(load_project).transpose()? {
                Some(project) => !crate::core::project_is_archived(&project)? && !crate::core::project_is_read_only(&project)?,
                None => false,
            };
            if open && !peer.directory.is_empty() && !found.iter().any(|p| p.ident == peer.ident) {
                found.push(peer);
            }
        }
    }
    Ok(found)
}

/// The peers a group's stored `members` name, leaving out `this` project
/// (every checkout of its `id`). A member `id` expands to every checkout of
/// that project, in the order `read_group` shows them. A legacy name only
/// one project has resolves to it. Any other member is returned as stored
/// with no folder, and [`joined_peers`] then leaves it out.
fn related_peers(
    index: &crate::core::ProjectKeyIndex,
    members: &[String],
    this: &crate::core::ProjectSummary,
) -> Vec<RelatedPeer> {
    let is_this = |s: &crate::core::ProjectSummary| {
        (!this.id.is_empty() && s.id == this.id)
            || (!this.local_key.is_empty() && s.local_key == this.local_key)
    };
    let mut peers = Vec::new();
    for member in members {
        let keys = index.member_keys(member);
        for key in keys {
            match index.summaries().iter().find(|s| crate::core::checkout_ident(s) == key)
                .or_else(|| index.resolve(&key))
            {
                Some(summary) if is_this(summary) => {}
                Some(summary) => peers.push(RelatedPeer {
                    name: summary.name.clone(),
                    directory: summary.directory.clone(),
                    ident: crate::core::checkout_ident(summary).to_string(),
                }),
                None => peers.push(RelatedPeer {
                    name: key.clone(),
                    directory: String::new(),
                    ident: key,
                }),
            }
        }
    }
    peers
}

/// The peers of `group` that joined it on this machine. A member `id` expands
/// to every checkout of that project, and a clone must not show as a peer. A
/// member no registered checkout claims has no join to read, so it is left out.
fn joined_peers(
    index: &crate::core::ProjectKeyIndex,
    group: &crate::core::ProjectGroup,
    this: &crate::core::ProjectSummary,
) -> Vec<RelatedPeer> {
    related_peers(index, &group.projects, this)
        .into_iter()
        .filter(|peer| {
            crate::core::read_project(&peer.ident)
                .ok()
                .and_then(|raw| serde_json::from_str::<crate::core::Project>(&raw).ok())
                .is_some_and(|p| {
                    p.local_confirmed_groups.contains(&group.name) && !p.local_awaiting_confirmation
                })
        })
        .collect()
}

// ── Reading scope ────────────────────────────────────────────────────────────

/// The refusal when no reading checkout is found. It names the folder, and does
/// not ask for it to be added, because it may be registered already: a client
/// can start the server elsewhere, or a repository can sit between.
fn no_reading_checkout(folder: Option<&std::path::Path>) -> String {
    let seen = folder.map_or_else(|| "an unknown folder".to_string(), |f| format!("'{}'", f.display()));
    format!(
        "This Automatic server runs in {}. It will not share contexts or project details \
         here: that folder must be inside a registered project with no other repository in \
         between, or, if it is inside no registered project, every root the client lists must \
         resolve to one project.",
        seen
    )
}

/// How long a client gets to answer `roots/list`. A tool call must not hang on
/// a client that never does.
const ROOTS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// The most roots a list may hold. Each one is canonicalised on every tool call.
const MAX_ROOTS: usize = 64;

type RootsFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<String>, String>> + Send>>;

/// Asks the connected client for its root URIs. An empty list means it declared
/// no `roots` capability.
type RootsSource = std::sync::Arc<dyn Fn() -> RootsFuture + Send + Sync>;

/// [`RootsSource`] over a connected client. rmcp's request timeout also sends
/// the client a cancel. `roots/list` is deprecated by SEP-2577 and errors on
/// protocol 2026-07-28 or later, which then reads as no reading checkout.
#[allow(deprecated)]
fn peer_roots(peer: rmcp::Peer<rmcp::RoleServer>, timeout: std::time::Duration) -> RootsSource {
    use rmcp::model::{ClientResult, ListRootsRequest, ServerRequest};
    std::sync::Arc::new(move || {
        let peer = peer.clone();
        Box::pin(async move {
            if !peer.peer_info().is_some_and(|info| info.capabilities.roots.is_some()) {
                return Ok(Vec::new());
            }
            let request = ServerRequest::ListRootsRequest(ListRootsRequest {
                method: Default::default(),
                extensions: Default::default(),
            });
            let options = rmcp::service::PeerRequestOptions::with_timeout(timeout);
            let handle = peer
                .send_request_with_option(request, options)
                .await
                .map_err(|e| e.to_string())?;
            match handle.await_response().await.map_err(|e| e.to_string())? {
                ClientResult::ListRootsResult(listed) => {
                    Ok(listed.roots.into_iter().map(|root| root.uri).collect())
                }
                _ => Err("the client answered roots/list with something else".to_string()),
            }
        })
    })
}

fn awaiting_confirmation(name: &str) -> String {
    format!(
        "An agent registered the project '{}', and the user has not kept it yet. Ask the user to \
         confirm it in the Automatic app.",
        name
    )
}

/// `target` with any checkout the user has not kept taken out. Every tool that
/// acts on a project comes through here, so a held project reaches nothing.
fn without_held_checkouts(
    target: crate::core::ProjectTarget,
) -> Result<crate::core::ProjectTarget, String> {
    use crate::core::ProjectTarget;
    match target {
        ProjectTarget::Checkout(summary) if summary.awaiting_confirmation => {
            Err(awaiting_confirmation(&summary.name))
        }
        ProjectTarget::Project { id, checkouts } => {
            let first = checkouts[0].name.clone();
            let mut kept: Vec<_> =
                checkouts.into_iter().filter(|s| !s.awaiting_confirmation).collect();
            match kept.len() {
                0 => Err(awaiting_confirmation(&first)),
                1 => Ok(ProjectTarget::Checkout(kept.remove(0))),
                _ => Ok(ProjectTarget::Project { id, checkouts: kept }),
            }
        }
        target => Ok(target),
    }
}

const SCRIPTS_OFF: &str = "The Scripts plugin is off, so this project's scripts are not listed. \
     Continue without them, and do not retry.";

const GROUPS_UNREADABLE: &str = "Automatic could not read its project groups, so it will not \
     share contexts or project details until they are repaired.";

/// The contexts offered to `project`. The cause goes to stderr only: it names
/// a group, and this folder may not be a member of it.
fn offered_contexts(
    project: &crate::core::Project,
) -> Result<Vec<crate::core::ProjectContextEntry>, String> {
    crate::core::project_context_entries(project).map_err(|e| {
        eprintln!("[automatic] mcp-serve: could not read project groups: {}", e);
        GROUPS_UNREADABLE.to_string()
    })
}

const LINK_REFUSED: &str = "That path cannot be linked to that context from this folder.";

/// Fields `automatic_read_project` leaves out. The pending lists hold only names
/// the library has, so a repository could commit guesses and learn what exists.
/// The decisions show what the user chose about names a repository asked for.
const CHECKOUT_DECISION_FIELDS: &[&str] = &[
    "pending_contexts",
    "pending_integrations",
    "pending_profiles",
    "local_confirmed_contexts",
    "local_confirmed_integrations",
    "local_ignored_integrations",
    "local_integration_accounts",
    "local_task_tracker",
    "local_ignored_contexts",
    "local_ignored_profiles",
    "pending_project_mcp_servers",
    "local_confirmed_project_servers_id",
    "local_ignored_project_servers_id",
];

/// `content` without [`CHECKOUT_DECISION_FIELDS`].
fn without_checkout_decisions(content: &str) -> Result<String, String> {
    let mut project: serde_json::Value =
        serde_json::from_str(content).map_err(|e| e.to_string())?;
    if let Some(map) = project.as_object_mut() {
        for field in CHECKOUT_DECISION_FIELDS {
            map.remove(*field);
        }
    }
    serde_json::to_string_pretty(&project).map_err(|e| e.to_string())
}

const GROUP_REFUSED: &str = "A group can only be changed from a project that joined it.";

/// Refuse to register a folder holding the server's working directory or a
/// client root, so that an agent cannot make its own folder a reading checkout.
/// A server that does not know its folder cannot tell, so it refuses too.
fn check_registrable(
    reading_folder: Option<&std::path::Path>,
    roots: &[std::path::PathBuf],
    directory: &str,
) -> Result<(), String> {
    let refused = || {
        format!(
            "'{}' holds the folder this server reads from. The user adds it in the Automatic app.",
            directory.trim()
        )
    };
    let folder = reading_folder.ok_or_else(refused)?;
    let requested = std::path::PathBuf::from(directory.trim());
    let requested = std::fs::canonicalize(&requested).unwrap_or(requested);
    if folder.starts_with(&requested) || roots.iter().any(|root| root.starts_with(&requested)) {
        return Err(refused());
    }
    Ok(())
}

/// What this server may read. It comes from the checkout containing the folder
/// the server runs in, or, when that folder is inside no registered project,
/// the one checkout every client root resolves to. A repository can commit any
/// `id` or `AUTOMATIC_PROJECT`, and an agent can pass any `project`, so neither
/// decides this.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ReadingScope {
    /// The folder the server runs in, for refusals.
    folder: Option<std::path::PathBuf>,
    /// The checkout reads are for. See [`ReadingScope`].
    checkout: Option<crate::core::ProjectSummary>,
    /// The groups `checkout` joined.
    groups: Vec<String>,
    /// Checkouts of the other projects in those groups that joined them too.
    peers: Vec<crate::core::ProjectSummary>,
    /// Context slugs offered to `checkout`.
    contexts: Vec<String>,
    /// The name of a project in this folder that the user has not kept yet.
    awaiting: Option<String>,
}

impl ReadingScope {
    fn own_checkout(&self) -> Result<&crate::core::ProjectSummary, String> {
        if let Some(name) = &self.awaiting {
            return Err(awaiting_confirmation(name));
        }
        self.checkout.as_ref().ok_or_else(|| no_reading_checkout(self.folder.as_deref()))
    }

    /// Whether this folder may change `group`. The refusal is the same for a
    /// group that does not exist.
    fn check_group(&self, group: &str) -> Result<(), String> {
        if self.groups.iter().any(|g| g == group) {
            return Ok(());
        }
        Err(GROUP_REFUSED.to_string())
    }

    /// The checkout `explicit` names among those this scope can see, or the
    /// reading checkout when it is omitted. The refusal lists nothing, so it
    /// cannot be used to find other projects.
    fn project(&self, explicit: Option<&str>) -> Result<&crate::core::ProjectSummary, String> {
        let own = self.own_checkout()?;
        let Some(ident) = explicit.map(str::trim).filter(|v| !v.is_empty()) else {
            return Ok(own);
        };
        std::iter::once(own)
            .chain(&self.peers)
            .find(|s| {
                s.local_key == ident
                    || (!s.id.is_empty() && s.id == ident)
                    || crate::core::same_project_name(&s.name, ident)
            })
            .ok_or_else(|| {
                format!(
                    "Project '{}' is not readable from this folder. A project can read itself \
                     and the projects in the groups it joined.",
                    ident
                )
            })
    }

    /// The reading checkout, refusing `explicit` when it names another one.
    fn own_project(&self, explicit: Option<&str>) -> Result<&crate::core::ProjectSummary, String> {
        let own = self.own_checkout()?;
        let named = self.project(explicit)?;
        if named == own {
            return Ok(own);
        }
        Err(format!("Only this folder's own project '{}' can be used here.", own.name))
    }

    /// The canonical form of `path`, when an agent may link it into `slug`.
    /// The folder must be inside this folder's own project, or a link would
    /// open any file on the machine to a later read. It is compared after
    /// canonicalising, so a symlink cannot leave. `slug` must be one this folder
    /// could attach. Every refusal reads the same.
    fn check_linkable(&self, slug: &str, path: &str, created: &[String]) -> Result<String, String> {
        let own = self.own_checkout()?;
        let target = self.check_attach(slug, created).ok().and_then(|()| {
            let target = std::fs::canonicalize(path.trim()).ok()?;
            let root = std::fs::canonicalize(&own.directory).ok()?;
            target.starts_with(&root).then(|| target.to_str().map(str::to_string))?
        });
        target.ok_or_else(|| LINK_REFUSED.to_string())
    }

    /// Whether `slug` is offered to this folder. The slug is compared exactly:
    /// a case-insensitive filesystem must not widen it.
    fn check_context(&self, slug: &str) -> Result<(), String> {
        self.own_checkout()?;
        if self.contexts.iter().any(|c| c == slug) {
            return Ok(());
        }
        Err(format!("Context '{}' is not attached to this project.", slug))
    }

    /// Whether this folder may attach `slug`: it can see it already, or this
    /// server created it. Otherwise an attach would open any context to a read.
    fn check_attach(&self, slug: &str, created: &[String]) -> Result<(), String> {
        self.own_checkout()?;
        if created.iter().any(|c| c == slug) {
            return Ok(());
        }
        self.check_context(slug).map_err(|_| {
            format!(
                "Context '{}' cannot be attached from this folder. Ask the user to attach it \
                 in the Automatic app.",
                slug
            )
        })
    }
}

/// Build the scope of `checkout`. No file in a repository can widen it: joins
/// live in the registry pointer.
fn reading_scope_of(
    checkout: Option<crate::core::ProjectSummary>,
    folder: Option<std::path::PathBuf>,
    index: &crate::core::ProjectKeyIndex,
) -> Result<ReadingScope, String> {
    let Some(checkout) = checkout else {
        return Ok(ReadingScope { folder, ..Default::default() });
    };
    let project = load_project(&checkout)?;
    if project.local_awaiting_confirmation {
        return Ok(ReadingScope { folder, awaiting: Some(checkout.name), ..Default::default() });
    }
    // First, so an unreadable group refuses before anything is shared.
    let contexts = offered_contexts(&project)?
        .into_iter()
        .map(|entry| entry.slug)
        .collect();
    let joined = joined_groups_or_refuse(&project)?;
    let mut peers = Vec::new();
    for group in &joined {
        for peer in joined_peers(index, group, &checkout) {
            let found = index.summaries().iter().find(|s| crate::core::checkout_ident(s) == peer.ident);
            if let Some(summary) = found {
                if !peers.contains(summary) {
                    peers.push(summary.clone());
                }
            }
        }
    }
    let groups = joined.into_iter().map(|group| group.name).collect();
    Ok(ReadingScope { folder, checkout: Some(checkout), groups, peers, contexts, awaiting: None })
}

/// The groups `project` joined, with an unreadable group logged and refused
/// in the same words as a context read, so its name stays out of the reply.
fn joined_groups_or_refuse(
    project: &crate::core::Project,
) -> Result<Vec<crate::core::ProjectGroup>, String> {
    crate::core::joined_groups(project).map_err(|e| {
        eprintln!("[automatic] mcp-serve: {}", e);
        GROUPS_UNREADABLE.to_string()
    })
}

// ── MCP Server Handler ──────────────────────────────────────────────────────

#[derive(Clone)]
pub struct AutomaticMcpServer {
    tool_router: ToolRouter<Self>,
    /// The project this `mcp-serve` process works for, resolved once at
    /// startup. Tools use it when the `project` argument is omitted.
    current_project: crate::core::CurrentProject,
    /// The folder this server runs in, which decides what it may read. See
    /// [`ReadingScope`].
    reading_folder: Option<std::path::PathBuf>,
    /// The connected client's roots, set at `initialize`. Shared across clones
    /// of this handler.
    client_roots: std::sync::Arc<std::sync::Mutex<Option<RootsSource>>>,
    roots_timeout: std::time::Duration,
    /// The slug and `created_at` of each context this server created, which
    /// it may attach. `created_at` tells it from a later context on that slug.
    created_contexts: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

/// How a tool's `project` argument becomes the project it acts on. The
/// registry is read on every call, so a project registered, renamed or
/// removed since startup is seen.
impl AutomaticMcpServer {
    /// What this server may read. The registry and the client's roots are read
    /// on every call, so nothing goes stale and `list_changed` needs no handling.
    async fn reading_scope(&self) -> Result<ReadingScope, String> {
        let index = crate::core::ProjectKeyIndex::load()
            .map_err(|e| format!("Failed to read the project registry: {}", e))?;
        let checkout = self.reading_checkout(index.summaries()).await;
        reading_scope_of(checkout, self.reading_folder.clone(), &index)
    }

    /// The reading checkout. Roots are asked for only when they could decide
    /// it. A failed or refused `roots/list` means there is none. Other tools'
    /// `current_project` does not come through here.
    async fn reading_checkout(
        &self,
        summaries: &[crate::core::ProjectSummary],
    ) -> Option<crate::core::ProjectSummary> {
        let folder = self.reading_folder.as_deref();
        if !crate::core::reading_needs_roots(folder, summaries) {
            return crate::core::reading_checkout_of(folder, summaries);
        }
        match self.client_root_paths().await {
            Ok(roots) => crate::core::reading_checkout_with_roots(folder, &roots, summaries),
            Err(e) => {
                eprintln!("[automatic] mcp-serve: could not use the client's roots: {}", e);
                None
            }
        }
    }

    /// The client's roots as canonical folders. Empty when no client is
    /// connected or it declared no `roots` capability. A list that is too long,
    /// or holds a root that names no local folder, is an error: it can grant
    /// nothing.
    async fn client_root_paths(&self) -> Result<Vec<std::path::PathBuf>, String> {
        let source = self.client_roots.lock().ok().and_then(|held| held.clone());
        let Some(source) = source else {
            return Ok(Vec::new());
        };
        let uris = source().await?;
        if uris.len() > MAX_ROOTS {
            return Err(format!("the client listed {} roots", uris.len()));
        }
        uris.iter()
            .map(|uri| {
                crate::core::file_root_path(uri).ok_or_else(|| format!("unusable root '{}'", uri))
            })
            .collect()
    }

    /// The roots a registration must not take. When roots cannot decide the
    /// reading checkout, none needs protecting.
    async fn roots_to_protect(&self) -> Result<Vec<std::path::PathBuf>, String> {
        let summaries = crate::core::get_project_summaries()
            .map_err(|e| format!("Failed to read the project registry: {}", e))?;
        if !crate::core::reading_needs_roots(self.reading_folder.as_deref(), &summaries) {
            return Ok(Vec::new());
        }
        self.client_root_paths().await
    }

    /// Refuse a group target this folder has not joined, before anything
    /// reveals whether the group exists.
    async fn check_group_target(&self, project: &Option<String>, group: &Option<String>) -> Result<(), String> {
        match (project, group) {
            (None, Some(group)) => self.reading_scope().await?.check_group(group),
            _ => Ok(()),
        }
    }

    /// The context `slug`, when this server's folder may read it.
    async fn readable_context(&self, slug: &str) -> Result<crate::core::Context, String> {
        self.reading_scope().await?.check_context(slug)?;
        crate::core::read_context(slug)
    }

    /// Refuse an agent's profile attach when the profile lists a context this
    /// folder cannot attach itself. An applied profile offers its contexts to
    /// agents, so the attach would otherwise open any context to a read. A
    /// missing profile passes here and is reported by the attach.
    async fn check_profile_contexts(&self, profile: &str) -> Result<(), String> {
        let Ok(profile) = crate::core::read_project_profile_parsed(profile) else {
            return Ok(());
        };
        if profile.contexts.is_empty() {
            return Ok(());
        }
        let scope = self.reading_scope().await?;
        let created = self.live_created_contexts();
        for slug in &profile.contexts {
            if scope.check_attach(slug, &created).is_err() {
                return Err(format!(
                    "Profile '{}' lists context '{}', which cannot be attached from this \
                     folder. Ask the user to attach the profile in the Automatic app.",
                    profile.name, slug
                ));
            }
        }
        Ok(())
    }

    /// The contexts this server created that still exist. No MCP tool deletes
    /// a context, but the app can, and the slug may then be used again.
    fn live_created_contexts(&self) -> Vec<String> {
        let Ok(mut created) = self.created_contexts.lock() else {
            return Vec::new();
        };
        created.retain(|(slug, created_at)| {
            crate::core::read_context(slug).is_ok_and(|context| context.created_at == *created_at)
        });
        created.iter().map(|(slug, _)| slug.clone()).collect()
    }

    /// Resolve `explicit`, or the current project when it is omitted.
    fn project_target(&self, explicit: Option<&str>) -> Result<crate::core::ProjectTarget, String> {
        let summaries = crate::core::get_project_summaries()
            .map_err(|e| format!("Failed to read the project registry: {}", e))?;
        let target = crate::core::resolve_project_target(explicit, &self.current_project, &summaries)?;
        without_held_checkouts(target)
    }

    /// For tools that read or write one checkout's configuration or folder.
    /// A project id with several checkouts is an error listing them.
    fn project_checkout(&self, explicit: Option<&str>) -> Result<crate::core::ProjectSummary, String> {
        self.project_target(explicit)?.into_checkout()
    }

    /// For tools that reach a per-project store keyed by `id` (memory).
    fn project_store_keys(
        &self,
        explicit: Option<&str>,
    ) -> Result<crate::core::ProjectStoreKeys, String> {
        Ok(self.project_target(explicit)?.store_keys())
    }

    /// As [`Self::project_store_keys`], and the project must have feature
    /// tracking on. For a project with several checkouts the setting is
    /// read from the first, as `project_store_keys` does for an `id`.
    fn feature_store_keys(
        &self,
        explicit: Option<&str>,
    ) -> Result<crate::core::ProjectStoreKeys, String> {
        let target = self.project_target(explicit)?;
        crate::plugins::build::require_feature_tracking(crate::core::checkout_ident(
            target.representative(),
        ))?;
        Ok(target.store_keys())
    }

    /// Resolve the `project` / `group` pair of a context attach or detach
    /// call, with a label for the result message. Neither given means the
    /// reading checkout.
    fn context_target(
        scope: &ReadingScope,
        params: &AttachContextParams,
    ) -> Result<(crate::core::ContextTarget, String), String> {
        match (&params.project, &params.group) {
            (Some(_), Some(_)) => Err("Give `project` or `group`, not both.".to_string()),
            (None, Some(group)) => {
                scope.check_group(group)?;
                require_known_group(group)?;
                Ok((
                    crate::core::ContextTarget::Group(group.clone()),
                    format!("group '{}'", group),
                ))
            }
            (project, None) => {
                let checkout = scope.own_project(project.as_deref())?;
                Ok((
                    crate::core::ContextTarget::Project(
                        crate::core::checkout_ident(checkout).to_string(),
                    ),
                    format!("project '{}'", checkout.name),
                ))
            }
        }
    }
}

#[tool_router]
impl AutomaticMcpServer {
    /// A server with no current project. Every tool that acts on a project
    /// then needs its `project` argument.
    pub fn new() -> Self {
        Self::with_current_project(crate::core::CurrentProject::None)
    }

    pub fn with_current_project(current_project: crate::core::CurrentProject) -> Self {
        Self {
            tool_router: Self::tool_router(),
            current_project,
            reading_folder: None,
            client_roots: Default::default(),
            roots_timeout: ROOTS_TIMEOUT,
            created_contexts: Default::default(),
        }
    }

    /// Set the folder that decides what this server may read.
    pub fn with_reading_folder(mut self, folder: Option<std::path::PathBuf>) -> Self {
        self.reading_folder = folder;
        self
    }

    // ── Read-only tools ──────────────────────────────────────────────────

    #[tool(
        name = "automatic_get_credential",
        description = "Retrieve an API key for a given LLM provider stored in Automatic. \
                       Only recognised provider IDs are accepted (e.g. anthropic, openai)."
    )]
    async fn get_credential(
        &self,
        params: Parameters<GetCredentialParams>,
    ) -> Result<CallToolResult, McpError> {
        let provider = &params.0.provider;
        if let Err(e) = crate::core::agents::check_credential_provider(provider) {
            return Ok(tool_error(e));
        }
        match crate::core::get_api_key(provider) {
            Ok(key) => Ok(tool_success(key)),
            Err(e) => Ok(tool_error(format!(
                "Failed to retrieve credential for '{}': {}",
                provider, e
            ))),
        }
    }

    #[tool(
        name = "automatic_list_skills",
        description = "List all available skill names from the Automatic skill registry"
    )]
    async fn list_skills(&self) -> Result<CallToolResult, McpError> {
        match crate::core::list_skills() {
            Ok(skills) => {
                let json =
                    serde_json::to_string_pretty(&skills).unwrap_or_else(|_| "[]".to_string());
                Ok(tool_success(json))
            }
            Err(e) => Ok(tool_error(format!("Failed to list skills: {}", e))),
        }
    }

    #[tool(
        name = "automatic_read_skill",
        description = "Read the content of a specific skill. Project-local skills (skills \
                       that exist only within a project directory, not in the global registry) \
                       of the current project, or of `project` when given, are checked first; \
                       the global registry is used as a fallback."
    )]
    async fn read_skill(
        &self,
        params: Parameters<ReadSkillParams>,
    ) -> Result<CallToolResult, McpError> {
        let name = &params.0.name;

        // Try the project's own custom skills first: the explicit `project`,
        // else the current project. Their content lives inline in the
        // project JSON, so no disk read is needed. An explicit project that
        // does not resolve is an error; no project at all means the global
        // registry only.
        let target = match (&params.0.project, &self.current_project) {
            (None, crate::core::CurrentProject::None) => None,
            (explicit, _) => match self.project_target(explicit.as_deref()) {
                Ok(target) => Some(target),
                Err(e) => return Ok(tool_error(e)),
            },
        };
        if let Some(target) = target {
            let project = match load_project(target.representative()) {
                Ok(project) => project,
                Err(e) => return Ok(tool_error(e)),
            };
            if let Some(custom) = project
                .custom_skills
                .as_ref()
                .and_then(|skills| skills.iter().find(|s| s.name == *name))
            {
                return Ok(tool_success(custom.content.clone()));
            }
        }

        // Fall back to the global registry.
        match crate::core::read_skill(name) {
            Ok(content) => Ok(tool_success(content)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read skill '{}': {}",
                name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_list_mcp_servers",
        description = "List the MCP server configurations in the Automatic library that this \
                       project can use: every global server, plus the servers limited to this \
                       project once the user accepted them for this checkout. Servers limited \
                       to another project are not listed. Values set in `env` and `headers`, and \
                       OAuth client secrets, are replaced by {\"hidden_by_automatic\": true}. Names, \
                       ${NAME} references and empty values, which are read from the environment, \
                       are shown. Automatic adds the hidden values when the agent starts the server."
    )]
    async fn list_mcp_servers(&self) -> Result<CallToolResult, McpError> {
        // An unknown or unconfirmed checkout sees global servers only, and so
        // does one that has not accepted its id's project servers: the
        // committed id can be copied from another project.
        let project_id = match self.reading_scope().await {
            // A checkout with no key could only be found by name, which
            // another checkout may share, so it counts as not accepted.
            Ok(scope) => scope
                .own_checkout()
                .ok()
                .filter(|checkout| !checkout.local_key.is_empty())
                .and_then(|checkout| {
                    crate::core::checkout_accepted_mcp_scope_id(&checkout.local_key).ok().flatten()
                }),
            Err(_) => None,
        };
        match crate::core::list_visible_mcp_server_configs(project_id.as_deref()) {
            Ok(names) => {
                // Build a full config object with all server details
                let mut servers = serde_json::Map::new();
                for name in &names {
                    if let Ok(raw) = crate::core::read_mcp_server_config(name) {
                        if let Ok(config) = serde_json::from_str::<serde_json::Value>(&raw) {
                            servers.insert(name.clone(), crate::core::mcp_value_fields::with_values_hidden(config));
                        }
                    }
                }
                let result = serde_json::json!({ "mcpServers": servers });
                Ok(tool_success(
                    serde_json::to_string_pretty(&result).unwrap_or_else(|_| "{}".to_string()),
                ))
            }
            Err(e) => Ok(tool_error(format!("Failed to list MCP servers: {}", e))),
        }
    }

    // ── Project tools ────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_projects",
        description = "List the project this folder belongs to and the projects in the \
                       groups it joined. An unregistered folder lists nothing. Each entry has \
                       `name`, `local_key` (one checkout on this machine), `id` (the project, \
                       shared by every checkout of it), `directory`, and `current`. `current` \
                       is true for the project this agent is working in, which tools use when \
                       `project` is omitted. A project archived on this machine also has \
                       `archived: true`; Automatic does not sync it, but it can still be read. \
                       Any of `local_key`, `id` or `name` can be passed as `project`."
    )]
    async fn list_projects(&self) -> Result<CallToolResult, McpError> {
        match self.reading_scope().await {
            Ok(ReadingScope { awaiting: Some(name), .. }) => {
                Ok(tool_error(awaiting_confirmation(&name)))
            }
            Ok(scope) => {
                let readable: Vec<_> =
                    scope.checkout.iter().chain(&scope.peers).cloned().collect();
                Ok(tool_json(&project_list_rows(&readable, &self.current_project)))
            }
            Err(e) => Ok(tool_error(format!("Failed to list projects: {}", e))),
        }
    }

    #[tool(
        name = "automatic_read_project",
        description = "Read the full configuration for a project (skills, MCP servers, agents, \
                       directory, description). Omit `name` to read this folder's project. \
                       Only that project and the projects in the groups it joined can be read. \
                       `disabled_mcp_servers` lists the attached MCP servers that are \
                       switched off and left out of the agent config files; the field is \
                       absent when none are. \
                       `profiles` lists the attached profiles and \
                       `profile_contributions` records which entries each profile provides, \
                       including entries the project had before the profile was attached; \
                       those entries are owned by the profile and are re-attached on the \
                       next save if removed directly. `contexts` lists attached context \
                       slugs; the `contexts` of a profile's contribution are the slugs that \
                       profile provides, and `group_context_contributions` records which of \
                       them each project group provides. `group_profile_contributions` records which \
                       entries in `profiles` each project group provides; those can only be \
                       detached from the group. `integrations` lists the attached \
                       integrations by id and `integration_contributions` records the entries \
                       each one provides, which it owns in the same way."
    )]
    async fn read_project(
        &self,
        params: Parameters<ReadProjectParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        let checkout = match scope.project(params.0.name.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::core::read_project(crate::core::checkout_ident(checkout))
            .and_then(|content| without_checkout_decisions(&content))
        {
            Ok(content) => Ok(tool_success(content)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read project '{}': {}",
                checkout.name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_register_project",
        description = "Register a new project in Automatic. Agents cannot read its contexts or \
                       project details until the user keeps it in the Automatic app. Requires a project name and \
                       an absolute path to an existing directory on disk. Optionally provide a \
                       description and a list of agent tool ids (e.g. claude, cursor, codex) — \
                       when agents are given, their configuration files are synced into the \
                       directory immediately. Another project may share the name. Fails when \
                       the directory is already registered to another project, or the directory \
                       holds an unregistered Automatic config."
    )]
    async fn register_project(
        &self,
        params: Parameters<RegisterProjectParams>,
    ) -> Result<CallToolResult, McpError> {
        let protected = self.roots_to_protect().await.and_then(|roots| {
            check_registrable(self.reading_folder.as_deref(), &roots, &params.0.directory)
        });
        if let Err(e) = protected {
            return Ok(tool_error(e));
        }
        match register_project_impl(&params.0) {
            Ok(report) => Ok(tool_success(report)),
            Err(e) => Ok(tool_error(format!("Failed to register project: {}", e))),
        }
    }

    #[tool(
        name = "automatic_get_related_projects",
        description = "Return the projects related to this folder's project through the \
                       Project Groups it joined, listing the peers that joined them too, \
                       including each peer's name, description, directory, and relative path \
                       from this project's directory. `project` can only name this folder's \
                       own project. Use this to discover sibling projects you can explore or \
                       reference."
    )]
    async fn get_related_projects(
        &self,
        params: Parameters<GetRelatedProjectsParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        let this = match scope.own_project(params.0.project.as_deref()) {
            Ok(checkout) => checkout.clone(),
            Err(e) => return Ok(tool_error(e)),
        };
        let this_dir = this.directory.as_str();

        let project = match load_project(&this) {
            Ok(project) => project,
            Err(e) => return Ok(tool_error(e)),
        };
        // Only groups joined on this machine: a repository chooses its `id`.
        let groups = match joined_groups_or_refuse(&project) {
            Ok(groups) => groups,
            Err(e) => return Ok(tool_error(e)),
        };

        if groups.is_empty() {
            return Ok(tool_success(
                "This checkout has joined no groups, so it has no related projects.",
            ));
        }
        let index = match crate::core::ProjectKeyIndex::load() {
            Ok(index) => index,
            Err(e) => return Ok(tool_error(format!("Failed to read the project registry: {}", e))),
        };

        // Collect unique peer checkouts across all groups, avoiding duplicates.
        let mut seen = std::collections::HashSet::new();
        let mut output = String::new();

        output.push_str("## Related Projects\n");
        output.push_str("The following projects are related to this one. They are provided for context — explore or reference them when relevant to the current task.\n\n");

        for group in &groups {
            output.push_str(&format!("### {}\n", group.name));
            if !group.description.trim().is_empty() {
                output.push_str(group.description.trim());
                output.push('\n');
            }

            let peers = joined_peers(&index, group, &this);
            if peers.is_empty() {
                output.push_str("No other projects in this group yet.\n");
            } else {
                for peer in peers {
                    if !seen.insert(peer.ident.clone()) {
                        continue; // already included from another group
                    }
                    let peer_desc = crate::core::read_project(&peer.ident)
                        .ok()
                        .and_then(|raw| serde_json::from_str::<crate::core::Project>(&raw).ok())
                        .map(|p| p.description)
                        .unwrap_or_default();
                    let rel_path = crate::core::compute_relative_path(this_dir, &peer.directory);

                    // Every peer lists its folder, so peers that share a name
                    // stay distinguishable.
                    let mut entry = format!("**{}**", peer.name);
                    if !peer_desc.trim().is_empty() {
                        entry.push_str(&format!(": {}", peer_desc.trim()));
                    }
                    if !rel_path.is_empty() {
                        entry.push_str(&format!("\nLocation: `{}`", rel_path));
                    }
                    if !peer.directory.is_empty() {
                        entry.push_str(&format!("\nAbsolute path: `{}`", peer.directory));
                    }
                    output.push_str(&entry);
                    output.push('\n');
                }
            }
            output.push('\n');
        }

        Ok(tool_success(output))
    }

    // ── Rules tools ──────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_rules",
        description = "List every rule in the Automatic library. Returns an \
                       array of objects with `id` (machine name), `name` \
                       (display name), and optional `plugin_id` for \
                       plugin-provided rules that cannot be deleted."
    )]
    async fn list_rules(&self) -> Result<CallToolResult, McpError> {
        match crate::core::list_rules() {
            Ok(rules) => {
                let json =
                    serde_json::to_string_pretty(&rules).unwrap_or_else(|_| "[]".to_string());
                Ok(tool_success(json))
            }
            Err(e) => Ok(tool_error(format!("Failed to list rules: {}", e))),
        }
    }

    #[tool(
        name = "automatic_read_rule",
        description = "Read a rule by machine name. Returns the full rule \
                       JSON (`name`, `content`, optional `plugin_id`)."
    )]
    async fn read_rule(
        &self,
        params: Parameters<ReadRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        match crate::core::read_rule(&params.0.machine_name) {
            Ok(content) => Ok(tool_success(content)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read rule '{}': {}",
                params.0.machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_create_rule",
        description = "Create a new rule in the Automatic library. Fails if a \
                       rule with the same machine name already exists — use \
                       `automatic_update_rule` to modify an existing rule. \
                       Machine name must be lowercase letters, digits, and \
                       hyphens only, starting with a letter."
    )]
    async fn create_rule(
        &self,
        params: Parameters<CreateRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        if crate::core::read_rule(machine_name).is_ok() {
            return Ok(tool_error(format!(
                "Rule '{}' already exists. Use automatic_update_rule to modify it.",
                machine_name
            )));
        }

        match crate::core::user_writes::save_rule(machine_name, &params.0.name, &params.0.content) {
            Ok(()) => Ok(tool_success(format!("Created rule '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to create rule '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_update_rule",
        description = "Update an existing rule's display name and/or content. \
                       Fails if the rule does not exist, is bundled with \
                       Automatic, or is provided by a plugin. Omit a field to leave it unchanged; at least \
                       one of `name` or `content` must be provided."
    )]
    async fn update_rule(
        &self,
        params: Parameters<UpdateRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        if params.0.name.is_none() && params.0.content.is_none() {
            return Ok(tool_error(
                "Provide at least one of `name` or `content` to update.".to_string(),
            ));
        }

        // Load the existing rule so unspecified fields are preserved and we
        // can refuse plugin-owned rules with a clear message.
        let existing_raw = match crate::core::read_rule(machine_name) {
            Ok(raw) => raw,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Cannot update rule '{}': {}",
                    machine_name, e
                )));
            }
        };
        let existing: crate::core::Rule = match serde_json::from_str(&existing_raw) {
            Ok(rule) => rule,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse existing rule '{}': {}",
                    machine_name, e
                )));
            }
        };

        if existing.plugin_id.is_some() {
            return Ok(tool_error(format!(
                "Cannot update rule '{}' — it is provided by a plugin.",
                machine_name
            )));
        }
        // A library upgrade rewrites bundled rules, so an edit would be lost.
        if crate::core::is_bundled_rule(machine_name) {
            return Ok(tool_error(format!(
                "Cannot update rule '{}' — it is bundled with Automatic. \
                 Create a rule with a new name instead.",
                machine_name
            )));
        }

        let new_name = params.0.name.as_deref().unwrap_or(&existing.name);
        let new_content = params.0.content.as_deref().unwrap_or(&existing.content);

        match crate::core::user_writes::save_rule(machine_name, new_name, new_content) {
            Ok(()) => Ok(tool_success(format!("Updated rule '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to update rule '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_delete_rule",
        description = "Delete a rule from the Automatic library. Mandatory \
                       rules (e.g. `automatic-service`) and plugin-provided \
                       rules cannot be deleted. Note that this removes the \
                       rule from the library but does not detach it from any \
                       project — projects referencing the deleted rule will \
                       silently skip it on next sync."
    )]
    async fn delete_rule(
        &self,
        params: Parameters<DeleteRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;
        match crate::core::user_writes::delete_rule(machine_name) {
            Ok(()) => Ok(tool_success(format!("Deleted rule '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to delete rule '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_attach_rule",
        description = "Attach a rule to a project's instruction file so the \
                       rule's content is injected on next sync. Idempotent — \
                       attaching an already-attached rule reports success. \
                       Does not trigger a sync; call automatic_sync_project \
                       afterwards to write changes to disk."
    )]
    async fn attach_rule(
        &self,
        params: Parameters<AttachRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_ident = crate::core::checkout_ident(&checkout);
        let project_name = &checkout.name;
        if crate::core::read_rule(machine_name).is_err() {
            return Ok(tool_error(format!(
                "Rule '{}' does not exist in the library. Call \
                 automatic_list_rules to see available rules.",
                machine_name
            )));
        }

        let project_json = match crate::core::read_project(project_ident) {
            Ok(j) => j,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to read project '{}': {}",
                    project_name, e
                )));
            }
        };
        let mut project: crate::core::Project = match serde_json::from_str(&project_json) {
            Ok(p) => p,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse project '{}': {}",
                    project_name, e
                )));
            }
        };

        let key = match resolve_file_rules_key(&project, params.0.file.as_deref()) {
            Ok(k) => k,
            Err(e) => return Ok(tool_error(e)),
        };

        let entries = project.file_rules.entry(key.clone()).or_default();
        if entries.iter().any(|r| r == machine_name) {
            return Ok(tool_success(format!(
                "Rule '{}' is already attached to project '{}' under '{}'.",
                machine_name, project_name, key
            )));
        }
        entries.push(machine_name.to_string());

        let new_json = match serde_json::to_string(&project) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to serialise project '{}': {}",
                    project_name, e
                )));
            }
        };
        match crate::core::save_project(project_ident, &new_json) {
            Ok(()) => Ok(tool_success(format!(
                "Attached rule '{}' to project '{}' under '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                machine_name, project_name, key
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to save project '{}': {}",
                project_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_detach_rule",
        description = "Detach a rule from a project's instruction file. \
                       Mandatory rules (e.g. `automatic-service`) cannot be \
                       detached. Idempotent — detaching a rule that is not \
                       attached reports success. Does not trigger a sync. \
                       A rule provided by an attached profile is re-attached \
                       on the project's next save; detach the profile with \
                       automatic_detach_profile instead."
    )]
    async fn detach_rule(
        &self,
        params: Parameters<DetachRuleParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_ident = crate::core::checkout_ident(&checkout);
        let project_name = &checkout.name;
        if crate::core::is_mandatory_rule(machine_name) {
            return Ok(tool_error(format!(
                "Cannot detach rule '{}' — it is required by Automatic and \
                 is re-added automatically on save.",
                machine_name
            )));
        }

        let project_json = match crate::core::read_project(project_ident) {
            Ok(j) => j,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to read project '{}': {}",
                    project_name, e
                )));
            }
        };
        let mut project: crate::core::Project = match serde_json::from_str(&project_json) {
            Ok(p) => p,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse project '{}': {}",
                    project_name, e
                )));
            }
        };

        let key = match resolve_file_rules_key(&project, params.0.file.as_deref()) {
            Ok(k) => k,
            Err(e) => return Ok(tool_error(e)),
        };

        let removed = match project.file_rules.get_mut(&key) {
            Some(entries) => {
                let before = entries.len();
                entries.retain(|r| r != machine_name);
                before != entries.len()
            }
            None => false,
        };

        if !removed {
            return Ok(tool_success(format!(
                "Rule '{}' was not attached to project '{}' under '{}'.",
                machine_name, project_name, key
            )));
        }

        let new_json = match serde_json::to_string(&project) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to serialise project '{}': {}",
                    project_name, e
                )));
            }
        };
        match crate::core::save_project(project_ident, &new_json) {
            Ok(()) => Ok(tool_success(format!(
                "Detached rule '{}' from project '{}' under '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                machine_name, project_name, key
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to save project '{}': {}",
                project_name, e
            ))),
        }
    }

    // ── Hooks tools ──────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_hooks",
        description = "List every hook in the Automatic library. Returns an \
                       array of objects with `id` (machine name), `name`, \
                       `agent`, `event`, and optional `plugin_id`."
    )]
    async fn list_hooks(&self) -> Result<CallToolResult, McpError> {
        match crate::core::list_hooks() {
            Ok(hooks) => {
                let json =
                    serde_json::to_string_pretty(&hooks).unwrap_or_else(|_| "[]".to_string());
                Ok(tool_success(json))
            }
            Err(e) => Ok(tool_error(format!("Failed to list hooks: {}", e))),
        }
    }

    #[tool(
        name = "automatic_read_hook",
        description = "Read a hook by machine name. Returns the full hook \
                       JSON (`name`, `agent`, `event`, `matcher`, `handler`, \
                       `timeout_sec`, optional `plugin_id`)."
    )]
    async fn read_hook(
        &self,
        params: Parameters<ReadHookParams>,
    ) -> Result<CallToolResult, McpError> {
        match crate::core::read_hook(&params.0.machine_name) {
            Ok(content) => Ok(tool_success(content)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read hook '{}': {}",
                params.0.machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_create_hook",
        description = "Create a new hook in the Automatic library. Fails if a \
                       hook with the same machine name already exists — use \
                       `automatic_update_hook` to modify an existing hook. \
                       The handler payload follows the HookHandler shape: \
                       `{\"kind\":\"command\",\"command\":\"...\"}` or \
                       `{\"kind\":\"script\",\"interpreter\":\"bash\",\"script\":\"...\"}`."
    )]
    async fn create_hook(
        &self,
        params: Parameters<CreateHookParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        if crate::core::read_hook(machine_name).is_ok() {
            return Ok(tool_error(format!(
                "Hook '{}' already exists. Use automatic_update_hook to modify it.",
                machine_name
            )));
        }

        let handler: crate::core::HookHandler =
            match serde_json::from_value(params.0.handler.clone()) {
                Ok(h) => h,
                Err(e) => {
                    return Ok(tool_error(format!(
                        "Invalid handler payload for hook '{}': {}",
                        machine_name, e
                    )))
                }
            };

        match crate::core::save_hook(
            machine_name,
            &params.0.name,
            &params.0.agent,
            &params.0.event,
            params.0.matcher.as_deref(),
            handler,
            params.0.timeout_sec,
        ) {
            Ok(()) => Ok(tool_success(format!("Created hook '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to create hook '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_update_hook",
        description = "Update an existing hook. Fails if the hook does not \
                       exist or is provided by a plugin. Pass only the fields \
                       you want to change."
    )]
    async fn update_hook(
        &self,
        params: Parameters<UpdateHookParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        let existing_raw = match crate::core::read_hook(machine_name) {
            Ok(raw) => raw,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Cannot update hook '{}': {}",
                    machine_name, e
                )));
            }
        };
        let existing: crate::core::Hook = match serde_json::from_str(&existing_raw) {
            Ok(h) => h,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse existing hook '{}': {}",
                    machine_name, e
                )));
            }
        };

        if existing.plugin_id.is_some() {
            return Ok(tool_error(format!(
                "Cannot update hook '{}' — it is provided by a plugin.",
                machine_name
            )));
        }

        let new_name = params.0.name.as_deref().unwrap_or(&existing.name);
        let new_agent = params.0.agent.as_deref().unwrap_or(&existing.agent);
        let new_event = params.0.event.as_deref().unwrap_or(&existing.event);

        // `matcher` and `timeout_sec` are JSON values so callers can pass
        // `null` to clear them. Omitted fields keep the existing value.
        let new_matcher: Option<String> = match params.0.matcher {
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) => Some(s),
            Some(other) => {
                return Ok(tool_error(format!(
                    "Invalid matcher payload for hook '{}': expected string or null, got {}",
                    machine_name, other
                )));
            }
            None => existing.matcher.clone(),
        };

        let new_timeout: Option<u32> = match params.0.timeout_sec {
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::Number(n)) => match n.as_u64() {
                Some(v) if v <= u32::MAX as u64 => Some(v as u32),
                _ => {
                    return Ok(tool_error(format!(
                        "Invalid timeout_sec for hook '{}': must be a u32",
                        machine_name
                    )));
                }
            },
            Some(other) => {
                return Ok(tool_error(format!(
                    "Invalid timeout_sec for hook '{}': expected number or null, got {}",
                    machine_name, other
                )));
            }
            None => existing.timeout_sec,
        };

        let new_handler: crate::core::HookHandler = match params.0.handler {
            Some(val) => match serde_json::from_value(val) {
                Ok(h) => h,
                Err(e) => {
                    return Ok(tool_error(format!(
                        "Invalid handler payload for hook '{}': {}",
                        machine_name, e
                    )));
                }
            },
            None => existing.handler.clone(),
        };

        match crate::core::save_hook(
            machine_name,
            new_name,
            new_agent,
            new_event,
            new_matcher.as_deref(),
            new_handler,
            new_timeout,
        ) {
            Ok(()) => Ok(tool_success(format!("Updated hook '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to update hook '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_delete_hook",
        description = "Delete a hook from the Automatic library. Plugin-provided \
                       hooks cannot be deleted. Note that this removes the \
                       hook from the library but does not detach it from any \
                       project — projects referencing the deleted hook will \
                       silently skip it on next sync."
    )]
    async fn delete_hook(
        &self,
        params: Parameters<DeleteHookParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;
        match crate::core::delete_hook(machine_name) {
            Ok(()) => Ok(tool_success(format!("Deleted hook '{}'.", machine_name))),
            Err(e) => Ok(tool_error(format!(
                "Failed to delete hook '{}': {}",
                machine_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_attach_hook",
        description = "Attach a hook to a project. The hook's target agent is \
                       inferred from its library record. Idempotent. Does not \
                       trigger a sync — call automatic_sync_project to write \
                       the change to disk."
    )]
    async fn attach_hook(
        &self,
        params: Parameters<AttachHookParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_ident = crate::core::checkout_ident(&checkout);
        let project_name = &checkout.name;
        if crate::core::read_hook(machine_name).is_err() {
            return Ok(tool_error(format!(
                "Hook '{}' does not exist in the library. Call \
                 automatic_list_hooks to see available hooks.",
                machine_name
            )));
        }

        let project_json = match crate::core::read_project(project_ident) {
            Ok(j) => j,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to read project '{}': {}",
                    project_name, e
                )));
            }
        };
        let mut project: crate::core::Project = match serde_json::from_str(&project_json) {
            Ok(p) => p,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse project '{}': {}",
                    project_name, e
                )));
            }
        };

        if project.hooks.iter().any(|h| h == machine_name) {
            return Ok(tool_success(format!(
                "Hook '{}' is already attached to project '{}'.",
                machine_name, project_name
            )));
        }
        project.hooks.push(machine_name.to_string());

        let new_json = match serde_json::to_string(&project) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to serialise project '{}': {}",
                    project_name, e
                )));
            }
        };
        match crate::core::save_project(project_ident, &new_json) {
            Ok(()) => Ok(tool_success(format!(
                "Attached hook '{}' to project '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                machine_name, project_name
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to save project '{}': {}",
                project_name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_detach_hook",
        description = "Detach a hook from a project. Idempotent. Does not \
                       trigger a sync. A hook provided by an attached profile \
                       is re-attached on the project's next save; detach the \
                       profile with automatic_detach_profile instead."
    )]
    async fn detach_hook(
        &self,
        params: Parameters<DetachHookParams>,
    ) -> Result<CallToolResult, McpError> {
        let machine_name = &params.0.machine_name;

        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_ident = crate::core::checkout_ident(&checkout);
        let project_name = &checkout.name;

        let project_json = match crate::core::read_project(project_ident) {
            Ok(j) => j,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to read project '{}': {}",
                    project_name, e
                )));
            }
        };
        let mut project: crate::core::Project = match serde_json::from_str(&project_json) {
            Ok(p) => p,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to parse project '{}': {}",
                    project_name, e
                )));
            }
        };

        let before = project.hooks.len();
        project.hooks.retain(|h| h != machine_name);
        if project.hooks.len() == before {
            return Ok(tool_success(format!(
                "Hook '{}' was not attached to project '{}'.",
                machine_name, project_name
            )));
        }

        let new_json = match serde_json::to_string(&project) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to serialise project '{}': {}",
                    project_name, e
                )));
            }
        };
        match crate::core::save_project(project_ident, &new_json) {
            Ok(()) => Ok(tool_success(format!(
                "Detached hook '{}' from project '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                machine_name, project_name
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to save project '{}': {}",
                project_name, e
            ))),
        }
    }

    // ── Profile tools ────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_profiles",
        description = "List every profile in the Automatic library. A profile \
                       is a live bundle of library references (skills, MCP \
                       servers, providers, agents, sub-agents, commands, hooks, \
                       rules) that keeps every attached project in step. \
                       Returns an array of objects with `name` and \
                       `description`; call automatic_read_profile for contents."
    )]
    async fn list_profiles(&self) -> Result<CallToolResult, McpError> {
        let names = match crate::core::list_project_profiles() {
            Ok(names) => names,
            Err(e) => {
                return Ok(tool_error(format!("Failed to list profiles: {}", e)));
            }
        };
        let entries: Vec<serde_json::Value> = names
            .iter()
            .filter_map(|name| crate::core::read_project_profile_parsed(name).ok())
            .map(|profile| {
                serde_json::json!({
                    "name": profile.name,
                    "description": profile.description,
                })
            })
            .collect();
        let json = serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string());
        Ok(tool_success(json))
    }

    #[tool(
        name = "automatic_read_profile",
        description = "Read a profile by name. Returns the full profile JSON \
                       (`name`, `description`, `skills`, `mcp_servers`, \
                       `providers`, `agents`, `user_agents`, `user_commands`, \
                       `hooks`, `rules`)."
    )]
    async fn read_profile(
        &self,
        params: Parameters<ReadProfileParams>,
    ) -> Result<CallToolResult, McpError> {
        match crate::core::read_project_profile(&params.0.name) {
            Ok(content) => Ok(tool_success(content)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read profile '{}': {}",
                params.0.name, e
            ))),
        }
    }

    #[tool(
        name = "automatic_attach_profile",
        description = "Attach a profile to a project. Every skill, MCP server, \
                       provider, agent, sub-agent, command, hook, rule and \
                       context the profile lists is recorded as the profile's \
                       contribution, \
                       so later edits to the profile keep the project in step. \
                       Missing entries are added; entries the project already \
                       had are adopted by the profile. Idempotent. Give \
                       `project`, `group`, or neither for the current project. \
                       Attaching to a project does not trigger a sync — call \
                       automatic_sync_project to write the change to disk. \
                       Attaching to a group gives the profile to every member \
                       project and syncs each one that changed; only the \
                       group can remove it again. `group` must be one this \
                       folder's project joined. Refused when the profile lists \
                       a context this folder cannot read yet; the user attaches \
                       such a profile in the Automatic app."
    )]
    async fn attach_profile(
        &self,
        params: Parameters<AttachProfileParams>,
    ) -> Result<CallToolResult, McpError> {
        let profile_name = &params.0.profile;

        if let Err(e) = self.check_group_target(&params.0.project, &params.0.group).await {
            return Ok(tool_error(e));
        }
        if let Err(e) = self.check_profile_contexts(profile_name).await {
            return Ok(tool_error(e));
        }
        match profile_group_target(&params.0.project, &params.0.group) {
            Ok(Some(group)) => return Ok(attach_profile_to_group_result(group, profile_name)),
            Ok(None) => {}
            Err(e) => return Ok(tool_error(e)),
        }

        let checkout = match self
            .reading_scope()
            .await
            .and_then(|scope| scope.own_project(params.0.project.as_deref()).cloned())
        {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_name = &checkout.name;
        if crate::core::read_project_profile_parsed(profile_name).is_err() {
            return Ok(tool_error(format!(
                "Profile '{}' does not exist in the library. Call \
                 automatic_list_profiles to see available profiles.",
                profile_name
            )));
        }

        let mut project = match load_project(&checkout) {
            Ok(p) => p,
            Err(e) => return Ok(tool_error(e)),
        };

        let pending = project.pending_profiles.iter().any(|p| p == profile_name);
        if project.profiles.iter().any(|p| p == profile_name) && !pending {
            return Ok(tool_success(format!(
                "Profile '{}' is already attached to project '{}'.",
                profile_name, project_name
            )));
        }
        let groups = match crate::core::groups_listing(crate::core::checkout_ident(&checkout)) {
            Ok(groups) => groups,
            Err(e) => return Ok(tool_error(e)),
        };
        // Group profiles first: they decide which profiles are attached.
        crate::core::reconcile_group_profiles(&mut project, &groups);
        if !project.profiles.iter().any(|p| p == profile_name) {
            project.profiles.push(profile_name.to_string());
        }
        crate::core::accept_profile(&mut project, profile_name);
        crate::core::reconcile_project_profiles(&mut project);

        // Saved first, so a failure leaves the name pending.
        match persist_project(&checkout, &project).and_then(|()| {
            crate::core::confirm_project_profile(
                crate::core::checkout_ident(&checkout),
                profile_name,
            )
        }) {
            Ok(()) => Ok(tool_success(format!(
                "Attached profile '{}' to project '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                profile_name, project_name
            ))),
            Err(e) => Ok(tool_error(e)),
        }
    }

    #[tool(
        name = "automatic_detach_profile",
        description = "Detach a profile from a project. Removes every entry \
                       the profile provides, including entries the project had \
                       before it was attached; entries no attached profile \
                       lists stay. Idempotent. Give `project`, `group`, or \
                       neither for the current project. A profile a group \
                       provides cannot be detached from a member project; \
                       detach it from the group instead. Detaching from a \
                       project does not trigger a sync — call \
                       automatic_sync_project to write the change to disk. \
                       Detaching from a group removes the profile from every \
                       member project no other group provides it to, and \
                       syncs each one that changed. `group` must be one this \
                       folder's project joined."
    )]
    async fn detach_profile(
        &self,
        params: Parameters<DetachProfileParams>,
    ) -> Result<CallToolResult, McpError> {
        let profile_name = &params.0.profile;

        if let Err(e) = self.check_group_target(&params.0.project, &params.0.group).await {
            return Ok(tool_error(e));
        }
        match profile_group_target(&params.0.project, &params.0.group) {
            Ok(Some(group)) => return Ok(detach_profile_from_group_result(group, profile_name)),
            Ok(None) => {}
            Err(e) => return Ok(tool_error(e)),
        }

        let checkout = match self
            .reading_scope()
            .await
            .and_then(|scope| scope.own_project(params.0.project.as_deref()).cloned())
        {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project_name = &checkout.name;

        let mut project = match load_project(&checkout) {
            Ok(p) => p,
            Err(e) => return Ok(tool_error(e)),
        };

        // Reconcile against the groups on disk first, so a stale record
        // cannot refuse a detach the group no longer stands behind.
        let groups = match crate::core::groups_listing(crate::core::checkout_ident(&checkout)) {
            Ok(groups) => groups,
            Err(e) => return Ok(tool_error(e)),
        };
        let groups_changed = crate::core::reconcile_group_profiles(&mut project, &groups);
        if let Some(group) = crate::core::group_providing_profile(&project, profile_name) {
            return Ok(tool_error(format!(
                "Profile '{}' is provided by group '{}'. Detach it from the group instead: \
                 call automatic_detach_profile with `group`.",
                profile_name, group
            )));
        }

        // First, so a failure after this leaves the name pending and not trusted.
        if let Err(e) = crate::core::ensure_project_writable(&project) {
            return Ok(tool_error(e));
        }
        if let Err(e) = crate::core::forget_project_profile(
            crate::core::checkout_ident(&checkout),
            profile_name,
        ) {
            return Ok(tool_error(e));
        }

        if !crate::core::release_profile(&mut project, profile_name) && !groups_changed {
            return Ok(tool_success(format!(
                "Profile '{}' was not attached to project '{}'.",
                profile_name, project_name
            )));
        }
        crate::core::reconcile_project_profiles(&mut project);

        match persist_project(&checkout, &project) {
            Ok(()) => Ok(tool_success(format!(
                "Detached profile '{}' from project '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                profile_name, project_name
            ))),
            Err(e) => Ok(tool_error(e)),
        }
    }

    // ── Context tools ────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_contexts",
        description = "List the contexts attached to this folder's project: named collections \
                       of reference material (documentation pages, local files, URLs, cloud \
                       sources) that agents read on demand. Returns `slug`, `display_name`, \
                       `description` and `location` (`local` or `cloud`), `group` when a \
                       project group provides the context, and `profile` when an attached \
                       profile provides it. `all: true` and another `project` \
                       are refused. Call automatic_read_context next."
    )]
    async fn list_contexts(
        &self,
        params: Parameters<ListContextsParams>,
    ) -> Result<CallToolResult, McpError> {
        if params.0.all.unwrap_or(false) {
            return Ok(tool_error(
                "The context library cannot be listed from here. Ask the user which context \
                 to attach in the Automatic app."
                    .to_string(),
            ));
        }
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        let checkout = match scope.own_project(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let slugs = match load_project(checkout).and_then(|project| offered_contexts(&project)) {
            Ok(slugs) => slugs,
            Err(e) => return Ok(tool_error(e)),
        };
        let entries: Vec<serde_json::Value> = slugs
            .into_iter()
            .map(|entry| match crate::core::read_context(&entry.slug) {
                Ok(c) => serde_json::json!({
                    "slug": c.slug,
                    "display_name": c.display_name,
                    "description": c.description,
                    "location": match c.body {
                        crate::core::ContextBody::Local { .. } => "local",
                        crate::core::ContextBody::Cloud { .. } => "cloud",
                    },
                    "group": entry.group,
                    "profile": entry.profile,
                }),
                // An attached slug whose file is gone is reported, not hidden.
                Err(e) => serde_json::json!({
                    "slug": entry.slug,
                    "group": entry.group,
                    "profile": entry.profile,
                    "error": e,
                }),
            })
            .collect();
        Ok(tool_json(&entries))
    }

    #[tool(
        name = "automatic_read_context",
        description = "Read a context attached to this folder's project by slug. Returns its description and \
                       `sources`: each has an `id`, a `kind` (`documentation`, \
                       `local`, `url`, `cloud`, or a webapp kind for cloud \
                       contexts), and a display name and description. Call \
                       automatic_list_context_entries with a source id next. \
                       Cloud contexts need the user to be signed in."
    )]
    async fn read_context(
        &self,
        params: Parameters<ReadContextParams>,
    ) -> Result<CallToolResult, McpError> {
        let context = match self.readable_context(&params.0.context).await {
            Ok(c) => c,
            Err(e) => return Ok(tool_error(e)),
        };
        let sources = match crate::core::list_context_sources(&context).await {
            Ok(s) => s,
            Err(e) => {
                return Ok(tool_error(format!(
                    "Failed to list sources of context '{}': {}",
                    context.slug, e
                )))
            }
        };
        Ok(tool_json(&serde_json::json!({
            "slug": context.slug,
            "display_name": context.display_name,
            "description": context.description,
            "sources": sources,
        })))
    }

    #[tool(
        name = "automatic_list_context_entries",
        description = "List the readable entries of one source in a context attached to this \
                       folder's project. \
                       Returns `entries` (each with `path`, and `title` or \
                       `size` when known) and `truncated` when the source holds \
                       more than the listing limit. A URL source has one entry, \
                       `content`. Call automatic_read_context_entry with a path."
    )]
    async fn list_context_entries(
        &self,
        params: Parameters<ListContextEntriesParams>,
    ) -> Result<CallToolResult, McpError> {
        let context = match self.readable_context(&params.0.context).await {
            Ok(c) => c,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::core::list_source_entries(&context, &params.0.source).await {
            Ok(listing) => Ok(tool_json(&listing)),
            Err(e) => Ok(tool_error(format!(
                "Failed to list source '{}' of context '{}': {}",
                params.0.source, context.slug, e
            ))),
        }
    }

    #[tool(
        name = "automatic_read_context_entry",
        description = "Read the text of one entry in a source of a context attached to this \
                       folder's project. Local \
                       files are confined to the source's folder, and every \
                       entry is capped at 512,000 bytes of UTF-8 text. URL \
                       sources are served from cache while fresh; a failed \
                       fetch is an error rather than stale content."
    )]
    async fn read_context_entry(
        &self,
        params: Parameters<ReadContextEntryParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        let context = match self.readable_context(&p.context).await {
            Ok(c) => c,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::core::read_source_entry(&context, &p.source, &p.path).await {
            Ok(text) => Ok(tool_success(text)),
            Err(e) => Ok(tool_error(format!(
                "Failed to read '{}' from source '{}' of context '{}': {}",
                p.path, p.source, context.slug, e
            ))),
        }
    }

    #[tool(
        name = "automatic_attach_context",
        description = "Attach a context to a project or to a project group. \
                       Give neither for this folder's project, or `group` for \
                       a group it joined. A group's \
                       contexts are added to every member project and recorded \
                       as provided by that group. Idempotent. Only a context \
                       this folder can already read, or one this server \
                       created, can be attached. Contexts are read through MCP \
                       only, so no sync is needed."
    )]
    async fn attach_context(
        &self,
        params: Parameters<AttachContextParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        let (target, label) = match Self::context_target(&scope, &params.0) {
            Ok(t) => t,
            Err(e) => return Ok(tool_error(e)),
        };
        let slug = &params.0.context;
        let created = self.live_created_contexts();
        if let Err(e) = scope.check_attach(slug, &created) {
            return Ok(tool_error(e));
        }
        let attached = crate::core::attach_context(&target, slug).and_then(|changed| {
            // Only a context this server created: anything else this folder
            // can see is confirmed or provided by a group already.
            if let (crate::core::ContextTarget::Project(ident), true) = (&target, created.contains(slug)) {
                crate::core::confirm_project_context(ident, slug)?;
            }
            Ok(changed)
        });
        match attached {
            Ok(true) => Ok(tool_success(format!(
                "Attached context '{}' to {}.",
                slug, label
            ))),
            Ok(false) => Ok(tool_success(format!(
                "Context '{}' was already attached to {}.",
                slug, label
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to attach context '{}': {}",
                slug, e
            ))),
        }
    }

    #[tool(
        name = "automatic_detach_context",
        description = "Detach a context from a project or from a project group. \
                       Give `project`, `group`, or neither for the current \
                       project. A context a \
                       group provides cannot be detached from a member project; \
                       detach it from the group instead. Idempotent."
    )]
    async fn detach_context(
        &self,
        params: Parameters<AttachContextParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        let (target, label) = match Self::context_target(&scope, &params.0) {
            Ok(t) => t,
            Err(e) => return Ok(tool_error(e)),
        };
        let slug = &params.0.context;
        match crate::core::detach_context(&target, slug) {
            Ok(true) => Ok(tool_success(format!(
                "Detached context '{}' from {}.",
                slug, label
            ))),
            Ok(false) => Ok(tool_success(format!(
                "Context '{}' was not attached to {}.",
                slug, label
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to detach context '{}': {}",
                slug, e
            ))),
        }
    }

    #[tool(
        name = "automatic_create_context",
        description = "Create a local context with a name and description, \
                       ready for pages. Only when the user asks. Returns the \
                       new context's slug. Link folders and web pages with \
                       automatic_add_context_folder and \
                       automatic_add_context_web_page; cloud sources can only \
                       be added by the user in the Automatic app."
    )]
    async fn create_context(
        &self,
        params: Parameters<CreateContextParams>,
    ) -> Result<CallToolResult, McpError> {
        match crate::core::create_local_context(&params.0.name, &params.0.description) {
            Ok(context) => {
                if let Ok(mut created) = self.created_contexts.lock() {
                    created.push((context.slug.clone(), context.created_at.clone()));
                }
                Ok(tool_success(format!(
                    "Created context '{}' with slug '{}'. Add pages with \
                     automatic_write_context_page, and attach it with \
                     automatic_attach_context.",
                    context.display_name, context.slug
                )))
            }
            Err(e) => Ok(tool_error(format!("Failed to create context: {}", e))),
        }
    }

    #[tool(
        name = "automatic_write_context_page",
        description = "Create or replace a Markdown page in a local context. \
                       Give `title` (and optionally `folder`, e.g. \
                       \"Guides\") for a page addressed by name; the same \
                       title in the same folder replaces that page. Or give \
                       `path` to replace an existing page exactly. Write \
                       pages only when the user asks, or to record something \
                       durable the user has agreed, such as a decision. \
                       Returns the page path."
    )]
    async fn write_context_page(
        &self,
        params: Parameters<WriteContextPageParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        let target = match (&p.path, &p.title) {
            (Some(path), None) => crate::core::PageTarget::Path(path),
            (None, Some(title)) => crate::core::PageTarget::Title {
                folder: p.folder.as_deref(),
                title,
            },
            _ => return Ok(tool_error("Give exactly one of `title` or `path`.".to_string())),
        };
        match crate::core::write_context_page(&p.context, target, &p.content) {
            Ok(path) => Ok(tool_success(format!(
                "Saved page '{}' in context '{}'.",
                path, p.context
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to write page in context '{}': {}",
                p.context, e
            ))),
        }
    }

    #[tool(
        name = "automatic_move_context_page",
        description = "Move a page to another folder or rename it. Refuses to \
                       overwrite an existing page. Folders left empty are \
                       removed. Returns the new path."
    )]
    async fn move_context_page(
        &self,
        params: Parameters<MoveContextPageParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        match crate::core::move_context_page(&p.context, &p.path, p.folder.as_deref(), p.title.as_deref()) {
            Ok(to) => Ok(tool_success(format!(
                "Moved '{}' to '{}' in context '{}'.",
                p.path, to, p.context
            ))),
            Err(e) => Ok(tool_error(format!("Failed to move page '{}': {}", p.path, e))),
        }
    }

    #[tool(
        name = "automatic_delete_context_page",
        description = "Delete a page from a local context. This cannot be \
                       undone; only do it when the user asks."
    )]
    async fn delete_context_page(
        &self,
        params: Parameters<DeleteContextPageParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        match crate::core::delete_context_page(&p.context, &p.path) {
            Ok(()) => Ok(tool_success(format!(
                "Deleted page '{}' from context '{}'.",
                p.path, p.context
            ))),
            Err(e) => Ok(tool_error(format!("Failed to delete page '{}': {}", p.path, e))),
        }
    }

    #[tool(
        name = "automatic_add_context_folder",
        description = "Only a path inside this folder's own project, into a context this folder can read or this server created, can be linked. Link a local folder or file into a local context. Agents \
                       read its Markdown and text files where they are; \
                       nothing is copied. Only when the user asks. The user's \
                       settings can narrow this further; hidden, credential \
                       and system folders are always refused. The \
                       user sees it marked as added by an agent. Returns the \
                       source id."
    )]
    async fn add_context_folder(
        &self,
        params: Parameters<AddContextFolderParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        let created = self.live_created_contexts();
        let canonical = match self
            .reading_scope()
            .await
            .and_then(|scope| scope.check_linkable(&p.context, &p.path, &created))
        {
            Ok(canonical) => canonical,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::core::link_folder_for_agent(&p.context, &canonical, &p.name, &p.description) {
            Ok(id) => Ok(tool_success(format!(
                "Linked '{}' into context '{}' as source '{}'.",
                p.path, p.context, id
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to link '{}' into context '{}': {}",
                p.path, p.context, e
            ))),
        }
    }

    #[tool(
        name = "automatic_add_context_web_page",
        description = "Link a web page into a local context. It is downloaded \
                       when an agent reads it. Only when the user asks. Pages \
                       an agent adds may only reach public internet \
                       addresses until the user keeps them in the Automatic \
                       app. Returns the source id."
    )]
    async fn add_context_web_page(
        &self,
        params: Parameters<AddContextWebPageParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        match crate::core::link_web_page_for_agent(&p.context, &p.url, &p.name, &p.description, p.ttl_secs) {
            Ok(id) => Ok(tool_success(format!(
                "Linked '{}' into context '{}' as source '{}'.",
                p.url.trim(),
                p.context,
                id
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to link '{}' into context '{}': {}",
                p.url, p.context, e
            ))),
        }
    }

    #[tool(
        name = "automatic_remove_context_source",
        description = "Remove a linked folder, file, web page or cloud source \
                       from a local context. The material itself is not \
                       touched. The context's pages cannot be removed this \
                       way. Only when the user asks."
    )]
    async fn remove_context_source(
        &self,
        params: Parameters<RemoveContextSourceParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = &params.0;
        match crate::core::remove_linked_source(&p.context, &p.source) {
            Ok(()) => Ok(tool_success(format!(
                "Removed source '{}' from context '{}'.",
                p.source, p.context
            ))),
            Err(e) => Ok(tool_error(format!(
                "Failed to remove source '{}' from context '{}': {}",
                p.source, p.context, e
            ))),
        }
    }

    // ── Sessions tool ────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_sessions",
        description = "List active Claude Code sessions tracked by the Automatic hooks (session id, working directory, model, started_at)"
    )]
    async fn list_sessions(&self) -> Result<CallToolResult, McpError> {
        match crate::core::list_sessions() {
            Ok(json) => Ok(tool_success(json)),
            Err(e) => Ok(tool_error(format!("Failed to list sessions: {}", e))),
        }
    }

    // ── Scripts tool ─────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_scripts",
        description = "List the commands the user can run in this folder's project: npm scripts, make \
                       targets and similar found in its files, plus the ones the user saved. Each has \
                       `name`, the full `command` line, the `folder` it runs in, and the `file` that \
                       defines it (null for a saved one). `problems` names project files that could not \
                       be read. Read this when the user asks what they can run, or before you suggest a \
                       build, test or similar command. This tool runs nothing. It is refused while the \
                       Scripts plugin is off."
    )]
    async fn list_scripts(&self) -> Result<CallToolResult, McpError> {
        match crate::core::is_app_plugin_enabled(crate::plugins::scripts::PLUGIN_ID) {
            Ok(true) => {}
            Ok(false) => return Ok(tool_error(SCRIPTS_OFF.to_string())),
            Err(e) => return Ok(tool_error(format!("Failed to read plugin state: {}", e))),
        }
        let scope = match self.reading_scope().await {
            Ok(scope) => scope,
            Err(e) => return Ok(tool_error(e)),
        };
        // Only the folder's own project: a saved command can hold a secret.
        let checkout = match scope.own_checkout() {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let folder = crate::plugins::scripts::agent_folder(
            std::path::Path::new(&checkout.directory),
            self.reading_folder.as_deref(),
        );
        match crate::plugins::scripts::script_list(crate::core::checkout_ident(checkout), &folder) {
            Ok(list) => Ok(tool_json(&crate::plugins::scripts::agent_script_list(&list))),
            Err(e) => Ok(tool_error(format!("Failed to list scripts: {}", e))),
        }
    }

    // ── Skills Store tool ────────────────────────────────────────────────

    #[tool(
        name = "automatic_search_skills",
        description = "Search the skills.sh registry for community skills matching a query. Returns skill names, install counts, and source repos."
    )]
    async fn search_skills(
        &self,
        params: Parameters<SearchSkillsParams>,
    ) -> Result<CallToolResult, McpError> {
        match crate::core::search_remote_skills(&params.0.query).await {
            Ok(results) => {
                let json =
                    serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".to_string());
                Ok(tool_success(json))
            }
            Err(e) => Ok(tool_error(format!("Failed to search skills: {}", e))),
        }
    }

    // ── Project MCP server toggle ────────────────────────────────────────

    #[tool(
        name = "automatic_set_mcp_server_enabled",
        description = "Enable or disable one MCP server attached to a project. A \
                       disabled server stays attached, listed under \
                       `disabled_mcp_servers` by automatic_read_project, and is \
                       left out of the agent config files. Idempotent: asking \
                       for the state the server is already in reports success. \
                       Fails when the server is not attached to the project, \
                       when asked to disable `automatic`, and when an attached \
                       profile provides the server. Does not trigger a sync. \
                       Call automatic_sync_project afterwards to remove the \
                       server from the agent config files, or to write it back."
    )]
    async fn set_mcp_server_enabled(
        &self,
        params: Parameters<SetMcpServerEnabledParams>,
    ) -> Result<CallToolResult, McpError> {
        let enabled = params.0.enabled;
        let state = if enabled { "enabled" } else { "disabled" };

        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let mut project = match load_project(&checkout) {
            Ok(project) => project,
            Err(e) => return Ok(tool_error(e)),
        };

        // The replies name the server as the project spells it, not as the
        // caller typed it.
        let server =
            match crate::core::set_mcp_server_enabled(&mut project, &params.0.server, enabled) {
                Ok(toggle) if toggle.changed => toggle.server,
                Ok(toggle) => {
                    return Ok(tool_success(format!(
                        "MCP server '{}' is already {} on project '{}'.",
                        toggle.server, state, checkout.name
                    )));
                }
                Err(e) => return Ok(tool_error(e)),
            };

        match persist_project(&checkout, &project) {
            Ok(()) => Ok(tool_success(format!(
                "MCP server '{}' is now {} on project '{}'. Call \
                 automatic_sync_project to write the change to disk.",
                server, state, checkout.name
            ))),
            Err(e) => Ok(tool_error(e)),
        }
    }

    // ── Config sync tool ─────────────────────────────────────────────────

    #[tool(
        name = "automatic_sync_project",
        description = "Sync a project's MCP server configs to its directory for all configured agent tools. Omit `name` to sync the current project. The project must have a directory path. A project with no agent tools configured syncs nothing; agents are never added by a sync. A project archived on this machine is refused until it is unarchived."
    )]
    async fn sync_project(
        &self,
        params: Parameters<SyncProjectParams>,
    ) -> Result<CallToolResult, McpError> {
        let checkout = match self.project_checkout(params.0.name.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project = match load_project(&checkout) {
            Ok(project) => project,
            Err(e) => return Ok(tool_error(e)),
        };

        match crate::sync::sync_project(&project) {
            Ok(files) => {
                let mut response = serde_json::json!({
                    "synced_files": files,
                    "agents": project.agents,
                    "directory": project.directory,
                });
                if project.agents.is_empty() {
                    response["message"] = serde_json::Value::String(
                        "No agents configured, nothing synced. Add an agent tool to the project first."
                            .to_string(),
                    );
                }
                if let Ok(warnings) = crate::sync::project_sync_warnings(&project) {
                    let warnings = warnings.all();
                    if !warnings.is_empty() {
                        response["agent_sync_warnings"] = serde_json::json!(warnings);
                    }
                }
                match crate::sync::mcp_config_sync_notes(&project) {
                    Ok(notes) if !notes.is_empty() => {
                        response["mcp_servers_not_synced"] = serde_json::json!(notes.skipped);
                        response["mcp_server_warnings"] = serde_json::json!(notes.warnings);
                        if !notes.needs_integration.is_empty() {
                            response["mcp_servers_needing_integration"] =
                                serde_json::json!(notes.needs_integration);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        response["mcp_validation_error"] = serde_json::Value::String(e);
                    }
                }
                Ok(tool_success(
                    serde_json::to_string_pretty(&response)
                        .unwrap_or_else(|_| format!("Synced {} files", files.len())),
                ))
            }
            Err(e) => Ok(tool_error(format!("Sync failed: {}", e))),
        }
    }

    // ── Memory tools ─────────────────────────────────────────────────────

    #[tool(
        name = "automatic_store_memory",
        description = "Stores a memory entry (key-value pair) for a project. AI agents can use this to persist learned information, preferences, or context over time."
    )]
    async fn store_memory(
        &self,
        params: Parameters<StoreMemoryParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::store_memory(
            &keys,
            &params.0.key,
            &params.0.value,
            params.0.source.as_deref(),
        ) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to store memory: {}", e))),
        }
    }

    #[tool(
        name = "automatic_get_memory",
        description = "Retrieves a specific memory entry by key for a project."
    )]
    async fn get_memory(
        &self,
        params: Parameters<GetMemoryParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::get_memory(&keys, &params.0.key) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to get memory: {}", e))),
        }
    }

    #[tool(
        name = "automatic_list_memories",
        description = "Lists all stored memories for a project, optionally filtered by a key pattern."
    )]
    async fn list_memories(
        &self,
        params: Parameters<ListMemoriesParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::list_memories(&keys, params.0.pattern.as_deref()) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to list memories: {}", e))),
        }
    }

    #[tool(
        name = "automatic_search_memories",
        description = "Searches memory keys and values for a query string (case-insensitive substring match)."
    )]
    async fn search_memories(
        &self,
        params: Parameters<SearchMemoriesParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::search_memories(&keys, &params.0.query) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to search memories: {}", e))),
        }
    }

    #[tool(
        name = "automatic_delete_memory",
        description = "Deletes a specific memory entry by key for a project."
    )]
    async fn delete_memory(
        &self,
        params: Parameters<DeleteMemoryParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::delete_memory(&keys, &params.0.key) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to delete memory: {}", e))),
        }
    }

    #[tool(
        name = "automatic_clear_memories",
        description = "Clears all memories for a project, optionally filtered by pattern. Use with caution!"
    )]
    async fn clear_memories(
        &self,
        params: Parameters<ClearMemoriesParams>,
    ) -> Result<CallToolResult, McpError> {
        // Memory is keyed by project id, so every checkout of a project
        // shares it and an id with several checkouts is enough.
        let keys = match self.project_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::memory::clear_memories(
            &keys,
            params.0.pattern.as_deref(),
            params.0.confirm,
        ) {
            Ok(result) => Ok(tool_success(result)),
            Err(e) => Ok(tool_error(format!("Failed to clear memories: {}", e))),
        }
    }

    // ── Claude auto-memory integration ────────────────────────────────────

    #[tool(
        name = "automatic_read_claude_memory",
        description = "Reads Claude Code's auto-memory files for a project (MEMORY.md index and any topic files). \
                       Claude Code stores learnings it discovers during sessions in ~/.claude/projects/<encoded-path>/memory/. \
                       Use this to inspect what Claude has learned, then call automatic_store_memory to promote \
                       important entries into Automatic's structured memory store."
    )]
    async fn read_claude_memory(
        &self,
        params: Parameters<ReadClaudeMemoryParams>,
    ) -> Result<CallToolResult, McpError> {
        // Claude's auto-memory lives under one folder, so this needs one
        // checkout.
        let checkout = match self.project_checkout(params.0.project.as_deref()) {
            Ok(checkout) => checkout,
            Err(e) => return Ok(tool_error(e)),
        };
        let project = match load_project(&checkout) {
            Ok(project) => project,
            Err(e) => return Ok(tool_error(e)),
        };

        match crate::memory::read_claude_memory(&project.directory) {
            Ok(content) => {
                let mut output = format!(
                    "# Claude Auto-Memory for '{}'\n\nDirectory: {}\n\n",
                    checkout.name, content.memory_dir
                );

                match &content.memory_md {
                    Some(md) => {
                        output.push_str("## MEMORY.md\n\n");
                        output.push_str(md);
                        output.push('\n');
                    }
                    None => {
                        output.push_str("MEMORY.md does not exist yet — Claude has not written any auto-memory for this project.\n");
                    }
                }

                if !content.topic_files.is_empty() {
                    output.push_str(&format!(
                        "\n## Topic files ({} found)\n\n",
                        content.topic_files.len()
                    ));
                    for file in &content.topic_files {
                        output.push_str(&format!("### {}\n\n{}\n\n", file.name, file.content));
                    }
                }

                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!(
                "Failed to read Claude auto-memory: {}",
                e
            ))),
        }
    }

    // ── Feature tools ─────────────────────────────────────────────────────

    #[tool(
        name = "automatic_list_features",
        description = "List all features for a project. By default returns only active (non-archived) features grouped by state with id, title, priority, effort, and assignee. Optionally filter by state: backlog, todo, in_progress, review, complete, or cancelled. Pass include_archived: true to list archived features instead of active ones."
    )]
    async fn list_features(
        &self,
        params: Parameters<ListFeaturesParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        let include_archived = params.0.include_archived.unwrap_or(false);
        match crate::features::list_features(
            &keys,
            params.0.state.as_deref(),
            include_archived,
        ) {
            Ok(features) => {
                let output = crate::features::format_features_markdown(
                    &features,
                    &keys.name,
                    include_archived,
                );
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to list features: {}", e))),
        }
    }

    #[tool(
        name = "automatic_get_feature",
        description = "Get full detail for a specific feature by id, including description and all update history."
    )]
    async fn get_feature(
        &self,
        params: Parameters<GetFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::get_feature_with_updates(&keys, &params.0.feature_id) {
            Ok(fw) => {
                let output = crate::features::format_feature_detail_markdown(&fw);
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to get feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_create_feature",
        description = "Create a new feature in a project. Defaults to backlog; pass state to create in another column. Returns the created feature including its id, which you will need for subsequent calls."
    )]
    async fn create_feature(
        &self,
        params: Parameters<CreateFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        let p = params.0;
        match crate::features::create_feature(
            &keys,
            &p.title,
            p.description.as_deref().unwrap_or(""),
            p.priority.as_deref().unwrap_or("medium"),
            p.assignee.as_deref(),
            p.tags.as_deref().unwrap_or(&[]),
            p.linked_files.as_deref().unwrap_or(&[]),
            p.effort.as_deref(),
            p.created_by.as_deref(),
            p.state.as_deref(),
        ) {
            Ok(feature) => {
                let output = format!(
                    "Feature created successfully.\n\n**ID:** `{}`\n**Title:** {}\n**State:** {}\n**Priority:** {}\n",
                    feature.id, feature.title, feature.state, feature.priority
                );
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to create feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_update_feature",
        description = "Update a feature's metadata fields (title, description, priority, assignee, tags, linked_files, effort). Omit any field to leave it unchanged."
    )]
    async fn update_feature(
        &self,
        params: Parameters<UpdateFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        let p = params.0;
        let patch = crate::features::FeaturePatch {
            title: p.title,
            description: p.description,
            state: None,
            priority: p.priority,
            // MCP passes Option<String>; None means unchanged, Some(v) sets it.
            // There's no way to clear via this tool — use update_feature for that.
            assignee: p.assignee.map(Some),
            tags: p.tags,
            linked_files: p.linked_files,
            effort: p.effort.map(Some),
            // Archiving is not exposed via this tool; use archive/unarchive tools instead.
            archived: None,
        };
        match crate::features::update_feature(&keys, &p.feature_id, patch) {
            Ok(feature) => {
                let output = format!(
                    "Feature updated successfully.\n\n**ID:** `{}`\n**Title:** {}\n**State:** {}\n**Priority:** {}\n",
                    feature.id, feature.title, feature.state, feature.priority
                );
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to update feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_set_feature_state",
        description = "Change a feature's lifecycle state. Valid states: backlog, todo, in_progress, review, complete, cancelled. The feature is placed at the end of the target state column."
    )]
    async fn set_feature_state(
        &self,
        params: Parameters<SetFeatureStateParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::set_feature_state(
            &keys,
            &params.0.feature_id,
            &params.0.state,
        ) {
            Ok(feature) => {
                let output = format!(
                    "Feature state updated.\n\n**ID:** `{}`\n**Title:** {}\n**New state:** {}\n",
                    feature.id, feature.title, feature.state
                );
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to set feature state: {}", e))),
        }
    }

    #[tool(
        name = "automatic_delete_feature",
        description = "Permanently delete a feature and all its updates. This cannot be undone."
    )]
    async fn delete_feature(
        &self,
        params: Parameters<DeleteFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::delete_feature(&keys, &params.0.feature_id) {
            Ok(()) => Ok(tool_success(format!(
                "Feature '{}' deleted from project '{}'.",
                params.0.feature_id, keys.name
            ))),
            Err(e) => Ok(tool_error(format!("Failed to delete feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_archive_feature",
        description = "Archive a feature, hiding it from the Kanban board and default list views. The feature's state is preserved so it can be restored to its original column when unarchived."
    )]
    async fn archive_feature(
        &self,
        params: Parameters<ArchiveFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::archive_feature(&keys, &params.0.feature_id) {
            Ok(feature) => Ok(tool_success(format!(
                "Feature '{}' archived. State '{}' is preserved for later restoration.",
                feature.title, feature.state
            ))),
            Err(e) => Ok(tool_error(format!("Failed to archive feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_unarchive_feature",
        description = "Unarchive a feature, restoring it to its preserved state in the Kanban board and default list views."
    )]
    async fn unarchive_feature(
        &self,
        params: Parameters<UnarchiveFeatureParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::unarchive_feature(&keys, &params.0.feature_id) {
            Ok(feature) => Ok(tool_success(format!(
                "Feature '{}' unarchived and restored to state '{}'.",
                feature.title, feature.state
            ))),
            Err(e) => Ok(tool_error(format!("Failed to unarchive feature: {}", e))),
        }
    }

    #[tool(
        name = "automatic_add_feature_update",
        description = "Append a markdown progress update to a feature. Use this to log decisions, blockers, or progress notes. Updates are append-only and ordered newest-first."
    )]
    async fn add_feature_update(
        &self,
        params: Parameters<AddFeatureUpdateParams>,
    ) -> Result<CallToolResult, McpError> {
        // Features are keyed by project id, so every checkout of a project
        // shares them and an id with several checkouts is enough.
        let keys = match self.feature_store_keys(params.0.project.as_deref()) {
            Ok(keys) => keys,
            Err(e) => return Ok(tool_error(e)),
        };
        match crate::features::add_feature_update(
            &keys,
            &params.0.feature_id,
            &params.0.content,
            params.0.author.as_deref(),
        ) {
            Ok(update) => {
                let output = format!(
                    "Update added to feature '{}'.\n\n**Update ID:** {}\n**Timestamp:** {}\n**Author:** {}\n",
                    params.0.feature_id,
                    update.id,
                    update.timestamp,
                    update.author.as_deref().unwrap_or("unknown")
                );
                Ok(tool_success(output))
            }
            Err(e) => Ok(tool_error(format!("Failed to add feature update: {}", e))),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AutomaticMcpServer {
    /// Keeps the client at `initialize`, not `initialized`: a tool call that
    /// arrives before the notification must still be asked about roots.
    async fn initialize(
        &self,
        request: rmcp::model::InitializeRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::InitializeResult, McpError> {
        context.peer.set_peer_info(request.clone());
        if let Ok(mut held) = self.client_roots.lock() {
            *held = Some(peer_roots(context.peer.clone(), self.roots_timeout));
        }
        self.negotiate_initialize(&request)
    }

    fn get_info(&self) -> ServerConfig {
        let server_info = Implementation::new("automatic", env!("CARGO_PKG_VERSION"))
            .with_title("Automatic")
            .with_description(
                "Desktop hub for AI coding agents — skills, MCP configs, and project management",
            )
            .with_website_url("https://github.com/anomalyco/automatic");

        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(
                "Automatic is a desktop hub for AI coding agents. \
                 Use these tools to retrieve API keys, discover and search skills, list MCP \
                 server configs, inspect projects, read the contexts attached to a project, \
                 track active sessions, and sync project configurations. \
                 Automatic knows which project this agent is working in. Omit the `project` \
                 argument (`name` on automatic_read_project and automatic_sync_project) to act \
                 on that project. Pass it only to act on a different project; it accepts a \
                 local_key, an id or a name from automatic_list_projects. Contexts and project \
                 details are readable only for the registered project containing the folder \
                 this server runs in, or else the single project the client's roots name, \
                 and the groups that project joined.",
            )
            .with_server_info(server_info)
    }
}

// ── Entry Point ──────────────────────────────────────────────────────────────

pub async fn run_mcp_server() -> Result<(), Box<dyn std::error::Error>> {
    let service = serving_server().serve(stdio()).await?;
    service.waiting().await?;

    Ok(())
}

/// The server for this process. The profile migration runs first: joins decide
/// what can be read, and `mcp-serve` can start before the app does after an
/// upgrade.
fn serving_server() -> AutomaticMcpServer {
    if let Err(e) = crate::core::confirm_attached_profiles_once() {
        eprintln!("[automatic] profile confirmation error: {}", e);
    }
    if let Err(e) = crate::core::confirm_attached_contexts_once() {
        eprintln!("[automatic] context confirmation error: {}", e);
    }
    // Resolved once. Agents start one `mcp-serve` per session, and the
    // working directory and `AUTOMATIC_PROJECT` do not change during it.
    AutomaticMcpServer::with_current_project(crate::core::detect_current_project())
        .with_reading_folder(crate::core::detect_reading_folder())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::with_test_home;

    /// Tool names, descriptions and input schemas are a contract with every
    /// agent that calls this server. This fails on any change to them,
    /// including one that arrives through an rmcp or schemars upgrade. After
    /// an intended change, regenerate the file with
    /// `UPDATE_GOLDEN=1 cargo test tool_list_matches_golden_file` and review
    /// its diff.
    #[test]
    fn tool_list_matches_golden_file() {
        let mut tools: Vec<serde_json::Value> = AutomaticMcpServer::tool_router()
            .list_all()
            .into_iter()
            .map(|tool| {
                serde_json::json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                })
            })
            .collect();
        tools.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let actual = serde_json::to_string_pretty(&tools).expect("serialise tool list") + "\n";

        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/mcp_tools.golden.json");
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(path, &actual).expect("write golden tool list");
            return;
        }
        let expected = std::fs::read_to_string(path).expect("read golden tool list");
        assert!(
            actual == expected,
            "the MCP tool list no longer matches {path}. If the change is intended, \
             regenerate it with UPDATE_GOLDEN=1 and review the diff."
        );
    }

    fn params(name: &str, directory: &str, agents: Option<Vec<&str>>) -> RegisterProjectParams {
        RegisterProjectParams {
            name: name.to_string(),
            directory: directory.to_string(),
            description: None,
            agents: agents.map(|a| a.into_iter().map(String::from).collect()),
        }
    }

    #[test]
    fn get_credential_refuses_ids_that_are_not_llm_providers() {
        let server = AutomaticMcpServer::new();
        // An agent tool id, secret store accounts that hold OAuth tokens, and
        // an empty string must all be refused before the store is read.
        let refused = [
            "claude",
            "mcp_oauth_token_get-credential-test",
            "mcp_oauth_creds_get-credential-test",
            "",
            "Anthropic",
        ];
        for provider in refused {
            if !provider.is_empty() {
                crate::core::secret_store::store_secret(provider, "must-not-leak")
                    .expect("store");
            }
            let result = tauri::async_runtime::block_on(server.get_credential(Parameters(
                GetCredentialParams {
                    provider: provider.into(),
                },
            )))
            .expect("tool call");
            let text = result_text(&result);
            crate::core::secret_store::delete_secret(provider).ok();

            assert_eq!(result.is_error, Some(true), "'{provider}' was accepted: {text}");
            assert!(!text.contains("must-not-leak"), "'{provider}' leaked: {text}");
            for id in crate::core::agents::credential_providers() {
                assert!(text.contains(id.as_str()), "error does not name '{id}': {text}");
            }
        }
    }

    #[test]
    fn get_credential_returns_a_stored_provider_key() {
        // workers-ai is read by no other test, and the in-memory store is
        // shared across the test process.
        let provider = "workers-ai";
        crate::core::secret_store::store_secret(provider, "provider-key").expect("store");
        let server = AutomaticMcpServer::new();
        let result = tauri::async_runtime::block_on(server.get_credential(Parameters(
            GetCredentialParams {
                provider: provider.into(),
            },
        )))
        .expect("tool call");
        crate::core::secret_store::delete_secret(provider).expect("delete");

        assert_ne!(result.is_error, Some(true), "{:?}", result.content);
        assert_eq!(result_text(&result), "provider-key");
    }

    #[test]
    fn project_argument_accepts_names_after_registry_migration() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let project = crate::core::Project {
                name: "legacy".into(),
                ..Default::default()
            };
            crate::core::save_project("legacy", &serde_json::to_string(&project).unwrap())
                .expect("save");
            crate::core::ensure_project_keys().expect("migrate");
            let migrated = crate::core::read_project("legacy").expect("read");
            let local_key = serde_json::from_str::<crate::core::Project>(&migrated)
                .expect("parse")
                .local_key;

            let server = AutomaticMcpServer::new();
            let by_name = server.project_checkout(Some("legacy")).expect("the name is still valid");
            assert_eq!(by_name.name, "legacy");
            let by_key = server.project_checkout(Some(&local_key)).expect("a local_key is accepted");
            assert_eq!(by_key.name, "legacy", "a key resolves to the registered project");
        });
    }

    #[test]
    fn project_argument_resolves_to_the_registry_name_or_lists_names() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let project = crate::core::Project {
                name: "Website".into(),
                local_key: "5b1f0c7e-0000-4000-8000-000000000001".into(),
                ..Default::default()
            };
            crate::core::save_project("Website", &serde_json::to_string(&project).unwrap())
                .expect("save");

            let server = AutomaticMcpServer::new();
            assert_eq!(server.project_checkout(Some("website")).unwrap().name, "Website");
            assert_eq!(
                server
                    .project_checkout(Some("5b1f0c7e-0000-4000-8000-000000000001"))
                    .unwrap()
                    .name,
                "Website"
            );
            let err = server.project_checkout(Some("nope")).unwrap_err();
            assert!(err.contains("Valid project names are: Website"), "{err}");
        });
    }

    #[test]
    fn memory_tool_given_a_name_or_key_stores_under_the_id() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let key = "5b1f0c7e-0000-4000-8000-000000000002";
            let id = "5b1f0c7e-0000-4000-8000-0000000000aa";
            let project = crate::core::Project {
                name: "site".into(),
                id: id.into(),
                local_key: key.into(),
                ..Default::default()
            };
            crate::core::save_project("site", &serde_json::to_string(&project).unwrap())
                .expect("save");

            let server = AutomaticMcpServer::new();
            for (ident, memory_key) in [(key, "by-key"), ("site", "by-name")] {
                let result = tauri::async_runtime::block_on(server.store_memory(Parameters(
                    StoreMemoryParams {
                        project: Some(ident.into()),
                        key: memory_key.into(),
                        value: "v".into(),
                        source: None,
                    },
                )))
                .expect("tool call");
                assert_ne!(result.is_error, Some(true), "{:?}", result.content);
            }
            let stored = crate::memory::get_all_memories(id).unwrap();
            assert!(stored.contains_key("by-key") && stored.contains_key("by-name"));
            assert!(crate::memory::get_all_memories("site").unwrap().is_empty());
            assert!(crate::memory::get_all_memories(key).unwrap().is_empty());

            let read = tauri::async_runtime::block_on(server.get_memory(Parameters(GetMemoryParams {
                project: Some("site".into()),
                key: "by-key".into(),
            })))
            .expect("tool call");
            assert_ne!(read.is_error, Some(true), "{:?}", read.content);
        });
    }

    #[test]
    fn feature_tool_creates_under_the_id_and_names_the_project() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let id = "5b1f0c7e-0000-4000-8000-0000000000bb";
            let project = crate::core::Project {
                name: "site".into(),
                id: id.into(),
                local_key: "5b1f0c7e-0000-4000-8000-000000000003".into(),
                tools: vec!["build".into()],
                ..Default::default()
            };
            crate::core::save_project("site", &serde_json::to_string(&project).unwrap())
                .expect("save");
            let keys = crate::core::project_store_keys("site").unwrap();
            assert_eq!(keys.id, id);

            let created = crate::features::create_feature(
                &keys, "t", "", "medium", None, &[], &[], None, None, None,
            )
            .expect("create");
            assert_eq!(created.project, "site", "rows are named, not keyed");

            // Feature tools need the Build plugin on; write its state
            // directly to skip the plugin resource sync.
            let dir = crate::core::get_automatic_dir().unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("app_plugins.json"), r#"{"plugins":{"build":true}}"#).unwrap();

            let server = AutomaticMcpServer::new();
            let listed = tauri::async_runtime::block_on(server.list_features(Parameters(
                ListFeaturesParams {
                    project: Some("site".into()),
                    state: None,
                    include_archived: None,
                },
            )))
            .expect("tool call");
            assert_ne!(listed.is_error, Some(true), "{:?}", listed.content);
            let text = format!("{:?}", listed.content);
            assert!(text.contains(&created.id), "{text}");
            assert!(!text.contains(id), "the id stays internal: {text}");
            assert!(
                crate::features::list_features(&crate::core::ProjectStoreKeys::unregistered("site"), None, false)
                    .unwrap()
                    .is_empty(),
                "nothing is stored under the name"
            );
        });
    }

    fn turn_scripts_plugin(on: bool) {
        let dir = crate::core::get_automatic_dir().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let state = serde_json::json!({ "plugins": { "scripts": on } });
        std::fs::write(dir.join("app_plugins.json"), state.to_string()).unwrap();
    }

    #[test]
    fn list_scripts_gives_the_folders_own_scripts_without_hidden_ones() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            std::fs::write(folders.api.join("Makefile"), "build:\n\ttrue\nclean:\n\ttrue\n").unwrap();
            crate::plugins::scripts::registry::set_hidden(API_KEY, "make clean", true).unwrap();
            turn_scripts_plugin(true);

            let listed = call(server_in(&folders.api, None).list_scripts());
            assert_ne!(listed.is_error, Some(true), "{:?}", listed.content);
            let value: serde_json::Value = serde_json::from_str(&result_text(&listed)).expect("json");
            let commands: Vec<_> = value["scripts"].as_array().unwrap().iter().map(|s| s["command"].clone()).collect();
            assert_eq!(commands, vec![serde_json::json!("make build")]);

            // A folder in no project reads nothing, whatever the environment names.
            let outside = call(server_in(&folders.outside, Some(API_KEY)).list_scripts());
            assert_eq!(outside.is_error, Some(true));
            assert!(!result_text(&outside).contains("make build"));
        });
    }

    #[test]
    fn list_scripts_is_refused_while_the_plugin_is_off() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            std::fs::write(folders.api.join("Makefile"), "build:\n\ttrue\n").unwrap();
            turn_scripts_plugin(false);
            let refused = call(server_in(&folders.api, None).list_scripts());
            assert_eq!(refused.is_error, Some(true));
            assert_eq!(result_text(&refused), SCRIPTS_OFF);
        });
    }

    #[test]
    fn profile_tools_take_a_group_and_lock_group_profiles() {
        let home = tempfile::tempdir().expect("tempdir");
        let folder = tempfile::tempdir().expect("tempdir");
        let reading_folder = std::fs::canonicalize(folder.path()).expect("canonical");
        with_test_home(home.path().to_path_buf(), || {
            let mut project = crate::core::Project {
                name: "site".into(),
                directory: reading_folder.display().to_string(),
                ..Default::default()
            };
            crate::core::prepare_new_project_keys(&mut project).expect("keys");
            crate::core::save_project(
                &project.local_key.clone(),
                &serde_json::to_string(&project).unwrap(),
            )
            .expect("save");
            let profile = serde_json::json!({"name": "base", "skills": ["react"]});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            let group = serde_json::json!({"name": "team", "projects": ["site"]});
            crate::core::save_group("team", &group.to_string()).expect("save group");
            crate::core::record_group_joins("team", &group.to_string(), &["site".to_string()])
                .expect("join");

            let server = AutomaticMcpServer::new().with_reading_folder(Some(reading_folder));
            let attach = |project: Option<&str>, group: Option<&str>| {
                let result = tauri::async_runtime::block_on(server.attach_profile(Parameters(
                    AttachProfileParams {
                        project: project.map(str::to_string),
                        group: group.map(str::to_string),
                        profile: "base".into(),
                    },
                )))
                .expect("tool call");
                (result.is_error == Some(true), format!("{:?}", result.content))
            };
            let detach = |project: Option<&str>, group: Option<&str>| {
                let result = tauri::async_runtime::block_on(server.detach_profile(Parameters(
                    DetachProfileParams {
                        project: project.map(str::to_string),
                        group: group.map(str::to_string),
                        profile: "base".into(),
                    },
                )))
                .expect("tool call");
                (result.is_error == Some(true), format!("{:?}", result.content))
            };
            let read = || -> crate::core::Project {
                serde_json::from_str(&crate::core::read_project("site").unwrap()).unwrap()
            };

            let (failed, text) = attach(Some("site"), Some("team"));
            assert!(failed && text.contains("not both"), "{text}");
            let (failed, unknown) = attach(None, Some("nope"));
            assert!(failed && unknown.contains(GROUP_REFUSED), "{unknown}");

            let (failed, text) = attach(None, Some("team"));
            assert!(!failed, "{text}");
            let site = read();
            assert_eq!(site.profiles, vec!["base"]);
            assert_eq!(site.skills, vec!["react"]);
            assert_eq!(site.group_profile_contributions["team"], vec!["base"]);
            let (failed, text) = attach(None, Some("team"));
            assert!(!failed && text.contains("already attached"), "{text}");

            let (failed, text) = detach(Some("site"), None);
            assert!(failed && text.contains("provided by group 'team'"), "{text}");
            assert_eq!(read().profiles, vec!["base"]);

            let (failed, text) = detach(None, Some("team"));
            assert!(!failed, "{text}");
            let site = read();
            assert!(site.profiles.is_empty());
            assert!(site.skills.is_empty());
            assert!(site.group_profile_contributions.is_empty());
            let (failed, text) = detach(None, Some("team"));
            assert!(!failed && text.contains("was not attached"), "{text}");
        });
    }

    #[test]
    fn related_projects_are_listed_by_name() {
        let home = tempfile::tempdir().expect("tempdir");
        let folder = tempfile::tempdir().expect("tempdir");
        let site_dir = std::fs::canonicalize(folder.path()).expect("canonical");
        with_test_home(home.path().to_path_buf(), || {
            for (name, id, key) in [
                ("site", "5b1f0c7e-0000-4000-8000-0000000000c1", "5b1f0c7e-0000-4000-8000-0000000000d1"),
                ("api", "5b1f0c7e-0000-4000-8000-0000000000c2", "5b1f0c7e-0000-4000-8000-0000000000d2"),
            ] {
                let project = crate::core::Project {
                    name: name.into(),
                    id: id.into(),
                    local_key: key.into(),
                    directory: if name == "site" { site_dir.display().to_string() } else { String::new() },
                    ..Default::default()
                };
                crate::core::save_project(name, &serde_json::to_string(&project).unwrap())
                    .expect("save");
            }
            let group = serde_json::json!({"name": "team", "projects": ["site", "api"]});
            crate::core::save_group("team", &group.to_string()).expect("save group");
            crate::core::confirm_project_group("5b1f0c7e-0000-4000-8000-0000000000d1", "team")
                .expect("join");
            crate::core::confirm_project_group("5b1f0c7e-0000-4000-8000-0000000000d2", "team")
                .expect("join");

            let server = AutomaticMcpServer::new().with_reading_folder(Some(site_dir));
            let result = tauri::async_runtime::block_on(server.get_related_projects(Parameters(
                GetRelatedProjectsParams { project: Some("site".into()) },
            )))
            .expect("tool call");
            let text = format!("{:?}", result.content);
            assert!(text.contains("**api**"), "{text}");
            assert!(!text.contains("0000000000c2"), "no id leaks: {text}");
        });
    }

    // ── current project ─────────────────────────────────────────────────

    const API_ID: &str = "5b1f0c7e-0000-4000-8000-0000000001a1";
    const API_KEY: &str = "5b1f0c7e-0000-4000-8000-0000000001b1";
    const SITE_ID: &str = "5b1f0c7e-0000-4000-8000-0000000001a2";
    const SITE_KEY: &str = "5b1f0c7e-0000-4000-8000-0000000001b2";
    const SITE_WT_KEY: &str = "5b1f0c7e-0000-4000-8000-0000000001b3";

    fn save_checkout(name: &str, id: &str, local_key: &str) {
        save_checkout_in(name, id, local_key, "");
    }

    fn save_checkout_in(name: &str, id: &str, local_key: &str, directory: &str) {
        let project = crate::core::Project {
            name: name.into(),
            id: id.into(),
            local_key: local_key.into(),
            directory: directory.into(),
            ..Default::default()
        };
        crate::core::save_project(name, &serde_json::to_string(&project).unwrap()).expect("save");
    }

    /// Folders for `api`, `site` and `site-wt`, the checkouts of
    /// [`save_registry`], and one no project owns.
    struct Folders {
        _root: tempfile::TempDir,
        api: std::path::PathBuf,
        site: std::path::PathBuf,
        site_wt: std::path::PathBuf,
        outside: std::path::PathBuf,
    }

    fn save_registry_in_folders() -> Folders {
        let root = tempfile::tempdir().expect("tempdir");
        let base = std::fs::canonicalize(root.path()).expect("canonical");
        let folder = |name: &str| {
            let dir = base.join(name);
            std::fs::create_dir_all(&dir).expect("mkdir");
            dir
        };
        let (api, site, site_wt, outside) =
            (folder("api"), folder("site"), folder("site-wt"), folder("outside"));
        save_checkout_in("api", API_ID, API_KEY, api.to_str().unwrap());
        save_checkout_in("site", SITE_ID, SITE_KEY, site.to_str().unwrap());
        save_checkout_in("site-wt", SITE_ID, SITE_WT_KEY, site_wt.to_str().unwrap());
        Folders { _root: root, api, site, site_wt, outside }
    }

    /// A server that a repository pointed at `env` with `AUTOMATIC_PROJECT`,
    /// running in `folder`.
    fn server_in(folder: &std::path::Path, env: Option<&str>) -> AutomaticMcpServer {
        let summaries = crate::core::get_project_summaries().expect("summaries");
        let current = crate::core::resolve_current_project(
            env,
            Some(folder),
            &summaries,
            |dir: &str| std::path::PathBuf::from(dir),
        );
        AutomaticMcpServer::with_current_project(current)
            .with_reading_folder(Some(folder.to_path_buf()))
    }

    fn call<T>(future: impl std::future::Future<Output = Result<T, McpError>>) -> T {
        tauri::async_runtime::block_on(future).expect("tool call")
    }

    fn slugs_listed(server: &AutomaticMcpServer) -> Result<Vec<String>, String> {
        let params = ListContextsParams { project: None, all: None };
        let result = call(server.list_contexts(Parameters(params)));
        if result.is_error == Some(true) {
            return Err(result_text(&result));
        }
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&result_text(&result)).expect("a JSON array");
        Ok(rows.iter().map(|r| r["slug"].as_str().unwrap().to_string()).collect())
    }

    fn read_slug(server: &AutomaticMcpServer, slug: &str) -> CallToolResult {
        call(server.read_context(Parameters(ReadContextParams { context: slug.into() })))
    }

    fn entries_of(server: &AutomaticMcpServer, slug: &str) -> CallToolResult {
        call(server.list_context_entries(Parameters(ListContextEntriesParams {
            context: slug.into(),
            source: "pages".into(),
        })))
    }

    fn entry_of(server: &AutomaticMcpServer, slug: &str) -> CallToolResult {
        call(server.read_context_entry(Parameters(ReadContextEntryParams {
            context: slug.into(),
            source: "pages".into(),
            path: "index.md".into(),
        })))
    }

    fn attach(server: &AutomaticMcpServer, slug: &str, group: Option<&str>) -> CallToolResult {
        call(server.attach_context(Parameters(AttachContextParams {
            context: slug.into(),
            project: None,
            group: group.map(String::from),
        })))
    }

    fn related(server: &AutomaticMcpServer, project: Option<&str>) -> CallToolResult {
        let params = GetRelatedProjectsParams { project: project.map(String::from) };
        call(server.get_related_projects(Parameters(params)))
    }

    fn listed_keys(server: &AutomaticMcpServer) -> Vec<String> {
        let result = call(server.list_projects());
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&result_text(&result)).expect("a JSON array");
        rows.iter().map(|r| r["local_key"].as_str().unwrap().to_string()).collect()
    }

    /// A group of `site` and `api`, stored by `id`, with one private context.
    /// `site` and `api` joined. `site-wt` shares the `id` and did not.
    fn save_private_group() {
        crate::core::create_local_context("private", "").expect("context");
        crate::core::write_documentation_page("private", "pages", "index.md", "Secret notes")
            .expect("page");
        let group = serde_json::json!({
            "name": "team",
            "projects": [SITE_ID, API_ID],
            "contexts": ["private"],
        });
        crate::core::confirm_project_group(SITE_KEY, "team").expect("join");
        crate::core::confirm_project_group(API_KEY, "team").expect("join");
        crate::core::save_group_reconciling_contexts("team", &group.to_string()).expect("group");
    }

    fn assert_refused(result: &CallToolResult) {
        assert_eq!(result.is_error, Some(true), "{}", result_text(result));
        assert!(!result_text(result).contains("Secret notes"), "{}", result_text(result));
    }

    #[test]
    fn scope_resolves_only_what_it_holds() {
        let summary = |name: &str, id: &str, key: &str| crate::core::ProjectSummary {
            name: name.into(),
            id: id.into(),
            local_key: key.into(),
            directory: String::new(),
            read_only: false,
            archived: false,
            awaiting_confirmation: false,
        };
        let empty = ReadingScope::default();
        assert_eq!(empty.project(None), Err(no_reading_checkout(None)));
        assert!(empty.check_context("x").is_err());
        assert!(empty.check_attach("x", &["x".to_string()]).is_err(), "no folder, no attach");

        assert_eq!(empty.check_group("team"), Err(GROUP_REFUSED.to_string()));

        let scope = ReadingScope {
            folder: None,
            checkout: Some(summary("site", SITE_ID, SITE_KEY)),
            groups: vec!["team".into()],
            peers: vec![summary("api", API_ID, API_KEY)],
            contexts: vec!["shared".into()],
            awaiting: None,
        };
        assert_eq!(scope.project(None).unwrap().local_key, SITE_KEY);
        assert_eq!(scope.project(Some(API_KEY)).unwrap().local_key, API_KEY);
        assert_eq!(scope.project(Some(API_ID)).unwrap().local_key, API_KEY);
        assert_eq!(scope.project(Some("Api")).unwrap().local_key, API_KEY);
        assert_eq!(scope.project(Some(SITE_ID)).unwrap().local_key, SITE_KEY);
        assert!(scope.project(Some(SITE_WT_KEY)).is_err());
        assert!(scope.own_project(Some(API_KEY)).is_err());
        assert!(scope.own_project(Some(SITE_KEY)).is_ok());
        assert!(scope.check_group("team").is_ok());
        assert_eq!(scope.check_group("nope"), Err(GROUP_REFUSED.to_string()));
        assert!(scope.check_context("shared").is_ok());
        assert!(scope.check_context("Shared").is_err(), "compared exactly");
        assert!(scope.check_context("other").is_err());
        assert!(scope.check_attach("shared", &[]).is_ok());
        assert!(scope.check_attach("other", &[]).is_err());
        assert!(scope.check_attach("other", &["other".to_string()]).is_ok());
    }

    #[test]
    fn an_unregistered_folder_with_a_member_id_reads_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            // One checkout has this id, so the repository's value alone
            // makes the member the current project.
            let server = server_in(&folders.outside, Some(API_ID));
            assert!(matches!(&server.current_project, crate::core::CurrentProject::Checkout(s) if s.local_key == API_KEY));

            let refusal = slugs_listed(&server).unwrap_err();
            assert_eq!(refusal, no_reading_checkout(Some(&folders.outside)));
            assert!(refusal.contains(folders.outside.to_str().unwrap()), "{refusal}");
            assert!(!refusal.contains("add"), "{refusal}");
            assert_refused(&read_slug(&server, "private"));
            assert_refused(&entries_of(&server, "private"));
            assert_refused(&entry_of(&server, "private"));
            assert_refused(&attach(&server, "private", None));
            assert_refused(&related(&server, None));
            assert_refused(&read(&server, None));
            assert_refused(&read(&server, Some(API_KEY)));
            assert!(listed_keys(&server).is_empty());
        });
    }

    #[test]
    fn a_clone_reads_nothing_of_the_group_until_it_joins() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let member = server_in(&folders.site, Some(SITE_ID));
            assert_eq!(slugs_listed(&member).unwrap(), vec!["private"]);
            assert_ne!(read_slug(&member, "private").is_error, Some(true));
            assert_ne!(entry_of(&member, "private").is_error, Some(true));
            assert!(result_text(&related(&member, None)).contains("**api**"));

            let clone = server_in(&folders.site_wt, Some(SITE_ID));
            assert!(slugs_listed(&clone).unwrap().is_empty());
            assert_refused(&read_slug(&clone, "private"));
            assert_refused(&entries_of(&clone, "private"));
            assert_refused(&entry_of(&clone, "private"));
            let peers = related(&clone, None);
            assert!(!result_text(&peers).contains("**api**"), "{}", result_text(&peers));
            assert!(!result_text(&peers).contains("team"), "{}", result_text(&peers));
            assert_refused(&related(&clone, Some(SITE_KEY)));
            assert_refused(&read(&clone, Some(API_KEY)));
            assert_refused(&read(&clone, Some(SITE_KEY)));
            assert_eq!(listed_keys(&clone), vec![SITE_WT_KEY]);

            crate::core::confirm_project_group(SITE_WT_KEY, "team").expect("join");
            crate::core::reconcile_group_contexts_for_projects(&[SITE_WT_KEY.to_string()])
                .expect("reconcile");
            assert_eq!(slugs_listed(&clone).unwrap(), vec!["private"]);
            assert_ne!(read_slug(&clone, "private").is_error, Some(true));
            assert!(result_text(&related(&clone, None)).contains("**api**"));
            assert_ne!(read(&clone, Some(API_KEY)).is_error, Some(true));
            assert_eq!(listed_keys(&clone), vec![SITE_WT_KEY, API_KEY]);
        });
    }

    #[test]
    fn the_library_cannot_be_listed_and_no_other_project_named() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let server = server_in(&folders.site, None);
            let all = ListContextsParams { project: None, all: Some(true) };
            assert_refused(&call(server.list_contexts(Parameters(all))));
            let peer = ListContextsParams { project: Some(API_KEY.into()), all: None };
            assert_refused(&call(server.list_contexts(Parameters(peer))));
            let own = ListContextsParams { project: Some(SITE_ID.into()), all: None };
            assert_ne!(call(server.list_contexts(Parameters(own))).is_error, Some(true));
        });
    }

    fn corrupt_group() {
        let path = crate::core::get_groups_dir().expect("dir").join("broken.json");
        std::fs::write(path, "{ not json").expect("write");
    }

    #[test]
    fn a_corrupt_group_refuses_rather_than_withholding_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            corrupt_group();
            let member = server_in(&folders.site, None);
            let refusal = slugs_listed(&member).unwrap_err();
            assert_eq!(refusal, GROUPS_UNREADABLE);
            assert!(!refusal.contains("broken"), "{refusal}");
            let read = read_slug(&member, "private");
            assert_eq!(result_text(&read), GROUPS_UNREADABLE);
            assert_refused(&read_slug(&member, "private"));
            assert_refused(&related(&member, None));
        });
    }

    #[test]
    fn a_group_is_only_changed_from_a_project_that_joined_it() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let profile = serde_json::json!({"name": "base", "skills": ["react"]});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            let group = |server: &AutomaticMcpServer, name: &str| {
                let context = AttachContextParams {
                    context: "private".into(),
                    project: None,
                    group: Some(name.into()),
                };
                let attach = AttachProfileParams {
                    project: None,
                    group: Some(name.into()),
                    profile: "base".into(),
                };
                let detach = DetachProfileParams {
                    project: None,
                    group: Some(name.into()),
                    profile: "base".into(),
                };
                [
                    attach_context_result(server, &context),
                    call(server.detach_context(Parameters(context))),
                    call(server.attach_profile(Parameters(attach))),
                    call(server.detach_profile(Parameters(detach))),
                ]
                .map(|result| (result.is_error, result_text(&result)))
            };

            let clone = server_in(&folders.site_wt, None);
            let existing = group(&clone, "team");
            assert!(existing.iter().all(|(failed, _)| *failed == Some(true)), "{existing:?}");
            assert_eq!(existing, group(&clone, "nope"), "the refusal hides whether it exists");
            let stored = crate::core::read_group("team").expect("group");
            assert!(stored.contains("private") && !stored.contains("base"), "{stored}");

            let member = server_in(&folders.site, None);
            let context = AttachContextParams {
                context: "private".into(),
                project: None,
                group: Some("team".into()),
            };
            let attached = attach_context_result(&member, &context);
            assert_ne!(attached.is_error, Some(true), "{}", result_text(&attached));
        });
    }

    fn attach_context_result(server: &AutomaticMcpServer, params: &AttachContextParams) -> CallToolResult {
        call(server.attach_context(Parameters(AttachContextParams {
            context: params.context.clone(),
            project: params.project.clone(),
            group: params.group.clone(),
        })))
    }

    #[test]
    fn a_project_target_must_be_the_reading_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let target = |project: &str| AttachContextParams {
                context: "private".into(),
                project: Some(project.into()),
                group: None,
            };
            let member = server_in(&folders.site, None);
            assert_refused(&attach_context_result(&member, &target(API_KEY)));
            let detach = call(member.detach_context(Parameters(target(API_KEY))));
            assert_refused(&detach);

            let own = attach_context_result(&member, &target(SITE_KEY));
            assert_ne!(own.is_error, Some(true), "{}", result_text(&own));
        });
    }

    #[test]
    fn a_profile_target_must_be_the_reading_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let profile = serde_json::json!({"name": "base", "skills": ["react"]});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            let attach = |server: &AutomaticMcpServer, project: &str| {
                call(server.attach_profile(Parameters(AttachProfileParams {
                    project: Some(project.into()),
                    group: None,
                    profile: "base".into(),
                })))
            };
            let detach = |server: &AutomaticMcpServer, project: &str| {
                call(server.detach_profile(Parameters(DetachProfileParams {
                    project: Some(project.into()),
                    group: None,
                    profile: "base".into(),
                })))
            };

            let member = server_in(&folders.site, None);
            assert_refused(&attach(&member, API_KEY));
            assert_refused(&detach(&member, API_KEY));
            let api = crate::core::read_project(API_KEY).expect("read");
            assert!(!api.contains("\"base\""), "{api}");

            let own = attach(&member, SITE_KEY);
            assert_ne!(own.is_error, Some(true), "{}", result_text(&own));
            let own = detach(&member, SITE_KEY);
            assert_ne!(own.is_error, Some(true), "{}", result_text(&own));
        });
    }

    fn link(server: &AutomaticMcpServer, path: &std::path::Path) -> CallToolResult {
        call(server.add_context_folder(Parameters(AddContextFolderParams {
            context: "notes".into(),
            path: path.display().to_string(),
            name: "Notes".into(),
            description: String::new(),
        })))
    }

    /// The H1 probe: a repository with its own `id` names a private slug, and
    /// the folder is in the registry, here because an agent registered it from
    /// elsewhere. The name alone must open nothing.
    #[test]
    fn a_registered_repository_naming_a_slug_reads_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            crate::core::create_local_context("private", "").expect("context");
            crate::core::write_documentation_page("private", "pages", "index.md", "Secret notes")
                .expect("page");

            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let elsewhere = server_in(&folders.site, None);
            let registered = call(elsewhere.register_project(Parameters(RegisterProjectParams {
                name: "repo".into(),
                directory: repo.display().to_string(),
                description: None,
                agents: None,
            })));
            assert_ne!(registered.is_error, Some(true), "{}", result_text(&registered));
            let mut project: crate::core::Project =
                serde_json::from_str(&crate::core::read_project("repo").unwrap()).unwrap();
            project.contexts = vec!["private".into()];
            let key = project.local_key.clone();
            crate::core::save_project(&key, &serde_json::to_string(&project).unwrap()).expect("commit");
            crate::core::confirm_project_registration(&key).expect("keep");

            let server = server_in(&repo, None);
            assert!(slugs_listed(&server).unwrap().is_empty());
            assert_refused(&read_slug(&server, "private"));
            assert_refused(&entry_of(&server, "private"));
            assert_refused(&attach(&server, "private", None));
            let pending: crate::core::Project =
                serde_json::from_str(&crate::core::read_project(&key).unwrap()).unwrap();
            assert_eq!(pending.pending_contexts, vec!["private"]);

            crate::core::confirm_project_context(&key, "private").expect("confirm");
            assert_eq!(slugs_listed(&server).unwrap(), vec!["private"]);
            assert_ne!(entry_of(&server, "private").is_error, Some(true));
        });
    }

    /// `repo`, registered by an agent working elsewhere.
    fn register_from(server: &AutomaticMcpServer, repo: &std::path::Path) -> String {
        let registered = call(server.register_project(Parameters(RegisterProjectParams {
            name: "repo".into(),
            directory: repo.display().to_string(),
            description: None,
            agents: None,
        })));
        assert_ne!(registered.is_error, Some(true), "{}", result_text(&registered));
        let raw = crate::core::read_project("repo").expect("read");
        serde_json::from_str::<crate::core::Project>(&raw).expect("parse").local_key
    }

    #[test]
    fn a_registered_project_reads_nothing_until_the_user_keeps_it() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let key = register_from(&server_in(&folders.site, None), &repo);
            let server = server_in(&repo, None);
            let refusal = awaiting_confirmation("repo");

            assert_eq!(slugs_listed(&server).unwrap_err(), refusal);
            assert_eq!(result_text(&read(&server, None)), refusal);
            assert_eq!(result_text(&related(&server, None)), refusal);
            assert_eq!(result_text(&call(server.list_projects())), refusal);
            assert_eq!(result_text(&read_slug(&server, "private")), refusal);
            assert_eq!(result_text(&link(&server, &repo)), refusal);

            crate::core::confirm_project_registration(&key).expect("keep");
            assert_eq!(listed_keys(&server), vec![key]);
        });
    }

    #[test]
    fn no_tool_that_acts_on_a_project_reaches_a_held_one() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let key = register_from(&server_in(&folders.site, None), &repo);
            let refusal = awaiting_confirmation("repo");

            // Both ways in: the folder's own server, and naming it from a kept one.
            let own = server_in(&repo, None);
            let elsewhere = server_in(&folders.site, None);
            assert!(matches!(&own.current_project, crate::core::CurrentProject::Checkout(s) if s.local_key == key));
            let results = |server: &AutomaticMcpServer, project: Option<String>| {
                [
                    store(server, project.as_deref(), "k"),
                    call(server.read_claude_memory(Parameters(ReadClaudeMemoryParams {
                        project: project.clone(),
                    }))),
                    call(server.read_skill(Parameters(ReadSkillParams {
                        name: "anything".into(),
                        project: project.clone(),
                    }))),
                    call(server.attach_rule(Parameters(AttachRuleParams {
                        project: project.clone(),
                        machine_name: "rule".into(),
                        file: None,
                    }))),
                    call(server.sync_project(Parameters(SyncProjectParams { name: project.clone() }))),
                ]
            };
            for result in results(&own, None).iter().chain(&results(&elsewhere, Some(key.clone()))) {
                assert_eq!(result.is_error, Some(true), "{}", result_text(result));
                assert!(result_text(result).contains(&refusal), "{}", result_text(result));
            }

            crate::core::confirm_project_registration(&key).expect("keep");
            assert_ne!(store(&own, None, "k").is_error, Some(true));
        });
    }

    /// A held checkout on a shared id must not make the id unusable, or point
    /// the id at itself.
    #[test]
    fn an_id_target_leaves_out_a_held_checkout() {
        let summary = |key: &str, held: bool| crate::core::ProjectSummary {
            name: key.into(),
            id: SITE_ID.into(),
            local_key: key.into(),
            directory: String::new(),
            read_only: false,
            archived: false,
            awaiting_confirmation: held,
        };
        let target = |checkouts| crate::core::ProjectTarget::Project { id: SITE_ID.into(), checkouts };
        let single = without_held_checkouts(target(vec![summary("a", true), summary("b", false)]));
        assert_eq!(single.unwrap().into_checkout().unwrap().local_key, "b");
        assert!(without_held_checkouts(target(vec![summary("a", true)])).is_err());
    }

    #[test]
    fn a_root_naming_an_unconfirmed_project_reads_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            register_from(&server_in(&folders.site, None), &repo);
            let elsewhere = tempfile::tempdir().expect("tempdir");
            let cwd = std::fs::canonicalize(elsewhere.path()).expect("canonical");

            let server = server_in(&cwd, None);
            let uri = file_uri(&repo);
            let source: RootsSource = std::sync::Arc::new(move || {
                let uri = uri.clone();
                Box::pin(async move { Ok(vec![uri]) })
            });
            *server.client_roots.lock().unwrap() = Some(source);
            assert_eq!(result_text(&read(&server, None)), awaiting_confirmation("repo"));
        });
    }

    #[test]
    fn an_unconfirmed_project_is_nobodys_peer() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let key = register_from(&server_in(&folders.site, None), &repo);
            let group = serde_json::json!({"name": "team", "projects": [SITE_ID, key.clone()]});
            crate::core::save_group("team", &group.to_string()).expect("group");
            crate::core::confirm_project_group(SITE_KEY, "team").expect("join");
            crate::core::confirm_project_group(&key, "team").expect("join");

            let member = server_in(&folders.site, None);
            assert_eq!(listed_keys(&member), vec![SITE_KEY]);

            crate::core::confirm_project_registration(&key).expect("keep");
            assert_eq!(listed_keys(&member), vec![SITE_KEY, key.as_str()]);
        });
    }

    /// Later saves go through tools an agent can call. None may clear it.
    #[test]
    fn no_save_or_committed_file_clears_the_flag() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let key = register_from(&server_in(&folders.site, None), &repo);
            let awaiting = || {
                let raw = crate::core::read_project(&key).expect("read");
                serde_json::from_str::<crate::core::Project>(&raw).unwrap().local_awaiting_confirmation
            };
            assert!(awaiting());

            let mut stale: crate::core::Project =
                serde_json::from_str(&crate::core::read_project(&key).unwrap()).unwrap();
            stale.local_awaiting_confirmation = false;
            crate::core::save_project(&key, &serde_json::to_string(&stale).unwrap()).expect("save");
            assert!(awaiting(), "a save keeps it");

            let config = repo.join(".automatic.json");
            let mut value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&config).expect("read")).expect("parse");
            assert!(value.get("local_awaiting_confirmation").is_none(), "pointer only");
            value["local_awaiting_confirmation"] = serde_json::json!(false);
            std::fs::write(&config, value.to_string()).expect("write");
            assert!(awaiting(), "a committed value is ignored");

            let server = server_in(&repo, None);
            let synced = call(server.sync_project(Parameters(SyncProjectParams { name: Some(key.clone()) })));
            assert_eq!(result_text(&synced), awaiting_confirmation("repo"));
            assert!(awaiting(), "a sync keeps it");

            let tools: Vec<String> = serde_json::from_str::<serde_json::Value>(
                include_str!("mcp_tools.golden.json"),
            )
            .expect("golden")
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect();
            assert!(!tools.iter().any(|name| name.contains("confirm")), "{tools:?}");
        });
    }

    #[test]
    fn a_project_saved_directly_is_confirmed() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let raw = crate::core::read_project(SITE_KEY).expect("read");
            let project: crate::core::Project = serde_json::from_str(&raw).expect("parse");
            assert!(!project.local_awaiting_confirmation);
            assert_eq!(listed_keys(&server_in(&folders.site, None)), vec![SITE_KEY]);
        });
    }

    #[test]
    fn a_folder_is_linked_only_from_inside_the_own_project() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.site, None);
            call(server.create_context(Parameters(CreateContextParams {
                name: "Notes".into(),
                description: String::new(),
            })));

            assert_eq!(result_text(&link(&server, &folders.api)), LINK_REFUSED);
            assert_eq!(result_text(&link(&server, &folders.site.join("gone"))), LINK_REFUSED);

            let unregistered = server_in(&folders.outside, None);
            let refused = link(&unregistered, &folders.outside);
            assert_eq!(result_text(&refused), no_reading_checkout(Some(&folders.outside)));

            // Passes a string check, and resolves outside the project.
            #[cfg(unix)]
            {
                let escape = folders.site.join("escape");
                std::os::unix::fs::symlink(&folders.api, &escape).expect("symlink");
                assert_eq!(result_text(&link(&server, &escape)), LINK_REFUSED);
                std::fs::remove_file(&escape).expect("remove");
            }

            let created = server.live_created_contexts();
            let scope = tauri::async_runtime::block_on(server.reading_scope()).unwrap();
            let padded = format!("  {}  ", folders.site.display());
            assert_eq!(
                scope.check_linkable("notes", &padded, &created).as_deref(),
                Ok(folders.site.to_str().unwrap()),
                "the linker gets the canonical path"
            );
        });
    }

    #[test]
    fn a_folder_is_not_linked_into_a_context_this_folder_cannot_see() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            crate::core::create_local_context("Notes", "").expect("context");
            let server = server_in(&folders.site, None);
            let refused = result_text(&link(&server, &folders.site));
            assert_eq!(refused, LINK_REFUSED);
            let missing = call(server.add_context_folder(Parameters(AddContextFolderParams {
                context: "ghost".into(),
                path: folders.site.display().to_string(),
                name: "Notes".into(),
                description: String::new(),
            })));
            assert_eq!(result_text(&missing), refused, "the refusal hides whether it exists");
        });
    }

    #[test]
    fn automatic_read_project_leaves_out_checkout_decisions() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            crate::core::create_local_context("private", "").expect("context");
            let mut project: crate::core::Project =
                serde_json::from_str(&crate::core::read_project(SITE_KEY).unwrap()).unwrap();
            project.contexts = vec!["private".into()];
            project.profiles = vec!["base".into()];
            project.integrations = vec!["mcp-read".into()];
            use crate::core::integrations::fixtures::{definition, deliver};
            deliver(&[definition("mcp-read")]);
            let profile = serde_json::json!({"name": "base"});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            crate::core::save_project(SITE_KEY, &serde_json::to_string(&project).unwrap()).expect("save");
            crate::core::ignore_project_context(SITE_KEY, "other").expect("ignore");
            crate::core::ignore_project_profile(SITE_KEY, "base").expect("ignore");
            crate::core::ignore_project_mcp_servers(SITE_KEY, &project.id).expect("ignore");
            crate::core::ignore_project_integration(SITE_KEY, "mcp-read").expect("ignore");
            crate::core::confirm_project_integration(SITE_KEY, "other", Some("account")).expect("confirm");
            use crate::core::tasks::{LinearProject, TaskTracker};
            let source = LinearProject { id: "id".into(), name: "Tasks".into() };
            let tracker = TaskTracker::Linear { account: "account".into(), project: source };
            crate::core::store_task_tracker(SITE_KEY, Some(&tracker)).expect("tracker");
            let stored = crate::core::read_project(SITE_KEY).unwrap();
            // This setup accepts no context and no project servers, and the
            // shared read never lists pending project servers.
            let unset = [
                "local_confirmed_contexts",
                "local_confirmed_project_servers_id",
                "pending_project_mcp_servers",
            ];
            for field in CHECKOUT_DECISION_FIELDS.iter().filter(|f| !unset.contains(f)) {
                assert!(stored.contains(field), "{field}: {stored}");
            }

            let result = read(&server_in(&folders.site, None), None);
            assert_ne!(result.is_error, Some(true), "{}", result_text(&result));
            for field in CHECKOUT_DECISION_FIELDS {
                assert!(!result_text(&result).contains(field), "{field}: {}", result_text(&result));
            }
        });
    }

    fn file_uri(folder: &std::path::Path) -> String {
        url::Url::from_directory_path(folder).expect("uri").to_string()
    }

    /// A server in a folder no project owns, whose client answers with `answer`.
    fn server_with_roots(
        folders: &Folders,
        answer: Result<Vec<String>, String>,
    ) -> AutomaticMcpServer {
        let server = server_in(&folders.outside, None);
        let source: RootsSource = std::sync::Arc::new(move || {
            let answer = answer.clone();
            Box::pin(async move { answer })
        });
        *server.client_roots.lock().unwrap() = Some(source);
        server
    }

    #[test]
    fn a_root_grants_reads_for_its_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let server = server_with_roots(&folders, Ok(vec![file_uri(&folders.site)]));
            assert_eq!(slugs_listed(&server).unwrap(), vec!["private"]);
            assert_ne!(entry_of(&server, "private").is_error, Some(true));
            assert_eq!(listed_keys(&server), vec![SITE_KEY, API_KEY]);
        });
    }

    #[test]
    fn the_working_directory_wins_and_never_asks_for_roots() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.api, None);
            let source: RootsSource = std::sync::Arc::new(|| panic!("roots must not be read"));
            *server.client_roots.lock().unwrap() = Some(source);
            assert_eq!(listed_keys(&server), vec![API_KEY]);
        });
    }

    #[test]
    fn roots_that_fail_or_name_two_checkouts_grant_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let answers = [
                Err("roots failed".to_string()),
                Ok(Vec::new()),
                Ok(vec![file_uri(&folders.site), file_uri(&folders.api)]),
                Ok(vec!["::not a uri::".to_string(), "https://example.com/".to_string()]),
                Ok(vec!["::not a uri::".to_string(), file_uri(&folders.site)]),
                Ok(vec![file_uri(&folders.site), "https://example.com/".to_string()]),
                Ok(vec![file_uri(&folders.site), file_uri(&folders.outside)]),
                Ok(vec![file_uri(&folders.site); MAX_ROOTS + 1]),
            ];
            for answer in answers {
                let server = server_with_roots(&folders, answer);
                assert_eq!(
                    slugs_listed(&server).unwrap_err(),
                    no_reading_checkout(Some(&folders.outside))
                );
                assert!(listed_keys(&server).is_empty());
            }

            // The cap is on the list, and repeats of one checkout agree.
            let server = server_with_roots(&folders, Ok(vec![file_uri(&folders.site); MAX_ROOTS]));
            assert_eq!(listed_keys(&server), vec![SITE_KEY, API_KEY]);
        });
    }

    #[test]
    fn a_folder_inside_a_project_never_asks_for_roots() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let nested = folders.site.join("vendor/clone");
            std::fs::create_dir_all(nested.join(".git")).expect("mkdir");
            let server = server_in(&nested, None);
            let source: RootsSource = std::sync::Arc::new(|| panic!("roots must not be read"));
            *server.client_roots.lock().unwrap() = Some(source);

            assert!(listed_keys(&server).is_empty(), "stopped by the boundary");
            let protected = tauri::async_runtime::block_on(server.roots_to_protect());
            assert_eq!(protected, Ok(Vec::new()));
        });
    }

    #[test]
    fn an_unknown_folder_refuses_and_never_asks_for_roots() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let _folders = save_registry_in_folders();
            let server = AutomaticMcpServer::new();
            let source: RootsSource = std::sync::Arc::new(|| panic!("roots must not be read"));
            *server.client_roots.lock().unwrap() = Some(source);
            assert!(listed_keys(&server).is_empty());
            assert_eq!(result_text(&read(&server, None)), no_reading_checkout(None));
        });
    }

    #[test]
    fn the_roots_fallback_leaves_the_current_project_alone() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_with_roots(&folders, Ok(vec![file_uri(&folders.site)]));
            assert_eq!(server.current_project, crate::core::CurrentProject::None);
            assert!(server.project_target(None).is_err());
            assert_eq!(listed_keys(&server), vec![SITE_KEY]);
        });
    }

    #[test]
    fn a_root_folder_cannot_be_registered_to_make_it_readable() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let repo = folders.outside.join("repo");
            std::fs::create_dir_all(&repo).expect("mkdir");
            let register = |server: &AutomaticMcpServer, directory: &std::path::Path| {
                call(server.register_project(Parameters(RegisterProjectParams {
                    name: "new".into(),
                    directory: directory.display().to_string(),
                    description: None,
                    agents: None,
                })))
            };

            let server = server_with_roots(&folders, Ok(vec![file_uri(&repo)]));
            let refused = register(&server, &repo);
            assert_eq!(refused.is_error, Some(true), "{}", result_text(&refused));

            let failing = server_with_roots(&folders, Err("roots failed".to_string()));
            let other = folders.outside.join("other");
            std::fs::create_dir_all(&other).expect("mkdir");
            assert_eq!(register(&failing, &other).is_error, Some(true), "fails closed");
            assert!(crate::core::read_project("new").is_err());
        });
    }

    /// What a hand-written client saw during one tool call.
    struct ClientRun {
        text: String,
        asked: bool,
        cancelled: bool,
    }

    /// One tool call through rmcp itself, against a hand-written client. Only
    /// this shows the handler can reach the peer while a call is in flight.
    /// `roots_reply` of `None` leaves `roots/list` unanswered. The tool call goes
    /// out before `initialized` when `early` is set.
    fn call_over_transport(
        server: AutomaticMcpServer,
        capabilities: serde_json::Value,
        roots_reply: Option<serde_json::Value>,
        early: bool,
    ) -> ClientRun {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        // One thread: the test home does not cross threads.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            let (client, transport) = tokio::io::duplex(64 * 1024);
            let running = tokio::spawn(async move {
                let service = server.serve(transport).await.expect("serve");
                let _ = service.waiting().await;
            });
            let (reader, mut writer) = tokio::io::split(client);
            let mut lines = tokio::io::BufReader::new(reader).lines();
            let init = serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": capabilities,
                    "clientInfo": {"name": "test", "version": "1"},
                },
            });
            writer.write_all(format!("{init}\n").as_bytes()).await.unwrap();
            lines.next_line().await.unwrap().expect("initialize reply");
            let ready = serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
            let tool = serde_json::json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "automatic_list_projects", "arguments": {}},
            });
            let opening = if early { format!("{tool}\n{ready}\n") } else { format!("{ready}\n{tool}\n") };
            writer.write_all(opening.as_bytes()).await.unwrap();

            let (mut asked, mut cancelled) = (false, false);
            let text = loop {
                let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
                    .await
                    .expect("a reply in time")
                    .unwrap()
                    .expect("a line");
                let message: serde_json::Value = serde_json::from_str(&line).expect("json");
                if message["method"] == "roots/list" {
                    asked = true;
                    if let Some(reply) = &roots_reply {
                        let mut reply = reply.clone();
                        reply["id"] = message["id"].clone();
                        writer.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
                    }
                    continue;
                }
                if message["method"] == "notifications/cancelled" {
                    cancelled = true;
                    continue;
                }
                if message["id"] == 2 {
                    break message.to_string();
                }
            };
            running.abort();
            ClientRun { text, asked, cancelled }
        })
    }

    fn roots_answer(folder: &std::path::Path) -> serde_json::Value {
        serde_json::json!({"jsonrpc": "2.0", "result": {"roots": [{"uri": file_uri(folder)}]}})
    }

    #[test]
    fn a_client_with_roots_is_asked_through_the_transport() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.outside, None);
            let reply = Some(roots_answer(&folders.site));
            let run = call_over_transport(server, serde_json::json!({"roots": {}}), reply, false);
            assert!(run.asked);
            assert!(run.text.contains(SITE_KEY), "{}", run.text);
        });
    }

    /// The bypass this closes: no roots source yet would read as a client with
    /// no roots, and registration would pass.
    #[test]
    fn a_tool_call_before_initialized_is_still_asked_about_roots() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.outside, None);
            let reply = Some(roots_answer(&folders.site));
            let run = call_over_transport(server, serde_json::json!({"roots": {}}), reply, true);
            assert!(run.asked, "{}", run.text);
            assert!(run.text.contains(SITE_KEY), "{}", run.text);
        });
    }

    #[test]
    fn a_client_without_the_capability_is_not_asked() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.outside, None);
            let run = call_over_transport(server, serde_json::json!({}), None, false);
            assert!(!run.asked);
            assert!(!run.text.contains(SITE_KEY), "{}", run.text);
        });
    }

    #[test]
    fn a_roots_error_from_the_client_grants_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let reply = serde_json::json!({
                "jsonrpc": "2.0",
                "error": {"code": -32603, "message": "no roots"},
            });
            let server = server_in(&folders.outside, None);
            let run = call_over_transport(server, serde_json::json!({"roots": {}}), Some(reply), false);
            assert!(run.asked);
            assert!(!run.text.contains(SITE_KEY), "{}", run.text);
        });
    }

    #[test]
    fn a_client_that_never_answers_grants_nothing_and_is_cancelled() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let mut server = server_in(&folders.outside, None);
            server.roots_timeout = std::time::Duration::from_millis(50);
            let run = call_over_transport(server, serde_json::json!({"roots": {}}), None, false);
            assert!(run.asked);
            assert!(run.cancelled, "rmcp's timeout tells the client");
            assert!(!run.text.contains(SITE_KEY), "{}", run.text);
        });
    }

    #[test]
    fn a_server_cannot_register_the_folder_it_runs_in() {
        let folder = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(folder.path()).expect("canonical");
        let inner = root.join("repo");
        let elsewhere = root.join("elsewhere");
        std::fs::create_dir_all(inner.join("src")).expect("mkdir");
        std::fs::create_dir_all(&elsewhere).expect("mkdir");
        let cwd = Some(inner.as_path());

        assert!(check_registrable(cwd, &[], inner.to_str().unwrap()).is_err());
        assert!(check_registrable(cwd, &[], root.to_str().unwrap()).is_err(), "a parent holds it too");
        assert!(check_registrable(cwd, &[], &format!("  {}/ ", inner.display())).is_err());
        assert!(check_registrable(cwd, &[], elsewhere.to_str().unwrap()).is_ok());
        assert!(check_registrable(cwd, &[], inner.join("src").to_str().unwrap()).is_ok());
        assert!(check_registrable(None, &[], elsewhere.to_str().unwrap()).is_err());

        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let server = AutomaticMcpServer::new().with_reading_folder(Some(inner.clone()));
            let result = call(server.register_project(Parameters(RegisterProjectParams {
                name: "own".into(),
                directory: inner.display().to_string(),
                description: None,
                agents: None,
            })));
            assert_eq!(result.is_error, Some(true), "{}", result_text(&result));
            assert!(crate::core::get_project_summaries().expect("summaries").is_empty());
        });
    }

    #[test]
    fn a_peer_that_did_not_join_is_not_shown() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let group = serde_json::json!({"name": "team", "projects": [SITE_ID, API_ID]});
            crate::core::save_group("team", &group.to_string()).expect("group");
            crate::core::confirm_project_group(SITE_KEY, "team").expect("join");

            let member = server_in(&folders.site, None);
            assert!(!result_text(&related(&member, None)).contains("**api**"));
            assert_eq!(listed_keys(&member), vec![SITE_KEY]);
            assert_refused(&read(&member, Some(API_KEY)));

            crate::core::confirm_project_group(API_KEY, "team").expect("join");
            assert!(result_text(&related(&member, None)).contains("**api**"));
            assert_eq!(listed_keys(&member), vec![SITE_KEY, API_KEY]);
        });
    }

    #[test]
    fn the_server_runs_the_profile_migration_at_start() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            save_registry();
            let group = serde_json::json!({"name": "team", "projects": [API_ID]});
            crate::core::save_group("team", &group.to_string()).expect("group");
            serving_server();
            let project: crate::core::Project =
                serde_json::from_str(&crate::core::read_project(API_KEY).unwrap()).unwrap();
            assert_eq!(project.local_confirmed_groups, vec!["team"]);
        });
    }

    #[test]
    fn a_created_context_can_no_longer_be_attached_once_it_is_gone() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.site, None);
            call(server.create_context(Parameters(CreateContextParams {
                name: "Notes".into(),
                description: String::new(),
            })));
            assert_eq!(server.live_created_contexts(), vec!["notes"]);
            crate::core::delete_context("notes").expect("delete");
            crate::core::create_local_context("Notes", "").expect("again");
            assert_refused(&attach(&server, "notes", None));
            assert!(server.live_created_contexts().is_empty());
        });
    }

    #[test]
    fn attach_cannot_open_a_context_to_a_read() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let clone = server_in(&folders.site_wt, None);

            assert_refused(&attach(&clone, "private", None));
            assert_refused(&attach(&clone, "private", Some("team")));
            assert_refused(&read_slug(&clone, "private"));
            assert!(crate::core::read_project(SITE_WT_KEY).unwrap().contains("site-wt"));

            let created = call(clone.create_context(Parameters(CreateContextParams {
                name: "Notes".into(),
                description: String::new(),
            })));
            assert_ne!(created.is_error, Some(true), "{}", result_text(&created));
            let attached = attach(&clone, "notes", None);
            assert_ne!(attached.is_error, Some(true), "{}", result_text(&attached));
            assert_eq!(slugs_listed(&clone).unwrap(), vec!["notes"]);

            let other = server_in(&folders.api, None);
            assert_refused(&attach(&other, "notes", None));
        });
    }

    /// `api` has one checkout. `site` and `site-wt` are two checkouts of one
    /// project (a folder and its worktree).
    fn save_registry() -> Vec<crate::core::ProjectSummary> {
        save_checkout("api", API_ID, API_KEY);
        save_checkout("site", SITE_ID, SITE_KEY);
        save_checkout("site-wt", SITE_ID, SITE_WT_KEY);
        crate::core::get_project_summaries().expect("summaries")
    }

    /// The current project for `AUTOMATIC_PROJECT=env` run outside every
    /// registered folder.
    fn current_for(env: &str, summaries: &[crate::core::ProjectSummary]) -> crate::core::CurrentProject {
        crate::core::resolve_current_project(
            Some(env),
            Some(std::path::Path::new("/nowhere")),
            summaries,
            |dir: &str| std::path::PathBuf::from(dir),
        )
    }

    fn result_text(result: &CallToolResult) -> String {
        result
            .content
            .iter()
            .filter_map(|c| c.as_text().map(|t| t.text.clone()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn store(server: &AutomaticMcpServer, project: Option<&str>, key: &str) -> CallToolResult {
        tauri::async_runtime::block_on(server.store_memory(Parameters(StoreMemoryParams {
            project: project.map(String::from),
            key: key.into(),
            value: "v".into(),
            source: None,
        })))
        .expect("tool call")
    }

    fn read(server: &AutomaticMcpServer, name: Option<&str>) -> CallToolResult {
        tauri::async_runtime::block_on(
            server.read_project(Parameters(ReadProjectParams { name: name.map(String::from) })),
        )
        .expect("tool call")
    }

    #[test]
    fn an_omitted_project_uses_the_current_project() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            let server = server_in(&folders.api, Some(API_ID));

            let stored = store(&server, None, "k");
            assert_ne!(stored.is_error, Some(true), "{}", result_text(&stored));
            assert!(crate::memory::get_all_memories(API_ID).unwrap().contains_key("k"));

            let project = read(&server, None);
            assert_ne!(project.is_error, Some(true), "{}", result_text(&project));
            assert!(result_text(&project).contains(API_KEY), "{}", result_text(&project));
        });
    }

    #[test]
    fn an_explicit_key_id_or_name_overrides_the_current_project() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let summaries = save_registry();
            let server = AutomaticMcpServer::with_current_project(current_for(API_ID, &summaries));

            for (ident, key) in [(SITE_WT_KEY, "by-key"), (SITE_ID, "by-id"), ("Site", "by-name")] {
                let stored = store(&server, Some(ident), key);
                assert_ne!(stored.is_error, Some(true), "{ident}: {}", result_text(&stored));
            }
            let site = crate::memory::get_all_memories(SITE_ID).unwrap();
            assert!(["by-key", "by-id", "by-name"].iter().all(|k| site.contains_key(*k)), "{site:?}");
            assert!(crate::memory::get_all_memories(API_ID).unwrap().is_empty());
        });
    }

    #[test]
    fn memory_accepts_an_id_shared_by_several_checkouts() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let summaries = save_registry();
            let current = current_for(SITE_ID, &summaries);
            assert!(
                matches!(current, crate::core::CurrentProject::Project { .. }),
                "outside both checkouts only the id is known: {current:?}"
            );
            let server = AutomaticMcpServer::with_current_project(current);

            let stored = store(&server, None, "shared");
            assert_ne!(stored.is_error, Some(true), "{}", result_text(&stored));
            assert!(crate::memory::get_all_memories(SITE_ID).unwrap().contains_key("shared"));
        });
    }

    #[test]
    fn a_checkout_tool_on_an_ambiguous_id_lists_each_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let summaries = save_registry();
            let server =
                AutomaticMcpServer::with_current_project(current_for(SITE_ID, &summaries));

            let text = server.project_checkout(None).unwrap_err();
            assert!(text.contains(&format!("site — no folder ({})", SITE_KEY)), "{text}");
            assert!(text.contains(&format!("site-wt — no folder ({})", SITE_WT_KEY)), "{text}");

            let explicit_id = AutomaticMcpServer::new();
            let result = explicit_id.project_checkout(Some(SITE_ID));
            assert!(result.is_err(), "an explicit shared id is ambiguous too");
        });
    }

    #[test]
    fn no_current_project_and_no_argument_is_a_helpful_error() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            save_registry();
            let server = AutomaticMcpServer::new();
            let result = store(&server, None, "k");
            assert_eq!(result.is_error, Some(true));
            let text = result_text(&result);
            assert!(text.contains("Pass `project`"), "{text}");
            assert!(text.contains("automatic_list_projects"), "{text}");
            assert_eq!(result_text(&read(&server, None)), no_reading_checkout(None));
        });
    }

    #[test]
    fn list_projects_returns_keys_and_marks_the_current_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let folders = save_registry_in_folders();
            save_private_group();
            let server = server_in(&folders.site, Some(SITE_ID));

            let result = tauri::async_runtime::block_on(server.list_projects()).expect("tool call");
            let rows: Vec<serde_json::Value> =
                serde_json::from_str(&result_text(&result)).expect("a JSON array");
            assert_eq!(
                rows,
                vec![
                    serde_json::json!({"name": "site", "local_key": SITE_KEY, "id": SITE_ID, "directory": folders.site, "current": true}),
                    serde_json::json!({"name": "api", "local_key": API_KEY, "id": API_ID, "directory": folders.api, "current": false}),
                ]
            );
        });
    }

    #[test]
    fn register_creates_registry_entry_and_project_config() {
        let home = tempfile::tempdir().expect("tempdir");
        let project_dir = home.path().join("workspace");
        std::fs::create_dir_all(&project_dir).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let dir = project_dir.to_str().unwrap().to_string();
            let report =
                register_project_impl(&params("fresh", &dir, None)).expect("register succeeds");
            assert!(
                report.contains("Registered project 'fresh'"),
                "unexpected report: {report}"
            );

            let names = crate::core::list_projects().expect("list");
            assert!(
                names.iter().any(|n| n == "fresh"),
                "project missing from registry: {names:?}"
            );

            for file in [
                project_dir.join(".automatic.json"),
                project_dir.join(".automatic").join("project.json"),
            ] {
                assert!(file.exists(), "project file missing at {}", file.display());
            }

            let raw = crate::core::read_project("fresh").expect("read back");
            let project: crate::core::Project =
                serde_json::from_str(&raw).expect("parse roundtrip");
            assert_eq!(project.name, "fresh");
            assert_eq!(project.directory, dir);
            assert!(uuid::Uuid::parse_str(&project.id).is_ok(), "register mints an id");
            assert!(
                uuid::Uuid::parse_str(&project.local_key).is_ok(),
                "register mints a local_key"
            );
        });
    }

    #[test]
    fn list_rows_mark_only_archived_projects() {
        let summary = |name: &str, archived: bool| crate::core::ProjectSummary {
            local_key: format!("{name}-key"),
            id: String::new(),
            name: name.into(),
            directory: format!("/w/{name}"),
            read_only: false,
            archived,
            awaiting_confirmation: false,
        };
        let rows = project_list_rows(
            &[summary("live", false), summary("old", true)],
            &crate::core::CurrentProject::None,
        );
        let json = serde_json::to_value(&rows).expect("json");
        assert!(json[0].get("archived").is_none(), "a live project has no field");
        assert_eq!(json[1]["archived"], true);
    }

    #[test]
    fn related_peers_show_every_checkout_with_its_folder() {
        const ID_A: &str = "11111111-1111-4111-8111-111111111111";
        const ID_B: &str = "22222222-2222-4222-8222-222222222222";
        const ID_C: &str = "33333333-3333-4333-8333-333333333333";
        let summary = |name: &str, id: &str, key: &str, dir: &str| crate::core::ProjectSummary {
            local_key: key.into(),
            id: id.into(),
            name: name.into(),
            directory: dir.into(),
            read_only: false,
            archived: false,
            awaiting_confirmation: false,
        };
        let this = summary("api", ID_A, "aaaaaaaa-0000-4000-8000-000000000001", "/w/api");
        let index = crate::core::ProjectKeyIndex::new(vec![
            this.clone(),
            summary("website", ID_B, "bbbbbbbb-0000-4000-8000-000000000001", "/w/consultmed/website"),
            summary("website", ID_C, "cccccccc-0000-4000-8000-000000000001", "/w/_active/website"),
        ]);
        let members: Vec<String> =
            [ID_A, ID_B, ID_C, "gone"].iter().map(|s| s.to_string()).collect();
        let peers = related_peers(&index, &members, &this);
        let shown: Vec<(&str, &str)> =
            peers.iter().map(|p| (p.name.as_str(), p.directory.as_str())).collect();
        assert_eq!(
            shown,
            vec![
                ("website", "/w/consultmed/website"),
                ("website", "/w/_active/website"),
                ("gone", ""),
            ],
            "this project is left out; same-named peers keep their folders; unknown members stay"
        );
    }

    #[test]
    fn register_allows_a_name_another_project_uses() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws1 = home.path().join("ws1");
        let ws2 = home.path().join("ws2");
        std::fs::create_dir_all(&ws1).expect("mkdir");
        std::fs::create_dir_all(&ws2).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            register_project_impl(&params("alpha", ws1.to_str().unwrap(), None))
                .expect("first registration");
            let report = register_project_impl(&params("alpha", ws2.to_str().unwrap(), None))
                .expect("a shared name registers");
            assert!(report.contains("local_key: "), "{report}");

            let summaries = crate::core::get_project_summaries().expect("summaries");
            assert_eq!(summaries.len(), 2);
            assert!(summaries.iter().all(|s| s.name == "alpha"));
            assert_ne!(summaries[0].id, summaries[1].id);
            let dirs: Vec<&str> = summaries.iter().map(|s| s.directory.as_str()).collect();
            assert!(dirs.contains(&ws1.to_str().unwrap()) && dirs.contains(&ws2.to_str().unwrap()));

            let err = crate::core::resolve_project_target(Some("alpha"), &crate::core::CurrentProject::None, &summaries)
                .expect_err("a shared name is ambiguous");
            assert!(err.contains(&summaries[0].local_key) && err.contains(&summaries[1].local_key));
        });
    }

    #[test]
    fn register_rejects_directory_already_registered() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            register_project_impl(&params("alpha", ws.to_str().unwrap(), None))
                .expect("first registration");

            let err = register_project_impl(&params("beta", ws.to_str().unwrap(), None))
                .expect_err("directory claimed by another project must be rejected");
            assert!(
                err.contains("already registered as project 'alpha'"),
                "unexpected error: {err}"
            );
        });
    }

    #[test]
    fn register_rejects_missing_directory() {
        let home = tempfile::tempdir().expect("tempdir");
        let missing = home.path().join("does-not-exist");

        with_test_home(home.path().to_path_buf(), || {
            let err = register_project_impl(&params("ghost", missing.to_str().unwrap(), None))
                .expect_err("missing directory must be rejected");
            assert!(
                err.contains("does not exist"),
                "unexpected error: {err}"
            );

            let names = crate::core::list_projects().expect("list");
            assert!(
                !names.iter().any(|n| n == "ghost"),
                "nothing should have been registered: {names:?}"
            );
        });
    }

    #[test]
    fn register_rejects_relative_directory() {
        let home = tempfile::tempdir().expect("tempdir");

        with_test_home(home.path().to_path_buf(), || {
            let err = register_project_impl(&params("rel", "some/relative/path", None))
                .expect_err("relative directory must be rejected");
            assert!(
                err.contains("absolute path"),
                "unexpected error: {err}"
            );
        });
    }

    #[test]
    fn register_rejects_invalid_name() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let err = register_project_impl(&params("../escape", ws.to_str().unwrap(), None))
                .expect_err("path traversal name must be rejected");
            assert!(
                err.contains("Invalid project name"),
                "unexpected error: {err}"
            );
        });
    }

    #[test]
    fn register_rejects_unknown_agent_without_registering() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let err = register_project_impl(&params(
                "bad-agent",
                ws.to_str().unwrap(),
                Some(vec!["claude", "not-an-agent"]),
            ))
            .expect_err("unknown agent id must be rejected");
            assert!(
                err.contains("Unknown agent 'not-an-agent'"),
                "unexpected error: {err}"
            );
            assert!(
                err.contains("claude"),
                "error should list valid agent ids: {err}"
            );

            let names = crate::core::list_projects().expect("list");
            assert!(
                !names.iter().any(|n| n == "bad-agent"),
                "nothing should have been registered: {names:?}"
            );
        });
    }

    #[test]
    fn register_refuses_orphan_config_and_leaves_it_untouched() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("orphan-ws");
        let automatic_dir = ws.join(".automatic");
        std::fs::create_dir_all(&automatic_dir).expect("mkdir");
        let orphan_raw = r#"{"name":"orphan","directory":"x"}"#;
        std::fs::write(automatic_dir.join("project.json"), orphan_raw).expect("write orphan");

        with_test_home(home.path().to_path_buf(), || {
            let err = register_project_impl(&params("fresh", ws.to_str().unwrap(), None))
                .expect_err("orphan on-disk config must be refused");
            assert!(
                err.contains("not registered"),
                "unexpected error: {err}"
            );

            // The orphan config must be left exactly as it was.
            let on_disk =
                std::fs::read_to_string(automatic_dir.join("project.json")).expect("reread");
            assert_eq!(on_disk, orphan_raw);

            let names = crate::core::list_projects().expect("list");
            assert!(
                !names.iter().any(|n| n == "fresh"),
                "nothing should have been registered: {names:?}"
            );
        });
    }

    #[test]
    fn register_with_agents_syncs_agent_configs() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let report = register_project_impl(&params(
                "with-agents",
                ws.to_str().unwrap(),
                Some(vec!["claude"]),
            ))
            .expect("register with agents");
            assert!(
                report.contains("Agents: claude"),
                "unexpected report: {report}"
            );
            assert!(
                !report.contains("Warning"),
                "sync should not have failed: {report}"
            );

            // Claude Code owns .mcp.json and CLAUDE.md in the project root.
            let mcp = ws.join(".mcp.json");
            assert!(mcp.exists(), ".mcp.json missing at {}", mcp.display());
            let mcp_content = std::fs::read_to_string(&mcp).expect("read .mcp.json");
            assert!(
                mcp_content.contains("automatic"),
                "the automatic server should be injected into .mcp.json: {mcp_content}"
            );
            assert!(ws.join("CLAUDE.md").exists(), "CLAUDE.md missing");

            let raw = crate::core::read_project("with-agents").expect("read back");
            let project: crate::core::Project =
                serde_json::from_str(&raw).expect("parse roundtrip");
            assert!(
                project.agents.iter().any(|a| a == "claude"),
                "agent missing from saved project: {:?}",
                project.agents
            );
        });
    }

    /// The server names in a project's root `.mcp.json`, sorted.
    fn root_mcp_server_names(dir: &std::path::Path) -> Vec<String> {
        let raw = std::fs::read_to_string(dir.join(".mcp.json")).expect("read .mcp.json");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse .mcp.json");
        let mut names: Vec<String> = parsed["mcpServers"]
            .as_object()
            .expect("mcpServers object")
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    }

    #[test]
    fn list_mcp_servers_shows_names_and_references_but_no_value() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let local = r#"{"command":"npx","env":{"DB_KEY":"SENTINEL","PORT":8080,"REGION":"${REGION}"},
                "oauth":{"clientId":"public","clientSecret":"SENTINEL"}}"#;
            let remote = r#"{"type":"http","url":"https://e.com/mcp","headers":{"X-Key":"SENTINEL","Authorization":"Bearer ${TOKEN}"}}"#;
            crate::core::save_mcp_server_config("local", local).expect("save");
            crate::core::save_mcp_server_config("remote", remote).expect("save");
            // As an older version stored it: in plain text and under another name.
            let old = r#"{"type":"http","url":"https://e.com/old","http_headers":{"X-Old":"SENTINEL"}}"#;
            std::fs::write(crate::core::get_mcp_servers_dir().unwrap().join("old.json"), old).expect("write");

            let result = tauri::async_runtime::block_on(server_in(home.path(), None).list_mcp_servers()).expect("tool call");
            let text = result_text(&result);
            assert!(!text.contains("SENTINEL"), "{text}");
            assert!(!text.contains("enc:v1:"), "{text}");
            let servers = &serde_json::from_str::<serde_json::Value>(&text).expect("json")["mcpServers"];
            let hidden = serde_json::json!({ "hidden_by_automatic": true });
            for at in ["/local/env/DB_KEY", "/local/env/PORT", "/local/oauth/clientSecret", "/remote/headers/X-Key", "/old/headers/X-Old"] {
                assert_eq!(servers.pointer(at), Some(&hidden), "{at}: {text}");
            }
            assert_eq!(servers["local"]["command"], "npx");
            assert_eq!(servers["local"]["env"]["REGION"], "${REGION}");
            assert_eq!(servers["remote"]["headers"]["Authorization"], "Bearer ${TOKEN}");
        });
    }

    fn toggle(server: &AutomaticMcpServer, name: &str, enabled: bool) -> CallToolResult {
        tauri::async_runtime::block_on(server.set_mcp_server_enabled(Parameters(
            SetMcpServerEnabledParams {
                project: Some("toggle".into()),
                server: name.into(),
                enabled,
            },
        )))
        .expect("tool call")
    }

    fn sync_toggle_project(server: &AutomaticMcpServer) {
        let synced = tauri::async_runtime::block_on(server.sync_project(Parameters(
            SyncProjectParams {
                name: Some("toggle".into()),
            },
        )))
        .expect("tool call");
        assert_ne!(synced.is_error, Some(true), "{:?}", synced.content);
    }

    fn toggle_project_drifted() -> bool {
        let raw = crate::core::read_project("toggle").expect("read");
        let project: crate::core::Project = serde_json::from_str(&raw).expect("parse");
        crate::sync::check_project_drift(&project)
            .expect("drift check")
            .drifted
    }

    #[test]
    fn attach_profile_tool_applies_a_pending_profile() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let profile = serde_json::json!({"name": "base", "skills": ["react"]});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            register_project_impl(&params("pending", ws.to_str().unwrap(), None))
                .expect("register");
            crate::core::confirm_project_registration("pending").expect("keep");
            let mut project: crate::core::Project =
                serde_json::from_str(&crate::core::read_project("pending").expect("read"))
                    .expect("parse");
            project.profiles.push("base".to_string());
            crate::core::save_project("pending", &serde_json::to_string(&project).unwrap())
                .expect("save");
            let read = || -> crate::core::Project {
                serde_json::from_str(&crate::core::read_project("pending").expect("read"))
                    .expect("parse")
            };
            assert_eq!(read().pending_profiles, vec!["base"]);

            let folder = std::fs::canonicalize(&ws).expect("canonical");
            let server = AutomaticMcpServer::new().with_reading_folder(Some(folder));
            let result = tauri::async_runtime::block_on(server.attach_profile(Parameters(
                AttachProfileParams {
                    project: Some("pending".into()),
                    group: None,
                    profile: "base".into(),
                },
            )))
            .expect("tool call");

            assert_ne!(result.is_error, Some(true), "{:?}", result.content);
            let attached = read();
            assert!(attached.pending_profiles.is_empty());
            assert_eq!(attached.skills, vec!["react"]);
        });
    }

    /// An applied profile offers its contexts to agents, so an agent may only
    /// attach one whose contexts this folder can already read.
    #[test]
    fn attach_profile_tool_refuses_a_profile_with_an_unreadable_context() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let private = crate::core::create_local_context("Private", "").expect("context").slug;
            let open = crate::core::create_local_context("Open", "").expect("context").slug;
            register_project_impl(&params("app", ws.to_str().unwrap(), None)).expect("register");
            crate::core::confirm_project_registration("app").expect("keep");
            crate::core::attach_context_for_user(&crate::core::ContextTarget::Project("app".into()), &open)
                .expect("user attaches open");
            let read = || -> crate::core::Project {
                serde_json::from_str(&crate::core::read_project("app").expect("read")).expect("parse")
            };

            let folder = std::fs::canonicalize(&ws).expect("canonical");
            let server = AutomaticMcpServer::new().with_reading_folder(Some(folder));
            let attach = |profile: &str| {
                tauri::async_runtime::block_on(server.attach_profile(Parameters(AttachProfileParams {
                    project: None,
                    group: None,
                    profile: profile.into(),
                })))
                .expect("tool call")
            };

            let profile = serde_json::json!({"name": "wide", "contexts": [open, private]});
            crate::core::save_project_profile("wide", &profile.to_string()).expect("profile");
            let refused = attach("wide");
            assert_eq!(refused.is_error, Some(true));
            assert!(format!("{:?}", refused.content).contains(&private));
            assert!(read().profiles.is_empty());
            assert!(!read().local_confirmed_profiles.contains(&"wide".to_string()));

            let profile = serde_json::json!({"name": "narrow", "contexts": [open]});
            crate::core::save_project_profile("narrow", &profile.to_string()).expect("profile");
            let allowed = attach("narrow");
            assert_ne!(allowed.is_error, Some(true), "{:?}", allowed.content);
            assert_eq!(read().profile_contributions["narrow"].contexts, vec![open]);
        });
    }

    #[test]
    fn attach_profile_tool_is_refused_on_read_only_and_detach_forgets() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            let profile = serde_json::json!({"name": "base", "skills": ["react"]});
            crate::core::save_project_profile("base", &profile.to_string()).expect("profile");
            register_project_impl(&params("site", ws.to_str().unwrap(), None)).expect("register");
            crate::core::confirm_project_registration("site").expect("keep");
            let read = || -> crate::core::Project {
                serde_json::from_str(&crate::core::read_project("site").expect("read"))
                    .expect("parse")
            };
            let folder = std::fs::canonicalize(&ws).expect("canonical");
            let server = AutomaticMcpServer::new().with_reading_folder(Some(folder));
            let attach = || {
                tauri::async_runtime::block_on(server.attach_profile(Parameters(
                    AttachProfileParams {
                        project: Some("site".into()),
                        group: None,
                        profile: "base".into(),
                    },
                )))
                .expect("tool call")
            };

            crate::core::set_project_read_only("site", true).expect("on");
            assert_eq!(attach().is_error, Some(true));
            assert!(read().local_confirmed_profiles.is_empty());
            crate::core::set_project_read_only("site", false).expect("off");

            assert_ne!(attach().is_error, Some(true));
            assert_eq!(read().local_confirmed_profiles, vec!["base"]);

            let result = tauri::async_runtime::block_on(server.detach_profile(Parameters(
                DetachProfileParams {
                    project: Some("site".into()),
                    group: None,
                    profile: "base".into(),
                },
            )))
            .expect("tool call");
            assert_ne!(result.is_error, Some(true), "{:?}", result.content);
            assert!(read().local_confirmed_profiles.is_empty());
            assert!(read().skills.is_empty());
        });
    }

    #[test]
    fn set_mcp_server_enabled_tool_drops_and_restores_the_server_on_sync() {
        let home = tempfile::tempdir().expect("tempdir");
        let ws = home.path().join("ws");
        std::fs::create_dir_all(&ws).expect("mkdir");

        with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config(
                "github",
                r#"{"command":"npx","args":["-y","server-github"]}"#,
            )
            .expect("save server");
            register_project_impl(&params("toggle", ws.to_str().unwrap(), Some(vec!["claude"])))
                .expect("register");
            crate::core::confirm_project_registration("toggle").expect("keep");
            let mut project: crate::core::Project =
                serde_json::from_str(&crate::core::read_project("toggle").expect("read"))
                    .expect("parse");
            project.mcp_servers.push("github".to_string());
            crate::core::save_project("toggle", &serde_json::to_string(&project).unwrap())
                .expect("save");

            let server = AutomaticMcpServer::new();
            sync_toggle_project(&server);
            assert_eq!(root_mcp_server_names(&ws), vec!["automatic", "github"]);

            // Disabling saves the project and leaves the files alone.
            let disabled = toggle(&server, "github", false);
            assert_ne!(disabled.is_error, Some(true), "{:?}", disabled.content);
            assert!(
                format!("{:?}", disabled.content).contains("automatic_sync_project"),
                "the reply must tell the caller to sync: {:?}",
                disabled.content
            );
            assert_eq!(
                root_mcp_server_names(&ws),
                vec!["automatic", "github"],
                "the tool must not sync on its own"
            );
            let read = crate::core::read_project("toggle").expect("read");
            let saved: crate::core::Project = serde_json::from_str(&read).expect("parse");
            assert_eq!(saved.disabled_mcp_servers, vec!["github".to_string()]);
            assert!(
                read.contains("disabled_mcp_servers"),
                "automatic_read_project must report the disabled server: {read}"
            );
            assert!(saved.mcp_servers.iter().any(|s| s == "github"), "still attached");

            sync_toggle_project(&server);
            assert_eq!(
                root_mcp_server_names(&ws),
                vec!["automatic"],
                "the sync must remove the disabled server"
            );
            assert!(!toggle_project_drifted(), "a disabled server is not drift");
            let after_sync: crate::core::Project =
                serde_json::from_str(&crate::core::read_project("toggle").expect("read"))
                    .expect("parse");
            assert_eq!(
                after_sync.disabled_mcp_servers,
                vec!["github".to_string()],
                "the sync must not switch it back on"
            );

            // Replies name the server as the project spells it.
            let again = toggle(&server, "GITHUB", false);
            assert_ne!(again.is_error, Some(true), "{:?}", again.content);
            assert!(
                format!("{:?}", again.content).contains("'github' is already disabled"),
                "{:?}",
                again.content
            );

            let enabled = toggle(&server, "GitHub", true);
            assert_ne!(enabled.is_error, Some(true), "{:?}", enabled.content);
            assert!(
                format!("{:?}", enabled.content).contains("'github' is now enabled"),
                "{:?}",
                enabled.content
            );
            sync_toggle_project(&server);
            assert_eq!(
                root_mcp_server_names(&ws),
                vec!["automatic", "github"],
                "enabling and syncing must write the server back"
            );
            assert!(!toggle_project_drifted());
        });
    }

    #[test]
    fn set_mcp_server_enabled_tool_refuses_unattached_and_automatic() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let project = crate::core::Project {
                name: "toggle".into(),
                mcp_servers: vec!["automatic".into(), "github".into()],
                ..Default::default()
            };
            crate::core::save_project("toggle", &serde_json::to_string(&project).unwrap())
                .expect("save");
            let server = AutomaticMcpServer::new();

            let unattached = toggle(&server, "linear", false);
            assert_eq!(unattached.is_error, Some(true));
            assert!(
                format!("{:?}", unattached.content).contains("not attached"),
                "{:?}",
                unattached.content
            );

            let automatic = toggle(&server, "automatic", false);
            assert_eq!(automatic.is_error, Some(true));
            assert!(
                format!("{:?}", automatic.content).contains("cannot be disabled"),
                "{:?}",
                automatic.content
            );

            let saved: crate::core::Project =
                serde_json::from_str(&crate::core::read_project("toggle").expect("read"))
                    .expect("parse");
            assert!(saved.disabled_mcp_servers.is_empty(), "a refusal saves nothing");
        });
    }

    /// The bundled `automatic` skill is the agent-facing reference for this
    /// server, so a tool it does not name is a tool agents never learn about.
    /// Feature tools are exempt: the skill defers to the `automatic-features`
    /// skill, which the Build plugin installs alongside them.
    #[test]
    fn automatic_skill_documents_every_tool() {
        let skill = include_str!("../assets/skills/automatic/SKILL.md");
        let mut missing: Vec<String> = AutomaticMcpServer::tool_router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .filter(|name| !name.contains("_feature"))
            .filter(|name| !skill.contains(&format!("`{name}`")))
            .collect();
        missing.sort();
        assert!(
            missing.is_empty(),
            "assets/skills/automatic/SKILL.md does not document: {missing:?}"
        );
    }

    /// The rule tools are user writes: each clears a source's claim on the
    /// rule, so a later removal of the source leaves it alone (VEL-385).
    #[test]
    fn the_rule_tools_take_a_rule_away_from_its_source() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            use crate::core::remote_sources::{get_provenance, record_provenance};
            let server = AutomaticMcpServer::new();
            for name in ["vel385-created", "vel385-updated", "vel385-deleted"] {
                record_provenance("rule", name, "acme/tools").expect("own");
            }
            crate::core::save_rule("vel385-updated", "Old", "Old.\n").expect("save");
            crate::core::save_rule("vel385-deleted", "Old", "Old.\n").expect("save");

            tauri::async_runtime::block_on(server.create_rule(Parameters(CreateRuleParams {
                machine_name: "vel385-created".into(),
                name: "Created".into(),
                content: "New.\n".into(),
            })))
            .expect("create");
            tauri::async_runtime::block_on(server.update_rule(Parameters(UpdateRuleParams {
                machine_name: "vel385-updated".into(),
                name: None,
                content: Some("Mine.\n".into()),
            })))
            .expect("update");
            tauri::async_runtime::block_on(server.delete_rule(Parameters(DeleteRuleParams {
                machine_name: "vel385-deleted".into(),
            })))
            .expect("delete");

            for name in ["vel385-created", "vel385-updated", "vel385-deleted"] {
                assert_eq!(get_provenance("rule", name), Ok(None), "{name}");
            }
        });
    }

    /// A library upgrade rewrites bundled rules, so the tools refuse to
    /// edit or create them.
    #[test]
    fn the_rule_tools_refuse_bundled_rules() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            crate::core::install_default_rules().expect("install");
            let before = crate::core::read_rule_content("automatic-general").expect("read");
            let server = AutomaticMcpServer::new();

            let updated = tauri::async_runtime::block_on(server.update_rule(Parameters(
                UpdateRuleParams {
                    machine_name: "automatic-general".into(),
                    name: None,
                    content: Some("Edited.\n".into()),
                },
            )))
            .expect("update");
            assert_eq!(updated.is_error, Some(true));

            let rules_dir = crate::core::get_rules_dir().expect("rules dir");
            std::fs::remove_file(rules_dir.join("automatic-prose.json")).expect("remove");
            let created = tauri::async_runtime::block_on(server.create_rule(Parameters(
                CreateRuleParams {
                    machine_name: "automatic-prose".into(),
                    name: "Prose".into(),
                    content: "Mine.\n".into(),
                },
            )))
            .expect("create");
            assert_eq!(created.is_error, Some(true));

            assert_eq!(
                crate::core::read_rule_content("automatic-general").expect("read"),
                before
            );
            assert!(crate::core::read_rule("automatic-prose").is_err());
        });
    }
}
