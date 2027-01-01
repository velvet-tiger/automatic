use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::agents::credential::delete_gateway_token;
use super::agents::GatewayConfig;
use super::custom_gateway::{ClearedCustomGateway, GatewayErase};
use super::paths::get_automatic_dir;
use super::types::AgentOptions;

// ── Settings (~/.automatic/settings.json) ────────────────────────────────────

/// Onboarding answers captured by the first-run wizard.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct OnboardingData {
    /// The user's primary development role (e.g. "fullstack", "backend").
    #[serde(default)]
    pub role: String,
    /// How the user incorporates AI into their workflow (e.g. "full_agentic").
    #[serde(default)]
    pub ai_usage: String,
    /// Agent IDs the user selected during onboarding.
    #[serde(default)]
    pub agents: Vec<String>,
    /// Email address provided for newsletter subscription (empty if skipped).
    #[serde(default)]
    pub email: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Settings {
    /// How items (skills, etc.) are synced to agent directories: `"symlink"` or `"copy"`.
    /// Renamed from the legacy `skill_sync_mode`; the alias ensures old settings files
    /// deserialise without data loss.
    #[serde(alias = "skill_sync_mode")]
    pub sync_mode: String,
    /// Whether the user has opted in to anonymous analytics.
    /// Defaults to true; can be disabled in Settings.
    #[serde(default = "default_analytics_enabled")]
    pub analytics_enabled: bool,
    /// Set to true once the first-run wizard has been completed.
    /// If false (or absent), the wizard is shown on next launch.
    #[serde(default)]
    pub wizard_completed: bool,
    /// Answers collected during the first-run wizard.
    #[serde(default)]
    pub onboarding: OnboardingData,
    /// Agent IDs that are automatically pre-selected when creating a new project.
    #[serde(default)]
    pub default_agents: Vec<String>,
    /// Set to true once the user dismisses the welcome message on the dashboard.
    #[serde(default)]
    pub welcome_dismissed: bool,
    /// Default per-agent options applied when a new project is created.
    /// Keyed by agent id (e.g. `"claude"`).  Agents absent from this map
    /// use `AgentOptions::default()` when a project is created.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub default_agent_options: HashMap<String, AgentOptions>,
    /// Legacy: the app version at which bundled skills were last written
    /// to disk. Superseded by `library_version`; read-only from Phase 2
    /// onward, retained on the struct so older settings.json files still
    /// round-trip without data loss. `bootstrap::ensure_library_version`
    /// migrates the value into `library_version` on first boot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundled_skills_version: Option<String>,
    /// The content-library version at which bundled assets were last
    /// written to disk. When the current library version (see
    /// `bundled_library::version()`) differs from this value, bundled
    /// assets that still match the last-installed content are overwritten
    /// with the versions shipped in the new library. User edits are
    /// preserved: an on-disk file whose contents diverge from the last
    /// installed version is left alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_version: Option<String>,
    /// The app version whose release notes were last shown, or recorded
    /// silently on a fresh install. See `core::whats_new`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whats_new_seen_version: Option<String>,
    /// Master toggle for in-app AI features (Settings > Agents).
    ///
    /// `None` means the toggle has never been set explicitly — the effective
    /// state follows whether any agent API key is stored, preserving the
    /// pre-toggle behaviour for users who upgrade.
    /// `Some(true)` enables in-app AI features; `Some(false)` disables them
    /// even if a key is stored.
    ///
    /// Set automatically by `save_api_key` (to `Some(true)` on the first key
    /// add) and `delete_api_key` (to `Some(false)` when the last key is
    /// removed). User toggles in the UI always write an explicit `Some(...)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_features_enabled: Option<bool>,
    /// The active AI model provider ID (e.g. `"anthropic"`). When absent,
    /// `"anthropic"` is used. Subsequent PRs add additional provider IDs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_agent: Option<String>,
    /// Per-agent Cloudflare AI Gateway configuration, keyed by agent ID
    /// (e.g. `"anthropic"`). Agents absent from this map have no gateway.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub agent_gateways: HashMap<String, GatewayConfig>,
    /// User-selected model for each agent, keyed by agent ID. When absent for
    /// an agent, the hardcoded default from `agents::default_model` is used.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub agent_models: HashMap<String, String>,
    /// When true, Dev Servers run with the nvm-installed Node version named
    /// by the project's `.nvmrc` or `.node-version` (see `node_runtime`).
    /// Off by default: projects then use the Node on the app's `PATH`.
    #[serde(default)]
    pub nvm_enabled: bool,
    /// Where agents may link local folders and files into a context over
    /// MCP. Users can link anything from the app regardless.
    #[serde(default)]
    pub agent_folder_links: AgentFolderLinks,
    /// Where Automatic saves the folders Claude Code may edit for a project
    /// (see `core::claude_dirs`). Change it with `set_writable_folders_target`.
    #[serde(default)]
    pub writable_folders_target: WritableFoldersTarget,
    /// Whether the user agreed that Claude Code's user settings,
    /// `~/.claude/settings.json`, may hold project folders. Entries there
    /// apply to every Claude Code session on the machine, so Automatic writes
    /// none until this is true.
    #[serde(default)]
    pub writable_folders_user_consent: bool,
    /// Experimental: the rules folder mode for projects that do not set
    /// their own (see `Project::rules_folder`).  Off by default.
    #[serde(default)]
    pub rules_folder_default: bool,
    /// Whether a sync commits the files it changed, for projects that do not
    /// set their own (see `Project::local_auto_commit`). Off by default.
    #[serde(default)]
    pub auto_commit_default: bool,
    /// Beta: whether the Workspace section, which runs agent sessions
    /// through the user's own Claude Code or Codex CLI, is shown. Off by
    /// default; the user turns it on in Settings.
    #[serde(default)]
    pub agent_sessions_enabled: bool,
    /// Beta: whether orchestrators are shown and run. They also need agents
    /// on (see [`Settings::orchestrators_active`]). Off by default; the user
    /// turns it on in Settings > Workspace.
    #[serde(default)]
    pub orchestrators_enabled: bool,
    /// Beta: whether the Agent Map shows on the Workspace's All and group
    /// pages. It also needs agents on. Off by default; the user turns it
    /// on in Settings > Workspace.
    #[serde(default)]
    pub agent_map_enabled: bool,
    /// Whether a session whose worktree and branch have both been removed
    /// is archived as soon as Automatic finds that out. Off by default; the
    /// user turns it on in Settings > Workspace.
    #[serde(default)]
    pub agent_sessions_auto_archive_complete: bool,
    /// Whether archiving a session by hand also removes the worktree
    /// Automatic made for it, when nothing in it can be lost, and deletes
    /// its branch when the branch is merged. On by default; the user turns
    /// it off in Settings > Workspace.
    #[serde(default = "default_archive_removes_worktree")]
    pub agent_sessions_archive_removes_worktree: bool,
    /// Delete an archived session once it has gone unused for this many
    /// days. `None`, the default, keeps archived sessions until the user
    /// deletes them. Read it through [`Settings::archived_session_days`].
    #[serde(default)]
    pub agent_sessions_delete_archived_after_days: Option<u32>,
    /// Whether a system notification tells the user when an agent session
    /// finishes a turn or waits for them, while Automatic is in the
    /// background. On by default.
    #[serde(default = "default_session_notifications_enabled")]
    pub session_notifications_enabled: bool,
    /// What a new agent session starts with when its project has no last
    /// pick. Set in Settings > Workspace.
    #[serde(default)]
    pub agent_session_defaults: SessionDefaults,
    /// The model that names a new session after its first message. On with
    /// Claude Haiku when missing. Set in Settings > Coding agents. Only
    /// [`update_settings`] changes it, as with `agent_clis`.
    #[serde(default)]
    pub agent_session_naming: SessionNaming,
    /// Where each agent CLI is, and whether new sessions offer it. Set in
    /// Settings > Coding agents. Only [`update_settings`] changes it, as
    /// with the writable-folders choices, so a page that read settings
    /// earlier cannot write back an old location.
    #[serde(default)]
    pub agent_clis: AgentClis,
    /// Whether Automatic updates the agent CLIs when a newer version is
    /// out, between session turns. On by default; a missing field reads as
    /// on. Set in Settings > Coding agents. Only [`update_settings`]
    /// changes it, as with `agent_clis`.
    #[serde(default = "default_auto_update_agent_clis")]
    pub auto_update_agent_clis: bool,
    /// How often, in minutes, the pull request list refreshes while a Pull
    /// Requests page is open. `None` means no timed refresh. Set in
    /// Settings > Workspace. Written as `null` when `None`, so the choice
    /// does not read back as the default.
    #[serde(default = "default_pull_requests_refresh_open_minutes")]
    pub pull_requests_refresh_open_minutes: Option<u32>,
    /// How often, in minutes, the pull request list refreshes while no Pull
    /// Requests page is open. `None` means no timed refresh. Set in
    /// Settings > Workspace. Written as `null` when `None`, so the choice
    /// does not read back as the default.
    #[serde(default = "default_pull_requests_refresh_closed_minutes")]
    pub pull_requests_refresh_closed_minutes: Option<u32>,
}

