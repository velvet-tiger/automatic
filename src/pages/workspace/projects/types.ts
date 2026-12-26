// Shared domain types for the Projects workspace feature.
//
// These were extracted verbatim from Projects.tsx as part of a behavior-preserving
// refactor. Component prop interfaces (`*Props`) stay co-located with their
// components; only cross-cutting domain types live here.

import type { AgentOptions } from "../../../components/AgentSelector";
import type { ItemProvider } from "../../../components/ProtectionBadge";

export interface CustomRule {
  name: string;
  content: string;
}

export interface CustomAgent {
  name: string;
  content: string;
}

export interface CustomCommand {
  name: string;
  content: string;
}

export interface CustomSkill {
  name: string;
  content: string;
}

export interface SubagentEntry {
  id: string;
  name: string;
}

export interface UserCommandEntry {
  id: string;
  description: string;
}

export interface Project {
  name: string;
  /**
   * Permanent project identity, committed in `.automatic.json`. Set by the
   * backend; the frontend passes it back unchanged on save.
   */
  readonly id?: string;
  /**
   * Identity of this checkout on this machine. Kept out of the committed
   * config. Set by the backend; passed back unchanged on save.
   */
  readonly local_key?: string;
  description: string;
  directory: string;
  skills: string[];
  mcp_servers: string[];
  disabled_mcp_servers?: string[];
  providers: string[];
  agents: string[];
  created_at: string;
  updated_at: string;
  last_activity?: string;
  created_by?: string;
  file_rules?: Record<string, string[]>;
  instruction_mode?: string;
  /** Per-agent options keyed by agent id. Agents not present use defaults. */
  agent_options?: Record<string, AgentOptions>;
  /** Inline custom rules stored directly in this project (not in the global registry). */
  custom_rules?: CustomRule[];
  /** Inline custom agents stored directly in this project. Written to .claude/agents/ (or equivalent) on sync. */
  custom_agents?: CustomAgent[];
  /** Tool names detected as present in this project (populated by autodetect). */
  tools?: string[];
  /** Workspace agent names selected for this project. Written to agent's sub-agent directory on sync. */
  user_agents?: string[];
  /** Workspace command names selected for this project. Written to .agents/commands and then synced into provider command directories. */
  user_commands?: string[];
  /** Hook machine names selected for this project. Each hook's target agent is in its library record; the sync engine groups by agent. */
  hooks?: string[];
  /** Inline custom commands stored directly in this project. */
  custom_commands?: CustomCommand[];
  /** Profiles attached to this project, in attach order. */
  profiles?: string[];
  /**
   * What each attached profile provides to this project, keyed by profile name.
   * Entries listed here belong to the profile: the editor shows a badge and
   * hides their remove controls. Anything not listed is the project's own.
   */
  profile_contributions?: Record<string, ProfileContribution>;
  /** Ids of the integrations this project uses, in attach order. */
  integrations?: string[];
  /**
   * What each integration provides to this project, keyed by integration id.
   * Locked and badged in the same way as `profile_contributions`.
   */
  integration_contributions?: Record<string, ProfileContribution>;
  /** Integration ids this checkout accepted from the repository. Stored only on this machine. */
  local_confirmed_integrations?: string[];
  /** Integration ids from the repository this checkout ignored. Stored only on this machine. */
  local_ignored_integrations?: string[];
  /** Integration id to the id of the account this checkout uses. Stored only on this machine. */
  local_integration_accounts?: Record<string, string>;
  /**
   * Computed by backend at read-time: ids in `integrations` that do not apply
   * here, because this checkout has not accepted them. Never saved.
   */
  pending_integrations?: string[];
  /** Context slugs attached to this project. Agents read them through MCP. */
  contexts?: string[];
  /**
   * Which entries in `contexts` each project group provides, keyed by group
   * name. Those are managed from the group; the rest are the project's own.
   */
  group_context_contributions?: Record<string, string[]>;
  /**
   * Which entries in `profiles` each project group provides, keyed by group
   * name. Those are detached at the group; the rest are the project's own.
   */
  group_profile_contributions?: Record<string, string[]>;
  /** Inline custom skills stored directly in this project. Written to skill directories on sync. */
  custom_skills?: CustomSkill[];
  /** When true, rules are written to .automatic/instructions/ and the instruction file becomes an index. */
  instructions_index_mode?: boolean;
  /**
   * Experimental rules folder mode. When true, sync writes each rule to
   * .automatic/rules/ and the instruction files list those files. Unset
   * follows the global default (`rules_folder_default` in settings).
   */
  rules_folder?: boolean;
  /**
   * The branch agent sessions start from and merge back into. Unset
   * detects it. Committed in .automatic.json.
   */
  merge_branch?: string;
  /**
   * When true, Automatic maintains a managed block in the project's .gitignore
   * listing every path it writes, so generated agent config is not committed.
   * The block is removed on the next sync when this is turned back off.
   */
  manage_gitignore?: boolean;
  /**
   * Sync mode for this project.
   * - "normal" (default): files are written directly into the project directory.
   * - "silent": files that would normally go outside .automatic/ are redirected
   *   to .automatic/silent/, leaving the rest of the project tree untouched.
   */
  mode?: 'normal' | 'silent';
  /**
   * Committed hint: a checkout that adds this project from its existing
   * files starts in read-only mode. Does not make this machine read-only.
   */
  read_only?: boolean;
  /**
   * Whether this machine treats the project as read-only: Automatic reads it
   * but never writes into its folder. Stored only on this machine. Change it
   * with the `set_project_read_only` command; saving the project keeps it.
   */
  local_read_only?: boolean;
  /**
   * Whether this machine has archived the project: Automatic does not sync
   * it, and lists hide it unless "Show archived" is on. Stored only on this
   * machine. Change it with the `set_project_archived` command; saving the
   * project keeps it.
   */
  local_archived?: boolean;
  /** Pending profile names this checkout chose to ignore. Stored only on this machine. */
  local_ignored_profiles?: string[];
  /** Groups this checkout joined. Stored only on this machine. */
  local_confirmed_groups?: string[];
  /**
   * Computed by backend at read-time: names in `profiles` that do not apply
   * here, because this checkout has not confirmed them. Never saved.
   */
  pending_profiles?: string[];
  /** An agent registered this project and the user has not kept it. Stored only on this machine. */
  local_awaiting_confirmation?: boolean;
  /** Pending context slugs this checkout chose to ignore. Stored only on this machine. */
  local_ignored_contexts?: string[];
  /**
   * Other folders Claude Code may edit from this checkout, besides group
   * members. Absolute paths, stored only on this machine. Change them with
   * the `set_project_writable_folders` command; saving the project keeps them.
   */
  local_writable_folders?: string[];
  /** "Not now" on the notice asking to save folders in user settings. Stored only on this machine. */
  local_writable_folders_notice_hidden?: boolean;
  /**
   * Whether a sync commits the files it changed. `null` or absent follows
   * `auto_commit_default` in settings. Stored only on this machine. Change it
   * with the `set_project_auto_commit` command; saving the project keeps it.
   */
  local_auto_commit?: boolean | null;
  /**
   * Computed by backend at read-time: slugs in `contexts` agents are not
   * offered here, because this checkout has not confirmed them. Never saved.
   */
  pending_contexts?: string[];
  /**
   * The project id whose project MCP servers this checkout accepted. Stored
   * only on this machine. Change it with `confirm_project_mcp_servers`.
   */
  local_confirmed_project_servers_id?: string;
  /** The project id whose pending project MCP servers notice this checkout hid. */
  local_ignored_project_servers_id?: string;
  /**
   * Computed by backend at read-time: library servers limited to this
   * project's id that this checkout has not accepted, so it neither sees nor
   * syncs them. Never saved.
   */
  pending_project_mcp_servers?: string[];
  /**
   * Computed by backend at read-time: the read-only project whose folder
   * holds this one's. Such a project is read-only too. Never saved.
   */
  read_only_owner?: string;
  /** Computed by backend at read-time: true when directory is set but no longer exists on disk. */
  directory_missing?: boolean;
}

