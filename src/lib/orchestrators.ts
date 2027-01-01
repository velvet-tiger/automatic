/**
 * Orchestrators: agent sessions that work on other sessions. Mirrors
 * `src-tauri/src/orchestrators/` and the commands in
 * `src-tauri/src/commands/orchestrators.rs`. Part of the agents beta
 * (`src/lib/agentSessionsSetting.ts`). See
 * automatic-meta/general/plans/orchestrators/plan.md.
 */
import { invoke } from "@tauri-apps/api/core";
import { shownFolder } from "./agentSessions";
import type { AgentId, FolderTrust, PermissionMode, SessionSummary } from "./agentSessions";

/** The window event sent when an orchestrator's state changes. Its payload is the orchestrator id. */
export const ORCHESTRATOR_CHANGED_EVENT = "orchestrator-changed";

/** Where an orchestrator may act. */
export type OrchestratorScope =
  | { kind: "project"; key: string }
  | { kind: "group"; name: string }
  | { kind: "many"; projects: string[]; groups: string[] };

/** The playbook an orchestrator started from. */
export type OrchestratorPreset = "triage" | "dispatcher" | "reviewer" | "mergeQueue" | "testManager" | "custom";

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
  /** Send messages, to sessions it did not start only with `actOnUserSessions`. */
  sendMessage: { allow: boolean };
  /**
   * Hear the events of sessions it did not start and was not handed, raise
   * them with the user, answer their open question and, with `sendMessage`,
   * message them. It never holds, archives or merges them. Off, it can
   * still list and read them.
   */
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
  /** Wake every this many minutes, or null. Set at most one of minutes, weekday and monthly day. */
  scheduleMinutes: number | null;
  /** Wake once a month on this day, 1 to 31, or null. */
  scheduleMonthlyDay?: number | null;
  /** Wake once a week on this weekday, 0 (Monday) to 6 (Sunday), or null. */
  scheduleWeekday?: number | null;
  /**
   * The local time a daily, weekly or monthly schedule wakes at, in minutes
   * after midnight, or null. Alone it means every day at this time. Never
   * set with `scheduleMinutes`.
   */
  scheduleTime?: number | null;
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
  | "pausedByUser"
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
  /** What picking an option means, by option. An option with no explanation has no entry. */
  optionNotes?: Record<string, string>;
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

/**
 * The pinned row's one line, such as "3 working, 1 needs you".
 * `needsYouShown`: the row already shows that count, so the line leaves it
 * out. The line is then empty when it has nothing else to say.
 */
export function orchestratorSummaryLine(o: OrchestratorSummary, needsYouShown = false): string {
  if (o.paused) return "Paused";
  const parts: string[] = [];
  if (o.workers.working > 0) parts.push(`${o.workers.working} working`);
  if (o.workers.question > 0) parts.push(`${o.workers.question} asking`);
  if (o.needsYou > 0 && !needsYouShown) parts.push(`${o.needsYou} needs you`);
  if (o.workers.held > 0) parts.push(`${o.workers.held} on hold`);
  if (parts.length > 0 || (o.needsYou > 0 && needsYouShown)) return parts.join(", ");
  return o.run ? "Thinking" : "Watching";
}

/** The schedule fields of an orchestrator, as an indicator reads them. */
export type ScheduleFields = Pick<OrchestratorDraft, "scheduleMinutes"> &
  Partial<Pick<OrchestratorDraft, "scheduleMonthlyDay" | "scheduleWeekday" | "scheduleTime">>;

/**
 * The words for an orchestrator's schedule, for its indicator's label and
 * tooltip, such as "Wakes every 30 min" or "Wakes every Monday at 09:00".
 * Null: no schedule. A paused orchestrator keeps its schedule but does not
 * wake until the user resumes it, so the label says so.
 */
export function scheduleLabel(schedule: ScheduleFields, paused: boolean): string | null {
  const when = scheduleWhen(schedule);
  if (when === null) return null;
  return paused ? `${when} when resumed` : when;
}

function scheduleWhen(schedule: ScheduleFields): string | null {
  const at = schedule.scheduleTime != null ? ` at ${timeOfDay(schedule.scheduleTime)}` : "";
  if (schedule.scheduleMonthlyDay != null) return `Wakes on the ${ordinalDay(schedule.scheduleMonthlyDay)} of each month${at}`;
  if (schedule.scheduleWeekday != null) return `Wakes every ${WEEKDAYS[schedule.scheduleWeekday] ?? "week"}${at}`;
  if (schedule.scheduleTime != null) return `Wakes every day${at}`;
  if (schedule.scheduleMinutes === null) return null;
  if (schedule.scheduleMinutes === HOUR_MINUTES) return "Wakes every hour";
  if (schedule.scheduleMinutes === DAY_MINUTES) return "Wakes every day";
  if (schedule.scheduleMinutes === WEEK_MINUTES) return "Wakes every week";
  return `Wakes every ${schedule.scheduleMinutes} min`;
}

/** Weekday names by the backend's number: 0 is Monday. */
export const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"] as const;