/// The settings for each agent CLI that sessions run. Same ids as
/// `agent_sessions::AgentKind`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct AgentClis {
    #[serde(default)]
    pub claude: AgentCli,
    #[serde(default)]
    pub codex: AgentCli,
    #[serde(default)]
    pub cursor: AgentCli,
}

/// One agent CLI's settings.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AgentCli {
    /// The full path of the CLI to run. `None` finds it on the login
    /// shell's `PATH`. Checked each time it is used, never replaced by a
    /// `PATH` lookup when it is wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Whether new sessions offer this agent. Existing sessions and
    /// orchestrators keep running it either way. On by default.
    #[serde(default = "default_agent_cli_enabled")]
    pub enabled: bool,
    /// The extra plans (accounts) this CLI is signed in to, each in its own
    /// folder. The Default plan, the CLI's own folder, is never stored
    /// here. Only `agent_sessions::setup` changes the list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plans: Vec<AgentPlan>,
}

impl Default for AgentCli {
    fn default() -> Self {
        Self { path: None, enabled: true, plans: Vec::new() }
    }
}

/// One extra plan of an agent CLI: a folder Automatic made, which the CLI
/// keeps its sign-in and sessions in (`CLAUDE_CONFIG_DIR` or `CODEX_HOME`).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AgentPlan {
    /// A simple UUID v4, also the folder's name.
    pub id: String,
    /// The user's name for it, such as "Work". Unique per agent.
    pub label: String,
    /// The folder's absolute path, under `<automatic dir>/agent-homes`.
    pub home: String,
}

fn default_agent_cli_enabled() -> bool {
    true
}

fn default_auto_update_agent_clis() -> bool {
    true
}

/// Where the folders Claude Code may edit for a project are saved.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WritableFoldersTarget {
    /// The project's own `.claude/settings.local.json` when Claude Code will
    /// honour it there, and user settings otherwise.
    #[default]
    PreferLocal,
    /// Always Claude Code's user settings.
    AlwaysUser,
}

/// Which local folders an agent may link into a context. Agent-added
/// folders are read by any agent the context is attached to, so this bounds
/// what a prompt-injected agent could expose.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentFolderLinks {
    /// Only folders inside a registered project's directory.
    #[default]
    InsideProjects,
    /// Any folder except the home folder, its ancestors, system folders and
    /// known credential folders.
    Anywhere,
    /// Agents cannot link folders.
    None,
}

/// What a new agent session starts with. The project's last pick wins over
/// these. A project can later hold its own as `Option<SessionDefaults>`.
///
/// Reading is lenient. A value Automatic does not accept reads as its
/// default, with a warning, so one bad value never stops settings.json from
/// loading. Allow all cannot be a default, because the user confirms it for
/// each session.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Default)]
pub struct SessionDefaults {
    /// The agent a new chat starts with.
    pub agent: SessionAgent,
    /// The plan of `agent` a new chat starts with, by id. `None` is the
    /// Default plan. A plan that was removed since starts on the Default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The model and effort for Claude Code.
    pub claude: SessionChoice,
    /// The model and effort for Codex.
    pub codex: SessionChoice,
    /// The model and effort for Cursor.
    pub cursor: SessionChoice,
    /// How much the agent asks before it acts. A mode the chosen agent does
    /// not offer, such as Ask for Cursor, starts in that agent's own
    /// default mode instead.
    pub permission_mode: DefaultPermissionMode,
    /// True to start in a new git worktree instead of the project folder.
    pub worktree: bool,
    /// The work type the New session screen starts with, by id. `None` is
    /// General. A type that was deleted since also starts as General.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_type: Option<String>,
}

/// The agent CLI a new session runs. Same ids as `agent_sessions::AgentKind`.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SessionAgent {
    #[default]
    Claude,
    Codex,
    Cursor,
}

/// The model and effort for one agent. `None` leaves the CLI's own setting.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Default)]
pub struct SessionChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// The permission modes a new session can start in. The same names as
/// `agent_sessions::mode::PermissionMode`, without Allow all.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DefaultPermissionMode {
    #[default]
    Ask,
    AcceptEdits,
    Auto,
    Plan,
}

/// The longest model or effort name kept, as in `agent_sessions::choice`.
const MAX_SESSION_NAME: usize = 100;

impl<'de> Deserialize<'de> for SessionDefaults {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(SessionDefaults::from_value(&value))
    }
}

impl SessionDefaults {
    /// Read the defaults from JSON, replacing each value Automatic does not
    /// accept with its default. Never fails.
    pub fn from_value(value: &serde_json::Value) -> Self {
        let Some(map) = value.as_object() else {
            if !value.is_null() {
                warn_session_default("", "is not an object");
            }
            return Self::default();
        };
        let worktree = match map.get("worktree") {
            None | Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::Bool(on)) => *on,
            Some(_) => {
                warn_session_default("worktree", "is not true or false");
                false
            }
        };
        Self {
            agent: map.get("agent").map_or_else(SessionAgent::default, SessionAgent::from_value),
            plan: session_plan(map.get("plan")),
            claude: map
                .get("claude")
                .map_or_else(SessionChoice::default, |v| SessionChoice::from_value(v, "claude")),
            codex: map
                .get("codex")
                .map_or_else(SessionChoice::default, |v| SessionChoice::from_value(v, "codex")),
            cursor: map
                .get("cursor")
                .map_or_else(SessionChoice::default, |v| SessionChoice::from_value(v, "cursor")),
            permission_mode: map
                .get("permission_mode")
                .map_or_else(DefaultPermissionMode::default, DefaultPermissionMode::from_value),
            worktree,
            work_type: session_work_type(map.get("work_type")),
        }
    }
}

/// The work type id in `value`, or `None` when it is missing or does not have
/// the shape of one: a built-in type's name or a UUID.
fn session_work_type(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value.filter(|v| !v.is_null())?;
    let id = value.as_str().filter(|id| {
        !id.is_empty()
            && id.len() <= MAX_SESSION_NAME
            && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    });
    if id.is_none() {
        warn_session_default("work_type", "is not a work type id, so General is used");
    }
    id.map(str::to_string)
}

impl SessionAgent {
    /// The agent `value` names, or Claude Code for anything else.
    fn from_value(value: &serde_json::Value) -> Self {
        match value.as_str() {
            Some("claude") => Self::Claude,
            Some("codex") => Self::Codex,
            Some("cursor") => Self::Cursor,
            _ if value.is_null() => Self::default(),
            _ => {
                warn_session_default("agent", "is not an agent sessions can run");
                Self::default()
            }
        }
    }
}

impl SessionChoice {
    /// The model and effort in `value`. A name that is missing, not a
    /// string, or one a session would refuse reads as the CLI's default.
    fn from_value(value: &serde_json::Value, agent: &str) -> Self {
        let Some(map) = value.as_object() else {
            if !value.is_null() {
                warn_session_default(agent, "is not an object");
            }
            return Self::default();
        };
        Self {
            model: session_name(map.get("model"), &format!("{}.model", agent)),
            effort: session_name(map.get("effort"), &format!("{}.effort", agent)),
        }
    }
}

impl DefaultPermissionMode {
    /// The mode `value` names. Allow all and unknown names read as Ask.
    fn from_value(value: &serde_json::Value) -> Self {
        match value.as_str() {
            Some("ask") => Self::Ask,
            Some("acceptEdits") => Self::AcceptEdits,
            Some("auto") => Self::Auto,
            Some("plan") => Self::Plan,
            Some("allowAll") => {
                warn_session_default("permission_mode", "is Allow all, which cannot be a default, so it reads as Ask");
                Self::Ask
            }
            _ if value.is_null() => Self::default(),
            _ => {
                warn_session_default("permission_mode", "is not a known mode, so it reads as Ask");
                Self::Ask
            }
        }
    }
}

/// A plan id, if `value` is one: a simple UUID, 32 lowercase hex digits.
/// Anything else reads as the Default plan.
fn session_plan(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    match value.as_str() {
        Some(id) if is_plan_id(id) => Some(id.to_string()),
        _ => {
            warn_session_default("plan", "is not a plan id, so the Default plan is used");
            None
        }
    }
}

/// Whether `id` has the shape of an [`AgentPlan`] id: a simple UUID, 32
/// lowercase hex digits. Such an id is safe as a folder name.
pub fn is_plan_id(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// A model or effort name, if `value` is one a session would accept: not
/// empty, not too long, not starting with `-`, and only letters, digits and
/// `.`, `_`, `-`, `:`, `/`, `[`, `]`. The session start checks again.
fn session_name(value: Option<&serde_json::Value>, field: &str) -> Option<String> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    match value.as_str() {
        Some(name) if is_session_name(name) => Some(name.to_string()),
        _ => {
            warn_session_default(field, "is not a valid name, so the CLI's default is used");
            None
        }
    }
}

/// Whether `name` is a model or effort name, as [`session_name`] describes.
fn is_session_name(name: &str) -> bool {
    // `=` and `,` appear in Cursor's model ids, as in `agent_sessions::choice`.
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '[' | ']' | '=' | ',');
    !name.is_empty() && name.len() <= MAX_SESSION_NAME && !name.starts_with('-') && name.chars().all(allowed)
}