export interface AgentCapabilities {
  skills: boolean;
  instructions: boolean;
  mcp_servers: boolean;
  /** Automatic can write user-level MCP config for this agent (Providers > MCP tab). */
  global_mcp_servers: boolean;
  agents: boolean;
  commands: boolean;
  hooks: boolean;
}

export interface AgentInfo {
  id: string;
  label: string;
  description: string;
  /**
   * Informational note about the agent's MCP handling. Presence alone does
   * not mean Automatic cannot write MCP config — Z Code and OpenCode carry
   * notes but are writable. Check `capabilities.mcp_servers` for that.
   */
  mcp_note: string | null;
  capabilities?: AgentCapabilities;
}

export interface HookEntry {
  id: string;
  name: string;
  agent: string;
  event: string;
  plugin_id?: string | null;
}

export interface DriftedFile {
  path: string;
  reason: "missing" | "modified" | "stale" | "unreadable" | "refused";
  /** Content Automatic would generate. Present when reason === "modified", and on every .gitignore entry. */
  expected?: string;
  /** Content currently on disk. Present when `expected` is. */
  actual?: string;
}

export interface AgentDrift {
  agent_id: string;
  agent_label: string;
  files: DriftedFile[];
}

export interface InstructionFileConflict {
  /** The instruction filename (e.g. "AGENTS.md", "CLAUDE.md"). */
  filename: string;
  /** Agent labels that use this file. */
  agent_labels: string[];
  /** User-authored content currently on disk (managed sections stripped). */
  disk_content: string;
  /** User-authored content Automatic has stored (empty if never set through Automatic). */
  automatic_content: string;
}