/** Minutes after midnight as a 24-hour "HH:MM" time, such as "09:05". */
export function timeOfDay(minutes: number): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`;
}

/** An "HH:MM" time as minutes after midnight. Null for an empty or malformed time. */
export function minutesOfTime(time: string): number | null {
  const match = /^(\d{2}):(\d{2})$/.exec(time);
  if (match === null) return null;
  const hours = Number(match[1]);
  const minutes = Number(match[2]);
  if (hours > 23 || minutes > 59) return null;
  return hours * 60 + minutes;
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

/** The longest "every N minutes" the form offers: one day. Hour, day, week and month are presets. */
export const SCHEDULE_MINUTES_FORM_MAX = 1440;

/** How often a schedule wakes, as the form picks it. */
export type ScheduleUnit = "minutes" | "hour" | "day" | "week" | "month";

/** A schedule as the form holds it. The form holds `null` for no schedule. */
export interface ScheduleForm {
  unit: ScheduleUnit;
  /** Minutes between wakes. Used when `unit` is "minutes". */
  minutes: number;
  /** The day of the month, 1 to 31. Used when `unit` is "month". */
  monthlyDay: number;
  /** The weekday, 0 (Monday) to 6 (Sunday). Used when `unit` is "week". */
  weekday: number;
  /** The local time to wake at, "HH:MM", or "" for none. Used for day, week and month. */
  time: string;
}

/** The units that take a time of day. */
export function scheduleUnitTakesTime(unit: ScheduleUnit): boolean {
  return unit === "day" || unit === "week" || unit === "month";
}

const HOUR_MINUTES = 60;
const DAY_MINUTES = 1440;
const WEEK_MINUTES = 10080;
/** The count a new "every N minutes" schedule starts from. */
const DEFAULT_MINUTES = 30;

/** The day of the month and the weekday (0 is Monday) of `date`. */
export function calendarDayOf(date: Date): { monthlyDay: number; weekday: number } {
  return { monthlyDay: date.getDate(), weekday: (date.getDay() + 6) % 7 };
}

/**
 * The form's schedule for a saved orchestrator. `today` fills the day of
 * the month and the weekday a schedule has none of. A schedule saved as
 * "every week" before weekdays existed reads as a week on today's weekday.
 */
export function scheduleFormOf(
  saved: Pick<OrchestratorDraft, "scheduleMinutes" | "scheduleMonthlyDay" | "scheduleWeekday" | "scheduleTime">,
  today: Date,
): ScheduleForm | null {
  const base = { minutes: DEFAULT_MINUTES, ...calendarDayOf(today), time: saved.scheduleTime != null ? timeOfDay(saved.scheduleTime) : "" };
  if (saved.scheduleMonthlyDay != null) return { ...base, unit: "month", monthlyDay: saved.scheduleMonthlyDay };
  if (saved.scheduleWeekday != null) return { ...base, unit: "week", weekday: saved.scheduleWeekday };
  if (saved.scheduleTime != null) return { ...base, unit: "day" };
  if (saved.scheduleMinutes == null) return null;
  if (saved.scheduleMinutes === HOUR_MINUTES) return { ...base, unit: "hour" };
  if (saved.scheduleMinutes === DAY_MINUTES) return { ...base, unit: "day" };
  if (saved.scheduleMinutes === WEEK_MINUTES) return { ...base, unit: "week" };
  return { ...base, unit: "minutes", minutes: saved.scheduleMinutes };
}

type ScheduleDraft = Required<Pick<OrchestratorDraft, "scheduleMinutes" | "scheduleMonthlyDay" | "scheduleWeekday" | "scheduleTime">>;

/**
 * The schedule fields the draft sends for the form's schedule. `null` sends
 * no schedule. A day with no time wakes every 24 hours; with a time it wakes
 * at that time each day.
 */
export function scheduleDraftFields(schedule: ScheduleForm | null): ScheduleDraft {
  const none: ScheduleDraft = { scheduleMinutes: null, scheduleMonthlyDay: null, scheduleWeekday: null, scheduleTime: null };
  if (schedule === null) return none;
  const scheduleTime = scheduleUnitTakesTime(schedule.unit) ? minutesOfTime(schedule.time) : null;
  switch (schedule.unit) {
    case "minutes":
      return { ...none, scheduleMinutes: schedule.minutes };
    case "hour":
      return { ...none, scheduleMinutes: HOUR_MINUTES };
    case "day":
      return scheduleTime === null ? { ...none, scheduleMinutes: DAY_MINUTES } : { ...none, scheduleTime };
    case "week":
      return { ...none, scheduleWeekday: schedule.weekday, scheduleTime };
    case "month":
      return { ...none, scheduleMonthlyDay: schedule.monthlyDay, scheduleTime };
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
 * none. An orchestrator does not answer that session's questions.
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
  "act_on_user_sessions": "it did not start that session",
  "act_on_user_sessions.allow": "it may not act on sessions it did not start",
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
 * with what each folder's settings and git do. Ignored projects are included, with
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
 * Trust the folders of `projects` for sessions and git actions, each as the
 * user reviewed it. Only projects in orchestrator `id`'s scope are trusted. Returns
 * the ones that were not, and why.
 */
export async function trustScopeProjects(id: string, projects: UntrustedProject[]): Promise<TrustFailure[]> {
  const requests = projects.map((p) => ({ project: p.key, shown: shownFolder(p.trust) }));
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
