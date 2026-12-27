use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

// Serde helper: skip serializing a bool field when it is false.
// Used for transient runtime flags that should not be persisted to disk but
// must be visible in API responses when set.
fn is_false(v: &bool) -> bool {
    !v
}

/// Controls how Automatic writes synced files for a project.
///
/// - `Normal` (default) — files are written directly into the project directory
///   (e.g. `CLAUDE.md`, `.agents/skills/`, `.claude/agents/`).
/// - `Silent` — all files that would normally be written outside `.automatic/`
///   are instead redirected into `.automatic/silent/`, leaving the rest of the
///   project tree untouched. Designed for existing codebases where the normal
///   instruction files cannot be modified.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ProjectMode {
    #[default]
    Normal,
    Silent,
}

fn is_normal_mode(mode: &ProjectMode) -> bool {
    *mode == ProjectMode::Normal
}

// ── Data Structures ──────────────────────────────────────────────────────────

// ── skill.json (velvet-tiger/skills-json spec) ───────────────────────────────

/// Publisher-side package metadata for an AI agent skill package.
/// Lives at the root of a skill repo as `skill.json`.
/// Spec: https://github.com/velvet-tiger/skills-json
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct SkillsJson {
    /// URL to the JSON Schema (optional, for validation tooling).
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Package identifier. Lowercase, hyphens allowed.
    pub name: String,
    /// Semver version.
    pub version: String,
    /// One-line package summary.
    pub description: String,
    /// Package author.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<SkillsJsonAuthor>,
    /// SPDX license identifier. Inherited by skills unless overridden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Source repository info.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<SkillsJsonRepository>,
    /// Documentation URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Package-level search terms.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Array of skill entries (minimum 1).
    pub skills: Vec<SkillsJsonSkill>,
}

/// Author info — object form (npm shorthand strings are not supported here,
/// use the object form for serialization).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillsJsonAuthor {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// Repository info.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillsJsonRepository {
    #[serde(rename = "type")]
    pub repo_type: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// A single skill entry within a `skill.json` package.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillsJsonSkill {
    /// Unique skill identifier. Should match directory name.
    pub name: String,
    /// Relative path from skill.json to the skill directory.
    pub path: String,
    /// What this skill does and when to use it.
    pub description: String,
    /// Skill-specific version override.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// SRI hash of skill directory contents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity: Option<String>,
    /// Main instruction file relative to path. Defaults to "SKILL.md".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entrypoint: Option<String>,
    /// Primary category for organisation and filtering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Search and filter tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// SPDX license override for this skill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Compatibility constraints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<SkillsJsonRequires>,
    /// Other skill names within this package that must also be installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
}

impl SkillsJsonSkill {
    /// Resolve the entrypoint filename. Returns "SKILL.md" when not specified.
    pub fn entrypoint_file(&self) -> &str {
        self.entrypoint.as_deref().unwrap_or("SKILL.md")
    }
}

/// Compatibility constraints for a skill.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct SkillsJsonRequires {
    /// Required tool availability (e.g. ["python3", "node"]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// External skill dependencies ("package/skill-name" format).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Minimum agent versions keyed by agent slug.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub min_agent_versions: HashMap<String, String>,
}

/// Remote origin of a skill imported from skills.sh, or the bundled origin
/// for skills shipped with the app.
/// Stored in ~/.automatic/skills.json keyed by skill name.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillSource {
    /// GitHub owner/repo, e.g. "vercel-labs/skills".
    /// For bundled skills this is "automatic/automatic-app".
    pub source: String,
    /// Full skills.sh id, e.g. "vercel-labs/skills/find-skills".
    /// For bundled skills this is "automatic/automatic-app/<name>".
    pub id: String,
    /// "github" for registry-imported skills; "bundled" for skills shipped
    /// with the Automatic app.  Defaults to "github" when absent so existing
    /// registry entries are not broken.
    #[serde(default = "default_skill_source_kind")]
    pub kind: String,
    /// Hex-encoded SHA256 of the SKILL.md content recorded when the skill was
    /// imported.  Used to detect upstream changes (and to distinguish a local
    /// edit from an upstream update).  Optional — absent for skills imported
    /// before this field was added or for bundled skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_sha: Option<String>,
    /// The version reported by the publisher's `skill.json` at install time,
    /// if any.  Lets us show a "vX → vY" upgrade hint when the upstream
    /// version increments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    /// Hex-encoded SHA256 over every file in the skill folder (sorted
    /// relative path and content), recorded when the whole folder was
    /// installed. When present, the update check compares folders instead of
    /// `installed_sha`. Absent for skills installed as SKILL.md only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_tree_sha: Option<String>,
    /// ISO 8601 timestamp of when this record was first written or last
    /// refreshed from the remote (e.g. on import or update).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
}

