/**
 * Orchestrators: agent sessions that work on other sessions. Mirrors
 * `src-tauri/src/orchestrators/` and the commands in
 * `src-tauri/src/commands/orchestrators.rs`. Part of the agents beta
 * (`src/lib/agentSessionsSetting.ts`). See
 * automatic-meta/general/plans/orchestrators/plan.md.
 */
import { invoke } from "@tauri-apps/api/core";
import type { AgentId, FolderTrust, PermissionMode, SessionSummary } from "./agentSessions";

/** The window event sent when an orchestrator's state changes. Its payload is the orchestrator id. */
export const ORCHESTRATOR_CHANGED_EVENT = "orchestrator-changed";

/** Where an orchestrator may act. */
export type OrchestratorScope =
  | { kind: "project"; key: string }
  | { kind: "group"; name: string }
  | { kind: "many"; projects: string[]; groups: string[] };

/** The playbook an orchestrator started from. */
export type OrchestratorPreset = "triage" | "dispatcher" | "reviewer" | "mergeQueue" | "custom";

export interface OrchestratorPolicy {
  /** `maxWeeklyPlanPercent`: starts stop once the plan's weekly limit is this used. Null: no such limit. */
  limits: {
    /** Workers it started that may work at once. Idle workers do not count. */
    maxLiveWorkers: number;
    maxWeeklyPlanPercent?: number | null;
    /** Messages it may send other orchestrators in any hour. At least 1. */
    maxMessagesPerHour: number;
    /**
     * Minutes a session it started may sit idle with no finished work before
     * Automatic wakes it about the stall. 1 to {@link STALL_MINUTES_MAX}.
     */
    stallMinutes: number;
  };
  startSession: { allow: boolean; projects: string[] };
  /** Answer questions: in its own sessions, and with `actOnUserSessions` in the user's. */
  answerQuestion: { allow: boolean };
  /** Send messages to the sessions it started. */
  sendMessage: { allow: boolean };
  /** Answer the open question of sessions it did not start. Nothing else. */
  actOnUserSessions: { allow: boolean };
  /** The mode its sessions start in. Never "allowAll". */
  workerPermissionMode: PermissionMode;
  /** Merge approved, checked work into these branches. */
  merge: { allow: boolean; targets: string[] };
  /** Other orchestrators, by id, that may review, check, merge, hold or archive this one's sessions. */
  handOffTo: string[];
  /** Other orchestrators, by id, it may send messages to. A message is data for the recipient and grants it nothing. */
  messageOrchestrators: string[];
  /** Run checks without asking the user first. Off by default. */
  runChecksWithoutApproval: { allow: boolean };
  /** Let sessions run in the project's main checkout instead of a worktree. Off by default. */
  workersInMainCheckout: { allow: boolean };
}

/** What the user chooses when creating or editing an orchestrator. */
export interface OrchestratorDraft {
  name: string;
  scope: OrchestratorScope;
  playbook: string;
  preset: OrchestratorPreset;
  agent: AgentId;
  /** The plan of `agent` each run uses, and its workers of the same agent. Missing or null: the Default plan. */
  plan?: string | null;
  model: string | null;
  effort: string | null;
  policy: OrchestratorPolicy;
  /** Library MCP servers each run gets, such as a task manager's. */
  mcpServers: string[];
  /** Wake every this many minutes, or null for no schedule. Set one of the two schedule fields, not both. */
  scheduleMinutes: number | null;
  /** Wake once a month on this day, 1 to 31, or null. Set instead of `scheduleMinutes`. */
  scheduleMonthlyDay?: number | null;
  /** The shell command that checks a project's work, by project key. */
  checkCommands: Record<string, string>;
}

/** A saved orchestrator. */
export interface Orchestrator extends OrchestratorDraft {
  id: string;
  paused: boolean;
  /** RFC 3339: when the user paused it. Null while it runs, and missing for a pause saved before the time was kept. */
  pausedAt?: string | null;
  createdAt: string;
}

