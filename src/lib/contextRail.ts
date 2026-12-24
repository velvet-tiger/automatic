import { uiText } from "./i18n";
/**
 * Pure logic for the Context Rail: the strip of chips under an agent
 * session's title that shows the project around the session. Everything
 * here is free of React and Tauri, apart from the localStorage helpers,
 * so it can be unit tested on its own.
 */
import type { DriftReport, Project, ProjectNotice } from "../pages/workspace/projects/types";

/** The chips the rail can show, in rail order. */
export type RailChipId =
  | "sync"
  | "usage"
  | "feature"
  | "contexts"
  | "notes"
  | "memory"
  | "servers"
  | "git"
  | "pulls"
  | "changes"
  | "loadout";

/** Every rail chip with its label, in rail order. */
export const RAIL_CHIPS: readonly { id: RailChipId; label: string }[] = [
  { id: "sync", get label() { return uiText("Sync health"); } },
  { id: "usage", get label() { return uiText("Usage"); } },
  { id: "feature", get label() { return uiText("Feature"); } },
  { id: "contexts", get label() { return uiText("Contexts"); } },
  { id: "notes", get label() { return uiText("Notes, links and files"); } },
  { id: "memory", get label() { return uiText("Memory"); } },
  { id: "servers", get label() { return uiText("Dev servers"); } },
  { id: "git", label: "Git" },
  { id: "pulls", get label() { return uiText("Pull request"); } },
  { id: "changes", get label() { return uiText("Changes"); } },
  { id: "loadout", get label() { return uiText("Agent loadout"); } },
];

/** Sync health shows only when something is wrong, so the user cannot turn it off. */
export const TOGGLEABLE_CHIPS: readonly RailChipId[] = RAIL_CHIPS.map((c) => c.id).filter((id) => id !== "sync");

/** The chip's label, as the "more" menu and the panels show it. */
export function railChipLabel(id: RailChipId): string {
  return RAIL_CHIPS.find((c) => c.id === id)?.label ?? id;
}

function isRailChipId(value: unknown): value is RailChipId {
  return typeof value === "string" && RAIL_CHIPS.some((c) => c.id === value);
}

/** The editor tabs a rail panel can open. They match `validTabs` in ProjectEditor. */
export type ProjectEditorTab = "summary" | "contexts" | "memory" | "activity" | "mcp_servers";

// ── Persisted preferences ────────────────────────────────────────────────────

const HIDDEN_CHIPS_KEY = "automatic.agentSessions.rail.hiddenChips";
const PINNED_PANELS_KEY = "automatic.agentSessions.rail.pinnedPanels";
const FEATURE_KEY_PREFIX = "automatic.agentSessions.rail.feature.";
const SHOW_LABELS_KEY = "automatic.agentSessions.rail.showLabels";

/** Read a stored list of chip ids. Unknown ids are dropped with a warning. */
function readChipList(key: string, what: string): RailChipId[] {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      console.warn(`[context-rail] ignored saved ${what} that is not a list`, raw);
      return [];
    }
    const known = parsed.filter(isRailChipId);
    if (known.length !== parsed.length) console.warn(`[context-rail] ignored unknown saved ${what}`, raw);
    return known;
  } catch (e: unknown) {
    // Storage can be unavailable or hold broken JSON. An empty list shows
    // every chip and pins nothing, so nothing is hidden by mistake.
    console.warn(`[context-rail] could not read the saved ${what}`, e);
    return [];
  }
}

function writeChipList(key: string, ids: readonly RailChipId[], what: string): void {
  try {
    localStorage.setItem(key, JSON.stringify(ids));
  } catch (e: unknown) {
    console.warn(`[context-rail] could not save the ${what}`, e);
  }
}

/** The chips the user turned off, for every session. */
export function savedHiddenChips(): RailChipId[] {
  return readChipList(HIDDEN_CHIPS_KEY, "hidden chips").filter((id) => id !== "sync");
}

/** Remember the chips the user turned off, for every session. */
export function saveHiddenChips(ids: readonly RailChipId[]): void {
  writeChipList(HIDDEN_CHIPS_KEY, ids, "hidden chips");
}