fn default_skill_source_kind() -> String {
    "github".to_string()
}

/// MCP server specification stored in project config for portability.
/// Contains the server definition (type, command, args) but NOT secret
/// environment variable values — only the key names are recorded so that
/// another Automatic instance knows which env vars need to be configured.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct McpServerSpec {
    /// Server transport type (e.g. "stdio", "sse").
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub server_type: Option<String>,
    /// Executable command (e.g. "npx", "uvx").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Command arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Environment variable names required by this server (values omitted).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_keys: Vec<String>,
    /// Server URL for SSE/HTTP transports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Resolved content of a workspace rule, snapshotted into project config
/// so that the project remains self-contained across machines.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ResolvedRule {
    /// Human-readable display name.
    pub name: String,
    /// Markdown content of the rule.
    pub content: String,
}

// ── Agent Options ─────────────────────────────────────────────────────────────

/// Per-agent configuration options stored in a project.
///
/// Each agent has a corresponding `AgentOptions` entry that can override
/// default sync behaviour for that specific agent within a project.
/// Fields default to the recommended value so that existing projects without
/// this struct in their JSON behave identically to newly created ones.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentOptions {
    /// **Claude Code only.**  When `true` (the default), rules are written as
    /// individual Markdown files under `.claude/rules/` rather than being
    /// injected as an `<!-- automatic:rules:start/end -->` block inside
    /// `CLAUDE.md`.  This matches the format recommended by the Claude Code
    /// documentation and is easier for Claude to discover and follow.
    ///
    /// Set to `false` to revert to the legacy inline-injection behaviour.
    #[serde(default = "default_true")]
    pub claude_rules_in_dot_claude: bool,

    /// **Cursor only.**  When `true`, rules are written as individual MDC
    /// files under `.cursor/rules/` (with YAML frontmatter) rather than being
    /// injected inline into `AGENTS.md`.  This is Cursor's native project-rule
    /// format.
    ///
    /// Defaults to `false` so existing projects keep the inline behaviour;
    /// inline rules in `AGENTS.md` remain fully supported by Cursor.
    #[serde(default)]
    pub cursor_rules_in_dot_cursor: bool,

    /// **Claude Code only.**  When `true`, Automatic writes `CLAUDE.md` as a
    /// single `@AGENTS.md` import instead of copying the instructions into
    /// it, and stops writing `.claude/rules/`: Claude then reads the rules
    /// through `AGENTS.md`.  Takes effect only when another selected agent
    /// uses `AGENTS.md` (see `core::claude_imports_agents_md`).
    ///
    /// Defaults to `false`, so existing projects keep a full `CLAUDE.md`.
    #[serde(default)]
    pub claude_md_imports_agents_md: bool,
}

impl Default for AgentOptions {
    fn default() -> Self {
        Self {
            claude_rules_in_dot_claude: true,
            cursor_rules_in_dot_cursor: false,
            claude_md_imports_agents_md: false,
        }
    }
}

fn default_true() -> bool {
    true
}

