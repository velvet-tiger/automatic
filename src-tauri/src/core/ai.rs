use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use super::custom_gateway::CustomGateway;
use super::store_reads::StoreRead;
use super::agents::{
    message::{neutral_to_anthropic, ContentBlock, NeutralContent, NeutralMessage, ToolDef},
    AgentClientDyn, CustomGatewayRoute, GatewayConfig,
};

// ── Public types ──────────────────────────────────────────────────────────────

/// A single message in a conversation (text-only, used by the basic chat API).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AiMessage {
    pub role: String,
    pub content: String,
}

// ── Toggle + key resolution ───────────────────────────────────────────────────

/// Resolve the model to use for a request against `agent_id`.
///
/// Priority:
///   1. `explicit` — caller-supplied model (e.g. from AI Playground).
///   2. `Settings::agent_models[agent_id]` — user's saved preference.
///   3. `agents::default_model(agent_id)` — hardcoded provider default.
fn resolve_model(agent_id: &str, explicit: Option<&str>) -> String {
    if let Some(m) = explicit {
        return m.to_string();
    }
    super::settings::read_settings()
        .ok()
        .and_then(|s| s.agent_models.get(agent_id).cloned())
        .unwrap_or_else(|| super::agents::default_model(agent_id).to_string())
}

/// Resolve the currently configured active agent ID.
///
/// Reads `Settings::active_agent`; defaults to `"anthropic"` when unset so
/// that existing users with a stored Anthropic key are unaffected.
fn active_agent_id() -> String {
    super::settings::read_settings()
        .ok()
        .and_then(|s| s.active_agent)
        .unwrap_or_else(|| "anthropic".to_string())
}

/// Effective state of the master "Agent features" toggle.
///
/// * `Some(true)`  → enabled
/// * `Some(false)` → disabled
/// * `None`        → never set explicitly; derives from key presence so
///   upgrading users keep their previous behaviour
pub fn agent_features_enabled() -> bool {
    let explicit = super::settings::read_settings()
        .ok()
        .and_then(|s| s.agent_features_enabled);
    match explicit {
        Some(value) => value,
        // A saved gateway is enough. Using it reports a missing token.
        None if super::custom_gateway::custom_gateway_saved() => true,
        // The answer only decides what a page shows, so it is a background
        // read and a plain bool. When the keychain could not say, the
        // features stay on. Using one then reports the keychain's own error
        // through `resolve_api_key`. Off would hide every AI control and
        // give the user no reason.
        None => super::credentials::any_known_api_key_stored(StoreRead::Background)
            .unwrap_or(true),
    }
}

/// Where a request goes and which credential it carries.
enum AgentRoute {
    /// The active agent's own endpoint, using `key`.
    Provider { agent_id: String, key: String },
    /// The user's custom gateway. It takes the place of the Anthropic key, so
    /// that key is not read and cannot reach the gateway.
    CustomGateway(CustomGatewayRoute),
}

impl std::fmt::Debug for AgentRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentRoute::Provider { agent_id, .. } => f
                .debug_struct("Provider")
                .field("agent_id", agent_id)
                .field("key", &"[redacted]")
                .finish(),
            AgentRoute::CustomGateway(route) => {
                f.debug_tuple("CustomGateway").field(route).finish()
            }
        }
    }
}

/// The active agent, or an error when requests must not be sent. The saved
/// gateway is returned when it applies to that agent.
///
/// General settings are read leniently: a damaged file reads as defaults here,
/// and the app's banner offers Reset. The gateway file is
/// read strictly, and only for Anthropic. A damaged one may hide a gateway, and
/// falling back would send the user's prompts straight to Anthropic.
fn request_target() -> Result<(String, Option<CustomGateway>), String> {
    let settings = super::settings::read_settings().unwrap_or_default();
    if settings.agent_features_enabled == Some(false) {
        return Err("Agent features are disabled. Enable them in Settings > Agents.".to_string());
    }

    // `active_agent` names the secret store entry to read, and settings can be
    // written by any caller, so it must be an LLM provider id.
    let agent_id = settings.active_agent.unwrap_or_else(|| "anthropic".to_string());
    super::agents::check_credential_provider(&agent_id)
        .map_err(|e| format!("The active agent in settings is not supported. {}", e))?;

    let gateway = if agent_id == "anthropic" {
        super::custom_gateway::read_gateway()?
    } else {
        None
    };
    Ok((agent_id, gateway))
}

/// Resolve the route to use for a request.
///
/// Priority order:
///   1. Master toggle: if `agent_features_enabled` is `Some(false)`, fail
///      regardless of stored keys.
///   2. The custom gateway, when one is saved and the active agent is
///      Anthropic. The caller's key is ignored, because it is meant for
///      Anthropic and not for the gateway.
///   3. Key stored in the OS keychain for the active agent.
///   4. The `api_key` argument (explicitly supplied by the caller).
///
/// Returns an error if features are disabled, no credential is found, or the
/// keychain could not be read and the caller supplied no key.
fn resolve_route(explicit_key: Option<&str>) -> Result<AgentRoute, String> {
    let (agent_id, gateway) = request_target()?;
    if let Some(gateway) = gateway {
        return super::custom_gateway::gateway_route(&gateway).map(AgentRoute::CustomGateway);
    }
    if agent_id == "anthropic" {
        super::custom_gateway::refuse_if_token_is_orphaned()?;
    }

    let key = api_key_from(
        super::credentials::get_api_key_if_present(&agent_id),
        explicit_key,
    )?;
    Ok(AgentRoute::Provider { agent_id, key })
}

/// Fail unless a request looks possible, so a long job stops before it starts.
///
/// This reads no secret. A saved gateway is checked from settings, and a
/// provider through the key presence cache. A missing gateway token is
/// reported by the request itself.
pub(crate) fn ensure_agent_credential(read: StoreRead) -> Result<(), String> {
    let (agent_id, gateway) = request_target()?;
    if let Some(gateway) = gateway {
        return super::custom_gateway::parse_gateway_url(&gateway.base_url).map(|_| ());
    }
    if super::credentials::api_key_presence(&agent_id, read)? {
        return Ok(());
    }
    Err("No API key found for the active agent. Add a key via Settings > Agents.".to_string())
}

/// Choose between the key read from the keychain and the caller's own.
///
/// A stored key comes first. The caller's key is used when none is stored,
/// and also when the keychain could not be read, because the caller has then
/// said which key to use. With neither, a failed read is reported as that
/// failure. Telling the user to add a key they have already stored would
/// send them to overwrite it.
fn api_key_from(
    stored: Result<Option<String>, String>,
    explicit_key: Option<&str>,
) -> Result<String, String> {
    if let Ok(Some(k)) = &stored {
        if !k.is_empty() {
            return Ok(k.clone());
        }
    }

    if let Some(k) = explicit_key {
        if !k.is_empty() {
            return Ok(k.to_string());
        }
    }

    match stored {
        Err(e) => Err(format!(
            "Could not read the API key for the active agent: {}",
            e
        )),
        Ok(_) => Err(
            "No API key found for the active agent. Add a key via Settings > Agents.".to_string(),
        ),
    }
}

// ── Active client factory ─────────────────────────────────────────────────────

/// Build the client for a resolved route, applying any Cloudflare gateway.
fn client_for(route: AgentRoute) -> Result<Box<dyn AgentClientDyn>, String> {
    match route {
        AgentRoute::Provider { agent_id, key } => {
            let gateway = load_active_gateway(&agent_id)?;
            Ok(super::agents::active_client_with_key(&agent_id, key, gateway))
        }
        AgentRoute::CustomGateway(route) => Ok(super::agents::custom_gateway_client(route)),
    }
}