/** One orchestrator for the pinned list and its view. */
export interface OrchestratorSummary extends Orchestrator {
  /** The project keys in scope. */
  projects: string[];
  /** The project's or group's name. */
  scopeName: string;
  workers: { working: number; waiting: number; question: number; held: number };
  /** Items waiting on the user, plus one when the live run asks the user. */
  needsYou: number;
  /** The items waiting on the user. */
  approvals: Approval[];
  /** The live run, if any. */
  run: SessionSummary | null;
}

export type WorkStage = "working" | "waiting" | "question" | "ended" | "review" | "mergeQueue" | "done";

export interface WorkItem {
  sessionId: string;
  project: string;
  externalRef: string | null;
  title: string;
  stage: WorkStage;
  startedAt: string;
  updatedAt: string;
}

/**
 * What a worker is doing now, as the Work list shows it. Mirrors
 * `WorkStatus` in src-tauri/src/orchestrators/work_list.rs.
 */
export type WorkStatus =
  | "working"
  | "approval"
  | "question"
  | "background"
  | "heldByPause"
  | "heldByOrchestrator"
  | "heldByUser"
  | "idle"
  | "review"
  | "mergeQueue"
  | "done"
  | "ended";

/** One worker in the Work list: built from live worker state, with the ledger's title and reference. */
export interface WorkRow {
  sessionId: string;
  project: string;
  externalRef: string | null;
  title: string;
  status: WorkStatus;
  /** RFC 3339: the worker's last activity. */
  since: string;
  /** For a review worker: the session whose work it reviews. */
  reviews: string | null;
  /** For a worker held by another orchestrator: that orchestrator's id, and its name if it still exists. */
  heldBy?: string | null;
  heldByName?: string | null;
}

export interface Approval {
  key: string;
  summary: string;
  detail: string | null;
  sessionId: string | null;
  since: string;
  updatedAt: string;
  /** Something the user can approve, such as a check run. */
  action?: { kind: "runChecks"; sessionId: string } | null;
  /** The choices the user picks from, when the question has a fixed set. Missing for open questions. */
  options?: string[];
}

export interface Decision {
  at: string;
  tool: string;
  target: string | null;
  reason: string;
  outcome: string;
}

/** Who wrote a note: a run of the orchestrator, or the user. */
export type NoteAuthor = "orchestrator" | "user";

/** An earlier text of a note, kept so the reader can see how it changed. */
export interface NoteVersion {
  text: string;
  /** RFC 3339: when this text was set. */
  at: string;
  by: NoteAuthor;
  reason?: string | null;
}

/** A fact kept in the ledger under a key. */
export interface Note {
  text: string;
  /** RFC 3339: when the text was set. */
  at: string;
  by: NoteAuthor;
  /** Why the text was set, when the writer gave a reason. */
  reason?: string | null;
  /** Earlier texts, newest first. Missing when the note never changed. */
  history?: NoteVersion[];
}

/** An orchestrator's state, written by Automatic. */
export interface Ledger {
  work: WorkItem[];
  approvals: Approval[];
  /** Oldest first. */
  decisions: Decision[];
  /** By key. */
  notes: Record<string, Note>;
}

export interface PresetDefaults {
  playbook: string;
  policy: OrchestratorPolicy;
}

/** Every orchestrator. An empty list when the backend returns nothing. */
export async function listOrchestrators(): Promise<OrchestratorSummary[]> {
  return (await invoke<OrchestratorSummary[] | undefined>("orchestrator_list")) ?? [];
}

export function presetDefaults(preset: OrchestratorPreset): Promise<PresetDefaults> {
  return invoke<PresetDefaults>("orchestrator_preset", { preset });
}

export function createOrchestrator(draft: OrchestratorDraft): Promise<Orchestrator> {
  return invoke<Orchestrator>("orchestrator_create", { draft });
}

export function updateOrchestrator(id: string, draft: OrchestratorDraft): Promise<Orchestrator> {
  return invoke<Orchestrator>("orchestrator_update", { id, draft });
}