/// The model that names a new session after its first message.
///
/// The first message goes to `agent`'s provider, so a value Automatic does
/// not accept turns naming off. It is never replaced by another agent, plan
/// or model, which could send the message somewhere the user did not choose.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct SessionNaming {
    pub enabled: bool,
    pub agent: NamingAgent,
    /// The plan of `agent`, by id. `None` is the Default plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// `None` is the CLI's own default. It is written as `null`, because a
    /// missing model reads as [`NamingAgent::starting_model`].
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// The agent CLIs that can name a session: those
/// `agent_sessions::naming` can run for one reply.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NamingAgent {
    #[default]
    Claude,
    Codex,
}

impl NamingAgent {
    /// The model used when none was ever chosen: Claude's smallest. Codex
    /// names its models by version, so it starts with its own default.
    fn starting_model(self) -> Option<String> {
        match self {
            Self::Claude => Some("haiku".to_string()),
            Self::Codex => None,
        }
    }
}

impl Default for SessionNaming {
    fn default() -> Self {
        let agent = NamingAgent::default();
        Self { enabled: true, agent, plan: None, model: agent.starting_model(), effort: None }
    }
}

impl<'de> Deserialize<'de> for SessionNaming {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(SessionNaming::from_value(&value))
    }
}

impl SessionNaming {
    /// Read the setting from JSON. `null` reads as the default, and any
    /// value Automatic does not accept as naming turned off. Never fails.
    pub fn from_value(value: &serde_json::Value) -> Self {
        if value.is_null() {
            return Self::default();
        }
        Self::checked(value).unwrap_or_else(|problem| {
            // The value itself is left out, as in `parse_error`.
            eprintln!("[automatic] settings.json: agent_session_naming{}, so sessions are not named", problem);
            Self { enabled: false, ..Self::default() }
        })
    }

    /// The setting in `value`, or which part of it is not accepted, as in
    /// ".agent is not an agent that can name sessions".
    pub fn checked(value: &serde_json::Value) -> Result<Self, &'static str> {
        use serde_json::Value;
        let map = value.as_object().ok_or(" is not an object")?;
        let set = |field: &str| map.get(field).filter(|v| !v.is_null());
        let name = |field: &str, problem: &'static str| match set(field) {
            None => Ok(None),
            Some(v) => v.as_str().filter(|n| is_session_name(n)).map(|n| Some(n.to_string())).ok_or(problem),
        };
        let enabled = match set("enabled") {
            None => true,
            Some(v) => v.as_bool().ok_or(".enabled is not true or false")?,
        };
        let agent = match set("agent").map(Value::as_str) {
            None => NamingAgent::default(),
            Some(Some("claude")) => NamingAgent::Claude,
            Some(Some("codex")) => NamingAgent::Codex,
            Some(_) => return Err(".agent is not an agent that can name sessions"),
        };
        let plan = match set("plan") {
            None => None,
            Some(v) => Some(v.as_str().filter(|id| is_plan_id(id)).ok_or(".plan is not a plan id")?.to_string()),
        };
        let model = match map.get("model") {
            None => agent.starting_model(),
            Some(_) => name("model", ".model is not a valid name")?,
        };
        Ok(Self { enabled, agent, plan, model, effort: name("effort", ".effort is not a valid name")? })
    }
}

/// Log a value in `agent_session_defaults` that was replaced. The value
/// itself is left out, as in [`parse_error`].
fn warn_session_default(field: &str, problem: &str) {
    let path = if field.is_empty() {
        "agent_session_defaults".to_string()
    } else {
        format!("agent_session_defaults.{}", field)
    };
    eprintln!("[automatic] settings.json: {} {}", path, problem);
}

fn default_analytics_enabled() -> bool {
    true
}

fn default_session_notifications_enabled() -> bool {
    true
}

fn default_archive_removes_worktree() -> bool {
    true
}

fn default_pull_requests_refresh_open_minutes() -> Option<u32> {
    Some(5)
}

fn default_pull_requests_refresh_closed_minutes() -> Option<u32> {
    Some(30)
}

impl Settings {
    /// Whether orchestrators run. They need agent sessions on as well, so
    /// turning agents off also stops every orchestrator.
    pub fn orchestrators_active(&self) -> bool {
        self.agent_sessions_enabled && self.orchestrators_enabled
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sync_mode: "symlink".to_string(),
            analytics_enabled: true,
            wizard_completed: false,
            onboarding: OnboardingData::default(),
            default_agents: Vec::new(),
            welcome_dismissed: false,
            default_agent_options: HashMap::new(),
            bundled_skills_version: None,
            library_version: None,
            whats_new_seen_version: None,
            agent_features_enabled: None,
            active_agent: None,
            agent_gateways: HashMap::new(),
            agent_models: HashMap::new(),
            nvm_enabled: false,
            agent_folder_links: AgentFolderLinks::default(),
            writable_folders_target: WritableFoldersTarget::default(),
            writable_folders_user_consent: false,
            rules_folder_default: false,
            auto_commit_default: false,
            agent_sessions_enabled: false,
            orchestrators_enabled: false,
            agent_map_enabled: false,
            agent_sessions_auto_archive_complete: false,
            agent_sessions_archive_removes_worktree: true,
            agent_sessions_delete_archived_after_days: None,
            session_notifications_enabled: true,
            agent_session_defaults: SessionDefaults::default(),
            agent_session_naming: SessionNaming::default(),
            agent_clis: AgentClis::default(),
            auto_update_agent_clis: true,
            pull_requests_refresh_open_minutes: default_pull_requests_refresh_open_minutes(),
            pull_requests_refresh_closed_minutes: default_pull_requests_refresh_closed_minutes(),
        }
    }
}

/// The periods, in days, after which archived sessions can be deleted.
pub const ARCHIVED_SESSION_DAYS: [u32; 3] = [14, 30, 90];

impl Settings {
    /// The days an archived session is kept unused before it is deleted, or
    /// `None` to keep it. A saved number that is not one Automatic offers,
    /// such as 0 typed by hand, also keeps it: a deleted session cannot be
    /// brought back.
    pub fn archived_session_days(&self) -> Option<u32> {
        self.agent_sessions_delete_archived_after_days.filter(|days| ARCHIVED_SESSION_DAYS.contains(days))
    }
}

/// Read `~/.automatic/settings.json`, or defaults when it does not exist.
///
/// A file that cannot be parsed is an error, not defaults. A caller that wrote
/// defaults back would lose every setting in a file that could have been
/// recovered. The user recovers through Reset, which keeps a copy of the file.
pub fn read_settings() -> Result<Settings, String> {
    let path = get_automatic_dir()?.join("settings.json");
    if !path.exists() {
        return Ok(Settings::default());
    }
    // Bytes, so a file that is not UTF-8 reads as damaged, like any other
    // unparsable file.
    let raw = fs::read(&path).map_err(|e| format!("Could not read {}: {}", path.display(), e))?;
    serde_json::from_slice(&raw).map_err(|e| parse_error(&path, &e))
}

/// The message for a settings file that cannot be parsed. It names the file,
/// the kind of fault and its position. The parser's own message is left out
/// because it can quote a value from the file, and this message reaches the
/// console and the app's banner.
fn parse_error(path: &Path, e: &serde_json::Error) -> String {
    let fault = match e.classify() {
        serde_json::error::Category::Io => "could not be read",
        serde_json::error::Category::Syntax => "is not valid JSON",
        serde_json::error::Category::Eof => "ends too early",
        serde_json::error::Category::Data => "holds a value Automatic does not accept",
    };
    format!(
        "Automatic could not read its settings: {} {} (line {}, column {})",
        path.display(),
        fault,
        e.line(),
        e.column()
    )
}

/// Write settings. A file that cannot be parsed is not replaced: the caller
/// built `settings` without it, so writing would lose what it held. Only
/// [`reset_settings`] replaces a damaged file.
///
/// Where writable folders go, and the user's agreement to user settings, keep
/// the values on disk: only [`update_settings`] with an explicit edit changes
/// them (see `core::claude_dirs`). A caller holding settings it read earlier
/// therefore cannot bring back an agreement the user has since withdrawn.
/// The agent CLI settings and the session naming are kept the same way, so an
/// old read cannot bring back a location, or a provider that gets the user's
/// messages, that the user has since changed.
pub fn write_settings(settings: &Settings) -> Result<(), String> {
    update_settings(SettingsRead::Strict, |stored| Settings {
        writable_folders_target: stored.writable_folders_target,
        writable_folders_user_consent: stored.writable_folders_user_consent,
        agent_session_naming: stored.agent_session_naming,
        agent_clis: stored.agent_clis,
        auto_update_agent_clis: stored.auto_update_agent_clis,
        ..settings.clone()
    })
}

/// Write `settings` whole, including the writable-folders choices. For a reset
/// back to defaults. A file that cannot be parsed is replaced, so it heals, and
/// a copy stays beside it as `settings.json.damaged` for anyone who wants what
/// was in it.
fn replace_settings(settings: &Settings) -> Result<(), String> {
    update_settings(SettingsRead::Lenient, |_| settings.clone())
}

/// How [`update_settings`] treats a file that cannot be parsed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsRead {
    /// Start from defaults, and keep a copy of the damaged file.
    Lenient,
    /// Refuse, because the edit would write defaults over every setting.
    Strict,
}