export interface CustomSkillConflict {
  /** Machine-name of the custom skill. */
  skill_name: string;
  /** Relative path of the on-disk SKILL.md. */
  path: string;
  /** Content currently on disk. */
  disk_content: string;
  /** Content stored in the project's custom_skills entry. */
  automatic_content: string;
}

export type CustomAssetKind = "skill" | "rule" | "agent" | "command";

export interface CustomAssetConflict {
  kind: CustomAssetKind;
  name: string;
  path: string;
  disk_content: string;
  automatic_content: string;
}

export interface UnifiedCandidate {
  filename: string;
  agent_labels: string[];
  user_content: string;
  exists: boolean;
  modified_ms: number | null;
}

export interface UnifiedInspection {
  candidates: UnifiedCandidate[];
  consistent: boolean;
}

export interface RebuildPreviewCategory {
  key: string;
  label: string;
  automatic: string[];
  disk: string[];
  added: string[];
  removed: string[];
}

export interface RebuildPreview {
  project_name: string;
  categories: RebuildPreviewCategory[];
  changed: boolean;
  /** Sub-agent files rebuild could not read, each with the reason. */
  refused_files?: string[];
}

export interface DriftReport {
  drifted: boolean;
  agents: AgentDrift[];
  /** Instruction files that have external content Automatic does not recognise. */
  instruction_conflicts?: InstructionFileConflict[];
  /** Project-scoped custom assets whose on-disk files differ from stored content. */
  custom_conflicts?: CustomAssetConflict[];
  /** The project-root .gitignore, when its managed block differs from what a sync would write. */
  gitignore?: DriftedFile;
}

/**
 * The last drift check for one project, as the project list shows it. A
 * project with no entry has not been checked yet. A failed check is its own
 * state, so it can never read as "in sync". The error is the backend message,
 * which names the server or file that could not be read.
 */
export type ProjectDriftState =
  | { status: "checked"; drifted: boolean }
  | { status: "failed"; error: string };

export type ProjectProblemKind =
  | "mcp_user_scope_conflict"
  | "silent_mode_stale_root_mcp"
  | "mcp_server_config_invalid"
  | "agent_sync_limits"
  | "writable_folders_blocked"
  | "mcp_values_in_plain_text"
  | "junie_commands_as_subagents"
  | "missing_skills";