export function deleteOrchestrator(id: string): Promise<void> {
  return invoke<void>("orchestrator_delete", { id });
}

/** Pause: end the run, start no new one, and hold the workers it started. */
export function pauseOrchestrator(id: string): Promise<Orchestrator> {
  return invoke<Orchestrator>("orchestrator_pause", { id });
}

/** Resume a paused orchestrator and release the workers Pause held. */
export function resumeOrchestrator(id: string): Promise<Orchestrator> {
  return invoke<Orchestrator>("orchestrator_resume", { id });
}

/** Send the orchestrator a message. It wakes at once. */
export function sendOrchestratorMessage(id: string, text: string): Promise<void> {
  return invoke<void>("orchestrator_send_message", { id, text });
}

/** Start a run now, as the Run button asks. Refused while paused. */
export function runOrchestrator(id: string): Promise<void> {
  return invoke<void>("orchestrator_run_now", { id });
}

/**
 * Answer a waiting item with one of its options. The backend checks that the
 * item waits and the option is one of its own, then passes the pick to the
 * orchestrator as an answer. It wakes at once.
 */
export function answerItem(id: string, key: string, option: string): Promise<void> {
  return invoke<void>("orchestrator_answer_item", { id, key, option });
}

export async function loadLedger(id: string): Promise<Ledger> {
  const ledger = await invoke<Ledger | undefined>("orchestrator_ledger", { id });
  return ledger ?? { work: [], approvals: [], decisions: [], notes: {} };
}

/**
 * The orchestrator's Work list: every worker it started that is not
 * archived, with what it is doing now. An empty list when the backend
 * returns nothing.
 */
export async function loadWork(id: string): Promise<WorkRow[]> {
  return (await invoke<WorkRow[] | undefined>("orchestrator_work", { id })) ?? [];
}

/**
 * The header's line for a paused orchestrator: who paused it and since
 * when, such as "Paused by you since 14 Dec, 09:00". A pause saved before
 * the time was kept reads "Paused by you".
 */
export function pausedText(pausedAt: string | null | undefined): string {
  const at = pausedAt ? new Date(pausedAt) : null;
  if (at === null || Number.isNaN(at.getTime())) return "Paused by you";
  const when = at.toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  return `Paused by you since ${when}`;
}

/** Do what a Needs you item asks the user to approve, such as a check run. Returns what happened. */
export function approveItem(id: string, key: string): Promise<string> {
  return invoke<string>("orchestrator_approve", { id, key });
}

/** Remove an item from the orchestrator's Needs you list. */
export function dismissApproval(id: string, key: string): Promise<void> {
  return invoke<void>("orchestrator_dismiss", { id, key });
}

/** Set note `key` to `text`, as the user. The text it replaces stays in the note's history. */
export function setOrchestratorNote(id: string, key: string, text: string): Promise<void> {
  return invoke<void>("orchestrator_set_note", { id, key, text });
}

/** Remove note `key`, as the user. */
export function removeOrchestratorNote(id: string, key: string): Promise<void> {
  return invoke<void>("orchestrator_remove_note", { id, key });
}

/** The pinned row's one line, such as "3 working, 1 needs you". */
export function orchestratorSummaryLine(o: OrchestratorSummary): string {
  if (o.paused) return "Paused";
  const parts: string[] = [];
  if (o.workers.working > 0) parts.push(`${o.workers.working} working`);
  if (o.workers.question > 0) parts.push(`${o.workers.question} asking`);
  if (o.needsYou > 0) parts.push(`${o.needsYou} needs you`);
  if (o.workers.held > 0) parts.push(`${o.workers.held} on hold`);
  if (parts.length > 0) return parts.join(", ");
  return o.run ? "Thinking" : "Watching";
}

/** The schedule fields of an orchestrator, as an indicator reads them. */
export type ScheduleFields = Pick<OrchestratorDraft, "scheduleMinutes"> & Partial<Pick<OrchestratorDraft, "scheduleMonthlyDay">>;