/// How many times [`update_settings`] starts again after another writer
/// changed the file between its read and its write.
const SETTINGS_WRITE_TRIES: usize = 3;

/// Read the settings, apply `edit`, and write the result, unless the file
/// changed since it was read. Then it reads again and retries, a few times.
pub fn update_settings(read: SettingsRead, edit: impl Fn(Settings) -> Settings) -> Result<(), String> {
    try_update_settings(read, |settings| Ok(edit(settings)))
}

/// [`update_settings`] with an edit that can refuse. The edit sees the
/// settings the write is checked against, so a check it makes cannot go
/// stale before the write. An error from it writes nothing and is returned.
pub fn try_update_settings(read: SettingsRead, edit: impl Fn(Settings) -> Result<Settings, String>) -> Result<(), String> {
    let path = get_automatic_dir()?.join("settings.json");
    for _ in 0..SETTINGS_WRITE_TRIES {
        // Bytes, not text: a file that is not UTF-8 is damaged like any
        // other unparsable file, and must still be replaced.
        let seen = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("Could not read {}: {}", path.display(), e)),
        };
        let stored = match seen.as_deref().map(serde_json::from_slice::<Settings>) {
            None => Settings::default(),
            Some(Ok(stored)) => stored,
            Some(Err(e)) if read == SettingsRead::Strict => return Err(parse_error(&path, &e)),
            Some(Err(_)) => Settings::default(),
        };
        let edited = edit(stored)?;
        keep_damaged_copy(&path)?;
        let raw = serde_json::to_string_pretty(&edited).map_err(|e| e.to_string())?;
        match write_unless_changed(&path, &raw, seen.as_deref())? {
            Written::Yes => return Ok(()),
            Written::Changed => continue,
        }
    }
    Err(format!(
        "{} kept changing while Automatic was writing it. Try again.",
        path.display()
    ))
}

/// Copy a settings file that cannot be parsed, replacing any earlier copy.
///
/// The copy can hold anything the file held, so it is owner-only. It goes
/// through a temporary file, because a rename replaces a link at the copy's
/// path instead of writing through it.
fn keep_damaged_copy(path: &Path) -> Result<(), String> {
    let Ok(raw) = fs::read(path) else {
        return Ok(());
    };
    if serde_json::from_slice::<Settings>(&raw).is_ok() {
        return Ok(());
    }
    let failed = |e: &dyn std::fmt::Display| {
        format!("Could not keep a copy of the damaged settings file: {}", e)
    };
    let mut copy = path.as_os_str().to_owned();
    copy.push(".damaged");
    let parent = path.parent().ok_or_else(|| failed(&"it has no parent folder"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| failed(&e))?;
    temp.write_all(&raw).map_err(|e| failed(&e))?;
    temp.as_file().sync_all().map_err(|e| failed(&e))?;
    temp.persist(&copy).map_err(|e| failed(&e.error))?;
    Ok(())
}

/// The file a write really changes. A symlink resolves to its target, so that
/// the link survives the rename, and a link to a file not yet created still
/// creates it, as a plain write would.
fn followed_link(path: &Path) -> Result<PathBuf, String> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
    if !is_link {
        return Ok(path.to_path_buf());
    }
    if let Ok(target) = path.canonicalize() {
        return Ok(target);
    }
    let link = fs::read_link(path).map_err(|e| e.to_string())?;
    Ok(path.parent().map_or(link.clone(), |parent| parent.join(&link)))
}

/// Whether [`write_unless_changed`] replaced the file.
enum Written {
    Yes,
    /// The file no longer held what the caller read. Nothing was written.
    Changed,
}

/// [`write_atomically`], unless the file no longer holds `seen` (`None`: no
/// file) just before the rename.
fn write_unless_changed(path: &Path, text: &str, seen: Option<&[u8]>) -> Result<Written, String> {
    let target = followed_link(path)?;
    let temp = prepare_temp(&target, text)?;
    let current = match fs::read(&target) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Could not read {}: {}", target.display(), e)),
    };
    if current.as_deref() != seen {
        return Ok(Written::Changed);
    }
    temp.persist(&target).map_err(|e| e.error.to_string())?;
    Ok(Written::Yes)
}

/// A temporary file beside `target` holding `text`, with `target`'s
/// permissions when it exists.
fn prepare_temp(target: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let parent = target.parent().ok_or("The file has no parent folder")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    if let Ok(existing) = fs::metadata(target) {
        fs::set_permissions(temp.path(), existing.permissions()).map_err(|e| e.to_string())?;
    }
    Ok(temp)
}

/// Replace a file in one step, so a crash cannot leave half of it. An existing
/// file keeps its permissions. A new file is readable only by its owner.
pub(super) fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    write_bytes_atomically(path, text.as_bytes())
}

/// [`write_atomically`] for content that may not be UTF-8.
pub(super) fn write_bytes_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let target = followed_link(path)?;
    let parent = target.parent().ok_or("The file has no parent folder")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;

    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(bytes).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    if let Ok(existing) = fs::metadata(&target) {
        fs::set_permissions(temp.path(), existing.permissions()).map_err(|e| e.to_string())?;
    }
    temp.persist(&target).map_err(|e| e.error.to_string())?;
    Ok(())
}

pub fn reset_settings() -> Result<(), String> {
    delete_all_gateway_tokens()?;
    replace_settings(&Settings::default())
}

/// Remove the secret store token of every configured gateway. Runs before a
/// reset or an erase removes the record of them.
///
/// A recorded token that cannot be removed stops the wipe, and the user can
/// try again. A gateway with no recorded token never does: reset and erase
/// are how a user recovers a broken setup, which can include a store that
/// does not work. A file that cannot be parsed reads as no gateways for the
/// same reason. A corrupt file must not block a reset, though its tokens then
/// stay behind.
fn delete_all_gateway_tokens() -> Result<(), String> {
    let gateways = match read_settings() {
        Ok(settings) => settings.agent_gateways,
        Err(e) => {
            eprintln!("[automatic] resetting unreadable settings: {}", e);
            HashMap::new()
        }
    };
    for (agent_id, gateway) in gateways {
        match delete_gateway_token(&agent_id) {
            Err(e) if gateway.cf_token_stored => {
                return Err(format!(
                    "could not remove the gateway token for '{}': {}",
                    agent_id, e
                ));
            }
            Err(e) => eprintln!("[automatic] could not check for a gateway token: {}", e),
            Ok(()) => {}
        }
    }
    Ok(())
}

/// Reinstall all bundled defaults (rules, templates, skills, bundled agents,
/// Discover catalogues, and the Automatic MCP server) without touching
/// projects, memories, or app settings.
///
/// Every bundled file ends up matching the current binary. Most are
/// force-overwritten. The Discover MCP and template catalogues are rewritten
/// only when they differ, which gives the same result. This is equivalent to
/// what happens on a version upgrade but scoped only to the factory-supplied
/// content.
pub fn reinstall_defaults() -> Result<(), String> {
    super::init_discover_files()?;
    super::install_default_rules_inner(true)?;
    super::install_default_instructions_inner(true)?;
    super::install_default_skills_inner(true)?;
    super::install_default_subagents_inner(true)?;
    super::install_bundled_integrations(true)?;
    super::ensure_automatic_in_global_mcp()?;
    Ok(())
}

/// Delete the file or folder at `path`. One that is already gone is fine:
/// `mcp-serve` and other threads write and remove files of their own.
fn remove_entry(path: &Path) -> Result<(), String> {
    let removed = fs::symlink_metadata(path)
        .and_then(|meta| if meta.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) });
    match removed {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not erase {}: {}", path.display(), e)),
        _ => Ok(()),
    }
}

/// Delete the sign-in of every account, API keys included, and the OAuth
/// secrets of every server in the library. Returns what could not be deleted.
///
/// A secret is filed under its server's name and address, which only the
/// library knows, so this runs before the library goes.
fn forget_every_sign_in() -> Vec<String> {
    // The accounts first: they do not need the list of servers.
    let mut kept = super::integrations::forget_every_sign_in();
    let servers = match super::list_mcp_server_configs() {
        Ok(servers) => servers,
        Err(e) => {
            kept.push(e);
            return kept;
        }
    };
    for server in servers {
        // An entry that is not valid JSON has no known address. Its account,
        // if it has one, went above.
        match super::saved_mcp_server_url(&server) {
            Ok(Some(url)) => kept.extend(crate::proxy::forget_oauth_secrets_reporting(&server, &url)),
            Ok(None) => {}
            Err(e) => eprintln!("[automatic] {}", e),
        }
    }
    kept
}