/// A skill entry with its name and which skill directories it exists in.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillEntry {
    pub name: String,
    /// Which sources contain this skill: e.g., ["library", "agents", "claude"].
    /// "library" is Automatic's managed store at ~/.automatic/library/skills/;
    /// "agents" (~/.agents/skills/), "claude" (~/.claude/skills/) and any
    /// agent id are external scan locations that Automatic reads but does
    /// not write to.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Remote origin from ~/.automatic/skills.json, if this was imported from skills.sh
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<SkillSource>,
    /// True if the skill directory contains any files or subdirectories besides SKILL.md
    #[serde(default)]
    pub has_resources: bool,
    /// License from the SKILL.md frontmatter `license:` field, if present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// One-line summary from the SKILL.md frontmatter `description:` field, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// When set, this skill is owned by a plugin and cannot be deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// Skill collection this skill belongs to. Analogous to a repository or
    /// skill.json package name. Stored in ~/.automatic/skill-collections.json.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Project {
    /// Display label. Not an identity: see `id` and `local_key`.
    pub name: String,
    /// Permanent identity of the logical project (UUID v4). Stored in the
    /// committed `.automatic.json`, so it travels with the repo through git
    /// and every checkout on every machine shares it. Empty until minted by a
    /// create path or the startup backfill (`ensure_project_keys`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// Identity of this one checkout on this machine (UUID v4). Stored in the
    /// gitignored state file and the registry pointer, never in the committed
    /// config, because two checkouts of one repo must not share it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_key: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub directory: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_mcp_servers: Vec<String>,
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default)]
    pub agents: Vec<String>,
    /// Tool names assigned to this project. Tool definitions live in
    /// `~/.automatic/tools/`. Populated by autodetection or manual addition.
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    /// Most recent project activity timestamp (ISO 8601 UTC). Updated whenever
    /// an activity row is appended for this project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_activity: Option<String>,
    /// Clerk user ID of the user who created this project.  Populated by the
    /// frontend from the useProfile hook.  Used for future team/cloud sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    /// Rules attached to each project instruction file.  Maps filename
    /// (e.g. "CLAUDE.md") to an ordered list of rule names whose content is
    /// appended below the user-authored content when the file is written.
    /// In unified mode the key `"_unified"` is used for all files.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub file_rules: BTreeMap<String, Vec<String>>,
    /// `"unified"` — one set of instructions written to all agent files.
    /// `"per-agent"` (default) — each agent file is edited independently.
    #[serde(default = "default_instruction_mode")]
    pub instruction_mode: String,
    /// Per-agent configuration options keyed by agent id (e.g. `"claude"`).
    /// Agents not present in this map use their `AgentOptions::default()`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub agent_options: BTreeMap<String, AgentOptions>,
    /// Hash of the full content Automatic last wrote to each instruction file.
    /// Maps filename (e.g. `"AGENTS.md"`) to a hex-encoded hash.  Used by
    /// drift detection to identify files that were modified externally.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instruction_file_hashes: BTreeMap<String, String>,
    /// Inline custom rules stored directly in the project (not in the global
    /// rule registry). These are injected into instruction files in the same
    /// way as global rules, but are scoped to this project only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_rules: Vec<CustomRule>,
    /// Workspace agent names selected for this project. These are written
    /// to the agent's sub-agent directory (e.g. `.claude/agents/`) on sync.
    /// Agent machine names reference files in `~/.automatic/agents/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_agents: Vec<String>,
    /// Workspace command names selected for this project. These reference files
    /// in `~/.automatic/commands/`, are copied into the project's canonical
    /// `.agents/commands/` directory, and may then be linked or transformed
    /// into agent-specific command directories for providers that support them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_commands: Vec<String>,
    /// Hook machine names selected for this project. These reference files in
    /// `~/.automatic/library/hooks/{name}.json`. Each hook carries its own
    /// `agent` field; the sync engine groups by agent and dispatches to each
    /// `Agent` impl's `sync_hooks` method.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<String>,
    /// Profiles attached to this project, in attach order. Each name
    /// references `~/.automatic/library/profiles/{name}.json`. A profile is a
    /// live bundle of library references: saving it brings every attached
    /// project back in step (see `core::reconcile_project_profiles`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<String>,
    /// What each attached profile provides to this project's lists, keyed by
    /// profile name. Every entry a profile lists is recorded, whether the
    /// profile added it or adopted an entry the project already had; entries
    /// no attached profile lists stay the project's own. Drives the
    /// "Profile: X" badge and lock in the editor, and lets a later reconcile
    /// remove exactly what a profile no longer provides. Local to each
    /// checkout: profiles are machine-local, so a fresh clone starts with no
    /// record and the first reconcile builds it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profile_contributions: BTreeMap<String, ProfileContribution>,
    /// Ids of the integrations attached to this project, in attach order. See
    /// `core::integrations`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub integrations: Vec<String>,
    /// What each attached integration provides to this project's lists, keyed
    /// by id. Works like `profile_contributions`, except that an item can be
    /// in several records. Local to each checkout, because the account behind
    /// a server is.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub integration_contributions: BTreeMap<String, ProfileContribution>,
    /// Context slugs attached to this project. Each references
    /// `~/.automatic/library/contexts/{slug}.json`. Agents read contexts on
    /// demand through the MCP server; nothing is written into the project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<String>,
    /// Which entries in `contexts` each project group provides, keyed by
    /// group name. Entries no group records are the project's own. Lets a
    /// later reconcile remove exactly what a group no longer provides.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_context_contributions: BTreeMap<String, Vec<String>>,
    /// Which entries in `profiles` each project group provides, keyed by
    /// group name. Entries no group records are the project's own. A
    /// group-provided profile can only be removed at the group (see
    /// `core::reconcile_group_profiles`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_profile_contributions: BTreeMap<String, Vec<String>>,
    /// Inline custom sub-agents stored directly in the project configuration.
    /// These are written to each agent's sub-agent directory (e.g.
    /// `.claude/agents/`) during sync. Unlike workspace user_agents, custom
    /// agents are project-scoped and travel with the project JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_agents: Option<Vec<CustomAgent>>,
    /// Inline custom commands stored directly in the project configuration.
    /// These are written to the project's canonical `.agents/commands/`
    /// directory during sync and may then be linked or transformed into
    /// agent-specific command directories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_commands: Option<Vec<CustomCommand>>,
    /// Inline custom skills stored directly in the project configuration.
    /// These are written to each agent's skill directory during sync,
    /// alongside global and local skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_skills: Option<Vec<CustomSkill>>,
    /// When `true`, rules and injected content are written as individual files
    /// under `.automatic/instructions/` and the main instruction file (CLAUDE.md,
    /// AGENTS.md, etc.) becomes a short index listing those files.  This keeps
    /// instruction files under ~100 lines, which is the recommended best practice.
    /// Defaults to `false` to preserve existing inline-injection behaviour.
    #[serde(default)]
    pub instructions_index_mode: bool,

    /// Experimental rules folder mode for this project.  When on, sync
    /// writes each library rule to `.automatic/rules/<machine-name>.md` and
    /// the instruction files that have no agent rules folder of their own
    /// list those files in a short block instead of holding the rules
    /// inline.  `None` follows the global default
    /// ([`crate::core::Settings::rules_folder_default`]).
    ///
    /// Committed config: it decides what the committed instruction files
    /// say, so every checkout must agree on it.  Omitted when unset, so
    /// existing `.automatic.json` files do not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_folder: Option<bool>,

    /// The branch agent session worktrees start from and merge back into,
    /// the "Merge into" setting. `None` detects it: the branch the main
    /// checkout was on when the session started, else `origin/HEAD`'s
    /// branch, else `main`, else `master` (see
    /// `core::git_ops::branches::pick_merge_branch`).
    ///
    /// Committed config, so everyone working on the repository merges into
    /// the same branch. Checked as a branch name whenever a project is read
    /// or saved ([`crate::core::validate_merge_branch`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_branch: Option<String>,

    /// When `true`, Automatic maintains a managed block in the project's
    /// `.gitignore` listing every path it writes (instruction files and agent
    /// config directories), so generated agent configuration is not committed.
    /// The block is bounded by explicit markers and is safe to re-run. When set
    /// back to `false`, the sync engine removes the managed block and leaves the
    /// rest of `.gitignore` untouched. Opt-in per project; defaults to `false`.
    #[serde(default)]
    pub manage_gitignore: bool,

    /// Committed hint: when `true`, a checkout that adds this project from
    /// its existing files starts in read-only mode. It does not make this
    /// machine read-only; [`Project::local_read_only`] does that.
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,

    /// Whether this machine treats the project as read-only: Automatic reads
    /// its files but never writes into its folder. Stored only in this
    /// machine's registry pointer (`~/.automatic/projects/`), never in the
    /// project folder, so it can be on while the folder is untouched. Change
    /// it with `set_project_read_only`; `save_project` keeps the stored
    /// value whatever the incoming data says.
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_read_only: bool,

    /// Whether this machine has archived the project: Automatic does not
    /// sync it and lists hide it unless the user asks to see archived
    /// projects. Files already synced into the folder stay as they are.
    /// Stored only in this machine's registry pointer, like
    /// `local_read_only`. Change it with `set_project_archived`;
    /// `save_project` keeps the stored value whatever the incoming data says.
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_archived: bool,

    /// Names in `profiles` this checkout has accepted. Stored only in this
    /// machine's registry pointer, like `local_read_only`, so a repository
    /// can never grant one. See `core::profile_confirmation`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_confirmed_profiles: Vec<String>,

    /// Pending names whose notice this checkout has hidden. Stored only in
    /// the registry pointer. The names stay pending.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_ignored_profiles: Vec<String>,

    /// Groups this checkout joined on this machine. Group members are stored
    /// by project `id`, which a repository chooses, so a group provides its
    /// profiles only to a checkout listed here. Stored only in the registry
    /// pointer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_confirmed_groups: Vec<String>,

    /// Groups this checkout left whose records it still holds, because the
    /// reconcile that releases them failed or was skipped. Stored only in the
    /// registry pointer. They provide nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_departed_groups: Vec<String>,

    /// Profile names a joined group stopped listing, kept until the reconcile
    /// releases them. Stored only in the registry pointer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_releasing_profiles: Vec<String>,

    /// Slugs in `contexts` this checkout has accepted. `contexts` is committed,
    /// so a repository can name any context in the library. Stored only in the
    /// registry pointer, so a repository can never grant one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_confirmed_contexts: Vec<String>,

    /// Pending slugs whose notice this checkout has hidden. Stored only in the
    /// registry pointer. They stay pending.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_ignored_contexts: Vec<String>,

    /// Ids in `integrations` this checkout has accepted. Stored only in the
    /// registry pointer, so a repository can never grant one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_confirmed_integrations: Vec<String>,

    /// Pending ids whose notice this checkout has hidden. Stored only in the
    /// registry pointer. They stay pending.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_ignored_integrations: Vec<String>,

    /// The account each integration uses here: integration id to connection
    /// id. Stored only in the registry pointer, so a repository can never
    /// choose an account.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local_integration_accounts: BTreeMap<String, String>,

    /// "Allow agents to edit other folders": absolute folders Claude Code may edit
    /// from this checkout, besides group members. Machine-specific paths, so
    /// stored only in the registry pointer. See `core::claude_dirs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_writable_folders: Vec<String>,

    /// Set when the user chose "Not now" on the notice that asks whether
    /// Claude Code's user settings may hold this checkout's folders. Hides
    /// the notice for this checkout only. Stored only in the registry pointer.
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_writable_folders_notice_hidden: bool,

    /// Whether a sync of this checkout commits the files it changed. `None`
    /// follows `Settings::auto_commit_default`. Stored only in the registry
    /// pointer, so a repository cannot turn it on. Change it with
    /// `set_project_auto_commit`; `save_project` keeps the stored value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_auto_commit: Option<bool>,

    /// Set when an agent registered this project over MCP, until the user keeps
    /// it in the app. Until then agents cannot read its contexts or project
    /// details, and it is nobody's peer, or an agent could make any folder a
    /// reading checkout. Stored only in the
    /// registry pointer, so a repository cannot clear it. Absent means confirmed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_awaiting_confirmation: bool,

    /// The project `id` whose project MCP servers this checkout accepted.
    /// The id is committed, so a repository can copy another project's id;
    /// project servers are offered and synced only while this equals `id`.
    /// Storing the id, not a flag, means a changed `id` needs a new Accept.
    /// Stored only in the registry pointer. See `core::profile_confirmation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_confirmed_project_servers_id: Option<String>,

    /// The project `id` whose pending project MCP servers notice this checkout
    /// hid. The servers stay pending. Stored only in the registry pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_ignored_project_servers_id: Option<String>,

    /// Computed at read-time: slugs in `contexts` that agents are not offered
    /// here, because this checkout has not confirmed them and no group it
    /// joined provides them. Never persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_contexts: Vec<String>,

    /// Computed at read-time: names in `profiles` that are not applied here,
    /// because this checkout has not confirmed them and no group provides
    /// them. Never persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_profiles: Vec<String>,

    /// Computed at read-time: ids in `integrations` that this checkout has not
    /// confirmed, so they provide nothing. Never persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_integrations: Vec<String>,

    /// Computed only by `read_project_for_app`, for the app's notice: library
    /// servers limited to this project's `id` that this checkout has not
    /// accepted, so it neither sees nor syncs them. Never persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_project_mcp_servers: Vec<String>,

    /// Computed at read-time: the name of the read-only project whose folder
    /// holds this project's folder, when this project is not read-only
    /// itself. Such a project is read-only too, because its files belong to
    /// that repository. Never persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_owner: Option<String>,

    /// How Automatic writes synced files for this project.
    /// `Normal` (default) — files go directly into the project directory.
    /// `Silent` — files that would normally live outside `.automatic/` are
    /// redirected to `.automatic/silent/`, leaving the project tree untouched.
    #[serde(default, skip_serializing_if = "is_normal_mode")]
    pub mode: ProjectMode,

    /// Computed at read-time: `true` when `directory` is non-empty but the path
    /// does not exist on disk (folder moved or deleted).  Never persisted —
    /// `save_project` always resets this to `false` before writing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub directory_missing: bool,

    // ── Resolved metadata (machine-local snapshots) ─────────────────────────
    //
    // These fields snapshot this machine's user-level registry data. They live
    // in the state file, never in the committed config, and do not travel to
    // another machine.
    // They are populated automatically on save and should not be edited by hand.
    /// Provenance metadata for skills in the `skills` list.
    /// Keyed by skill name → SkillSource (GitHub owner/repo, skills.sh id, kind).
    /// Populated from `~/.automatic/skills.json` on save.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_sources: BTreeMap<String, SkillSource>,

    /// Collection grouping for skills in the `skills` list.
    /// Keyed by skill name → collection name.
    /// Populated from `~/.automatic/skill-collections.json` on save.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_collections: BTreeMap<String, String>,

    /// MCP server specifications (transport, command, args) without secret
    /// values.  Keyed by server name.  Allows another Automatic instance to
    /// know what servers are required even without the user-level config.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp_server_specs: BTreeMap<String, McpServerSpec>,

    /// Snapshot of workspace rule content for rules referenced in
    /// `file_rules`.  Keyed by rule machine name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolved_rules: BTreeMap<String, ResolvedRule>,

    /// Snapshot of workspace agent content for agents in `user_agents`.
    /// Keyed by agent machine name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolved_agents: BTreeMap<String, CustomAgent>,

    /// Snapshot of workspace command content for commands in `user_commands`.
    /// Keyed by command machine name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolved_commands: BTreeMap<String, CustomCommand>,
}