/**
 * The words for an orchestrator's schedule, for its indicator's label and
 * tooltip, such as "Wakes every 30 min" or "Wakes on the 19th of each month".
 * Null: no schedule. A paused orchestrator keeps its schedule but does not
 * wake until the user resumes it, so the label says so.
 */
export function scheduleLabel(schedule: ScheduleFields, paused: boolean): string | null {
  const when = scheduleWhen(schedule);
  if (when === null) return null;
  return paused ? `${when} when resumed` : when;
}

function scheduleWhen(schedule: ScheduleFields): string | null {
  if (schedule.scheduleMonthlyDay != null) return `Wakes on the ${ordinalDay(schedule.scheduleMonthlyDay)} of each month`;
  if (schedule.scheduleMinutes === null) return null;
  if (schedule.scheduleMinutes === HOUR_MINUTES) return "Wakes every hour";
  if (schedule.scheduleMinutes === WEEK_MINUTES) return "Wakes every week";
  return `Wakes every ${schedule.scheduleMinutes} min`;
}

/**
 * The orchestrators a session list shows: those whose scope holds the open
 * project, those that share a project with `scope` (a group view), or all.
 */
export function orchestratorsForView(
  list: OrchestratorSummary[],
  project: string | null,
  scope: ReadonlySet<string> | null,
): OrchestratorSummary[] {
  if (project !== null) return list.filter((o) => o.projects.includes(project));
  if (scope !== null) return list.filter((o) => o.projects.some((p) => scope.has(p)));
  return list;
}

/** The longest orchestrator name. The backend refuses longer ones. */
export const ORCHESTRATOR_NAME_MAX = 80;

/** The longest stall limit, in minutes: one day. Mirrors `MAX_STALL_MINUTES`. */
export const STALL_MINUTES_MAX = 1440;

/** The longest minute schedule, in minutes: one week. Mirrors `MAX_SCHEDULE`. */
export const SCHEDULE_MINUTES_MAX = 10080;

/** The longest "every N minutes" the form offers: one day. Hour, week and month are presets. */
export const SCHEDULE_MINUTES_FORM_MAX = 1440;

/** How often a schedule wakes, as the form picks it. */
export type ScheduleUnit = "minutes" | "hour" | "week" | "month";

/** A schedule as the form holds it. The form holds `null` for no schedule. */
export interface ScheduleForm {
  unit: ScheduleUnit;
  /** Minutes between wakes. Used when `unit` is "minutes". */
  minutes: number;
  /** The day of the month, 1 to 31. Used when `unit` is "month". */
  monthlyDay: number;
}

const HOUR_MINUTES = 60;
const WEEK_MINUTES = 10080;
/** The count a new "every N minutes" schedule starts from. */
const DEFAULT_MINUTES = 30;

/**
 * The form's schedule for a saved or new orchestrator. `today` is the day of
 * the month, used for a schedule that has no day of its own.
 */
export function scheduleFormOf(
  saved: Pick<OrchestratorDraft, "scheduleMinutes" | "scheduleMonthlyDay">,
  today: number,
): ScheduleForm | null {
  if (saved.scheduleMonthlyDay != null) {
    return { unit: "month", minutes: DEFAULT_MINUTES, monthlyDay: saved.scheduleMonthlyDay };
  }
  if (saved.scheduleMinutes == null) return null;
  if (saved.scheduleMinutes === HOUR_MINUTES) return { unit: "hour", minutes: DEFAULT_MINUTES, monthlyDay: today };
  if (saved.scheduleMinutes === WEEK_MINUTES) return { unit: "week", minutes: DEFAULT_MINUTES, monthlyDay: today };
  return { unit: "minutes", minutes: saved.scheduleMinutes, monthlyDay: today };
}