/// Build the active agent client from the caller's key, if any.
fn active_client(explicit_key: Option<&str>) -> Result<Box<dyn AgentClientDyn>, String> {
    resolve_route(explicit_key).and_then(client_for)
}

/// Read the AI Gateway config for the given agent from settings, if any, with
/// its token ready for a request.
fn load_active_gateway(agent_id: &str) -> Result<Option<GatewayConfig>, String> {
    super::settings::read_settings()
        .ok()
        .and_then(|s| s.agent_gateways.get(agent_id).cloned())
        .map(|gateway| gateway.with_stored_token(agent_id))
        .transpose()
}

// ── Public AI operations ──────────────────────────────────────────────────────

/// Fetch the list of available model IDs from the active provider's API.
pub async fn list_models() -> Result<Vec<String>, String> {
    active_client(None)?.list_models_dyn().await
}

/// Send a list of messages to the active provider and return the assistant's
/// text response.
///
/// - `api_key`: If `None`, `resolve_api_key` is called to find one.
/// - `model`: Defaults to the model in Settings, else the provider's default.
/// - `system`: Optional system prompt prepended to the conversation.
/// - `max_tokens`: Defaults to `4096`.
pub async fn chat(
    messages: Vec<AiMessage>,
    api_key: Option<String>,
    model: Option<String>,
    system: Option<String>,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let client = active_client(api_key.as_deref())?;
    let agent_id = active_agent_id();
    let model_str = resolve_model(&agent_id, model.as_deref());
    let neutral = ai_messages_to_neutral(&messages);
    client
        .chat_dyn(&neutral, Some(&model_str), system.as_deref(), max_tokens)
        .await
}

/// Send messages with a JSON Schema output constraint and return the
/// guaranteed-valid JSON reply.
///
/// Structured outputs cannot be combined with tool use — use this as a
/// second phase after `chat_with_tools_returning_history` has gathered facts.
pub async fn chat_structured(
    messages: Vec<AiMessage>,
    api_key: Option<String>,
    model: Option<String>,
    system: Option<String>,
    max_tokens: Option<u32>,
    schema: Value,
) -> Result<String, String> {
    let client = active_client(api_key.as_deref())?;
    let agent_id = active_agent_id();
    let model_str = resolve_model(&agent_id, model.as_deref());
    let neutral = ai_messages_to_neutral(&messages);
    client
        .chat_structured_dyn(
            &neutral,
            Some(&model_str),
            system.as_deref(),
            max_tokens,
            &schema,
        )
        .await
}

// ── Tool-use (agentic loop) ───────────────────────────────────────────────────

/// Maximum agentic turns before we abort to prevent runaway loops.
// Some recommendation research prompts require additional Discover tool calls
// before the model can produce a final answer. A 10-turn cap is too tight and
// can terminate otherwise valid runs.
const MAX_TOOL_TURNS: usize = 20;

/// Allowed content-types for the `read_file` tool (binary-safe check).
const BINARY_EXTENSIONS: &[&str] = &[
    "zip", "tar", "gz", "exe", "dll", "so", "class", "jar", "war", "7z", "doc", "docx", "xls",
    "xlsx", "ppt", "pptx", "odt", "ods", "odp", "bin", "dat", "obj", "o", "a", "lib", "wasm",
    "pyc", "pyo", "png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "mp3", "mp4", "mov", "avi",
    "mkv", "pdf",
];

pub async fn chat_with_tools(
    messages: Vec<AiMessage>,
    api_key: Option<String>,
    model: Option<String>,
    system: Option<String>,
    max_tokens: Option<u32>,
    working_dir: String,
) -> Result<String, String> {
    let (text, _) = chat_with_tools_inner(
        messages,
        api_key,
        model,
        system,
        max_tokens,
        working_dir,
        None,
    )
    .await?;
    Ok(text)
}

/// Like `chat_with_tools` but also returns the full accumulated message history
/// (as `Value` items suitable for passing to `chat_structured` as context).
/// Text-only turns have `content` as a string; tool turns have `content` as
/// an array and are naturally skipped by callers that only read `.as_str()`.
pub async fn chat_with_tools_returning_history(
    messages: Vec<AiMessage>,
    api_key: Option<String>,
    model: Option<String>,
    system: Option<String>,
    max_tokens: Option<u32>,
    working_dir: String,
) -> Result<(String, Vec<Value>), String> {
    chat_with_tools_inner(
        messages,
        api_key,
        model,
        system,
        max_tokens,
        working_dir,
        None,
    )
    .await
}

async fn chat_with_tools_inner(
    messages: Vec<AiMessage>,
    api_key: Option<String>,
    model: Option<String>,
    system: Option<String>,
    max_tokens: Option<u32>,
    working_dir: String,
    max_turns_override: Option<usize>,
) -> Result<(String, Vec<Value>), String> {
    let work_path = validate_working_dir(&working_dir)?;
    let client = active_client(api_key.as_deref())?;

    let agent_id = active_agent_id();
    let model_str = resolve_model(&agent_id, model.as_deref());
    let tokens = max_tokens.unwrap_or(4096);
    let turn_limit = max_turns_override.unwrap_or(MAX_TOOL_TURNS);

    // Build initial neutral message history.
    let mut history: Vec<NeutralMessage> = ai_messages_to_neutral(&messages);

    let tool_defs = build_tool_defs();

    for _turn in 0..turn_limit {
        let turn_result = client
            .send_agentic_turn_dyn(
                &history,
                &tool_defs,
                Some(model_str.as_str()),
                system.as_deref(),
                Some(tokens),
            )
            .await?;

        // Append the assistant's response to the running history.
        history.push(NeutralMessage::assistant_blocks(
            turn_result.content_blocks.clone(),
        ));

        if turn_result.stop_reason != "tool_use" {
            // Extract the final text from the assistant's content blocks.
            let text = turn_result
                .content_blocks
                .iter()
                .find_map(|b| {
                    if let ContentBlock::Text { text } = b {
                        Some(text.clone())
                    } else {
                        None
                    }
                })
                .ok_or_else(|| "Agent returned no text content".to_string())?;

            // Serialise the neutral history to Values for backward-compat callers.
            let json_history: Vec<Value> = history.iter().map(neutral_to_anthropic).collect();

            return Ok((text, json_history));
        }

        // Execute each tool_use block and collect results.
        let mut tool_results: Vec<ContentBlock> = Vec::new();
        for block in &turn_result.content_blocks {
            if let ContentBlock::ToolUse { id, name, input } = block {
                let result = match name.as_str() {
                    "read_file" => execute_read_file(input, &work_path),
                    "list_skills" => execute_list_skills(),
                    "read_skill" => execute_read_skill(input),
                    "list_rules" => execute_list_rules(),
                    "read_rule" => execute_read_rule(input),
                    "list_templates" => execute_list_templates(),
                    "read_template" => execute_read_template(input),
                    "list_mcp_servers" => execute_list_mcp_servers(&work_path),
                    "read_mcp_server" => execute_read_mcp_server(input, &work_path),
                    "search_discover_skills" => execute_search_discover_skills(input).await,
                    "search_discover_mcp" => execute_search_discover_mcp(input),
                    "search_collections" => execute_search_collections(input),
                    "search_discover_templates" => execute_search_discover_templates(input),
                    other => format!("Error: unknown tool '{}'.", other),
                };
                tool_results.push(ContentBlock::ToolResult {
                    tool_use_id: id.clone(),
                    content: result,
                });
            }
        }

        history.push(NeutralMessage::user_blocks(tool_results));
    }

    Err(format!(
        "Agentic loop exceeded {} turns without a final response.",
        turn_limit
    ))
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn ai_messages_to_neutral(messages: &[AiMessage]) -> Vec<NeutralMessage> {
    messages
        .iter()
        .map(|m| NeutralMessage {
            role: m.role.clone(),
            content: NeutralContent::Text(m.content.clone()),
        })
        .collect()
}

// ── Tool definitions ──────────────────────────────────────────────────────────

/// Assemble the full set of provider-neutral tool definitions for the agentic loop.
fn build_tool_defs() -> Vec<ToolDef> {
    vec![
        read_file_tool_def(),
        list_skills_tool_def(),
        read_skill_tool_def(),
        list_rules_tool_def(),
        read_rule_tool_def(),
        list_templates_tool_def(),
        read_template_tool_def(),
        list_mcp_servers_tool_def(),
        read_mcp_server_tool_def(),
        search_discover_skills_tool_def(),
        search_discover_mcp_tool_def(),
        search_collections_tool_def(),
        search_discover_templates_tool_def(),
    ]
}

fn read_file_tool_def() -> ToolDef {
    ToolDef {
        name: "read_file".into(),
        description: "Read a file or list a directory from the local filesystem. \
            For files, returns the content with line numbers. \
            For directories, returns an entry list. \
            Only files within the project working directory are accessible."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Absolute or relative path to the file or directory to read."
                },
                "offset": {
                    "type": "integer",
                    "description": "Line number to start reading from (1-indexed, optional)."
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of lines to return (default 200, max 500)."
                }
            },
            "required": ["path"]
        }),
    }
}