export interface ProjectProblem {
  kind: ProjectProblemKind;
  title: string;
  description: string;
  /** Fix steps, one per entry. Backtick-wrapped text is a command or path. */
  solution?: string[];
  reference_url?: string;
  agents: string[];
  resources: string[];
  /** The files that hold values, for `mcp_values_in_plain_text`. */
  files?: PlainTextFile[];
  /** The skills to repair, for `missing_skills`. */
  missing_skills?: MissingSkill[];
}

/** A skill the project names that the library no longer has. */
export interface MissingSkill {
  name: string;
  /** The project folder holds a copy that can be read. */
  has_copy: boolean;
  /** Why that copy cannot be restored: something in the library has the name. */
  restore_blocked?: string;
  /** Removing it lets a sync delete a folder that holds it. Can be true without `has_copy`. */
  removal_deletes: boolean;
  /** The attached profiles that provide it. It cannot be removed while one does. */
  profiles: string[];
  /** The attached integrations that provide it, with the same effect. */
  integrations: string[];
}

/** A project whose own content for a skill a restore would replace. */
export interface AffectedProject {
  /** Its unique identifier. Names can repeat. */
  key: string;
  name: string;
}

/**
 * Reply of `restore_missing_skill`. With `needs_confirmation`, nothing changed
 * yet. `own_folders` are paths of different copies in this project's own agent
 * folders, which the restore would also replace.
 */
export type SkillRestore =
  | { status: "restored"; sync_error: string | null }
  | { status: "needs_confirmation"; projects: AffectedProject[]; own_folders: string[] };

/** Reply of `remove_missing_skill`: the name is out, whatever `sync_error` says. */
export interface SkillRemoval {
  sync_error: string | null;
}

/** How the repair of a missing skill ended. */
export interface SkillRepair {
  /** The skill that is out of the project's stored list, or null. */
  removed: string | null;
  /** What to tell the user, or null when all went well. The change may still be saved. */
  error: string | null;
}

/** One agent config file that holds MCP server values in plain text. */
export interface PlainTextFile {
  /** Relative to the project folder, or absolute when outside it. */
  path: string;
  servers: string[];
  in_worktree: boolean;
}

/** What `remove_plain_text_mcp_values` did. */
export interface ValuesRemoval {
  cleaned: string[];
  /** The changed files git tracks, whose change is not committed. Can include a failed file. */
  to_commit: string[];
  /** Folders git could not be asked about, whose changed files may need a commit. */
  commit_unknown: string[];
  /** Files that still hold a value, and why. */
  failed: { path: string; reason: string }[];
  /** Anything else that went wrong, one sentence each. */
  problems: string[];
}

export interface ProjectProblemsReport {
  has_problems: boolean;
  problems: ProjectProblem[];
  /** What sync narrowed or left out on purpose. Nothing needs fixing. */
  notes?: string[];
  /** Set when the folders Claude Code may edit need the user's OK to go in user settings. */
  writable_folders_target?: WritableFoldersTargetNotice;
}

/** Why a project's folders need Claude Code's user settings rather than its local file. */
export type UserSettingsReason =
  | "preferred"
  | "read_only"
  | "not_repository_root"
  | "tracked"
  | "seen_tracked"
  | "git_unavailable"
  | "trust_unknown";

/** The decision the `writable_folders_target` notice asks for. */
export interface WritableFoldersTargetNotice {
  /** The folders that would be saved in user settings. */
  folders: string[];
  reason: UserSettingsReason;
  /** What to add to Claude Code's user settings to do it by hand. */
  paste_json: string;
}

/** Where a folder Claude Code may edit comes from. */
export type FolderSource =
  | { kind: "group_member"; group: string; project: string }
  | { kind: "extra" }
  | { kind: "main_checkout" };

/** Where a project's folders are saved. */
export type DirsTarget =
  | { kind: "local" }
  | { kind: "user"; reason: UserSettingsReason }
  | { kind: "needs_consent"; reason: UserSettingsReason };