/** The schedule fields the draft sends for the form's schedule. `null` sends no schedule. */
export function scheduleDraftFields(
  schedule: ScheduleForm | null,
): Pick<OrchestratorDraft, "scheduleMinutes" | "scheduleMonthlyDay"> {
  if (schedule === null) return { scheduleMinutes: null, scheduleMonthlyDay: null };
  switch (schedule.unit) {
    case "minutes":
      return { scheduleMinutes: schedule.minutes, scheduleMonthlyDay: null };
    case "hour":
      return { scheduleMinutes: HOUR_MINUTES, scheduleMonthlyDay: null };
    case "week":
      return { scheduleMinutes: WEEK_MINUTES, scheduleMonthlyDay: null };
    case "month":
      return { scheduleMinutes: null, scheduleMonthlyDay: schedule.monthlyDay };
  }
}

/** A day of the month with its suffix, such as "1st", "12th" or "23rd". */
export function ordinalDay(day: number): string {
  const teens = day % 100 >= 11 && day % 100 <= 13;
  if (teens) return `${day}th`;
  switch (day % 10) {
    case 1:
      return `${day}st`;
    case 2:
      return `${day}nd`;
    case 3:
      return `${day}rd`;
    default:
      return `${day}th`;
  }
}

/** The names of the user's project groups, for the scope picker. */
export async function listGroupNames(): Promise<string[]> {
  return (await invoke<string[] | undefined>("list_groups")) ?? [];
}

/** The MCP servers a new orchestrator for `scope` starts with. */
export async function scopeMcpServers(scope: OrchestratorScope): Promise<string[]> {
  return (await invoke<string[] | undefined>("orchestrator_scope_mcp_servers", { scope })) ?? [];
}

/** The library's MCP server names, for the picker. */
export async function listLibraryMcpServers(): Promise<string[]> {
  return (await invoke<string[] | undefined>("list_mcp_server_configs")) ?? [];
}

/**
 * Tell the backend which session the user has open in a focused window, or
 * none. An orchestrator does not answer or message that session.
 */
export function setFocusedSession(sessionId: string | null): Promise<void> {
  return invoke<void>("orchestrator_set_focused_session", { sessionId });
}

/**
 * What approving an item's action does, in Automatic's words, from the
 * action itself. The item's own text may come from elsewhere, so the
 * Approve button never relies on it.
 */
export function actionText(action: NonNullable<Approval["action"]>): string {
  switch (action.kind) {
    case "runChecks":
      return "Approve to run the project's check command in this session's worktree.";
  }
}

/** Plain words for each policy rule a refusal can name. */
const RULE_WORDS: Record<string, string> = {
  "start_session.allow": "it may not start sessions",
  "start_session.projects": "it may not start sessions in that project",
  "limits.max_live_workers": "too many of its sessions are working",
  // Retired. Kept so refusals already in activity logs still read plainly.
  "limits.max_starts_per_hour": "it started too many sessions this hour",
  "limits.max_weekly_plan_percent": "the plan's weekly limit is nearly used",
  "answer_question.allow": "it may not answer questions",
  "send_message.allow": "it may not send messages",
  "act_on_user_sessions": "that session is yours",
  "act_on_user_sessions.allow": "it may not act on your sessions",
  "session.permission_mode": "that session runs in Allow all",
  hand_off_to: "another orchestrator owns that session",
  "merge.allow": "merging is not allowed",
  "merge.targets": "it may not merge into that branch",
  "merge.when.review": "the work has no approved review",
  "merge.when.checks": "checks have not passed",
  "merge.when.conflicts": "the work conflicts with its target",
  "workers_in_main_checkout.allow": "sessions must start in a worktree",
  "ledger.work": "its work list is full",
  message_orchestrators: "it may not message that orchestrator",
  "recipient.exists": "that orchestrator no longer exists",
  "recipient.paused": "that orchestrator is paused",
  "limits.max_messages_per_hour": "it sent too many messages this hour",
};

/**
 * An outcome or error in plain words: a rule path becomes a phrase, and
 * commit hashes and file paths are left out.
 */