impl Project {
    /// Whether this machine must not write into this project's folder: it
    /// is read-only itself, or sits inside a read-only project. As of when
    /// the project was read; writers re-check with
    /// `ensure_project_writable`.
    pub fn is_read_only_here(&self) -> bool {
        self.local_read_only || self.read_only_owner.is_some()
    }

    pub fn enabled_mcp_servers(&self) -> Vec<String> {
        self.mcp_servers
            .iter()
            .filter(|server| {
                server.as_str() != "automatic"
                    && !self
                        .disabled_mcp_servers
                        .iter()
                        .any(|disabled| disabled == *server)
            })
            .cloned()
            .collect()
    }
}

/// An inline rule stored directly inside a project configuration.
/// Unlike global rules (which live in `~/.automatic/rules/`), custom rules
/// are project-scoped and travel with the project JSON.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CustomRule {
    /// Short human-readable name (shown in the UI).
    pub name: String,
    /// Markdown content that will be injected into instruction files.
    pub content: String,
}

/// A named group that relates two or more projects to each other.
///
/// When a project is synced, Automatic looks up all groups that contain it
/// and injects a short context block into each agent instruction file (after
/// the user content but before the rules section) so that the agent knows
/// about related projects and their locations.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ProjectGroup {
    /// Unique identifier and display name for the group.
    pub name: String,
    /// Optional one-line summary shown in the UI and injected into
    /// instruction files as the group description.
    #[serde(default)]
    pub description: String,
    /// Ordered list of project names belonging to this group.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Context slugs attached to the group. Each member project receives
    /// them in its own `contexts` list, recorded under
    /// `Project::group_context_contributions` (see
    /// `core::reconcile_group_contexts`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<String>,
    /// Profile names attached to the group. Each member project receives
    /// them in its own `profiles` list, recorded under
    /// `Project::group_profile_contributions` (see
    /// `core::reconcile_group_profiles`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<String>,
    /// "Allow agents to edit across this group". When on, Claude Code in each
    /// member checkout may edit the folders of the other members, through
    /// `permissions.additionalDirectories` (see `core::claude_dirs`). Off by
    /// default, because it widens every member's write boundary.
    #[serde(default, skip_serializing_if = "is_false")]
    pub agents_edit_across_group: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_instruction_mode() -> String {
    "per-agent".to_string()
}