/** The panels pinned into the session sidebar, in pin order, for every session. */
export function savedPinnedPanels(): RailChipId[] {
  return readChipList(PINNED_PANELS_KEY, "pinned panels");
}

/** Remember the pinned panels, in pin order, for every session. */
export function savePinnedPanels(ids: readonly RailChipId[]): void {
  writeChipList(PINNED_PANELS_KEY, ids, "pinned panels");
}

/** Whether rail chips show their text labels. Off unless the user turned it on. */
export function savedShowLabels(): boolean {
  try {
    const raw = localStorage.getItem(SHOW_LABELS_KEY);
    if (raw === null) return false;
    if (raw !== "true" && raw !== "false") {
      console.warn("[context-rail] ignored a saved label setting that is not true or false", raw);
      return false;
    }
    return raw === "true";
  } catch (e: unknown) {
    // Without the setting the rail shows icons only, the default.
    console.warn("[context-rail] could not read the label setting", e);
    return false;
  }
}

/** Remember whether rail chips show their text labels, for every session. */
export function saveShowLabels(show: boolean): void {
  try {
    localStorage.setItem(SHOW_LABELS_KEY, String(show));
  } catch (e: unknown) {
    console.warn("[context-rail] could not save the label setting", e);
  }
}

/** `ids` with `id` added at the end, or removed when `on` is false. */
export function toggleId(ids: readonly RailChipId[], id: RailChipId, on: boolean): RailChipId[] {
  const without = ids.filter((x) => x !== id);
  return on ? [...without, id] : without;
}

/** The feature the user picked for this session, or null when they picked none. */
export function savedFeatureChoice(sessionId: string): string | null {
  try {
    return localStorage.getItem(FEATURE_KEY_PREFIX + sessionId);
  } catch (e: unknown) {
    // Without the choice the rail picks the newest feature in progress.
    console.warn("[context-rail] could not read the saved feature", e);
    return null;
  }
}

/** Remember the feature this session works on. */
export function saveFeatureChoice(sessionId: string, featureId: string): void {
  try {
    localStorage.setItem(FEATURE_KEY_PREFIX + sessionId, featureId);
  } catch (e: unknown) {
    console.warn("[context-rail] could not save the feature", e);
  }
}

/** Forget the feature picked for a session. Called when the session is deleted. */
export function forgetFeatureChoice(sessionId: string): void {
  try {
    localStorage.removeItem(FEATURE_KEY_PREFIX + sessionId);
  } catch (e: unknown) {
    console.warn("[context-rail] could not forget the feature", e);
  }
}

// ── Overflow ─────────────────────────────────────────────────────────────────

/**
 * How many chips fit in the rail, keeping rail order. Chips that do not fit
 * move into the "more" menu, last chip first. `widths` are the chips' own
 * widths, `available` the rail's inner width, `moreWidth` the width of the
 * "more" button (always shown), and `gap` the space between two items.
 */
export function fitChipCount(widths: readonly number[], available: number, moreWidth: number, gap: number): number {
  // A row with no width has not been laid out (it is hidden, or not in a
  // document yet). Measuring it would move every chip into the menu.
  if (available <= 0) return widths.length;
  let used = moreWidth;
  for (let i = 0; i < widths.length; i++) {
    used += widths[i] + gap;
    if (used > available) return i;
  }
  return widths.length;
}

/**
 * How many chips fit, given both widths the "more" button can have. When
 * every chip fits beside the bare "⋯" button, all show. Otherwise the button
 * reads "⋯ N more" and is wider, so the count is taken against that width.
 */
export function fitChipCountWithMore(
  widths: readonly number[],
  available: number,
  bareMore: number,
  wideMore: number,
  gap: number,
): number {
  const all = fitChipCount(widths, available, bareMore, gap);
  return all === widths.length ? all : fitChipCount(widths, available, wideMore, gap);
}

/** The "more" button's label. */
export function moreLabel(hiddenForSpace: number): string {
  return hiddenForSpace > 0 ? `⋯ ${hiddenForSpace} more` : "⋯";
}