/** What `read_project_writable_folders` reports. Paths are absolute. */
export interface WritableFoldersFindings {
  wanted: { path: string; source: FolderSource }[];
  uncovered: string[];
  missing: { path: string; source: FolderSource }[];
  target: DirsTarget;
  blocked_by: string | null;
  ask_for_user_settings: boolean;
  paste_json: string;
  unreadable: string[];
  groups_switched_off: string[];
  last_sync_errors: string[];
  refused: { path: string; source: FolderSource; reason: string }[];
  left_in_tracked_local: string[];
  /** Extra Claude Code plans whose settings.json lacks folders this checkout keeps in user settings. */
  plans_missing?: { plan: string; label: string; folders: string[] }[];
}

export interface ProjectFileInfo {
  filename: string;
  agents: string[];
  exists: boolean;
  target_files?: string[];
  /** Set when Automatic writes this file as an import of another file
   * (CLAUDE.md importing AGENTS.md). The file is then read-only here. */
  imports?: string;
}

/** One instruction file in the `preview_instruction_files` result. */
export interface InstructionFilePreview {
  filename: string;
  /** Display names of the agents that read this file. */
  agents: string[];
  /** The exact text the next sync writes, or null when sync leaves the file alone. */
  content: string | null;
  /** Why sync leaves the file alone, when `content` is null. */
  reason: string | null;
}

/** Result of the read-only `preview_instruction_files` command. */
export interface InstructionPreview {
  files: InstructionFilePreview[];
  /** True in Silent mode, where the files are written under .automatic/silent. */
  silent: boolean;
  /** Steps the next sync runs first that the preview does not show. */
  notes: string[];
}

export interface TemplateProjectFile {
  filename: string;
  content: string;
}

export interface ProjectTemplate {
  name: string;
  description: string;
  skills: string[];
  mcp_servers: string[];
  providers: string[];
  agents: string[];
  user_agents: string[];
  user_commands: string[];
  hooks: string[];
  project_files: TemplateProjectFile[];
  unified_instruction?: string;
  unified_rules?: string[];
}

/** The resource kinds a profile can carry. Each names a list on `Project`. */
export type ProfileResourceKind =
  | "skills"
  | "mcp_servers"
  | "providers"
  | "agents"
  | "user_agents"
  | "user_commands"
  | "hooks"
  | "rules"
  | "contexts";

export const PROFILE_RESOURCE_KINDS: ProfileResourceKind[] = [
  "skills",
  "mcp_servers",
  "providers",
  "agents",
  "user_agents",
  "user_commands",
  "hooks",
  "rules",
  "contexts",
];

/** The items one attached profile provides to a project (mirrors the Rust struct). */
export type ProfileContribution = Partial<Record<ProfileResourceKind, string[]>>;

/**
 * A profile: a live bundle of library references. Saving it brings every
 * attached project back in step. Mirrors `core::ProjectProfile`.
 */
export interface ProjectProfile {
  name: string;
  description: string;
  skills: string[];
  mcp_servers: string[];
  providers: string[];
  agents: string[];
  user_agents: string[];
  user_commands: string[];
  hooks: string[];
  rules: string[];
  /** Context slugs. Agents can read them on projects that apply the profile. */
  contexts: string[];
  _author?: unknown;
}

/** Per kind, resource name → the profile or integration that provides it. */
export type ProfileLockMap = Record<ProfileResourceKind, Record<string, ItemProvider>>;

/** One registered project, as returned by `get_project_summaries`. */
export interface ProjectSummary {
  /** Identity of this checkout. Empty until the startup backfill mints it. */
  local_key: string;
  /** Permanent project identity. Empty until the startup backfill mints it. */
  id: string;
  name: string;
  /** Empty for a project with no folder yet. */
  directory: string;
  /** Whether this machine treats the project as read-only. */
  read_only?: boolean;
  /** Whether this machine has archived the project. Absent means not archived. */
  archived?: boolean;
  /** An agent registered this project and the user has not kept it. */
  awaiting_confirmation?: boolean;
}