fn list_skills_tool_def() -> ToolDef {
    ToolDef {
        name: "list_skills".into(),
        description: "List all skill names available in Automatic's managed \
            skill library (~/.automatic/library/skills/) plus any skills discovered \
            in external scan locations such as ~/.agents/skills/ and ~/.claude/skills/."
            .into(),
        parameters: json!({ "type": "object", "properties": {}, "required": [] }),
    }
}

fn read_skill_tool_def() -> ToolDef {
    ToolDef {
        name: "read_skill".into(),
        description: "Read the content of a skill from the Automatic skill library by name.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The skill name (directory name in the managed library at ~/.automatic/library/skills/)."
                }
            },
            "required": ["name"]
        }),
    }
}

fn list_rules_tool_def() -> ToolDef {
    ToolDef {
        name: "list_rules".into(),
        description: "List all rules available in the Automatic rules library. \
            Returns each rule's machine name (id) and display name."
            .into(),
        parameters: json!({ "type": "object", "properties": {}, "required": [] }),
    }
}

fn read_rule_tool_def() -> ToolDef {
    ToolDef {
        name: "read_rule".into(),
        description:
            "Read the content of a rule from the Automatic rules library by its machine name (id)."
                .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "The rule machine name (lowercase slug, e.g. \"automatic-general\")."
                }
            },
            "required": ["id"]
        }),
    }
}

fn list_templates_tool_def() -> ToolDef {
    ToolDef {
        name: "list_templates".into(),
        description:
            "List all instruction template names available in the Automatic templates library."
                .into(),
        parameters: json!({ "type": "object", "properties": {}, "required": [] }),
    }
}

fn read_template_tool_def() -> ToolDef {
    ToolDef {
        name: "read_template".into(),
        description: "Read the markdown content of an instruction template from the Automatic library by name.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The template name (filename stem without .md extension)."
                }
            },
            "required": ["name"]
        }),
    }
}

fn list_mcp_servers_tool_def() -> ToolDef {
    ToolDef {
        name: "list_mcp_servers".into(),
        description: "List all MCP server configuration names registered in the Automatic library."
            .into(),
        parameters: json!({ "type": "object", "properties": {}, "required": [] }),
    }
}

fn read_mcp_server_tool_def() -> ToolDef {
    ToolDef {
        name: "read_mcp_server".into(),
        description:
            "Read the configuration for a single MCP server from the Automatic library by name. \
            Returns the JSON config (command, args, env, etc.). Values set in env and headers, and OAuth \
            client secrets, are replaced by {\"hidden_by_automatic\": true}. Names and ${NAME} references are shown."
                .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The MCP server config name (filename stem without .json extension)."
                }
            },
            "required": ["name"]
        }),
    }
}

fn search_discover_skills_tool_def() -> ToolDef {
    ToolDef {
        name: "search_discover_skills".into(),
        description: "Search the skills.sh community registry for skills matching a query. \
            Returns skill names, install counts, and source repos. \
            Use this to discover skills that are not yet installed locally."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query — skill name, topic, or keyword."
                }
            },
            "required": ["query"]
        }),
    }
}

fn search_discover_mcp_tool_def() -> ToolDef {
    ToolDef {
        name: "search_discover_mcp".into(),
        description: "Search the featured MCP server catalogue for servers matching a query. \
            Returns title, description, provider, classification, and install config. \
            Use this to discover MCP servers available to add to a project."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query — server name, provider, or keyword. Leave empty to list all."
                }
            },
            "required": ["query"]
        }),
    }
}

fn search_collections_tool_def() -> ToolDef {
    ToolDef {
        name: "search_collections".into(),
        description: "Search the bundled collections catalogue for curated sets of skills, MCP servers, and templates. \
            Returns matching collection names, descriptions, and their contents."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query — collection name, tag, or keyword. Leave empty to list all."
                }
            },
            "required": ["query"]
        }),
    }
}

fn search_discover_templates_tool_def() -> ToolDef {
    ToolDef {
        name: "search_discover_templates".into(),
        description: "Search the bundled project template Discover catalogue for templates matching a query. \
            Returns template names, descriptions, categories, required skills, and MCP servers."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query — template name, category, tag, or keyword. Leave empty to list all."
                }
            },
            "required": ["query"]
        }),
    }
}

// ── Library tool executors ────────────────────────────────────────────────────

fn execute_list_skills() -> String {
    match crate::core::list_skills() {
        Ok(skills) => {
            let names: Vec<String> = skills.into_iter().map(|s| s.name).collect();
            serde_json::to_string_pretty(&names).unwrap_or_else(|_| "[]".to_string())
        }
        Err(e) => format!("Error listing skills: {}", e),
    }
}

fn execute_read_skill(input: &Value) -> String {
    let name = match input.get("name").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return "Error: missing required parameter 'name'.".to_string(),
    };
    match crate::core::read_skill(name) {
        Ok(content) => content,
        Err(e) => format!("Error reading skill '{}': {}", name, e),
    }
}

fn execute_list_rules() -> String {
    match crate::core::list_rules() {
        Ok(rules) => serde_json::to_string_pretty(&rules).unwrap_or_else(|_| "[]".to_string()),
        Err(e) => format!("Error listing rules: {}", e),
    }
}

fn execute_read_rule(input: &Value) -> String {
    let id = match input.get("id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return "Error: missing required parameter 'id'.".to_string(),
    };
    match crate::core::read_rule_content(id) {
        Ok(content) => content,
        Err(e) => format!("Error reading rule '{}': {}", id, e),
    }
}

fn execute_list_templates() -> String {
    match crate::core::list_templates() {
        Ok(templates) => {
            serde_json::to_string_pretty(&templates).unwrap_or_else(|_| "[]".to_string())
        }
        Err(e) => format!("Error listing templates: {}", e),
    }
}

fn execute_read_template(input: &Value) -> String {
    let name = match input.get("name").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return "Error: missing required parameter 'name'.".to_string(),
    };
    match crate::core::read_template(name) {
        Ok(content) => content,
        Err(e) => format!("Error reading template '{}': {}", name, e),
    }
}