// ── Message text ─────────────────────────────────────────────────────────────

/** `current` with `text` added as a new paragraph. */
export function appendToMessage(current: string, text: string): string {
  const head = current.trimEnd();
  return head === "" ? text : `${head}\n\n${text}`;
}

/** Tell the agent to read a context. Names it rather than pasting its pages, to keep the message small. */
export function contextInstruction(name: string, slug: string): string {
  return `Read the "${name}" context (${slug}) with automatic_read_context before you continue.`;
}

/** A short reference to a stored memory. */
export function memoryReference(key: string): string {
  return `Read the project memory "${key}" with automatic_get_memory and take it into account.`;
}

/** Tell the agent to work on a feature, read through the Build plugin's MCP tool. */
export function featureInstruction(feature: { id: string; title: string }): string {
  return `Work on the feature "${feature.title}" (${feature.id}). Read it first with the automatic_get_feature tool.`;
}

/** Ask for a review of the uncommitted changes in the session's folder. */
export function reviewChangesInstruction(inWorktree: boolean): string {
  return inWorktree
    ? "Review the uncommitted changes in this worktree for correctness before we commit."
    : "Review the uncommitted changes in this project for correctness before we commit.";
}

/** The number of log lines "Add log lines" puts in the message. */
export const LOG_LINES_TO_ADD = 50;

/**
 * A dev server's last log lines as a fenced code block. The fence is longer
 * than any backtick run in the log, so a log line cannot close it.
 */