/// A user-defined sub-agent stored directly in a project configuration.
/// Unlike global user agents (which live in `~/.automatic/agents/`),
/// custom agents are project-scoped and travel with the project JSON.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CustomAgent {
    /// Human-readable display name (from frontmatter `name` field).
    pub name: String,
    /// Full Markdown content including frontmatter.
    pub content: String,
}

/// A user-defined command stored directly in a project configuration.
/// Unlike global workspace commands (which live in `~/.automatic/commands/`),
/// custom commands are project-scoped and travel with the project JSON.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CustomCommand {
    /// Slash-command machine name.
    pub name: String,
    /// Full Markdown content for the command definition.
    pub content: String,
}

/// A user-defined skill stored directly in a project configuration.
/// Unlike global skills (which live in `~/.automatic/skills/`) or local skills
/// (which are auto-discovered from the project directory), custom skills are
/// explicitly authored in the project JSON and synced to skill directories
/// during project sync.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CustomSkill {
    /// Machine-name identifier (used as the skill directory name).
    pub name: String,
    /// Full Markdown content (SKILL.md) including optional YAML frontmatter.
    pub content: String,
}

/// The items one attached profile or integration provides to a project,
/// whether it added them or adopted entries the project already had. Stored on
/// `Project::profile_contributions` under the profile's name, or on
/// `Project::integration_contributions` under the integration's id. Every field
/// holds machine names; `rules` are the entries the profile provides in
/// `file_rules["_project"]`, and `contexts` are context slugs in
/// `Project::contexts`.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ProfileContribution {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codex_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub claude_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub droid_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pi_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub opencode_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gemini_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_agents: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_commands: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<String>,
}