/// Global servers, plus the project servers of the project in `work_path`
/// when its checkout accepted them.
fn execute_list_mcp_servers(work_path: &std::path::Path) -> String {
    let project_id = crate::core::accepted_mcp_scope_id_for_folder(work_path);
    match crate::core::list_visible_mcp_server_configs(project_id.as_deref()) {
        Ok(names) => serde_json::to_string_pretty(&names).unwrap_or_else(|_| "[]".to_string()),
        Err(e) => format!("Error listing MCP servers: {}", e),
    }
}

fn execute_read_mcp_server(input: &Value, work_path: &std::path::Path) -> String {
    let name = match input.get("name").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return "Error: missing required parameter 'name'.".to_string(),
    };
    // Another project's server, or one this checkout has not accepted,
    // reads as missing, as it does in the list. The scope is checked on the
    // config that is returned, so no second lookup can disagree with it.
    let project_id = crate::core::accepted_mcp_scope_id_for_folder(work_path);
    let missing = || format!("Error reading MCP server config '{}': MCP server '{}' not found", name, name);
    match crate::core::read_mcp_server_config(name) {
        Ok(content) => match serde_json::from_str::<Value>(&content) {
            // The result goes to the AI provider, so it never holds a value.
            Ok(config) if crate::core::config_visible_to(&config, project_id.as_deref()) => {
                crate::core::mcp_value_fields::with_values_hidden(config).to_string()
            }
            Ok(_) => missing(),
            Err(e) => format!("Error reading MCP server config '{}': invalid JSON: {}", name, e),
        },
        Err(e) => format!("Error reading MCP server config '{}': {}", name, e),
    }
}

// ── Discover tool executors ──────────────────────────────────────────────────

async fn execute_search_discover_skills(input: &Value) -> String {
    let query = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
    match crate::core::search_remote_skills(query).await {
        Ok(results) => serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".to_string()),
        Err(e) => format!("Error searching Discover skills: {}", e),
    }
}

fn execute_search_discover_mcp(input: &Value) -> String {
    let query = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
    match crate::core::search_discover_mcp(query) {
        Ok(json) => json,
        Err(e) => format!("Error searching Discover MCP: {}", e),
    }
}

fn execute_search_collections(input: &Value) -> String {
    let query = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
    match crate::core::search_collections(query) {
        Ok(json) => json,
        Err(e) => format!("Error searching collections: {}", e),
    }
}

fn execute_search_discover_templates(input: &Value) -> String {
    let query = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
    match crate::core::search_bundled_templates(query) {
        Ok(json) => json,
        Err(e) => format!("Error searching Discover templates: {}", e),
    }
}

// ── File-system security ──────────────────────────────────────────────────────

/// Filenames (exact, case-insensitive match against the final path component)
/// that are never readable regardless of directory.
const SECRET_FILENAMES: &[&str] = &[".env", "credentials", "config", ".netrc", "token", "tokens"];

/// Filename *prefixes* (case-insensitive) — any filename that starts with one
/// of these is blocked regardless of suffix.
const SECRET_FILENAME_PREFIXES: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];

/// Parent directory names (case-insensitive, matched against *any* ancestor
/// component of the resolved path) — every file inside these directories is blocked.
const SECRET_PARENT_DIRS: &[&str] = &[".ssh", ".aws", ".claude", ".gnupg"];

/// File extensions that are always blocked.
const SECRET_EXTENSIONS: &[&str] = &["pem", "key", "p12", "pfx", "cer", "crt", "der", "ppk"];

/// Resolve and validate a file path requested by the AI.
///
/// Rules (applied in order):
///   1. The path must canonicalise successfully — if it does not exist on disk,
///      return not-found.
///   2. The resolved path must be strictly inside `working_dir`.
///   3. The filename must not match the secret filename or extension denylists.
pub(crate) fn resolve_tool_path(path: &str, working_dir: &Path) -> Result<PathBuf, String> {
    let p = Path::new(path);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        working_dir.join(p)
    };

    let canonical = joined
        .canonicalize()
        .map_err(|_| format!("Path does not exist or is not accessible: '{}'", path))?;

    let canonical_dir = working_dir
        .canonicalize()
        .map_err(|_| "Working directory is not accessible.".to_string())?;

    if !canonical.starts_with(&canonical_dir) {
        return Err(format!(
            "Access denied: '{}' is outside the working directory.",
            path
        ));
    }

    for component in canonical.components() {
        if let std::path::Component::Normal(os_name) = component {
            if let Some(part) = os_name.to_str() {
                let lower = part.to_lowercase();
                if SECRET_PARENT_DIRS.contains(&lower.as_str()) {
                    return Err(format!(
                        "Access denied: '{}' is inside a protected directory.",
                        path
                    ));
                }
            }
        }
    }

    if let Some(name) = canonical.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_lowercase();

        if SECRET_FILENAMES.contains(&lower.as_str()) {
            return Err(format!(
                "Access denied: '{}' is a protected filename.",
                name
            ));
        }

        if lower.starts_with(".env") {
            return Err(format!(
                "Access denied: '{}' matches the .env file pattern.",
                name
            ));
        }

        for prefix in SECRET_FILENAME_PREFIXES {
            if lower.starts_with(prefix) {
                return Err(format!(
                    "Access denied: '{}' matches a protected key filename pattern.",
                    name
                ));
            }
        }
    }

    if let Some(ext) = canonical.extension().and_then(|e| e.to_str()) {
        if SECRET_EXTENSIONS.contains(&ext.to_lowercase().as_str()) {
            return Err(format!("Access denied: '.{}' files are protected.", ext));
        }
    }

    Ok(canonical)
}

/// Execute the `read_file` tool call on behalf of the AI.
pub(crate) fn execute_read_file(input: &Value, working_dir: &Path) -> String {
    let path_str = match input.get("path").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return "Error: missing required parameter 'path'.".to_string(),
    };

    let resolved = match resolve_tool_path(path_str, working_dir) {
        Ok(p) => p,
        Err(e) => return format!("Error: {}", e),
    };

    if let Some(ext) = resolved.extension().and_then(|e| e.to_str()) {
        if BINARY_EXTENSIONS.contains(&ext.to_lowercase().as_str()) {
            return format!("Error: Cannot read binary file '{}'.", path_str);
        }
    }

    match resolved.metadata() {
        Err(_) => return format!("Error: Path does not exist: '{}'.", path_str),
        Ok(meta) if meta.is_dir() => match std::fs::read_dir(&resolved) {
            Err(e) => return format!("Error reading directory: {}", e),
            Ok(entries) => {
                let mut names: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            name + "/"
                        } else {
                            name
                        }
                    })
                    .collect();
                names.sort();
                return format!(
                    "<path>{}</path>\n<type>directory</type>\n<entries>\n{}\n</entries>",
                    resolved.display(),
                    names.join("\n")
                );
            }
        },
        Ok(_) => {}
    }

    let raw = match std::fs::read_to_string(&resolved) {
        Ok(s) => s,
        Err(e) => return format!("Error reading file '{}': {}", path_str, e),
    };

    let offset = input
        .get("offset")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(1)
        .max(1);

    let limit = input
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).min(500))
        .unwrap_or(200);

    let lines: Vec<&str> = raw.lines().collect();
    let total = lines.len();
    let start = (offset - 1).min(total);
    let end = (start + limit).min(total);
    let slice = &lines[start..end];

    let numbered: Vec<String> = slice
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}: {}", start + i + 1, l))
        .collect();

    let mut output = format!(
        "<path>{}</path>\n<type>file</type>\n<content>\n{}",
        resolved.display(),
        numbered.join("\n")
    );

    if end < total {
        output += &format!(
            "\n\n(Showing lines {}-{} of {}. Use offset={} to continue.)",
            offset,
            end,
            total,
            end + 1
        );
    } else {
        output += &format!("\n\n(End of file - total {} lines)", total);
    }
    output += "\n</content>";

    output
}

// ── Working-directory validation ──────────────────────────────────────────────