export function logLinesBlock(serverName: string, lines: readonly string[]): string {
  const tail = lines.slice(-LOG_LINES_TO_ADD);
  const longestRun = Math.max(0, ...tail.map((l) => Math.max(0, ...(l.match(/`+/g) ?? []).map((m) => m.length))));
  const fence = "`".repeat(Math.max(3, longestRun + 1));
  return `The dev server "${serverName}" logged this:\n\n${fence}\n${tail.join("\n")}\n${fence}`;
}

/** `text` as a Markdown quote. */
export function quoteText(text: string): string {
  return text
    .trim()
    .split("\n")
    .map((line) => (line === "" ? ">" : `> ${line}`))
    .join("\n");
}

// ── Memory ───────────────────────────────────────────────────────────────────

/** The memory `source` for a memory saved from a session. */
export function memorySource(sessionId: string): string {
  return `agent-session:${sessionId}`;
}

const KEY_WORDS = 6;
const KEY_MAX_LENGTH = 60;
const STOP_WORDS = new Set(["a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "is", "are", "be", "it", "this", "that"]);

/**
 * A hierarchical memory key for `text`: `learnings/` and a slug of its first
 * meaningful words. The user can edit it before saving.
 */
export function suggestMemoryKey(text: string): string {
  const words = text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[^a-z0-9\s-]/g, " ")
    .split(/\s+/)
    .filter((w) => w !== "" && !STOP_WORDS.has(w))
    .slice(0, KEY_WORDS);
  const slug = words.join("-").replace(/-+/g, "-").slice(0, KEY_MAX_LENGTH).replace(/-$/, "");
  return `learnings/${slug === "" ? "note" : slug}`;
}

// ── Sync health ──────────────────────────────────────────────────────────────

/** Notices that need the user. Information-only notices do not show the chip. */
export function attentionNotices(notices: readonly ProjectNotice[]): ProjectNotice[] {
  return notices.filter((n) => n.severity !== "notice");
}

/** The files a drift report says differ from the project. */
export function driftedPaths(report: DriftReport): string[] {
  const paths = report.agents.flatMap((agent) => agent.files.map((f) => f.path));
  for (const c of report.instruction_conflicts ?? []) paths.push(c.filename);
  for (const c of report.custom_conflicts ?? []) paths.push(c.path);
  if (report.gitignore) paths.push(report.gitignore.path);
  return [...new Set(paths)];
}

/** Drift reasons a sync cannot settle: Automatic will not read or write the file. */
const UNSYNCABLE_REASONS: ReadonlySet<string> = new Set(["unreadable", "refused"]);

/**
 * A drift report split by what settles it. A sync rewrites `syncable`
 * files. `needsChoice` files were edited outside Automatic, or Automatic
 * will not touch them, so a sync leaves them as they are and the user
 * decides in the project. A file in both lists shows only in `needsChoice`.
 */
export function splitDrift(report: DriftReport): { syncable: string[]; needsChoice: string[] } {
  const needsChoice = new Set<string>();
  const syncable = new Set<string>();
  const files = report.agents.flatMap((agent) => agent.files);
  if (report.gitignore) files.push(report.gitignore);
  for (const file of files) (UNSYNCABLE_REASONS.has(file.reason) ? needsChoice : syncable).add(file.path);
  for (const c of report.instruction_conflicts ?? []) needsChoice.add(c.filename);
  for (const c of report.custom_conflicts ?? []) needsChoice.add(c.path);
  for (const path of needsChoice) syncable.delete(path);
  return { syncable: [...syncable], needsChoice: [...needsChoice] };
}

/** Up to three names joined with commas, then how many more there are. */
export function listNames(names: readonly string[]): string {
  return names.length <= 3 ? names.join(", ") : `${names.slice(0, 3).join(", ")} and ${names.length - 3} more`;
}

/** One line of title and one of detail for a notice row in the Sync health panel. */
export function noticeSummary(notice: ProjectNotice): { title: string; detail: string } {
  const { source } = notice;
  switch (source.kind) {
    case "missing_directory":
      return { title: uiText("Project folder not found"), detail: source.directory };
    case "check_failure":
      return { title: source.title, detail: source.error };
    case "problem":
      return { title: source.problem.title, detail: source.problem.description };
    case "drift": {
      const paths = driftedPaths(source.report);
      return {
        title: uiText("Agent files differ from the project"),
        detail: paths.length > 0 ? listNames(paths) : uiText("A sync would change the agent files."),
      };
    }
    case "pending_registration":
      return { title: uiText("An agent registered this project"), detail: uiText("Keep it in the project to let agents read it.") };
    case "pending_profiles":
      return { title: uiText("Profiles wait for approval"), detail: listNames(source.names) };
    case "pending_contexts":
      return { title: uiText("Contexts wait for approval"), detail: uiText("Named in .automatic.json, not attached yet: {0}", listNames(source.slugs)) };
    case "pending_project_mcp_servers":
      return { title: uiText("Project MCP servers wait for approval"), detail: listNames(source.names) };
    case "silent_mode":
      return { title: uiText("Silent mode"), detail: uiText("Agent files are kept under .automatic/silent.") };
    case "sync_notes":
      return { title: uiText("Sync notes"), detail: listNames(source.notes) };
    case "writable_folders_target":
      return { title: uiText("Folders need your approval"), detail: uiText("Claude Code's user settings must list some folders.") };
  }
}

/** The note every config change in the rail carries: a session reads its config when it starts. */
export const CONFIG_APPLIES_NOTE =
  "This session read its config when it started. A sync applies when you resume the session or start a new one.";

/** What the Sync health panel says about a sync that left something to do. */
export interface SyncOutcome {
  tone: "warn" | "error";
  text: string;
}

/**
 * What to tell the user after a sync, from the drift check that followed
 * it, or null when the sync settled every drifted file.
 */
export function afterSync(check: { report: DriftReport | null; error: string | null }): SyncOutcome | null {
  if (check.error !== null) {
    return { tone: "error", text: `Synced, but the check afterwards failed: ${check.error}` };
  }
  if (!check.report?.drifted) return null;
  const { syncable, needsChoice } = splitDrift(check.report);
  if (syncable.length > 0) {
    return { tone: "warn", text: `The sync did not change ${listNames(syncable)}. Open the project to see why.` };
  }
  if (needsChoice.length > 0) {
    const verb = needsChoice.length === 1 ? "needs" : "need";
    return { tone: "warn", text: `Synced. ${listNames(needsChoice)} still ${verb} your choice.` };
  }
  return null;
}

/** What the Sync health panel says after a sync while the session still runs on its old config. */
export const SYNC_PENDING_NOTE =
  "The agent files are up to date. This session still uses the config it started with. Stop and resume it, or start a new session, to use the new files.";

// ── Contexts ─────────────────────────────────────────────────────────────────

/** Where an attached context comes from: a project group, a profile, or the project itself. */
export function contextProvenance(project: Project, slug: string): string | null {
  const groups = Object.entries(project.group_context_contributions ?? {})
    .filter(([, slugs]) => slugs.includes(slug))
    .map(([group]) => group)
    .sort();
  if (groups.length > 0) return `from group "${groups[0]}"`;
  for (const [profile, contribution] of Object.entries(project.profile_contributions ?? {})) {
    if ((contribution.contexts ?? []).includes(slug)) return `from profile "${profile}"`;
  }
  return null;
}

// ── Notes, links and files ───────────────────────────────────────────────────

/** One entry of `.automatic/docs.json`, keyed by its name. */
export interface DocEntry {
  key: string;
  path: string;
  summary?: string;
}

/** Split docs the way the project editor's Notes, Links and Files panels do. */
export function classifyDocs(docs: Record<string, { path: string; summary?: string }>): {
  notes: DocEntry[];
  links: DocEntry[];
  files: DocEntry[];
} {
  const entries = Object.entries(docs).map(([key, v]) => ({ key, path: v.path, summary: v.summary }));
  const isLink = (p: string) => p.startsWith("http://") || p.startsWith("https://");
  const isNote = (p: string) => p.startsWith(".automatic/docs/");
  return {
    notes: entries.filter((e) => isNote(e.path)),
    links: entries.filter((e) => isLink(e.path)),
    files: entries.filter((e) => !isLink(e.path) && !isNote(e.path)),
  };
}

/** A doc entry resolved inside the project folder, or the reason it was refused. */
export type ResolvedDocPath =
  | { ok: true; absolute: string; relative: string }
  | { ok: false; reason: string };

/**
 * Resolve a doc entry's path for attaching. `.automatic/docs.json` comes from
 * the project's repository, so it is untrusted: an entry could name
 * `~/.ssh/id_rsa` or `../../etc/passwd` and attach it to an agent message.
 * For display only: it decides whether to offer Attach and what to show.
 * The backend (`agent_session_offer_project_doc`) reads docs.json again,
 * refuses links in any part of the path and anything not a regular file,
 * and is the only place that offers the file. Any `..` part is refused, as
 * the backend refuses it.
 */
export function resolveProjectDocPath(directory: string, path: string): ResolvedDocPath {
  const raw = path.trim();
  if (raw === "") return { ok: false, reason: "The path is empty." };
  if (raw.includes("\0")) return { ok: false, reason: "The path holds a null character." };
  if (raw.startsWith("~")) return { ok: false, reason: "Paths in the home folder are not attached." };
  if (raw.startsWith("/") || raw.startsWith("\\") || /^[A-Za-z]:/.test(raw)) {
    return { ok: false, reason: "Only paths inside the project folder are attached." };
  }
  const parts: string[] = [];
  for (const part of raw.split(/[\\/]+/)) {
    if (part === "" || part === ".") continue;
    if (part === "..") return { ok: false, reason: "The path leads out of the project folder." };
    parts.push(part);
  }
  if (parts.length === 0) return { ok: false, reason: "The path is the project folder itself." };
  const relative = parts.join("/");
  return { ok: true, relative, absolute: `${directory.replace(/[\\/]+$/, "")}/${relative}` };
}

/**
 * The file name of a note entry, when its path is exactly
 * `.automatic/docs/<name>`. Null for anything else, so a crafted entry is
 * never read. The backend checks the name again.
 */
export function noteFileName(directory: string, path: string): string | null {
  const resolved = resolveProjectDocPath(directory, path);
  if (!resolved.ok) return null;
  const parts = resolved.relative.split("/");
  return parts.length === 3 && parts[0] === ".automatic" && parts[1] === "docs" ? parts[2] : null;
}

/** The contexts agents can read now: attached, and not waiting for approval. */
export function attachedContexts(project: Project): string[] {
  const pending = new Set(project.pending_contexts ?? []);
  return (project.contexts ?? []).filter((slug) => !pending.has(slug));
}

// ── Dev servers ──────────────────────────────────────────────────────────────

/** The fields of a dev server status the rail reads. */
export interface ServerHealthInput {
  running: boolean;
  exit_code?: number | null;
  last_error?: string | null;
}

/**
 * A server failed when it exited with an error, or when it still runs under
 * a watch-mode supervisor that reported a crash line.
 */
export function serverFailed(status: ServerHealthInput): boolean {
  if (status.running) return Boolean(status.last_error);
  return status.exit_code !== undefined && status.exit_code !== null && status.exit_code !== 0;
}

/** The colour of the Dev servers chip's dot. */
export type ServersDot = "failed" | "running" | "stopped";

/** The chip's dot: red when any server failed, green when one runs, grey when none runs. */
export function serversDot(statuses: readonly ServerHealthInput[]): ServersDot {
  if (statuses.some(serverFailed)) return "failed";
  return statuses.some((s) => s.running) ? "running" : "stopped";
}

// ── Feature ──────────────────────────────────────────────────────────────────

/** The fields of a Build feature the rail reads. */
export interface FeatureLike {
  id: string;
  state: string;
  updated_at: string;
  archived: boolean;
}

/**
 * The feature the chip shows: the one the user picked for this session, if
 * it still exists, else the most recently updated feature in progress.
 */
export function pickFeature<F extends FeatureLike>(features: readonly F[], savedId: string | null): F | null {
  const live = features.filter((f) => !f.archived);
  const saved = savedId === null ? undefined : live.find((f) => f.id === savedId);
  if (saved) return saved;
  const inProgress = live.filter((f) => f.state === "in_progress");
  if (inProgress.length === 0) return null;
  return inProgress.reduce((newest, f) => (Date.parse(f.updated_at) > Date.parse(newest.updated_at) ? f : newest));
}

/** The Build plugin's feature states, in board order. Mirrors `STATES` in Features.tsx. */
export const FEATURE_STATES: readonly { id: string; label: string }[] = [
  { id: "backlog", get label() { return uiText("Backlog"); } },
  { id: "todo", get label() { return uiText("To Do"); } },
  { id: "in_progress", get label() { return uiText("In Progress"); } },
  { id: "review", get label() { return uiText("Review"); } },
  { id: "complete", get label() { return uiText("Complete"); } },
  { id: "cancelled", get label() { return uiText("Cancelled"); } },
];

/** The label for a feature state id, or the id itself when unknown. */
export function featureStateLabel(state: string): string {
  return FEATURE_STATES.find((s) => s.id === state)?.label ?? state;
}

// ── Loadout ──────────────────────────────────────────────────────────────────

/** What the project gives its agents, counted by kind. */
export interface LoadoutCounts {
  skills: number;
  rules: number;
  subAgents: number;
  hooks: number;
}

/** What the project gives its agents, counted. Rules are counted once each across files. */
export function loadoutCounts(project: Project): LoadoutCounts {
  const rules = new Set(Object.values(project.file_rules ?? {}).flat());
  for (const r of project.custom_rules ?? []) rules.add(r.name);
  return {
    skills: project.skills.length + (project.custom_skills ?? []).length,
    rules: rules.size,
    subAgents: (project.user_agents ?? []).length + (project.custom_agents ?? []).length,
    hooks: (project.hooks ?? []).length,
  };
}

function plural(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** The counts as one line, such as "3 skills · 2 rules · 1 sub-agent · 1 hook". */
export function loadoutLine(c: LoadoutCounts): string {
  return [
    plural(c.skills, "skill", "skills"),
    plural(c.rules, "rule", "rules"),
    plural(c.subAgents, "sub-agent", "sub-agents"),
    plural(c.hooks, "hook", "hooks"),
  ].join(" · ");
}