impl ProfileContribution {
    pub fn is_empty(&self) -> bool {
        self.codex_plugins.is_empty()
            && self.claude_plugins.is_empty()
            && self.droid_plugins.is_empty()
            && self.pi_plugins.is_empty()
            && self.opencode_plugins.is_empty()
            && self.gemini_plugins.is_empty()
            && self.skills.is_empty()
            && self.mcp_servers.is_empty()
            && self.providers.is_empty()
            && self.agents.is_empty()
            && self.user_agents.is_empty()
            && self.user_commands.is_empty()
            && self.hooks.is_empty()
            && self.rules.is_empty()
            && self.contexts.is_empty()
    }
}

/// A lightweight reference to a project: name + directory.
/// Used when listing projects that reference a rule or agent.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub name: String,
    pub directory: String,
    /// The project's `local_key`, so a list can address it by key. `None`
    /// while the project has no key yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_key: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_skills_serialize_roundtrip() {
        let mut project = Project {
            name: "test".into(),
            ..Default::default()
        };
        project.custom_skills = Some(vec![
            CustomSkill {
                name: "my-skill".into(),
                content: "---\nname: my-skill\n---\n\nDo the thing.\n".into(),
            },
            CustomSkill {
                name: "another".into(),
                content: "# Another skill\n".into(),
            },
        ]);

        let json = serde_json::to_string(&project).expect("serialize");
        let parsed: Project = serde_json::from_str(&json).expect("deserialize");

        let cs = parsed.custom_skills.expect("custom_skills should be Some");
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].name, "my-skill");
        assert_eq!(cs[1].name, "another");
        assert!(cs[0].content.contains("Do the thing."));
    }

    #[test]
    fn custom_skills_omitted_when_none() {
        let project = Project {
            name: "test".into(),
            ..Default::default()
        };

        let json = serde_json::to_string(&project).expect("serialize");
        assert!(
            !json.contains("custom_skills"),
            "custom_skills should be omitted from JSON when None"
        );
    }

    #[test]
    fn custom_skills_absent_in_json_deserializes_as_none() {
        let json = r#"{"name":"test","description":"","directory":"","skills":[],"mcp_servers":[],"providers":[],"agents":[],"created_at":"","updated_at":""}"#;
        let project: Project = serde_json::from_str(json).expect("deserialize");
        assert!(project.custom_skills.is_none());
    }

    #[test]
    fn legacy_local_skills_field_is_ignored_on_deserialize() {
        // Old project files written before unification still contain a
        // `local_skills` array. Serde ignores unknown fields by default, so
        // these files load without error and the field is silently dropped on
        // the next save. The on-disk SKILL.md content is later rediscovered by
        // autodetect and promoted into `custom_skills`.
        let json = r#"{"name":"test","directory":"","skills":[],"local_skills":["old-name"],"mcp_servers":[],"providers":[],"agents":[],"created_at":"","updated_at":""}"#;
        let project: Project = serde_json::from_str(json).expect("deserialize");
        assert_eq!(project.skills, Vec::<String>::new());
    }

    // ── Resolved metadata fields ────────────────────────────────────────────

    #[test]
    fn mcp_server_spec_serialize_roundtrip() {
        let spec = McpServerSpec {
            server_type: Some("stdio".into()),
            command: Some("npx".into()),
            args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
            env_keys: vec!["GITHUB_TOKEN".into()],
            url: None,
        };
        let json = serde_json::to_string(&spec).expect("serialize");
        let parsed: McpServerSpec = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.server_type.as_deref(), Some("stdio"));
        assert_eq!(parsed.command.as_deref(), Some("npx"));
        assert_eq!(parsed.args.len(), 2);
        assert_eq!(parsed.env_keys, vec!["GITHUB_TOKEN"]);
        assert!(parsed.url.is_none());
    }

    #[test]
    fn mcp_server_spec_empty_fields_omitted() {
        let spec = McpServerSpec {
            server_type: None,
            command: None,
            args: vec![],
            env_keys: vec![],
            url: None,
        };
        let json = serde_json::to_string(&spec).expect("serialize");
        assert!(!json.contains("args"));
        assert!(!json.contains("env_keys"));
        assert!(!json.contains("url"));
    }

    #[test]
    fn resolved_rule_serialize_roundtrip() {
        let rule = ResolvedRule {
            name: "My Rule".into(),
            content: "# Rule\nDo the thing.".into(),
        };
        let json = serde_json::to_string(&rule).expect("serialize");
        let parsed: ResolvedRule = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.name, "My Rule");
        assert!(parsed.content.contains("Do the thing."));
    }

    #[test]
    fn project_resolved_fields_serialize_roundtrip() {
        let mut project = Project {
            name: "portable".into(),
            skills: vec!["my-skill".into()],
            mcp_servers: vec!["github".into()],
            ..Default::default()
        };

        project.skill_sources.insert(
            "my-skill".into(),
            SkillSource {
                source: "owner/repo".into(),
                id: "owner/repo/my-skill".into(),
                kind: "github".into(),
                installed_sha: None,
                installed_version: None,
                installed_tree_sha: None,
                installed_at: None,
            },
        );
        project
            .skill_collections
            .insert("my-skill".into(), "my-collection".into());
        project.mcp_server_specs.insert(
            "github".into(),
            McpServerSpec {
                server_type: Some("stdio".into()),
                command: Some("npx".into()),
                args: vec![],
                env_keys: vec!["GITHUB_TOKEN".into()],
                url: None,
            },
        );
        project.resolved_rules.insert(
            "my-rule".into(),
            ResolvedRule {
                name: "My Rule".into(),
                content: "rule content".into(),
            },
        );
        project.resolved_agents.insert(
            "researcher".into(),
            CustomAgent {
                name: "Researcher".into(),
                content: "---\nname: Researcher\n---\nDo research.".into(),
            },
        );
        project.resolved_commands.insert(
            "lint".into(),
            CustomCommand {
                name: "lint".into(),
                content: "Run the linter.".into(),
            },
        );

        let json = serde_json::to_string(&project).expect("serialize");
        let parsed: Project = serde_json::from_str(&json).expect("deserialize");

        // skill_sources
        let src = parsed.skill_sources.get("my-skill").expect("skill source");
        assert_eq!(src.source, "owner/repo");
        assert_eq!(src.id, "owner/repo/my-skill");
        assert_eq!(src.kind, "github");

        // skill_collections
        assert_eq!(
            parsed.skill_collections.get("my-skill").map(|s| s.as_str()),
            Some("my-collection")
        );

        // mcp_server_specs
        let spec = parsed.mcp_server_specs.get("github").expect("server spec");
        assert_eq!(spec.command.as_deref(), Some("npx"));
        assert_eq!(spec.env_keys, vec!["GITHUB_TOKEN"]);

        // resolved_rules
        let rule = parsed.resolved_rules.get("my-rule").expect("rule");
        assert_eq!(rule.name, "My Rule");

        // resolved_agents
        let agent = parsed.resolved_agents.get("researcher").expect("agent");
        assert_eq!(agent.name, "Researcher");

        // resolved_commands
        let cmd = parsed.resolved_commands.get("lint").expect("command");
        assert_eq!(cmd.content, "Run the linter.");
    }

    #[test]
    fn resolved_fields_omitted_when_empty() {
        let project = Project {
            name: "minimal".into(),
            ..Default::default()
        };
        let json = serde_json::to_string(&project).expect("serialize");
        assert!(!json.contains("skill_sources"));
        assert!(!json.contains("skill_collections"));
        assert!(!json.contains("mcp_server_specs"));
        assert!(!json.contains("resolved_rules"));
        assert!(!json.contains("resolved_agents"));
        assert!(!json.contains("resolved_commands"));
    }

    #[test]
    fn resolved_fields_absent_in_json_deserialize_as_empty() {
        let json = r#"{"name":"old","description":"","directory":"","skills":[],"local_skills":[],"mcp_servers":[],"providers":[],"agents":[],"created_at":"","updated_at":""}"#;
        let project: Project = serde_json::from_str(json).expect("deserialize");
        assert!(project.skill_sources.is_empty());
        assert!(project.skill_collections.is_empty());
        assert!(project.mcp_server_specs.is_empty());
        assert!(project.resolved_rules.is_empty());
        assert!(project.resolved_agents.is_empty());
        assert!(project.resolved_commands.is_empty());
    }

    #[test]
    fn agent_options_written_before_the_import_option_load_with_it_off() {
        let json =
            r#"{"name":"old","agent_options":{"claude":{"claude_rules_in_dot_claude":true}}}"#;
        let project: Project = serde_json::from_str(json).expect("legacy project");
        let claude = &project.agent_options["claude"];
        assert!(claude.claude_rules_in_dot_claude);
        assert!(!claude.claude_md_imports_agents_md);

        // Settings keep the same struct in `default_agent_options`.
        let defaults: std::collections::HashMap<String, AgentOptions> =
            serde_json::from_str(r#"{"claude":{"claude_rules_in_dot_claude":false}}"#)
                .expect("legacy settings defaults");
        assert!(!defaults["claude"].claude_md_imports_agents_md);
    }
}