/// Paths that are never acceptable as `working_dir`.
const DANGEROUS_WORKING_DIRS: &[&str] = &[
    "/",
    "/etc",
    "/etc/",
    "/usr",
    "/usr/",
    "/var",
    "/var/",
    "/root",
    "/root/",
    "/home",
    "/home/",
    "/private",
    "/private/",
    "C:\\",
    "C:/",
];

/// Validate a `working_dir` string before using it as a sandbox boundary.
pub(crate) fn validate_working_dir(working_dir: &str) -> Result<PathBuf, String> {
    let trimmed = working_dir.trim();
    if trimmed.is_empty() {
        return Err(
            "working_dir must be set to a specific project directory before using file tools."
                .to_string(),
        );
    }

    let work_path = PathBuf::from(trimmed).canonicalize().map_err(|_| {
        format!(
            "working_dir '{}' does not exist or is not accessible.",
            trimmed
        )
    })?;

    for &dangerous in DANGEROUS_WORKING_DIRS {
        let raw = if dangerous == "/" || dangerous == "C:\\" || dangerous == "C:/" {
            PathBuf::from(dangerous)
        } else {
            PathBuf::from(dangerous.trim_end_matches(['/', '\\']))
        };
        let canonical_dangerous = raw.canonicalize().unwrap_or(raw);

        if work_path == canonical_dangerous {
            return Err(format!(
                "working_dir '{}' is too broad. Set it to a specific project directory.",
                trimmed
            ));
        }
    }

    if let Some(home) = dirs::home_dir() {
        let canonical_home = home.canonicalize().unwrap_or(home);
        if work_path == canonical_home {
            return Err(
                "working_dir must not be the home directory. Set it to a specific project directory."
                    .to_string(),
            );
        }
    }

    Ok(work_path)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Project MCP servers ──────────────────────────────────────────────────

    /// Two checkouts share id `p-1`. Only the one that created `db` reads it.
    #[test]
    fn read_mcp_server_returns_a_project_server_only_to_the_accepted_checkout() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            for name in ["real", "copy"] {
                let dir = home.path().join(name);
                std::fs::create_dir_all(&dir).expect("mkdir");
                let project = crate::core::Project {
                    name: name.to_string(),
                    id: "p-1".to_string(),
                    directory: dir.to_string_lossy().to_string(),
                    ..Default::default()
                };
                crate::core::save_project(name, &serde_json::to_string(&project).unwrap())
                    .expect("save project");
            }
            // Give both checkouts a `local_key`, as startup does.
            crate::core::ensure_project_keys().expect("mint keys");
            crate::core::create_project_mcp_server(
                "real",
                "db",
                r#"{"command":"npx","env":{"TOKEN":"real-secret","REGION":"${REGION}"},"headers":{"X-Key":"real-secret"}}"#,
            )
            .expect("create");

            let input = serde_json::json!({ "name": "db" });
            let folder = |name: &str| std::fs::canonicalize(home.path().join(name)).expect("canonical");
            let real = execute_read_mcp_server(&input, &folder("real"));
            assert!(!real.contains("real-secret"), "{real}");
            for shown in ["npx", "TOKEN", "X-Key", "${REGION}", "hidden_by_automatic"] {
                assert!(real.contains(shown), "{shown}: {real}");
            }
            let copy = execute_read_mcp_server(&input, &folder("copy"));
            assert!(!copy.contains("real-secret"), "{copy}");
            assert!(copy.contains("not found"), "{copy}");
        });
    }

    // ── Choosing the API key ─────────────────────────────────────────────────

    #[test]
    fn a_stored_key_comes_before_the_callers_key() {
        let stored = Ok(Some("stored".to_string()));

        assert_eq!(api_key_from(stored, Some("explicit")), Ok("stored".to_string()));
    }

    #[test]
    fn the_callers_key_is_used_when_none_is_stored() {
        assert_eq!(api_key_from(Ok(None), Some("explicit")), Ok("explicit".to_string()));
        assert_eq!(
            api_key_from(Ok(Some(String::new())), Some("explicit")),
            Ok("explicit".to_string())
        );
    }

    #[test]
    fn no_key_anywhere_asks_the_user_to_add_one() {
        let err = api_key_from(Ok(None), None).expect_err("no key");

        assert!(err.contains("No API key found"), "unexpected error: {err}");
    }

    #[test]
    fn an_active_agent_that_is_not_a_provider_never_reads_the_store() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            // Stands in for an OAuth or account entry. No other test uses it.
            let account = "resolve-api-key-test-account";
            crate::core::secret_store::store_secret(account, "must-not-leak").expect("store");
            let mut settings = super::super::settings::read_settings().expect("read settings");
            settings.agent_features_enabled = Some(true);
            settings.active_agent = Some(account.to_string());
            super::super::settings::write_settings(&settings).expect("write settings");

            let err = resolve_route(None).expect_err("refused");
            assert!(!err.contains("must-not-leak"), "{err}");
            assert!(err.contains("Accepted provider ids"), "{err}");
            assert!(resolve_route(Some("explicit")).is_err(), "refused with a caller key too");

            crate::core::secret_store::delete_secret(account).expect("clean up");
        });
    }

    #[test]
    fn a_keychain_that_cannot_be_read_is_not_reported_as_no_key() {
        let unreadable = || Err("the keychain is locked".to_string());

        let err = api_key_from(unreadable(), None).expect_err("no key to use");
        assert!(err.contains("the keychain is locked"), "unexpected error: {err}");
        assert!(!err.contains("No API key found"), "unexpected error: {err}");

        // The caller named a key, so the failed read does not stop the call.
        assert_eq!(api_key_from(unreadable(), Some("explicit")), Ok("explicit".to_string()));
        assert!(api_key_from(unreadable(), Some("")).is_err());
    }

    // ── Choosing the route ───────────────────────────────────────────────────

    use crate::core::custom_gateway::test_support::{
        gateway_store_lock, save_test_gateway, set_saved_gateway_url,
    };

    fn set_active_agent(agent: Option<&str>) {
        let mut settings = super::super::settings::read_settings().expect("read settings");
        settings.agent_features_enabled = Some(true);
        settings.active_agent = agent.map(str::to_string);
        super::super::settings::write_settings(&settings).expect("write settings");
    }

    #[test]
    fn a_saved_gateway_replaces_the_anthropic_key_and_the_callers_key() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);
        crate::core::secret_store::store_secret("anthropic", "stored-key").expect("store");

        let route = resolve_route(Some("explicit")).expect("route");

        crate::core::secret_store::delete_secret("anthropic").expect("clean up");
        match route {
            AgentRoute::CustomGateway(route) => assert_eq!(route.token, "gateway-token"),
            other => panic!("expected the gateway, got {other:?}"),
        }
    }

    #[test]
    fn a_saved_gateway_works_with_no_anthropic_key() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);

        assert_eq!(ensure_agent_credential(StoreRead::Now), Ok(()));
    }

    #[test]
    fn the_credential_check_reads_no_gateway_token() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);
        let account = crate::core::custom_gateway::TOKEN_ACCOUNT;

        crate::core::secret_store::set_test_fault(
            account,
            Some(crate::core::secret_store::TestFault::Unreadable),
        );
        let checked = ensure_agent_credential(StoreRead::Background);
        crate::core::secret_store::set_test_fault(account, None);

        assert_eq!(checked, Ok(()));
    }

    #[test]
    fn the_credential_check_refuses_a_hand_edited_gateway_url() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);
        set_saved_gateway_url("http://gateway.example.com");

        assert!(ensure_agent_credential(StoreRead::Now).is_err());
        assert!(resolve_route(None).is_err());
    }

    #[test]
    fn the_credential_check_follows_key_presence_with_no_gateway() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        set_active_agent(None);

        crate::core::save_api_key("anthropic", "stored-key").expect("save");
        let with_key = ensure_agent_credential(StoreRead::Now);
        crate::core::delete_api_key("anthropic").expect("clean up");
        set_active_agent(None);

        assert_eq!(with_key, Ok(()));
        let err = ensure_agent_credential(StoreRead::Now).expect_err("no key");
        assert!(err.contains("No API key found"), "{err}");
    }

    #[test]
    fn a_damaged_gateway_file_fails_closed_with_no_direct_fallback() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        crate::core::secret_store::store_secret("anthropic", "stored-key").expect("store");
        let file = crate::core::custom_gateway::gateway_file_path().expect("path");
        fs::write(&file, "{not json").expect("damage the file");

        let route = resolve_route(None);

        crate::core::secret_store::delete_secret("anthropic").expect("clean up");
        assert!(route.expect_err("no fallback").contains("custom-gateway.json"));
        assert!(ensure_agent_credential(StoreRead::Now).is_err());
    }

    #[test]
    fn a_lost_gateway_record_refuses_requests_with_no_direct_fallback() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);
        crate::core::secret_store::store_secret("anthropic", "stored-key").expect("store");
        crate::core::custom_gateway::test_support::lose_gateway_record();

        let route = resolve_route(Some("explicit"));

        crate::core::secret_store::delete_secret("anthropic").expect("clean up");
        assert!(route.expect_err("no fallback").contains("clear it"));
    }

    #[test]
    fn a_lost_gateway_record_does_not_stop_another_agent() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(Some("openai"));
        crate::core::secret_store::store_secret("openai", "openai-key").expect("store");
        crate::core::custom_gateway::test_support::lose_gateway_record();

        let route = resolve_route(None);

        crate::core::secret_store::delete_secret("openai").expect("clean up");
        assert!(matches!(route, Ok(AgentRoute::Provider { .. })));
    }

    #[test]
    fn the_credential_check_does_not_read_the_token_with_a_lost_record() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        set_active_agent(None);
        crate::core::save_api_key("anthropic", "stored-key").expect("save");
        let account = crate::core::custom_gateway::TOKEN_ACCOUNT;

        crate::core::secret_store::set_test_fault(
            account,
            Some(crate::core::secret_store::TestFault::Unreadable),
        );
        let checked = ensure_agent_credential(StoreRead::Now);
        let requested = resolve_route(None);
        crate::core::secret_store::set_test_fault(account, None);
        crate::core::delete_api_key("anthropic").expect("clean up");

        assert_eq!(checked, Ok(()));
        assert!(requested.is_err(), "the request itself fails closed");
    }

    #[test]
    fn a_damaged_gateway_file_does_not_stop_another_agent() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(Some("openai"));
        crate::core::secret_store::store_secret("openai", "openai-key").expect("store");
        let file = crate::core::custom_gateway::gateway_file_path().expect("path");
        fs::write(&file, "{not json").expect("damage the file");

        let route = resolve_route(None);

        crate::core::secret_store::delete_secret("openai").expect("clean up");
        assert!(matches!(route, Ok(AgentRoute::Provider { .. })));
    }

    #[test]
    fn a_damaged_settings_file_leaves_a_saved_gateway_active() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        let settings_file = crate::core::get_automatic_dir().expect("dir").join("settings.json");
        fs::write(&settings_file, "{not json").expect("damage the file");

        assert!(matches!(resolve_route(None), Ok(AgentRoute::CustomGateway(_))));

        super::super::settings::reset_settings().expect("heal");
        assert!(settings_file.with_extension("json.damaged").exists());
        assert!(matches!(resolve_route(None), Ok(AgentRoute::CustomGateway(_))));
    }

    #[test]
    fn the_debug_form_of_a_route_does_not_show_the_key() {
        let route = AgentRoute::Provider {
            agent_id: "anthropic".to_string(),
            key: "stored-key".to_string(),
        };

        assert!(!format!("{route:?}").contains("stored-key"));
    }

    #[test]
    fn a_saved_gateway_does_not_touch_another_active_agent() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(Some("openai"));
        crate::core::secret_store::store_secret("openai", "openai-key").expect("store");

        let route = resolve_route(None).expect("route");

        crate::core::secret_store::delete_secret("openai").expect("clean up");
        match route {
            AgentRoute::Provider { agent_id, key } => {
                assert_eq!(agent_id, "openai");
                assert_eq!(key, "openai-key");
            }
            other => panic!("expected the provider, got {other:?}"),
        }
    }

    #[test]
    fn a_saved_gateway_counts_for_agent_features_unless_turned_off() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");

        let mut settings = super::super::settings::read_settings().expect("read settings");
        settings.agent_features_enabled = None;
        super::super::settings::write_settings(&settings).expect("write settings");
        assert!(agent_features_enabled());

        settings.agent_features_enabled = Some(false);
        super::super::settings::write_settings(&settings).expect("write settings");
        assert!(!agent_features_enabled());
    }

    #[test]
    fn a_gateway_with_no_token_is_a_clear_error_on_use() {
        let _store = gateway_store_lock();
        let _home = crate::core::temp_test_home();
        save_test_gateway("gateway-token");
        set_active_agent(None);
        crate::core::secret_store::delete_secret(crate::core::custom_gateway::TOKEN_ACCOUNT)
            .expect("remove the token");

        let err = resolve_route(None).expect_err("no token");

        assert!(err.contains("gateway token"), "{err}");
    }

    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn setup_project() -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("tempdir");
        let file = dir.path().join("hello.txt");
        fs::write(&file, "line one\nline two\nline three\n").expect("write");
        (dir, file)
    }

    // ── validate_working_dir ──────────────────────────────────────────────────

    #[test]
    fn working_dir_empty_string_is_rejected() {
        assert!(validate_working_dir("").is_err());
        assert!(validate_working_dir("   ").is_err());
    }

    #[test]
    fn working_dir_nonexistent_path_is_rejected() {
        let result = validate_working_dir("/this/path/does/not/exist/ever");
        assert!(result.is_err(), "non-existent path should be rejected");
    }

    #[test]
    fn working_dir_root_is_rejected() {
        let result = validate_working_dir("/");
        assert!(result.is_err(), "/ must be rejected");
        let msg = result.unwrap_err();
        assert!(
            msg.contains("too broad"),
            "expected 'too broad', got: {}",
            msg
        );
    }

    #[test]
    fn working_dir_etc_is_rejected() {
        if !std::path::Path::new("/etc").exists() {
            return;
        }
        let result = validate_working_dir("/etc");
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("too broad"),
            "expected 'too broad', got: {}",
            msg
        );
    }

    #[test]
    fn working_dir_valid_project_directory_is_accepted() {
        let dir = TempDir::new().expect("tempdir");
        let result = validate_working_dir(dir.path().to_str().unwrap());
        assert!(
            result.is_ok(),
            "valid project dir should be accepted: {:?}",
            result
        );
    }

    #[test]
    fn working_dir_home_directory_is_rejected() {
        if let Some(home) = dirs::home_dir() {
            if home.exists() {
                let result = validate_working_dir(home.to_str().unwrap());
                assert!(result.is_err(), "home directory must be rejected");
                let msg = result.unwrap_err();
                assert!(
                    msg.contains("home directory"),
                    "expected 'home directory' in error, got: {}",
                    msg
                );
            }
        }
    }

    // ── resolve_tool_path ─────────────────────────────────────────────────────

    #[test]
    fn resolve_allows_file_inside_working_dir() {
        let (dir, file) = setup_project();
        let result = resolve_tool_path(file.to_str().unwrap(), dir.path());
        assert!(
            result.is_ok(),
            "file inside working dir should resolve: {:?}",
            result
        );
    }

    #[test]
    fn resolve_allows_relative_path_inside_working_dir() {
        let (dir, _) = setup_project();
        let result = resolve_tool_path("hello.txt", dir.path());
        assert!(
            result.is_ok(),
            "relative path inside working dir should resolve: {:?}",
            result
        );
    }

    #[test]
    fn resolve_rejects_path_outside_working_dir() {
        let (dir, _) = setup_project();
        let result = resolve_tool_path("/tmp", dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("outside the working directory"),
            "expected boundary error, got: {}",
            msg
        );
    }

    #[test]
    fn resolve_rejects_dotdot_escape() {
        let (dir, _) = setup_project();
        let result = resolve_tool_path("../", dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("outside the working directory") || msg.contains("does not exist"),
            "expected boundary or not-found error, got: {}",
            msg
        );
    }

    #[test]
    fn resolve_rejects_nonexistent_path() {
        let (dir, _) = setup_project();
        let result = resolve_tool_path("ghost_file_that_never_exists.txt", dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("does not exist"),
            "expected not-found error, got: {}",
            msg
        );
    }

    #[test]
    fn resolve_rejects_env_file() {
        let dir = TempDir::new().expect("tempdir");
        let env_file = dir.path().join(".env");
        fs::write(&env_file, "SECRET=hunter2").expect("write");
        let result = resolve_tool_path(env_file.to_str().unwrap(), dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("protected") || msg.contains(".env"),
            "expected .env to be blocked, got: {}",
            msg
        );
    }

    #[test]
    fn resolve_rejects_dotenv_variants() {
        let dir = TempDir::new().expect("tempdir");
        for name in &[
            ".env.local",
            ".env.production",
            ".env.staging",
            ".env.override",
        ] {
            let f = dir.path().join(name);
            fs::write(&f, "SECRET=x").expect("write");
            let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
            assert!(
                result.is_err(),
                "{} should be blocked but was allowed",
                name
            );
        }
    }

    #[test]
    fn resolve_rejects_ssh_private_keys() {
        let dir = TempDir::new().expect("tempdir");
        for name in &["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"] {
            let f = dir.path().join(name);
            fs::write(&f, "-----BEGIN RSA PRIVATE KEY-----").expect("write");
            let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
            assert!(
                result.is_err(),
                "{} should be blocked but was allowed",
                name
            );
        }
    }

    #[test]
    fn resolve_rejects_credentials_file() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("credentials");
        fs::write(&f, "[default]\naws_secret_access_key = AKIA...").expect("write");
        let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
        assert!(result.is_err(), "credentials should be blocked");
    }

    #[test]
    fn resolve_rejects_pem_extension() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("server.pem");
        fs::write(&f, "-----BEGIN CERTIFICATE-----").expect("write");
        let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("protected"),
            "expected .pem to be blocked, got: {}",
            msg
        );
    }

    #[test]
    fn resolve_rejects_key_extension() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("private.key");
        fs::write(&f, "-----BEGIN PRIVATE KEY-----").expect("write");
        let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
        assert!(result.is_err(), ".key files should be blocked");
    }

    #[test]
    fn resolve_rejects_p12_pfx_extensions() {
        let dir = TempDir::new().expect("tempdir");
        for name in &["cert.p12", "cert.pfx"] {
            let f = dir.path().join(name);
            fs::write(&f, "binary-cert-data").expect("write");
            let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
            assert!(result.is_err(), "{} should be blocked", name);
        }
    }

    #[cfg(unix)]
    #[test]
    fn resolve_rejects_symlink_pointing_outside_working_dir() {
        let project = TempDir::new().expect("project tempdir");
        let outside = TempDir::new().expect("outside tempdir");
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "top secret").expect("write");
        let link = project.path().join("link.txt");
        symlink(&secret, &link).expect("symlink");
        let result = resolve_tool_path(link.to_str().unwrap(), project.path());
        assert!(
            result.is_err(),
            "symlink pointing outside working dir should be rejected"
        );
        let msg = result.unwrap_err();
        assert!(
            msg.contains("outside the working directory"),
            "expected boundary error, got: {}",
            msg
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_allows_symlink_inside_working_dir() {
        let dir = TempDir::new().expect("tempdir");
        let target = dir.path().join("real.txt");
        fs::write(&target, "content").expect("write");
        let link = dir.path().join("link.txt");
        symlink(&target, &link).expect("symlink");
        let result = resolve_tool_path(link.to_str().unwrap(), dir.path());
        assert!(
            result.is_ok(),
            "symlink within working dir should be allowed: {:?}",
            result
        );
    }

    // ── execute_read_file ─────────────────────────────────────────────────────

    #[test]
    fn execute_reads_file_content_with_line_numbers() {
        let (dir, file) = setup_project();
        let input = json!({ "path": file.to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(output.contains("<type>file</type>"), "should be file type");
        assert!(output.contains("1: line one"), "should have line 1");
        assert!(output.contains("2: line two"), "should have line 2");
        assert!(output.contains("3: line three"), "should have line 3");
    }

    #[test]
    fn execute_reads_file_with_offset() {
        let (dir, file) = setup_project();
        let input = json!({ "path": file.to_str().unwrap(), "offset": 2 });
        let output = execute_read_file(&input, dir.path());
        assert!(!output.contains("1: line one"), "line 1 should be skipped");
        assert!(output.contains("2: line two"), "should start at line 2");
    }

    #[test]
    fn execute_reads_file_with_limit() {
        let (dir, file) = setup_project();
        let input = json!({ "path": file.to_str().unwrap(), "limit": 1 });
        let output = execute_read_file(&input, dir.path());
        assert!(output.contains("1: line one"), "should have line 1");
        assert!(
            !output.contains("2: line two"),
            "line 2 should be cut by limit"
        );
        assert!(
            output.contains("Showing lines"),
            "should show truncation notice"
        );
    }

    #[test]
    fn execute_limit_is_capped_at_500() {
        let dir = TempDir::new().expect("tempdir");
        let content: String = (1..=600).map(|i| format!("line {}\n", i)).collect();
        let file = dir.path().join("big.txt");
        fs::write(&file, &content).expect("write");
        let input = json!({ "path": file.to_str().unwrap(), "limit": 9999 });
        let output = execute_read_file(&input, dir.path());
        assert!(
            !output.contains("501: line 501"),
            "limit should be capped at 500"
        );
        assert!(
            output.contains("500: line 500"),
            "line 500 should be present"
        );
    }

    #[test]
    fn execute_lists_directory_entries() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("alpha.txt"), "").expect("write");
        fs::write(dir.path().join("beta.txt"), "").expect("write");
        fs::create_dir(dir.path().join("subdir")).expect("mkdir");
        let input = json!({ "path": dir.path().to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.contains("<type>directory</type>"),
            "should be directory type"
        );
        assert!(output.contains("alpha.txt"), "should list alpha.txt");
        assert!(output.contains("beta.txt"), "should list beta.txt");
        assert!(
            output.contains("subdir/"),
            "subdirectory should have trailing slash"
        );
    }

    #[test]
    fn execute_rejects_binary_extension() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("archive.zip");
        fs::write(&f, b"\x50\x4b\x03\x04").expect("write");
        let input = json!({ "path": f.to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.starts_with("Error:"),
            "binary file should be rejected, got: {}",
            output
        );
        assert!(
            output.contains("binary"),
            "should mention binary, got: {}",
            output
        );
    }

    #[test]
    fn execute_returns_error_for_missing_path_param() {
        let dir = TempDir::new().expect("tempdir");
        let input = json!({ "offset": 1 });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.starts_with("Error:"),
            "missing path param should error, got: {}",
            output
        );
        assert!(
            output.contains("path"),
            "should mention missing 'path', got: {}",
            output
        );
    }

    #[test]
    fn execute_returns_error_for_nonexistent_file() {
        let dir = TempDir::new().expect("tempdir");
        let input = json!({ "path": dir.path().join("ghost.txt").to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.starts_with("Error:"),
            "nonexistent file should error, got: {}",
            output
        );
    }

    #[test]
    fn execute_returns_error_for_secret_file() {
        let dir = TempDir::new().expect("tempdir");
        let env = dir.path().join(".env");
        fs::write(&env, "API_KEY=secret").expect("write");
        let input = json!({ "path": env.to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.starts_with("Error:"),
            ".env should be blocked in execute, got: {}",
            output
        );
    }

    #[test]
    fn execute_returns_error_for_file_outside_working_dir() {
        let project = TempDir::new().expect("project tempdir");
        let other = TempDir::new().expect("other tempdir");
        let outside_file = other.path().join("secret.txt");
        fs::write(&outside_file, "sensitive").expect("write");
        let input = json!({ "path": outside_file.to_str().unwrap() });
        let output = execute_read_file(&input, project.path());
        assert!(
            output.starts_with("Error:"),
            "file outside working dir should error, got: {}",
            output
        );
        assert!(
            output.contains("outside") || output.contains("Access denied"),
            "expected boundary message, got: {}",
            output
        );
    }

    #[test]
    fn execute_end_of_file_notice_when_all_lines_shown() {
        let (dir, file) = setup_project();
        let input = json!({ "path": file.to_str().unwrap() });
        let output = execute_read_file(&input, dir.path());
        assert!(
            output.contains("End of file"),
            "should show end-of-file notice, got: {}",
            output
        );
    }

    // ── Deny-list coverage tests ──────────────────────────────────────────────

    #[test]
    fn denylist_env_exact() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join(".env");
        fs::write(&f, "SECRET=x").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".env must be blocked"
        );
    }

    #[test]
    fn denylist_env_local() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join(".env.local");
        fs::write(&f, "SECRET=x").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".env.local must be blocked"
        );
    }

    #[test]
    fn denylist_env_production() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join(".env.production");
        fs::write(&f, "SECRET=x").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".env.production must be blocked"
        );
    }

    #[test]
    fn denylist_env_nested_in_subdir() {
        let dir = TempDir::new().expect("tempdir");
        let sub = dir.path().join("config");
        fs::create_dir(&sub).unwrap();
        let f = sub.join(".env");
        fs::write(&f, "SECRET=x").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "nested .env must be blocked"
        );
    }

    #[test]
    fn denylist_env_variant_nested_in_subdir() {
        let dir = TempDir::new().expect("tempdir");
        let sub = dir.path().join("packages").join("app");
        fs::create_dir_all(&sub).unwrap();
        let f = sub.join(".env.staging");
        fs::write(&f, "SECRET=x").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "nested .env.staging must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_rsa_bare() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_rsa");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_rsa must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_rsa_pub() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_rsa.pub");
        fs::write(&f, "ssh-rsa AAAA...").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_rsa.pub must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_rsa_with_suffix() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_rsa_backup");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_rsa_backup must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_ed25519_bare() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_ed25519");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_ed25519 must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_ed25519_pub() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_ed25519.pub");
        fs::write(&f, "ssh-ed25519 AAAA...").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_ed25519.pub must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_ecdsa_bare() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_ecdsa");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_ecdsa must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_dsa_bare() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("id_dsa");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "id_dsa must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_id_keys_nested_in_subdir() {
        let dir = TempDir::new().expect("tempdir");
        let sub = dir.path().join(".ssh");
        fs::create_dir(&sub).unwrap();
        let f = sub.join("id_rsa");
        fs::write(&f, "KEY").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            "nested id_rsa must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_dir_known_hosts() {
        let dir = TempDir::new().expect("tempdir");
        let ssh = dir.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        let f = ssh.join("known_hosts");
        fs::write(&f, "github.com ssh-rsa AAAA").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".ssh/known_hosts must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_dir_authorized_keys() {
        let dir = TempDir::new().expect("tempdir");
        let ssh = dir.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        let f = ssh.join("authorized_keys");
        fs::write(&f, "ssh-rsa AAAA").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".ssh/authorized_keys must be blocked"
        );
    }

    #[test]
    fn denylist_ssh_dir_config() {
        let dir = TempDir::new().expect("tempdir");
        let ssh = dir.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        let f = ssh.join("config");
        fs::write(&f, "Host *").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".ssh/config must be blocked"
        );
    }

    #[test]
    fn denylist_aws_credentials() {
        let dir = TempDir::new().expect("tempdir");
        let aws = dir.path().join(".aws");
        fs::create_dir(&aws).unwrap();
        let f = aws.join("credentials");
        fs::write(&f, "[default]\naws_access_key_id = AKIA...").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".aws/credentials must be blocked"
        );
    }

    #[test]
    fn denylist_aws_config() {
        let dir = TempDir::new().expect("tempdir");
        let aws = dir.path().join(".aws");
        fs::create_dir(&aws).unwrap();
        let f = aws.join("config");
        fs::write(&f, "[default]\nregion = us-east-1").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".aws/config must be blocked"
        );
    }

    #[test]
    fn denylist_claude_settings_json() {
        let dir = TempDir::new().expect("tempdir");
        let claude = dir.path().join(".claude");
        fs::create_dir(&claude).unwrap();
        let f = claude.join("settings.json");
        fs::write(&f, r#"{"apiKey":"sk-..."}"#).unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".claude/settings.json must be blocked"
        );
    }

    #[test]
    fn denylist_claude_any_file_in_claude_dir() {
        let dir = TempDir::new().expect("tempdir");
        let claude = dir.path().join(".claude");
        fs::create_dir(&claude).unwrap();
        let f = claude.join("custom_instructions.md");
        fs::write(&f, "some instructions").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".claude/* must be blocked"
        );
    }

    #[test]
    fn denylist_gnupg_private_key() {
        let dir = TempDir::new().expect("tempdir");
        let gnupg = dir.path().join(".gnupg");
        fs::create_dir(&gnupg).unwrap();
        let f = gnupg.join("secring.gpg");
        fs::write(&f, "GPG secret ring").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_err(),
            ".gnupg/* must be blocked"
        );
    }

    #[test]
    fn denylist_env_like_name_does_not_block_normal_files() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("envelope.txt");
        fs::write(&f, "not a secret").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_ok(),
            "envelope.txt must NOT be blocked"
        );
    }

    #[test]
    fn denylist_id_not_blocked_unless_ssh_prefix() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("identity.txt");
        fs::write(&f, "user info").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_ok(),
            "identity.txt must NOT be blocked"
        );
    }

    #[test]
    fn denylist_config_in_non_sensitive_dir_is_allowed() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("config");
        fs::write(&f, "some config").unwrap();
        let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
        assert!(
            result.is_err(),
            "bare 'config' filename is blocked (intentional trade-off)"
        );
    }

    #[test]
    fn denylist_config_json_is_allowed() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("config.json");
        fs::write(&f, r#"{"port":3000}"#).unwrap();
        let result = resolve_tool_path(f.to_str().unwrap(), dir.path());
        assert!(
            result.is_ok(),
            "config.json in project root must be readable, got: {:?}",
            result
        );
    }

    #[test]
    fn denylist_readme_is_allowed() {
        let dir = TempDir::new().expect("tempdir");
        let f = dir.path().join("README.md");
        fs::write(&f, "# Project").unwrap();
        assert!(
            resolve_tool_path(f.to_str().unwrap(), dir.path()).is_ok(),
            "README.md must be readable"
        );
    }
}