export function plainText(text: string): string {
  // Format characters (bidi overrides, zero-width marks) are dropped, and
  // line breaks and other control characters become spaces, so stored text
  // cannot pass for other text or start a line of its own.
  const shown = text.replace(/\p{Cf}/gu, "").replace(/[\p{Cc}\p{Zl}\p{Zp}]/gu, " ");
  // The rule alone, or the rule and its full message: "refused by <rule>: <message>".
  const refused = /^refused by ([^\s:]+)(?::\s.*)?$/.exec(shown.trim());
  if (refused) return `Refused: ${RULE_WORDS[refused[1]] ?? "a rule stopped it"}`;
  return shown
    .replace(/Refused by policy rule `([^`]+)`:/g, (_, rule: string) => `Refused (${RULE_WORDS[rule] ?? "a rule stopped it"}):`)
    .replace(/\b[0-9a-f]{7,64}\b/g, "")
    .replace(/(^|\s)(\/[^\s]+)+/g, "$1")
    .replace(/\s{2,}/g, " ")
    .trim();
}

/** A project in an orchestrator's scope. */
export interface ScopeProject {
  key: string;
  name: string;
  /** When the project folder is not a git repository: the repositories inside it. Missing otherwise. */
  repositories?: string[];
}

/** The projects in `scope`, for the per-project check commands. */
export async function scopeProjects(scope: OrchestratorScope): Promise<ScopeProject[]> {
  return (await invoke<ScopeProject[] | undefined>("orchestrator_scope_projects", { scope })) ?? [];
}

/**
 * A project in an orchestrator's scope whose folder is not trusted, so no
 * worker starts there. `ignored` means the user left it untrusted for this
 * orchestrator, so the orchestrator does not ask about it again.
 */
export interface UntrustedProject {
  key: string;
  name: string;
  ignored: boolean;
  trust: FolderTrust;
}

/** A project that was not trusted, and why. */
export interface TrustFailure {
  project: string;
  error: string;
}

/**
 * The projects in orchestrator `id`'s scope whose folders are not trusted,
 * with what each folder's settings do. Ignored projects are included, with
 * `ignored` set.
 */
export async function untrustedProjects(id: string): Promise<UntrustedProject[]> {
  return (await invoke<UntrustedProject[] | undefined>("orchestrator_untrusted_projects", { id })) ?? [];
}

/**
 * Ignore the folders of `keys` for orchestrator `id`, or stop ignoring them
 * with `ignored` false. Only this orchestrator changes, not the trust store.
 * Rejects when a key is not in its scope, and then nothing changes.
 */
export async function ignoreScopeProjects(id: string, keys: string[], ignored: boolean): Promise<void> {
  await invoke<void>("orchestrator_ignore_projects", { id, projects: keys, ignored });
}

/**
 * Trust the folders of `projects`, each with the fingerprint the user
 * reviewed. Only projects in orchestrator `id`'s scope are trusted. Returns
 * the ones that were not, and why.
 */
export async function trustScopeProjects(id: string, projects: UntrustedProject[]): Promise<TrustFailure[]> {
  const requests = projects.map((p) => ({ project: p.key, fingerprint: p.trust.fingerprint }));
  return (await invoke<TrustFailure[] | undefined>("orchestrator_trust_projects", { id, projects: requests })) ?? [];
}

/** The notice for untrusted projects in scope, such as "Workers cannot start in 2 projects until you trust their folders." */
export function untrustedNotice(count: number): string {
  return count === 1
    ? "Workers cannot start in 1 project until you trust its folder."
    : `Workers cannot start in ${count} projects until you trust their folders.`;
}

/** The trust button's label: "Trust all" when every listed project is chosen, else how many. */
export function trustButtonLabel(chosen: number, listed: number): string {
  if (chosen === listed) return "Trust all";
  return chosen === 1 ? "Trust 1 project" : `Trust ${chosen} projects`;
}

/** The quiet line for ignored folders, such as "2 ignored folders". */
export function ignoredFoldersText(count: number): string {
  return count === 1 ? "1 ignored folder" : `${count} ignored folders`;
}