/// Erase Automatic's data. Returns what stayed in Claude Code's settings.
///
/// The gateway comes first, because its record is in the folder being erased.
/// When Claude Code's file cannot be cleared the erase stops, or the token
/// would stay in that file with nothing left that knows about it.
pub fn erase_app_data() -> Result<ClearedCustomGateway, String> {
    let gateway = super::custom_gateway::clear_gateway_for_erase();
    if let GatewayErase::FileNotCleared(error) = gateway {
        return Err(error);
    }
    delete_all_gateway_tokens()?;
    let kept_secrets = forget_every_sign_in();

    let automatic_dir = get_automatic_dir()?;
    if automatic_dir.exists() {
        for entry in fs::read_dir(&automatic_dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            // This app still runs, and holds its lock in there.
            if entry.file_name() == crate::single_copy::FOLDER {
                continue;
            }
            remove_entry(&entry.path())?;
        }
    }

    // Recreate a clean baseline immediately so the app still has bundled
    // defaults (rules/instruction templates/skill registry metadata) without
    // requiring a restart.
    write_settings(&Settings::default())?;
    super::init_discover_files()?;
    super::install_default_rules()?;
    super::install_default_instructions()?;
    super::install_default_skills()?;
    super::install_default_subagents()?;
    super::install_bundled_integrations(false)?;
    // The erase has already happened, so a missing profile must not report
    // it as failed. The next launch tries again.
    if let Err(e) = super::seed_default_profile() {
        eprintln!("[automatic] default profile error: {}", e);
    }

    if !kept_secrets.is_empty() {
        return Err(format!(
            "App data was erased, but some sign-ins could not be removed from the \
             keychain: {}",
            kept_secrets.join("; ")
        ));
    }
    match gateway {
        GatewayErase::Cleared(cleared) => Ok(cleared),
        GatewayErase::TokenNotDeleted(error) => Err(format!(
            "App data was erased, but the custom gateway token could not be removed from the \
             keychain: {}",
            error
        )),
        GatewayErase::FileNotCleared(error) => Err(error),
    }
}