/** What `set_project_archived` reports. Mirrors `commands::projects::ArchiveChange`. */
export interface ArchiveChange {
  /** Library items an unarchived project still names but the library no longer has, as "kind name". */
  missing: string[];
  /** Why the folder's files could not be refreshed on unarchive. The project is unarchived either way. */
  refresh_error: string | null;
}

/** One commit that touched the project folder. Mirrors `core::git_activity::GitCommit`. */
export interface GitCommit {
  hash: string;
  /** Committer date, ISO 8601 with the committer's offset. */
  timestamp: string;
  author: string;
  subject: string;
  insertions: number;
  deletions: number;
  /** The commit changed a file Automatic writes for this project. */
  touches_agent_config: boolean;
}

export interface GitRepoState {
  /** Null on a detached HEAD. */
  branch: string | null;
  uncommitted_files: number;
  /** The upstream branch, kept even when it no longer exists. */
  upstream: string | null;
  /** Null when there is no upstream or it is gone. */
  ahead: number | null;
  behind: number | null;
  has_commits: boolean;
}

/** Mirrors `core::git_activity::GitActivity`. */
export interface GitActivity {
  repo: GitRepoState;
  /** Newest first. */
  commits: GitCommit[];
  /** The commit cap cut the history short. */
  truncated: boolean;
  history_days: number;
  /** False in a partial clone, where line counts would need a fetch. */
  line_stats: boolean;
}

export interface ActivityEntry {
  id: number;
  project: string;
  /** The project's `local_key`, when it is registered and has one. */
  local_key?: string;
  event: string;
  label: string;
  detail: string;
  timestamp: string;
}

export interface ProjectRecommendation {
  id: number;
  project: string;
  /** The project's `local_key`, when it is registered and has one. */
  local_key?: string;
  kind: string;
  title: string;
  body: string;
  priority: "low" | "normal" | "high";
  status: "pending" | "dismissed" | "actioned";
  source: string;
  /** Optional JSON blob with extra data, e.g. `{"id":"owner/repo/skill","name":"skill","source":"owner/repo","installs":0}` */
  metadata: string;
  created_at: string;
  updated_at: string;
}

export interface ProjectToolEntry {
  name: string;
  display_name: string;
  description: string;
  url: string;
  github_repo?: string;
  kind: "cli" | "doc_gen" | "analyser" | "planning" | "server" | "other";
  detect_binary?: string;
  detect_dir?: string;
  plugin_id?: string;
  /** `true` = binary on PATH, `false` = not found, `null` = no detect_binary */
  detected: boolean | null;
  /** When `true`, this tool contributes a top-level tab in the project nav. */
  provides_tab: boolean;
  /** When `false`, this tool has no per-project effect and should not be offered in the Project Tools tab. */
  project_scoped: boolean;
}

/**
 * How urgent a project notice is. A problem needs fixing, a warning needs a
 * sync or a decision, and a notice is information only.
 */
export type ProjectNoticeSeverity = "problem" | "warning" | "notice";

/** What a project notice is about, with the data its row shows. */
export type ProjectNoticeSource =
  | { kind: "missing_directory"; directory: string }
  | { kind: "check_failure"; title: string; error: string }
  | { kind: "problem"; problem: ProjectProblem }
  | { kind: "values_removal"; removal: ValuesRemoval }
  | { kind: "drift"; report: DriftReport }
  | { kind: "pending_registration" }
  | { kind: "pending_profiles"; names: string[] }
  | { kind: "pending_contexts"; slugs: string[] }
  | { kind: "pending_project_mcp_servers"; names: string[] }
  | { kind: "silent_mode"; directory: string }
  | { kind: "sync_notes"; notes: string[] }
  | { kind: "writable_folders_target"; notice: WritableFoldersTargetNotice };

/**
 * One entry in the project editor's notice list. `id` is stable across
 * checks, so the list can tell a new problem from one it has already shown.
 * `count` is how many rows the entry renders (one per waiting profile, for
 * example), for the counts in the list header.
 */
export interface ProjectNotice {
  id: string;
  severity: ProjectNoticeSeverity;
  count: number;
  source: ProjectNoticeSource;
}