pub fn dismiss_welcome() -> Result<(), String> {
    let mut settings = read_settings()?;
    if !settings.welcome_dismissed {
        settings.welcome_dismissed = true;
        write_settings(&settings)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    #[test]
    fn erasing_an_entry_that_is_gone_is_fine_and_other_errors_are_not() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("folder/inner")).unwrap();
        fs::write(dir.path().join("file"), "").unwrap();
        for name in ["folder", "file", "gone"] {
            remove_entry(&dir.path().join(name)).unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        // A path no file can have is an error of another kind.
        assert!(remove_entry(&dir.path().join("a\0b")).unwrap_err().contains("Could not erase"));
    }

    // ── Healing and atomic writes ─────────────────────────────────────────────

    fn real_settings_path() -> std::path::PathBuf {
        get_automatic_dir().expect("dir").join("settings.json")
    }

    fn damaged_copy_path() -> std::path::PathBuf {
        get_automatic_dir().expect("dir").join("settings.json.damaged")
    }

    fn damage_settings(text: &str) {
        fs::create_dir_all(get_automatic_dir().expect("dir")).expect("mkdir");
        fs::write(real_settings_path(), text).expect("damage");
    }

    #[test]
    fn a_write_leaves_a_damaged_file_alone() {
        let _home = crate::core::temp_test_home();
        damage_settings("{\"sync_mode\": \"co");

        let settings = Settings {
            wizard_completed: true,
            ..Settings::default()
        };
        let error = write_settings(&settings).expect_err("a damaged file must not be replaced");

        assert!(error.contains("settings.json"), "{error}");
        assert_eq!(fs::read_to_string(real_settings_path()).expect("read"), "{\"sync_mode\": \"co");
        assert!(!damaged_copy_path().exists());
    }

    /// Each caller that reads, edits and writes back stops at the read, so the
    /// damaged file keeps what it held.
    #[test]
    fn a_read_modify_write_leaves_a_damaged_file_alone() {
        let _home = crate::core::temp_test_home();
        let damaged = "{\"sync_mode\": \"copy\", \"wizard_completed\": true, \"agent_folder_links\": \"somewhere_new\"}";
        damage_settings(damaged);

        assert!(dismiss_welcome().is_err());
        assert!(crate::core::whats_new::mark_whats_new_seen().is_err());

        assert_eq!(fs::read_to_string(real_settings_path()).expect("read"), damaged);
        assert!(!damaged_copy_path().exists());
    }

    #[test]
    fn a_later_damage_replaces_the_earlier_copy() {
        let _home = crate::core::temp_test_home();
        damage_settings("first damage");
        reset_settings().expect("heal");
        damage_settings("second damage");
        reset_settings().expect("heal");

        assert_eq!(fs::read_to_string(damaged_copy_path()).expect("copy"), "second damage");
    }

    #[cfg(unix)]
    #[test]
    fn the_damaged_copy_is_owner_only_and_does_not_follow_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::core::temp_test_home();
        damage_settings("private damage");
        let elsewhere = tmp();
        let outside = elsewhere.path().join("outside.txt");
        fs::write(&outside, "untouched").expect("outside");
        std::os::unix::fs::symlink(&outside, damaged_copy_path()).expect("symlink");

        reset_settings().expect("heal");

        assert_eq!(fs::read_to_string(&outside).expect("read"), "untouched");
        let copy = fs::symlink_metadata(damaged_copy_path()).expect("meta");
        assert!(copy.file_type().is_file());
        assert_eq!(copy.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_healthy_write_leaves_no_copy() {
        let _home = crate::core::temp_test_home();
        write_settings(&Settings::default()).expect("write");
        write_settings(&Settings::default()).expect("write");

        assert!(!damaged_copy_path().exists());
    }

    #[test]
    fn reset_works_on_a_damaged_file() {
        let _home = crate::core::temp_test_home();
        damage_settings("{not json");

        reset_settings().expect("reset");

        assert_eq!(fs::read_to_string(damaged_copy_path()).expect("copy"), "{not json");
        assert!(serde_json::from_str::<Settings>(
            &fs::read_to_string(real_settings_path()).expect("read")
        )
        .is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_write_follows_a_symlinked_file() {
        let _home = crate::core::temp_test_home();
        let elsewhere = tmp();
        let target = elsewhere.path().join("settings.json");
        fs::write(&target, "{\"sync_mode\":\"copy\"}").expect("target");
        fs::create_dir_all(get_automatic_dir().expect("dir")).expect("mkdir");
        std::os::unix::fs::symlink(&target, real_settings_path()).expect("symlink");

        write_settings(&Settings::default()).expect("write");

        let link = fs::symlink_metadata(real_settings_path()).expect("meta");
        assert!(link.file_type().is_symlink());
        assert!(fs::read_to_string(&target).expect("read").contains("\"symlink\""));
    }

    #[cfg(unix)]
    #[test]
    fn a_write_through_a_dangling_link_creates_the_target() {
        let _home = crate::core::temp_test_home();
        let elsewhere = tmp();
        let target = elsewhere.path().join("settings.json");
        fs::create_dir_all(get_automatic_dir().expect("dir")).expect("mkdir");
        std::os::unix::fs::symlink(&target, real_settings_path()).expect("symlink");

        write_settings(&Settings::default()).expect("write");

        assert!(target.exists());
    }

    // ── Path-injectable helpers ───────────────────────────────────────────────

    fn settings_path(base: &Path) -> std::path::PathBuf {
        base.join("settings.json")
    }

    fn read_at(base: &Path) -> Result<Settings, String> {
        let path = settings_path(base);
        if !path.exists() {
            return Ok(Settings::default());
        }
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        serde_json::from_str(&raw).map_err(|e| e.to_string())
    }

    fn write_at(base: &Path, settings: &Settings) -> Result<(), String> {
        let path = settings_path(base);
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let raw = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
        fs::write(&path, raw).map_err(|e| e.to_string())
    }

    fn tmp() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    // ── Default values ────────────────────────────────────────────────────────

    #[test]
    fn default_settings_have_expected_values() {
        let s = Settings::default();
        assert_eq!(s.sync_mode, "symlink");
        assert!(s.analytics_enabled);
        assert!(s.auto_update_agent_clis);
        assert!(!s.wizard_completed);
        assert!(!s.welcome_dismissed);
        assert!(s.default_agents.is_empty());
    }

    // ── Read (missing file) ───────────────────────────────────────────────────

    #[test]
    fn read_returns_defaults_when_file_missing() {
        let dir = tmp();
        let settings = read_at(dir.path()).expect("read");
        assert_eq!(settings.sync_mode, "symlink");
        assert!(settings.analytics_enabled);
    }

    // ── Write + Read roundtrip ────────────────────────────────────────────────

    #[test]
    fn write_and_read_roundtrip() {
        let dir = tmp();
        let mut s = Settings::default();
        s.sync_mode = "copy".to_string();
        s.analytics_enabled = false;
        s.wizard_completed = true;

        write_at(dir.path(), &s).expect("write");
        let loaded = read_at(dir.path()).expect("read");

        assert_eq!(loaded.sync_mode, "copy");
        assert!(!loaded.analytics_enabled);
        assert!(loaded.wizard_completed);
    }

    #[test]
    fn write_creates_parent_directories() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let nested = tmp.path().join("a").join("b").join("c");
        let s = Settings::default();
        write_at(&nested, &s).expect("write to nested dir");
        assert!(settings_path(&nested).exists());
    }

    // ── Overwrite ─────────────────────────────────────────────────────────────

    #[test]
    fn second_write_overwrites_first() {
        let dir = tmp();

        let mut s1 = Settings::default();
        s1.wizard_completed = false;
        write_at(dir.path(), &s1).expect("write s1");

        let mut s2 = Settings::default();
        s2.wizard_completed = true;
        write_at(dir.path(), &s2).expect("write s2");

        let loaded = read_at(dir.path()).expect("read");
        assert!(loaded.wizard_completed);
    }

    // ── Legacy `bundled_skills_version` round-trip ──────────────────────────

    /// Older settings files carry `bundled_skills_version` (the pre-Phase-2
    /// marker keyed against `CARGO_PKG_VERSION`) and no `library_version`.
    /// They must deserialise cleanly with the legacy value preserved.
    #[test]
    fn legacy_bundled_skills_version_round_trips() {
        let dir = tmp();
        fs::write(
            settings_path(dir.path()),
            r#"{"sync_mode":"symlink","analytics_enabled":true,"bundled_skills_version":"1.19.0"}"#,
        )
        .expect("write legacy settings");
        let loaded = read_at(dir.path()).expect("read legacy");
        assert_eq!(loaded.bundled_skills_version.as_deref(), Some("1.19.0"));
        assert_eq!(loaded.library_version, None);
    }

    #[test]
    fn library_version_round_trips() {
        let dir = tmp();
        let mut s = Settings::default();
        s.library_version = Some("0.1.0".to_string());
        write_at(dir.path(), &s).expect("write");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.library_version.as_deref(), Some("0.1.0"));
    }

    // ── Default agents ────────────────────────────────────────────────────────

    #[test]
    fn default_agents_are_preserved() {
        let dir = tmp();
        let mut s = Settings::default();
        s.default_agents = vec!["claude".to_string(), "cursor".to_string()];
        write_at(dir.path(), &s).expect("write");

        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.default_agents, vec!["claude", "cursor"]);
    }

    // ── Onboarding ────────────────────────────────────────────────────────────

    #[test]
    fn onboarding_data_round_trips() {
        let dir = tmp();
        let mut s = Settings::default();
        s.onboarding = OnboardingData {
            role: "fullstack".to_string(),
            ai_usage: "full_agentic".to_string(),
            agents: vec!["claude".to_string()],
            email: "test@example.com".to_string(),
        };
        write_at(dir.path(), &s).expect("write");

        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.onboarding.role, "fullstack");
        assert_eq!(loaded.onboarding.email, "test@example.com");
    }

    // ── Corrupt file is an error ──────────────────────────────────────────────

    #[test]
    fn corrupt_settings_file_is_an_error() {
        let _home = crate::core::temp_test_home();
        damage_settings("this is not json");

        let error = read_settings().expect_err("a corrupt file must not read as defaults");

        assert!(error.contains(&real_settings_path().display().to_string()), "{error}");
        assert!(error.contains("is not valid JSON (line 1, column 2)"), "{error}");
    }

    /// Valid JSON can still fail: `sync_mode` has no default, and an older
    /// build meets values a newer one wrote.
    #[test]
    fn valid_json_that_does_not_fit_is_an_error() {
        let _home = crate::core::temp_test_home();
        for text in ["{}", r#"{"sync_mode":"copy","agent_folder_links":"somewhere_new"}"#] {
            damage_settings(text);
            let error = read_settings().expect_err(text);
            assert!(error.contains("holds a value Automatic does not accept"), "{error}");
            assert!(!error.contains("somewhere_new"), "the message must not quote the file: {error}");
        }
    }

    #[test]
    fn a_settings_file_that_is_not_utf8_is_an_error() {
        let _home = crate::core::temp_test_home();
        fs::create_dir_all(get_automatic_dir().expect("dir")).expect("mkdir");
        fs::write(real_settings_path(), [0xff, 0xfe, 0x00]).expect("write");

        assert!(read_settings().is_err());
    }

    // ── Legacy keys ───────────────────────────────────────────────────────────

    /// Settings files written before the Getting Started checklist was removed
    /// still carry a `getting_started` object. They must keep parsing: a parse
    /// failure makes `read_settings` an error, and the app asks for a reset.
    #[test]
    fn legacy_getting_started_key_still_parses() {
        let legacy = r#"{
            "sync_mode": "copy",
            "wizard_completed": true,
            "default_agents": ["claude"],
            "getting_started": { "skill_installed": true, "template_imported": false }
        }"#;

        // Parse directly so a regression reports the serde error itself.
        let parsed: Settings = serde_json::from_str(legacy).expect("legacy settings parse");
        assert_eq!(parsed.sync_mode, "copy");

        // And through the file path, where a parse failure would be an error.
        let dir = tmp();
        fs::write(settings_path(dir.path()), legacy).expect("write legacy settings");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.sync_mode, "copy");
        assert!(loaded.wizard_completed);
        assert_eq!(loaded.default_agents, vec!["claude".to_string()]);
    }

    // ── Agent features toggle ─────────────────────────────────────────────────

    #[test]
    fn agent_features_enabled_defaults_to_none() {
        let s = Settings::default();
        assert_eq!(s.agent_features_enabled, None);
    }

    #[test]
    fn agent_features_enabled_round_trips() {
        let dir = tmp();
        let mut s = Settings::default();
        s.agent_features_enabled = Some(true);
        write_at(dir.path(), &s).expect("write");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.agent_features_enabled, Some(true));

        s.agent_features_enabled = Some(false);
        write_at(dir.path(), &s).expect("write");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.agent_features_enabled, Some(false));
    }

    #[test]
    fn legacy_settings_without_toggle_deserialise_to_none() {
        let dir = tmp();
        // Pre-toggle settings.json that lacks the field entirely.
        let raw = r#"{"sync_mode":"symlink","analytics_enabled":true,"wizard_completed":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");

        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.agent_features_enabled, None);
    }

    #[test]
    fn agent_sessions_are_off_until_the_user_turns_them_on() {
        let dir = tmp();
        // A settings.json from before the toggle has no such field.
        let raw = r#"{"sync_mode":"symlink","analytics_enabled":true,"wizard_completed":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(!read_at(dir.path()).expect("read").agent_sessions_enabled);

        let mut s = Settings::default();
        s.agent_sessions_enabled = true;
        write_at(dir.path(), &s).expect("write");
        assert!(read_at(dir.path()).expect("read").agent_sessions_enabled);
    }

    #[test]
    fn orchestrators_are_off_until_the_user_turns_them_on() {
        let dir = tmp();
        // A settings.json from before the toggle has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(!read_at(dir.path()).expect("read").orchestrators_enabled);

        let mut s = Settings::default();
        assert!(!s.orchestrators_enabled);
        s.orchestrators_enabled = true;
        write_at(dir.path(), &s).expect("write");
        assert!(read_at(dir.path()).expect("read").orchestrators_enabled);
    }

    #[test]
    fn the_agent_map_is_off_until_the_user_turns_it_on() {
        let dir = tmp();
        // A settings.json from before the toggle has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(!read_at(dir.path()).expect("read").agent_map_enabled);

        let mut s = Settings::default();
        assert!(!s.agent_map_enabled);
        s.agent_map_enabled = true;
        write_at(dir.path(), &s).expect("write");
        assert!(read_at(dir.path()).expect("read").agent_map_enabled);
    }

    #[test]
    fn orchestrators_need_agents_and_their_own_setting() {
        let mut s = Settings::default();
        assert!(!s.orchestrators_active());

        s.orchestrators_enabled = true;
        assert!(!s.orchestrators_active(), "agents are still off");

        s.agent_sessions_enabled = true;
        assert!(s.orchestrators_active());

        s.orchestrators_enabled = false;
        assert!(!s.orchestrators_active(), "orchestrators are still off");
    }

    #[test]
    fn finished_sessions_are_kept_until_the_user_archives_them_automatically() {
        let dir = tmp();
        // A settings.json from before the setting has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(!read_at(dir.path()).expect("read").agent_sessions_auto_archive_complete);

        let mut s = Settings::default();
        assert!(!s.agent_sessions_auto_archive_complete);
        s.agent_sessions_auto_archive_complete = true;
        write_at(dir.path(), &s).expect("write");
        assert!(read_at(dir.path()).expect("read").agent_sessions_auto_archive_complete);
    }

    #[test]
    fn archiving_removes_the_session_worktree_until_the_user_turns_it_off() {
        let dir = tmp();
        // A settings.json from before the setting has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(read_at(dir.path()).expect("read").agent_sessions_archive_removes_worktree);

        let mut s = Settings::default();
        assert!(s.agent_sessions_archive_removes_worktree);
        s.agent_sessions_archive_removes_worktree = false;
        write_at(dir.path(), &s).expect("write");
        assert!(!read_at(dir.path()).expect("read").agent_sessions_archive_removes_worktree);
    }

    #[test]
    fn archived_sessions_are_kept_until_the_user_picks_an_offered_period() {
        let dir = tmp();
        // A settings.json from before the setting has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert_eq!(read_at(dir.path()).expect("read").archived_session_days(), None);

        let mut s = Settings::default();
        for (saved, used) in [(None, None), (Some(0), None), (Some(1), None), (Some(14), Some(14)), (Some(90), Some(90))] {
            s.agent_sessions_delete_archived_after_days = saved;
            write_at(dir.path(), &s).expect("write");
            assert_eq!(read_at(dir.path()).expect("read").archived_session_days(), used);
        }
    }

    #[test]
    fn session_notifications_are_on_until_the_user_turns_them_off() {
        let dir = tmp();
        // A settings.json from before the toggle has no such field.
        let raw = r#"{"sync_mode":"symlink","analytics_enabled":true,"wizard_completed":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(read_at(dir.path()).expect("read").session_notifications_enabled);

        let mut s = Settings::default();
        s.session_notifications_enabled = false;
        write_at(dir.path(), &s).expect("write");
        assert!(!read_at(dir.path()).expect("read").session_notifications_enabled);
    }

    #[test]
    fn pull_request_refresh_rates_default_and_keep_no_refresh() {
        let dir = tmp();
        // A settings.json from before the settings has no such fields.
        let raw = r#"{"sync_mode":"symlink","analytics_enabled":true,"wizard_completed":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.pull_requests_refresh_open_minutes, Some(5));
        assert_eq!(loaded.pull_requests_refresh_closed_minutes, Some(30));

        // An explicit null is "No refresh", not the default.
        let raw = r#"{"sync_mode":"symlink","pull_requests_refresh_open_minutes":null,"pull_requests_refresh_closed_minutes":null}"#;
        fs::write(settings_path(dir.path()), raw).expect("write nulls");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.pull_requests_refresh_open_minutes, None);
        assert_eq!(loaded.pull_requests_refresh_closed_minutes, None);

        // None is written as null, so it reads back as None.
        let mut s = Settings::default();
        s.pull_requests_refresh_open_minutes = None;
        s.pull_requests_refresh_closed_minutes = Some(45);
        write_at(dir.path(), &s).expect("write");
        let loaded = read_at(dir.path()).expect("read");
        assert_eq!(loaded.pull_requests_refresh_open_minutes, None);
        assert_eq!(loaded.pull_requests_refresh_closed_minutes, Some(45));
    }

    #[test]
    fn agent_features_enabled_none_is_omitted_from_serialised_json() {
        let s = Settings::default();
        let raw = serde_json::to_string(&s).expect("serialise");
        // skip_serializing_if = "Option::is_none" should keep legacy files clean.
        assert!(!raw.contains("agent_features_enabled"), "raw was: {raw}");
    }

    #[test]
    fn nvm_enabled_defaults_to_false_for_existing_settings_files() {
        let parsed: Settings = serde_json::from_str(r#"{"sync_mode":"copy"}"#).unwrap();
        assert!(!parsed.nvm_enabled);
        assert_eq!(parsed.sync_mode, "copy");
    }

    #[test]
    fn nvm_enabled_round_trips() {
        let dir = tmp();
        let settings = Settings {
            nvm_enabled: true,
            ..Settings::default()
        };
        write_at(dir.path(), &settings).unwrap();
        assert!(read_at(dir.path()).unwrap().nvm_enabled);
    }

    #[test]
    fn agent_folder_links_defaults_to_inside_projects() {
        let parsed: Settings = serde_json::from_str(r#"{"sync_mode":"copy"}"#).unwrap();
        assert_eq!(parsed.agent_folder_links, AgentFolderLinks::InsideProjects);
    }

    #[test]
    fn agent_folder_links_round_trips() {
        let dir = tmp();
        for value in [AgentFolderLinks::Anywhere, AgentFolderLinks::None] {
            let settings = Settings {
                agent_folder_links: value,
                ..Settings::default()
            };
            write_at(dir.path(), &settings).unwrap();
            assert_eq!(read_at(dir.path()).unwrap().agent_folder_links, value);
        }
        let raw = serde_json::to_string(&Settings::default()).unwrap();
        assert!(raw.contains(r#""agent_folder_links":"inside_projects""#), "{raw}");
    }

    // ── New session defaults ──────────────────────────────────────────────────

    #[test]
    fn session_defaults_are_the_fallbacks_when_missing() {
        let dir = tmp();
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");

        let loaded = read_at(dir.path()).expect("read").agent_session_defaults;
        assert_eq!(loaded, SessionDefaults::default());
        assert_eq!(loaded.agent, SessionAgent::Claude);
        assert_eq!(loaded.claude, SessionChoice::default());
        assert_eq!(loaded.permission_mode, DefaultPermissionMode::Ask);
        assert!(!loaded.worktree);
        assert_eq!(loaded.work_type, None);
    }

    #[test]
    fn session_defaults_round_trip() {
        let dir = tmp();
        let defaults = SessionDefaults {
            agent: SessionAgent::Codex,
            plan: None,
            claude: SessionChoice {
                model: Some("opus".to_string()),
                effort: Some("xhigh".to_string()),
            },
            codex: SessionChoice {
                model: Some("gpt-5.5-codex".to_string()),
                effort: None,
            },
            cursor: SessionChoice {
                model: Some("gpt-6[reasoning=high,fast=false]".to_string()),
                effort: None,
            },
            permission_mode: DefaultPermissionMode::AcceptEdits,
            worktree: true,
            work_type: Some("bug-fix".to_string()),
        };
        let settings = Settings {
            agent_session_defaults: defaults.clone(),
            ..Settings::default()
        };
        write_at(dir.path(), &settings).expect("write");
        assert_eq!(read_at(dir.path()).expect("read").agent_session_defaults, defaults);

        let raw = serde_json::to_value(&settings).expect("serialise");
        assert_eq!(
            raw["agent_session_defaults"],
            serde_json::json!({
                "agent": "codex",
                "claude": { "model": "opus", "effort": "xhigh" },
                "codex": { "model": "gpt-5.5-codex", "effort": null },
                "cursor": { "model": "gpt-6[reasoning=high,fast=false]", "effort": null },
                "permission_mode": "acceptEdits",
                "worktree": true,
                "work_type": "bug-fix"
            })
        );
    }

    #[test]
    fn allow_all_reads_back_as_ask() {
        let parsed: Settings = serde_json::from_str(
            r#"{"sync_mode":"copy","agent_session_defaults":{"agent":"codex","permission_mode":"allowAll"}}"#,
        )
        .expect("parse");
        assert_eq!(parsed.agent_session_defaults.permission_mode, DefaultPermissionMode::Ask);
        assert_eq!(parsed.agent_session_defaults.agent, SessionAgent::Codex);
        // What is written back cannot hold Allow all either.
        let raw = serde_json::to_string(&parsed).expect("serialise");
        assert!(!raw.contains("allowAll"), "{raw}");
    }

    #[test]
    fn bad_session_defaults_do_not_stop_settings_loading() {
        let dir = tmp();
        let raw = r#"{
            "sync_mode": "copy",
            "wizard_completed": true,
            "agent_session_defaults": {
                "agent": "gemini",
                "claude": { "model": "--dangerous", "effort": 7 },
                "codex": "fast",
                "permission_mode": "yolo",
                "worktree": "yes",
                "work_type": "../Bug fix",
                "future_field": 1
            }
        }"#;
        fs::write(settings_path(dir.path()), raw).expect("write");

        let loaded = read_at(dir.path()).expect("one bad value must not fail the whole file");
        assert_eq!(loaded.sync_mode, "copy");
        assert!(loaded.wizard_completed);
        assert_eq!(loaded.agent_session_defaults, SessionDefaults::default());

        for text in [
            r#"{"sync_mode":"copy","agent_session_defaults":null}"#,
            r#"{"sync_mode":"copy","agent_session_defaults":"claude"}"#,
            r#"{"sync_mode":"copy","agent_session_defaults":{"claude":{"model":"sonnet"},"worktree":null}}"#,
        ] {
            let parsed: Settings = serde_json::from_str(text).expect(text);
            assert_eq!(parsed.sync_mode, "copy");
            assert_eq!(parsed.agent_session_defaults.permission_mode, DefaultPermissionMode::Ask);
        }
        let partial: Settings = serde_json::from_str(
            r#"{"sync_mode":"copy","agent_session_defaults":{"claude":{"model":"sonnet"}}}"#,
        )
        .expect("partial");
        assert_eq!(partial.agent_session_defaults.claude.model.as_deref(), Some("sonnet"));
        assert_eq!(partial.agent_session_defaults.claude.effort, None);
    }

    // ── Session naming ────────────────────────────────────────────────────────

    /// `agent_session_naming` as read from a settings file holding `value`.
    fn naming_in(value: serde_json::Value) -> SessionNaming {
        let text = serde_json::json!({ "sync_mode": "copy", "agent_session_naming": value }).to_string();
        let parsed: Settings = serde_json::from_str(&text).expect("a bad value must not fail the whole file");
        assert_eq!(parsed.sync_mode, "copy");
        parsed.agent_session_naming
    }

    #[test]
    fn session_naming_is_on_with_haiku_when_missing() {
        let dir = tmp();
        fs::write(settings_path(dir.path()), r#"{"sync_mode":"symlink"}"#).expect("write legacy");
        let on = SessionNaming { enabled: true, agent: NamingAgent::Claude, plan: None, model: Some("haiku".into()), effort: None };
        assert_eq!(read_at(dir.path()).expect("read").agent_session_naming, on);
        assert_eq!(naming_in(serde_json::Value::Null), on);
        assert_eq!(naming_in(serde_json::json!({})), on);
        assert_eq!(naming_in(serde_json::json!({ "enabled": null, "agent": null, "plan": null, "effort": null })), on);
    }

    #[test]
    fn a_naming_agent_with_no_model_never_gets_another_agents() {
        assert_eq!(naming_in(serde_json::json!({ "agent": "codex" })).model, None);
        // Null is the user's pick of the CLI's own default.
        assert_eq!(naming_in(serde_json::json!({ "agent": "claude", "model": null })).model, None);
    }

    #[test]
    fn malformed_session_naming_is_off_and_never_another_provider() {
        for bad in [
            serde_json::json!("claude"),
            serde_json::json!(true),
            serde_json::json!([]),
            serde_json::json!({ "enabled": "yes" }),
            serde_json::json!({ "enabled": true, "agent": "cursor" }),
            serde_json::json!({ "enabled": true, "agent": "gemini" }),
            serde_json::json!({ "enabled": true, "agent": 7 }),
            serde_json::json!({ "enabled": true, "plan": "../work" }),
            serde_json::json!({ "enabled": true, "model": "--dangerous" }),
            serde_json::json!({ "enabled": true, "model": 5 }),
            serde_json::json!({ "enabled": true, "agent": "codex", "effort": "very high" }),
        ] {
            assert!(!naming_in(bad.clone()).enabled, "{bad}");
        }
    }

    #[test]
    fn session_naming_round_trips() {
        let dir = tmp();
        for naming in [
            SessionNaming::default(),
            SessionNaming { enabled: false, ..SessionNaming::default() },
            SessionNaming { model: None, ..SessionNaming::default() },
            SessionNaming {
                enabled: true,
                agent: NamingAgent::Codex,
                plan: Some("0123456789abcdef0123456789abcdef".into()),
                model: Some("gpt-5.5-codex-mini".into()),
                effort: Some("low".into()),
            },
        ] {
            let settings = Settings { agent_session_naming: naming.clone(), ..Settings::default() };
            write_at(dir.path(), &settings).expect("write");
            assert_eq!(read_at(dir.path()).expect("read").agent_session_naming, naming);
        }
    }

    // ── Agent CLIs ────────────────────────────────────────────────────────────

    #[test]
    fn agent_clis_default_to_path_lookup_and_on() {
        let dir = tmp();
        // A settings.json from before Settings > Coding agents has no such field.
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        let loaded = read_at(dir.path()).expect("read").agent_clis;
        assert_eq!(loaded, AgentClis::default());
        assert_eq!(loaded.claude, AgentCli { path: None, enabled: true, plans: Vec::new() });
        assert_eq!(loaded.codex, AgentCli { path: None, enabled: true, plans: Vec::new() });

        // A partial entry keeps the defaults for what it leaves out.
        let raw = r#"{"sync_mode":"symlink","agent_clis":{"codex":{"enabled":false}}}"#;
        fs::write(settings_path(dir.path()), raw).expect("write partial");
        let loaded = read_at(dir.path()).expect("read").agent_clis;
        assert_eq!(loaded.claude, AgentCli::default());
        assert_eq!(loaded.codex, AgentCli { path: None, enabled: false, plans: Vec::new() });
    }

    #[test]
    fn agent_clis_round_trip() {
        let dir = tmp();
        let clis = AgentClis {
            claude: AgentCli { path: Some("/opt/tools/claude".into()), enabled: true, plans: Vec::new() },
            codex: AgentCli { path: None, enabled: false, plans: Vec::new() },
            cursor: AgentCli { path: Some("/opt/tools/cursor-agent".into()), enabled: true, plans: Vec::new() },
        };
        let s = Settings { agent_clis: clis.clone(), ..Settings::default() };
        write_at(dir.path(), &s).expect("write");
        assert_eq!(read_at(dir.path()).expect("read").agent_clis, clis);
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(settings_path(dir.path())).expect("read raw")).expect("json");
        assert_eq!(raw["agent_clis"]["codex"], serde_json::json!({ "enabled": false }), "an unset path is left out");
    }

    #[test]
    fn write_settings_keeps_the_stored_agent_clis() {
        let _home = crate::core::temp_test_home();
        let clis = AgentClis {
            claude: AgentCli { path: Some("/opt/tools/claude".into()), enabled: false, plans: Vec::new() },
            codex: AgentCli::default(),
            cursor: AgentCli::default(),
        };
        update_settings(SettingsRead::Strict, |s| Settings { agent_clis: clis.clone(), ..s }).expect("update");
        // A page that read settings before the change writes them back.
        write_settings(&Settings { sync_mode: "copy".into(), ..Settings::default() }).expect("write");
        let stored = read_settings().expect("read");
        assert_eq!(stored.sync_mode, "copy");
        assert_eq!(stored.agent_clis, clis);
    }

    #[test]
    fn write_settings_keeps_the_stored_session_naming() {
        let _home = crate::core::temp_test_home();
        let off = SessionNaming { enabled: false, agent: NamingAgent::Codex, ..SessionNaming::default() };
        update_settings(SettingsRead::Strict, |s| Settings { agent_session_naming: off.clone(), ..s }).expect("update");
        // A page that read settings before the change writes them back.
        write_settings(&Settings { sync_mode: "copy".into(), ..Settings::default() }).expect("write");
        let stored = read_settings().expect("read");
        assert_eq!(stored.sync_mode, "copy");
        assert_eq!(stored.agent_session_naming, off);
    }

    #[test]
    fn auto_update_agent_clis_is_on_when_missing() {
        let dir = tmp();
        let raw = r#"{"sync_mode":"symlink","agent_sessions_enabled":true}"#;
        fs::write(settings_path(dir.path()), raw).expect("write legacy");
        assert!(read_at(dir.path()).expect("read").auto_update_agent_clis);
        let raw = r#"{"sync_mode":"symlink","auto_update_agent_clis":false}"#;
        fs::write(settings_path(dir.path()), raw).expect("write off");
        assert!(!read_at(dir.path()).expect("read").auto_update_agent_clis);
    }

    #[test]
    fn write_settings_keeps_the_stored_auto_update_choice() {
        let _home = crate::core::temp_test_home();
        update_settings(SettingsRead::Strict, |s| Settings { auto_update_agent_clis: false, ..s }).expect("update");
        // A page that read settings before the change writes them back.
        write_settings(&Settings { sync_mode: "copy".into(), ..Settings::default() }).expect("write");
        let stored = read_settings().expect("read");
        assert_eq!(stored.sync_mode, "copy");
        assert!(!stored.auto_update_agent_clis);
    }

    #[test]
    fn agent_plans_round_trip_and_are_left_out_when_empty() {
        let dir = tmp();
        let plan = AgentPlan {
            id: "0123456789abcdef0123456789abcdef".into(),
            label: "Work".into(),
            home: "/Users/me/.automatic/agent-homes/claude/0123456789abcdef0123456789abcdef".into(),
        };
        let clis = AgentClis {
            claude: AgentCli { plans: vec![plan.clone()], ..AgentCli::default() },
            codex: AgentCli::default(),
            cursor: AgentCli::default(),
        };
        write_at(dir.path(), &Settings { agent_clis: clis.clone(), ..Settings::default() }).expect("write");
        assert_eq!(read_at(dir.path()).expect("read").agent_clis, clis);
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(settings_path(dir.path())).expect("read raw")).expect("json");
        assert_eq!(raw["agent_clis"]["claude"]["plans"][0]["label"], "Work");
        assert!(raw["agent_clis"]["codex"].get("plans").is_none(), "no plans, no field");
    }

    #[test]
    fn write_settings_keeps_the_stored_plans() {
        let _home = crate::core::temp_test_home();
        let plan = AgentPlan { id: "0123456789abcdef0123456789abcdef".into(), label: "Work".into(), home: "/x".into() };
        update_settings(SettingsRead::Strict, |mut s| {
            s.agent_clis.codex.plans = vec![plan.clone()];
            s
        })
        .expect("update");
        write_settings(&Settings { sync_mode: "copy".into(), ..Settings::default() }).expect("write");
        assert_eq!(read_settings().expect("read").agent_clis.codex.plans, vec![plan]);
    }

    #[test]
    fn the_default_plan_reads_back_and_a_bad_one_is_dropped() {
        let parsed: Settings = serde_json::from_str(
            r#"{"sync_mode":"copy","agent_session_defaults":{"agent":"codex","plan":"0123456789abcdef0123456789abcdef"}}"#,
        )
        .expect("parse");
        assert_eq!(parsed.agent_session_defaults.plan.as_deref(), Some("0123456789abcdef0123456789abcdef"));
        for bad in [r#""../x""#, "7", r#""ABC""#] {
            let text = format!(r#"{{"sync_mode":"copy","agent_session_defaults":{{"plan":{}}}}}"#, bad);
            let parsed: Settings = serde_json::from_str(&text).expect("parse");
            assert_eq!(parsed.agent_session_defaults.plan, None, "{}", bad);
        }
    }

    #[test]
    fn a_refused_edit_writes_nothing() {
        let _home = crate::core::temp_test_home();
        update_settings(SettingsRead::Strict, |s| Settings { sync_mode: "copy".into(), ..s }).expect("update");
        let before = fs::read(real_settings_path()).expect("read");
        let err = try_update_settings(SettingsRead::Strict, |_| Err("no".to_string())).unwrap_err();
        assert_eq!(err, "no");
        assert_eq!(fs::read(real_settings_path()).expect("read"), before);
    }
}
