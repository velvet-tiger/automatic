/**
 * Agent sessions: run the user's installed Claude Code, Codex or Cursor CLI
 * inside Automatic. Mirrors `src-tauri/src/agent_sessions/events.rs` and the
 * commands in `src-tauri/src/commands/agent_sessions.rs`.
 *
 * Shown only when the user ticks Settings > Workspace > Enable agents
 * (`src/lib/agentSessionsSetting.ts`), a beta. See
 * automatic-meta/general/plans/harness/exploration.md.
 */
import { invoke } from "@tauri-apps/api/core";
import type { NextStepState } from "../pages/utilities/agent-sessions/nextStep";
import { shortHash } from "../pages/workspace/projects/git/logic";
import type { GitTrustScan } from "./gitTrust";
import type { OrchestratorSummary } from "./orchestrators";
import { queuePlaceLabel } from "./queues";

// ── Backend shapes ───────────────────────────────────────────────────────────

/** The event name every session event arrives on. */
export const AGENT_SESSION_EVENT = "agent-session-event";

/**
 * The event that says the saved session list changed without a session event,
 * such as a session a check archived. The payload is empty.
 */
export const SESSIONS_CHANGED_EVENT = "agent-sessions-changed";

/** Session events after which a session list should be read again. */
export const LIST_CHANGING_EVENTS: ReadonlySet<string> = new Set([
  "started",
  "userPrompt",
  "exited",
  "resumedAfterRestart",
  "resumed",
  "renamed",
  "autoNamed",
  // The list groups by the work state and the complete mark, so a change to either moves a session.
  "workStateChanged",
  "completeMarked",
  // The list carries the task a session is linked to.
  "taskLinkChanged",
  // What an idle session waits for decides its group.
  "waitChanged",
  // An orchestrator may not message a session in Allow all, so the mode can end a wait.
  "modeChanged",
  // Archiving or unarchiving moves a session in or out of Archived.
  "archiveChanged",
  // The repositories a session works on come from its record.
  "repositoriesAdded",
  // These change what a running session is doing, which the list groups by.
  "turnStarted",
  "turnEnded",
  "permissionRequested",
  "questionAsked",
  "permissionResolved",
  "sessionRequested",
  "sessionRequestClosed",
  "moveRequested",
  "moveDeclined",
  "workTypeRequested",
  "workTypeDeclined",
  "serverStartRequested",
  "serverStartClosed",
  // The list groups by project.
  "projectMoved",
  // A session that waits with open background tasks says so in the list.
  "backgroundTasksChanged",
  // A retry that waits is work, so Pause shows for it.
  "retryScheduled",
  "retryCancelled",
]);

export type AgentId = "claude" | "codex" | "cursor";

/**
 * Whether each agent takes a message while a turn runs. The message joins
 * the running turn. The backend refuses one the agent cannot take yet.
 * Cursor stops the running turn for a new message instead, so the GUI
 * holds a message sent mid-turn until the turn ends, unless the user
 * sends it now (see {@link QueuedMessage}).
 */
export const STEERS_MID_TURN: Record<AgentId, boolean> = { claude: true, codex: true, cursor: false };

/**
 * A message the user sent while a turn ran, to an agent that does not take
 * one mid-turn. The GUI sends it when the turn ends, or at once when the
 * user chooses Send now, which stops the turn.
 */
export interface QueuedMessage {
  text: string;
  /** Absolute paths of the attached files. */
  attachments: string[];
}

/** Whether a message sent now waits for the turn to end, rather than going to the agent. */
export function holdsMessage(agent: AgentId, turnRunning: boolean): boolean {
  return turnRunning && !STEERS_MID_TURN[agent];
}

/**
 * `queued` with another message added: the texts joined by a blank line and
 * the attachments combined, so one message goes when the turn ends.
 */
export function queueMessage(queued: QueuedMessage | null, text: string, attachments: readonly string[]): QueuedMessage {
  if (queued === null) return { text, attachments: [...attachments] };
  const joined = [queued.text, text].filter((t) => t !== "").join("\n\n");
  const files = [...queued.attachments, ...attachments.filter((a) => !queued.attachments.includes(a))];
  return { text: joined, attachments: files };
}

/** The held message to send now: one is held and the session can start a turn. */
export function queuedToSend(queued: QueuedMessage | null, canStartTurn: boolean): QueuedMessage | null {
  return canStartTurn ? queued : null;
}

/** Whether each agent can compact its conversation. */
export const COMPACTS: Record<AgentId, boolean> = { claude: true, codex: true, cursor: false };

/** Whether each agent reports plan limits and context use. */
export const REPORTS_USAGE: Record<AgentId, boolean> = { claude: true, codex: true, cursor: false };

/**
 * What an agent reports about usage, for the Usage panel. Cursor reports no
 * plan limits and no context use, and cannot compact.
 */
export interface UsageSupport {
  /** The agent's name, for the note that it reports no usage. */
  label: string;
  reportsUsage: boolean;
  compacts: boolean;
}

/** An agent that reports usage and compacts, as Claude Code and Codex do. */
export const FULL_USAGE_SUPPORT: UsageSupport = { label: "The agent", reportsUsage: true, compacts: true };

/** What `agent` reports about usage. */
export function usageSupportFor(agent: AgentId): UsageSupport {
  return { label: providerLabel(agent), reportsUsage: REPORTS_USAGE[agent], compacts: COMPACTS[agent] };
}

/** Whether each agent can be signed in to more than one plan. Mirrors `AgentKind::has_plans`. */
export const HAS_PLANS: Record<AgentId, boolean> = { claude: true, codex: true, cursor: false };

/** Mirrors `SetupState` in `agent_sessions/setup.rs`. */
export type SetupState =
  | "ready"
  | "apiKey"
  | "signedOut"
  | "tooOld"
  | "notInstalled"
  | "locationInvalid"
  | "unknown";

/** Mirrors `ActionId` in `agent_sessions/setup.rs`. */
export type AgentActionId = "signIn" | "signOut" | "update" | "install";

/** A command that fixes or changes an agent CLI's setup. Mirrors `AgentAction`. */
export interface AgentAction {
  id: AgentActionId;
  label: string;
  /** One line, ready for a terminal command tab. */
  command: string;
}

/** The account an agent CLI is signed in to. Mirrors `AgentAccount` in `agent_sessions/account.rs`. */
export interface AgentAccount {
  email: string;
  organisation: string | null;
  /** A label such as "Max (20x)" or "ChatGPT Plus". */
  plan: string | null;
  /** When the sign-in expires, as ISO 8601. */
  expires: string | null;
}

export interface AgentSetup {
  agent: AgentId;
  label: string;
  state: SetupState;
  version: string | null;
  /** What is wrong, in a sentence. Null when ready. */
  message: string | null;
  /** The terminal command that fixes it. */
  fix: string | null;
  /** The CLI that was checked. Null when none was found or the set location is invalid. */
  program: string | null;
  /** True when `program` is the location the user set. */
  fromOverride: boolean;
  /** The location the user set, valid or not. Null to find the CLI on PATH. */
  location: string | null;
  /** Whether new sessions offer this agent. */
  enabled: boolean;
  /** The commands Settings > Coding agents offers, first the one that fixes the state. */
  actions: AgentAction[];
  /** Why there are no actions when the state would have some. */
  actionsProblem: string | null;
  /** Claude Code's account. Always null for Codex and Cursor: see {@link agentAccount}. */
  account: AgentAccount | null;
  /** The plan checked, by id. Null for the Default plan. */
  plan: string | null;
  /** The plan's label. Null for the Default plan. */
  planLabel: string | null;
}

/** An extra plan (account) of an agent CLI. Mirrors `AgentPlan` in `core/settings.rs`. */
export interface AgentPlan {
  id: string;
  label: string;
  /** The folder the CLI keeps the plan's sign-in and sessions in. */
  home: string;
}

/** The longest plan label, in characters. Mirrors `MAX_PLAN_LABEL` in `agent_sessions/setup.rs`. */
export const MAX_PLAN_LABEL = 40;

/** An agent on one of its plans, as a picker offers it. `plan` null is the Default plan. */
export interface AgentChoice {
  agent: AgentId;
  plan: string | null;
  label: string;
}

/** Whether `agent` has any plan besides the Default one in `agents`. */
export function hasPlans(agents: readonly AgentSetup[], agent: AgentId): boolean {
  return agents.some((a) => a.agent === agent && a.plan !== null);
}

/**
 * The name of `setup`'s agent and plan: "Claude Code" while the agent has
 * only the Default plan, else "Claude Code · Work", or "Claude Code ·
 * Default" for the Default plan.
 */
export function planChoiceLabel(setup: AgentSetup, agents: readonly AgentSetup[], agentLabel: string = setup.label): string {
  if (!hasPlans(agents, setup.agent)) return agentLabel;
  return `${agentLabel} · ${setup.planLabel ?? "Default"}`;
}

/** Each entry of `agents` that `keep` accepts, as a picker choice with its plan label. */
export function agentChoices(
  agents: readonly AgentSetup[],
  keep: (setup: AgentSetup) => boolean = (a) => a.enabled,
  agentLabel: (agent: AgentId) => string | null = () => null,
): AgentChoice[] {
  return agents
    .filter(keep)
    .map((a) => ({ agent: a.agent, plan: a.plan, label: planChoiceLabel(a, agents, agentLabel(a.agent) ?? a.label) }));
}

/** The setup of `agent` on `plan` in `agents`, or undefined when it is not there. */
export function setupFor(agents: readonly AgentSetup[], agent: AgentId, plan: string | null): AgentSetup | undefined {
  return agents.find((a) => a.agent === agent && a.plan === plan);
}

/**
 * `plan` when `agent` still has it in `agents`, else the Default plan
 * (null). A plan removed since it was saved gives way to the Default. An
 * empty `agents` list, still loading, keeps `plan`.
 */
export function knownPlan(agents: readonly AgentSetup[], agent: AgentId, plan: string | null): string | null {
  if (plan === null || agents.length === 0) return plan;
  return setupFor(agents, agent, plan) === undefined ? null : plan;
}

/**
 * `wanted` when it is turned on in Settings > Coding agents, else the first
 * agent that is, or null when every agent is off. An empty `agents` list,
 * still loading, gives `wanted`.
 */
export function enabledAgentFor(agents: AgentSetup[], wanted: AgentId): AgentId | null {
  if (agents.length === 0) return wanted;
  const offered = agents.filter((a) => a.enabled);
  if (offered.some((a) => a.agent === wanted)) return wanted;
  return offered[0]?.agent ?? null;
}

/** Whether a session can start. An API-key login can, with a warning. */
export function canStartWith(setup: AgentSetup): boolean {
  return setup.state === "ready" || setup.state === "apiKey";
}

/** Mirrors `SettingKind` in `agent_sessions/trust.rs`. */
export type SettingKind =
  | "hook"
  | "mcpServer"
  | "helper"
  | "allowedTool"
  | "permissionMode"
  | "providerSwitch"
  | "env"
  | "other"
  | "unreadable";

export interface RepoSetting {
  /** Relative to the session folder, such as `.claude/settings.json`. */
  file: string;
  kind: SettingKind;
  detail: string;
  /**
   * The file marks this hook as written by Automatic's sync. The folder can
   * set that marker too, so it is a hint, never a reason to hide the hook.
   */
  addedByAutomatic: boolean;
}

/** A folder's trust and its own agent settings. */
export interface FolderSettings {
  folder: string;
  trusted: boolean;
  settings: RepoSetting[];
  /** Sent back unchanged to trust the folder. */
  fingerprint: string;
}

/** A folder's git repository, as a review shows it. Mirrors `FolderGit` in `agent_sessions/folder_git.rs`. */
export type FolderGit =
  | { state: "noRepository" }
  | { state: "scanned"; scan: GitTrustScan }
  /** Git could not be checked, so git actions stay read-only in the folder. */
  | { state: "unavailable"; reason: string };

/** Mirrors `FolderTrust` in `agent_sessions/trust.rs`. */
export interface FolderTrust extends FolderSettings {
  /** What git would run in the folder. Null when it is trusted. */
  git: FolderGit | null;
  /** For a session worktree to review: its project folder, when that needs trust too. */
  project: FolderTrust | null;
  /** The settings files that are not the same in `project` as here. The rows leave out some values. */
  projectDiffers: string[];
}

/** What the user was shown of one folder, sent back to trust it. Mirrors `ShownFolder`. */
export interface ShownFolder {
  fingerprint: string;
  git: { state: "noRepository" } | { state: "scanned"; fingerprint: string } | { state: "unavailable" } | null;
}

export type ToolStatus = "completed" | "failed" | "declined";

/** Where a subagent is. "stopped": interrupted, or its session ended first. */
export type SubagentStatus = "running" | "completed" | "failed" | "stopped";
export type TurnStop = "completed" | "cancelled" | "failed";

/** Who started a compaction: the user, or the agent on its own. */
export type CompactTrigger = "manual" | "auto";

/**
 * How much the agent asks before it acts. Mirrors `PermissionMode` in
 * `agent_sessions/mode.rs`, which maps each mode onto the CLI's own setting.
 */
export type PermissionMode = "ask" | "acceptEdits" | "auto" | "plan" | "readOnly" | "allowAll";

export const PERMISSION_MODES: readonly PermissionMode[] = ["ask", "acceptEdits", "auto", "plan", "readOnly", "allowAll"];

export const DEFAULT_MODE: PermissionMode = "ask";

/**
 * The modes `agent` offers, in menu order. Mirrors `PermissionMode::offered_by`.
 * Cursor cannot ask before every edit, so it has no Ask or Auto. Read only
 * is Cursor's own `ask` mode.
 */
export function modesFor(agent: AgentId): readonly PermissionMode[] {
  return agent === "cursor"
    ? ["acceptEdits", "plan", "readOnly", "allowAll"]
    : ["ask", "acceptEdits", "auto", "plan", "allowAll"];
}

/** The mode a new session of `agent` starts in when none is chosen. Mirrors `PermissionMode::default_for`. */
export function defaultModeFor(agent: AgentId): PermissionMode {
  return agent === "cursor" ? "acceptEdits" : DEFAULT_MODE;
}

/**
 * `mode` when `agent` offers it. Else, when `mode` asks before acting (Ask
 * or Auto) and the agent cannot (Cursor), the agent's strictest mode, Read
 * only, so a user who asked to be asked never starts a chat that edits
 * without asking. Else the agent's default mode.
 */
export function modeFor(agent: AgentId, mode: PermissionMode): PermissionMode {
  if (modesFor(agent).includes(mode)) return mode;
  if (agent === "cursor" && (mode === "ask" || mode === "auto")) return "readOnly";
  return defaultModeFor(agent);
}

/** What the New session form says about `agent`'s modes, or null for nothing. */
export function modeNoteFor(agent: AgentId): string | null {
  return agent === "cursor" ? "Cursor cannot ask before it edits files." : null;
}

/** The name the GUI shows for each mode. */
export function modeLabel(mode: PermissionMode): string {
  switch (mode) {
    case "ask":
      return "Ask";
    case "acceptEdits":
      return "Accept edits";
    case "auto":
      return "Auto";
    case "plan":
      return "Plan";
    case "readOnly":
      return "Read only";
    case "allowAll":
      return "Allow all";
  }
}

/**
 * The text colour for a mode. Auto lets a model approve requests, so it
 * shows as a warning. Allow all approves everything, so it shows as a danger.
 */
export function modeToneClass(mode: PermissionMode): string {
  if (mode === "auto") return "text-warning";
  if (mode === "allowAll") return "text-danger";
  return "";
}

export interface PermissionOption {
  id: string;
  label: string;
  allows: boolean;
}

/** One choice offered for a question. Mirrors `QuestionOption` in `events.rs`. */
export interface QuestionOption {
  label: string;
  description: string | null;
}

/** One question the agent asked. Mirrors `Question` in `events.rs`. */
export interface Question {
  id: string;
  /** A short label. May be empty. */
  header: string;
  question: string;
  /** Empty: the user types the answer. */
  options: QuestionOption[];
  multiSelect: boolean;
  /** The user may type an answer of their own. */
  allowOther: boolean;
  /** The answer is a secret. The card hides what the user types. */
  secret: boolean;
}

/** The user's answers, by question id. */
export type Answers = Record<string, string[]>;

/** One question and the user's answer. Mirrors `AnsweredQuestion` in `events.rs`. */
export interface AnsweredQuestion {
  header: string;
  question: string;
  /** Chosen labels or typed text. Always empty for a secret. */
  answers: string[];
  /** The answer was a secret and is not kept. */
  secret: boolean;
}

/** How close a plan limit is to running out. */
export type UsageSeverity = "normal" | "warning" | "danger";

/** One plan limit. Mirrors `UsageLimit` in `agent_sessions/usage.rs`. */
export interface UsageLimit {
  /** A short name, such as "Weekly" or "Weekly · Fable". */
  label: string;
  /** 0 to 100. */
  percent: number;
  /** Unix seconds. */
  resetsAt: number | null;
  /** How long the window lasts, in minutes. Null: the length is not fixed or was not reported. */
  windowMinutes: number | null;
  severity: UsageSeverity;
  /** The model the limit applies to, such as "Fable". Null: every model. */
  model: string | null;
}

/** How a context part counts against the window. Mirrors `ContextPartKind` in `usage.rs`. */
export type ContextPartKind = "used" | "deferred" | "reserved";

/** One part of the context, such as "Skills". Mirrors `ContextPart` in `usage.rs`. */
export interface ContextPart {
  /** The name the CLI gave the part. */
  label: string;
  tokens: number;
  kind: ContextPartKind;
}

/** How full the context window is. Mirrors `ContextUsage` in `usage.rs`. */
export interface ContextUsage {
  usedTokens: number;
  maxTokens: number;
  /** What the used tokens are made of. Empty when the CLI gave no breakdown. */
  parts: ContextPart[];
  /** The token count at which the CLI compacts on its own. */
  autoCompactAt: number | null;
}

/** One segment of the context bar, with its share of the whole window. */
export interface ContextSegment {
  label: string;
  tokens: number;
  /** 0 to 100, of `maxTokens`. */
  percent: number;
  /** A fill class from the chart palette, or a muted one for reserved and free space. */
  barClass: string;
}

/** The chart palette from the theme, used in turn for the parts in the context. */
const PART_BAR_CLASSES = [
  "bg-chart-skills",
  "bg-chart-mcp",
  "bg-chart-agents",
  "bg-chart-rules",
  "bg-chart-commands",
  "bg-chart-hooks",
];
const RESERVED_BAR_CLASS = "bg-text-muted/50";
const FREE_BAR_CLASS = "bg-text-muted/15";

/**
 * The context window as bar segments, in order: each part in the context,
 * then the space the CLI reserves, then free space. Free space is what is
 * left of the window after the used and reserved tokens. Deferred parts are
 * not in the context, so they are not segments: see `deferredParts`.
 * Empty when the CLI gave no breakdown.
 */
export function contextSegments(context: ContextUsage): ContextSegment[] {
  if (context.maxTokens <= 0 || context.parts.length === 0) return [];
  const share = (tokens: number) => Math.min(100, (tokens / context.maxTokens) * 100);
  const used = context.parts.filter((part) => part.kind === "used");
  const reserved = context.parts.filter((part) => part.kind === "reserved");
  const segments: ContextSegment[] = [
    ...used.map((part, i) => ({
      label: part.label,
      tokens: part.tokens,
      percent: share(part.tokens),
      barClass: PART_BAR_CLASSES[i % PART_BAR_CLASSES.length],
    })),
    ...reserved.map((part) => ({
      label: part.label,
      tokens: part.tokens,
      percent: share(part.tokens),
      barClass: RESERVED_BAR_CLASS,
    })),
  ];
  const reservedTokens = reserved.reduce((sum, part) => sum + part.tokens, 0);
  const free = Math.max(0, context.maxTokens - context.usedTokens - reservedTokens);
  segments.push({ label: "Free space", tokens: free, percent: share(free), barClass: FREE_BAR_CLASS });
  return segments;
}

/** The parts the CLI can load but has not, such as deferred tools. */
export function deferredParts(context: ContextUsage): ContextPart[] {
  return context.parts.filter((part) => part.kind === "deferred");
}

/** A token count in short form: 950, 12.3K, 1.2M. */
export function formatTokens(tokens: number): string {
  if (tokens >= 1_000_000) return `${trimZero((tokens / 1_000_000).toFixed(1))}M`;
  if (tokens >= 1_000) return `${trimZero((tokens / 1_000).toFixed(1))}K`;
  return String(tokens);
}

function trimZero(text: string): string {
  return text.endsWith(".0") ? text.slice(0, -2) : text;
}

/** What the CLI last reported about the user's plan and the context. */
export interface SessionUsage {
  plan: string | null;
  limits: UsageLimit[];
  context: ContextUsage | null;
}

/** How much of one plan is used, read with no session. Mirrors `PlanUsage` in `agent_sessions/usage.rs`. */
export interface PlanUsage {
  plan: string | null;
  /** Null for Claude Code, whose account comes with its setup. */
  account: AgentAccount | null;
  /** Empty when the plan has no limits, or the agent never reports any. */
  limits: UsageLimit[];
}

/** At or above these percents a meter shows warning or danger. Match `usage.rs`. */
const WARNING_PERCENT = 75;
const DANGER_PERCENT = 90;

/** The context use as a percent, 0 to 100. */
export function contextPercent(context: ContextUsage): number {
  return context.maxTokens > 0 ? Math.min(100, (context.usedTokens / context.maxTokens) * 100) : 0;
}

/** The severity of a percent, for meters the CLI does not grade. */
export function severityOf(percent: number): UsageSeverity {
  if (percent >= DANGER_PERCENT) return "danger";
  if (percent >= WARNING_PERCENT) return "warning";
  return "normal";
}

/** Text colour classes for a severity. */
export function severityTextClass(severity: UsageSeverity): string {
  if (severity === "danger") return "text-danger";
  if (severity === "warning") return "text-warning";
  return "";
}

/** Bar fill classes for a severity. */
export function severityBarClass(severity: UsageSeverity): string {
  if (severity === "danger") return "bg-danger";
  if (severity === "warning") return "bg-warning";
  return "bg-text-muted";
}

/**
 * When a limit resets, in the user's time zone: a time for today, a weekday
 * and time within a week, and a date after that.
 */
export function resetLabel(resetsAt: number, now: Date = new Date()): string {
  const when = new Date(resetsAt * 1000);
  const time = when.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  if (when.toDateString() === now.toDateString()) return `today ${time}`;
  const days = (when.getTime() - now.getTime()) / 86_400_000;
  if (days > 0 && days < 7) return `${when.toLocaleDateString(undefined, { weekday: "short" })} ${time}`;
  return `${when.toLocaleDateString(undefined, { day: "numeric", month: "short" })} ${time}`;
}

const MINUTE_MS = 60_000;

/** Where a limit stands against an even rate through its window, rounded to whole percents. */
export interface PaceReading {
  /** The share of the window already passed. */
  evenPercent: number;
  /** The share of the limit used. */
  usedPercent: number;
  /** Even pace minus used. Above zero: under pace. Below zero: over pace. */
  gap: number;
}

/**
 * Where a limit stands at an even rate, or null when its reset time or window
 * length is unknown. A limit saved before the length was recorded has none.
 */
export function paceReading(limit: UsageLimit, now: Date = new Date()): PaceReading | null {
  if (limit.resetsAt === null || typeof limit.windowMinutes !== "number" || limit.windowMinutes <= 0) return null;
  const windowMs = limit.windowMinutes * MINUTE_MS;
  const startMs = limit.resetsAt * 1000 - windowMs;
  const passed = Math.min(1, Math.max(0, (now.getTime() - startMs) / windowMs));
  const evenPercent = Math.round(passed * 100);
  const usedPercent = Math.round(limit.percent);
  return { evenPercent, usedPercent, gap: evenPercent - usedPercent };
}

/** The pace line under a limit, such as "Even pace 11% · 5 under pace". */
export function paceLabel(pace: PaceReading): string {
  return `Even pace ${pace.evenPercent}% · ${paceGapLabel(pace.gap)}`;
}

/** How far use is from an even rate, such as "5 under pace". */
export function paceGapLabel(gap: number): string {
  if (gap === 0) return "on pace";
  return gap > 0 ? `${gap} under pace` : `${-gap} over pace`;
}

/**
 * The fill of a limit's bar shows pace only: green when used is on or under
 * even pace, orange when over it. The percent text shows the severity. A limit
 * with no pace keeps the colour of its severity.
 */
export function limitBarClass(limit: UsageLimit, now: Date = new Date()): string {
  const pace = paceReading(limit, now);
  if (pace === null) return severityBarClass(limit.severity);
  return pace.gap >= 0 ? "bg-success" : "bg-warning";
}

/**
 * Who sent a prompt that was not the user's. Mirrors `PromptOrigin` in
 * `agent_sessions/events.rs`. "engine": Automatic's orchestrator engine
 * wrote it to a run, with what it holds in `message` (missing when not
 * recorded). "orchestrator": an orchestrator wrote it to a worker.
 * "automatic": Automatic told a session the user resumed what a hold cut off,
 * or to carry on after a pause. "pause": Automatic asked the agent to pause.
 * "session": the agent of another session wrote it, and the user approved it;
 * `title` is that session's title then. "workType": the user switched the work
 * type, and Automatic sent the new instructions. "queue": Automatic told the
 * session that its turn in a queue came.
 */
export type PromptOrigin =
  | { kind: "engine"; message?: EngineMessage }
  | { kind: "orchestrator"; id?: string; name: string }
  | { kind: "automatic" }
  | { kind: "mergeQueue" }
  | { kind: "queue" }
  | { kind: "pause" }
  | { kind: "session"; sessionId: string; title?: string | null }
  | { kind: "workType"; chosen: { name: string } | null };

/**
 * A new session an agent asked the user to start, with every value it will
 * run with. Mirrors `SessionRequest` in `agent_sessions/events.rs`. The
 * title, prompt and reason are the agent's words; the rest is Automatic's.
 */
export interface SessionRequest {
  requestId: string;
  project: string;
  projectName: string;
  folder: string;
  agent: AgentId;
  plan: string | null;
  planLabel: string | null;
  /** Null: the CLI's default. */
  model: string | null;
  effort: string | null;
  /** The agent named the model or effort, and Automatic could not check that the CLI has it. */
  modelUnchecked: boolean;
  permissionMode: PermissionMode;
  /** It gets a new worktree. False: it works in `folder` itself. */
  worktree: boolean;
  /** The repository inside `folder` the worktree is made from, when the folder is not one. */
  repository: string | null;
  title: string;
  prompt: string;
  reason: string;
}

/**
 * A move to another project that a session's agent proposed. Mirrors
 * `MoveRequest` in `agent_sessions/events.rs`. The reason is the agent's
 * words; the rest is Automatic's.
 */
export interface MoveRequest {
  requestId: string;
  project: string;
  projectName: string;
  folder: string;
  reason: string;
}

/**
 * A change of work type that a session's agent asked for. Mirrors
 * `WorkTypeRequest` in `agent_sessions/events.rs`. The reason is the agent's
 * words; the rest is the user's own work types.
 */
export interface WorkTypeRequest {
  requestId: string;
  /** The id of the type to change to. */
  workType: string;
  name: string;
  summary: string;
  /** The name of the type the session had when the agent asked. */
  current: string;
  reason: string;
}

/**
 * A saved dev server that a session's agent asked to start. Mirrors
 * `ServerStartRequest` in `agent_sessions/events.rs`. The reason is the
 * agent's words; the rest is the user's own server.
 */
export interface ServerStartRequest {
  requestId: string;
  serverId: string;
  name: string;
  command: string;
  /** "session": the session's own code. "main": the project's main checkout. */
  checkout: "session" | "main";
  /** The folder the command runs in. */
  folder: string;
  reason: string;
}

/** How the user answered a session request. Mirrors `SessionRequestOutcome`. */
export type SessionRequestOutcome =
  | { kind: "started"; sessionId: string }
  | { kind: "declined" }
  /** Its session was started and then ended or failed, and is kept. `note` says why. */
  | { kind: "kept"; sessionId: string; note: string };

/**
 * What the user pressed on a session request's card. Mirrors `Answer`.
 * Only `start` starts a session. `check` finds out how a start that is not
 * confirmed came out.
 */
export type SessionRequestAnswerKind = "start" | "check" | "decline";

/** What kind of event an orchestrator hears. Mirrors `EngineEventKind`. */
export type EngineEventKind =
  | "question"
  | "approval"
  | "turnEnded"
  | "ended"
  | "userMessage"
  | "schedule"
  | "runNow"
  | "enteredReview"
  | "enteredMergeQueue"
  | "answer"
  | "orchestratorMessage"
  | "sessionMessage"
  | "stalled";

/** One event in an engine message, as the engine recorded it. Mirrors `EngineEventNote`. */
export interface EngineEventNote {
  kind: EngineEventKind;
  /** The worker it is about. */
  sessionId?: string;
  /** The worker's project name. */
  label?: string;
  /** What the user typed in Automatic, for a user message only. */
  userText?: string;
  /** For an answer: the waiting item's key, and the option the user picked. */
  itemKey?: string;
  option?: string;
  /**
   * For a message from another orchestrator or from a session: the sender's
   * id and its name or title, and the message as it wrote it. A session
   * with no title has no name.
   */
  fromId?: string;
  fromName?: string;
  messageText?: string;
}

/** What a message from the engine to a run holds. Mirrors `EngineMessage`. */
export interface EngineMessage {
  /** "instructions": a run's first message. "events": the events that woke a live run. */
  kind: "instructions" | "events";
  events: EngineEventNote[];
}

export type SessionEvent =
  | { type: "started"; agentSessionId: string; model: string | null }
  | { type: "turnStarted" }
  /** `attachments`: the files attached to the message, with the path of
   * the copy the agent read. Missing when there are none. `origin`: who
   * sent it, when it was not the user. Missing for the user's own. */
  | { type: "userPrompt"; text: string; attachments?: SentAttachment[]; origin?: PromptOrigin }
  /** `subagentId` on this and the next three events: the subagent whose own
   * transcript it belongs to. Missing for the main conversation, and in
   * transcripts saved before subagents had transcripts. */
  | { type: "messageChunk"; text: string; subagentId?: string }
  | { type: "thoughtChunk"; text: string; subagentId?: string }
  | { type: "toolCall"; toolCallId: string; name: string; title: string; subagentId?: string }
  | { type: "toolCallUpdate"; toolCallId: string; status: ToolStatus; output: string; subagentId?: string }
  /** What the main agent told a subagent: its brief, or a later message. */
  | { type: "subagentPrompt"; subagentId: string; text: string }
  /** A subagent started or changed. A null field did not change.
   * `toolCallId`: the call that started it, shown in its place.
   * `atMs`: when this was reported, in milliseconds since the Unix epoch. */
  | {
      type: "subagentUpdated";
      subagentId: string;
      toolCallId: string | null;
      title: string | null;
      agentType: string | null;
      activity: string | null;
      report: string | null;
      /** Running totals. A newer value replaces the older. */
      usage: SubagentUsage | null;
      /** The model it ran on, once known. */
      model: string | null;
      status: SubagentStatus;
      atMs: number;
    }
  | {
      type: "permissionRequested";
      requestId: string;
      title: string;
      /** The concrete action, built from the tool input. */
      detail: string;
      /** The model's own explanation. Secondary: it can be wrong. */
      reason: string | null;
      options: PermissionOption[];
      /** False when `detail` was cut short. Only refusing options are offered then. */
      complete: boolean;
      /** The subagent that asked. Missing when the main agent asked. */
      subagentId?: string;
    }
  | {
      type: "questionAsked";
      requestId: string;
      questions: Question[];
      /** The answer goes back as the user's next message. It stays open after the turn ends. */
      answerAsMessage: boolean;
      /** The subagent that asked. Missing when the main agent asked. */
      subagentId?: string;
    }
  /** The user answered or skipped a question. Comes before the
   * `permissionResolved` that closes the card, and keeps the answers in
   * the transcript. */
  | { type: "questionAnswered"; requestId: string; questions: AnsweredQuestion[]; skipped: boolean }
  /** A permission request or question was answered or withdrawn. */
  | { type: "permissionResolved"; requestId: string }
  /** The agent asked the user to start another session. It waits for the
   * user past the end of the turn, the session and the app's run. */
  | { type: "sessionRequested"; request: SessionRequest }
  /** The user approved a session request, but the session could not start. It stays open. */
  | { type: "sessionRequestFailed"; requestId: string; error: string }
  /** The user approved a session request and its session runs, but its CLI
   * has not answered yet. It stays open until the CLI answers or fails. */
  | { type: "sessionRequestStarting"; requestId: string }
  /** The user answered a session request. */
  | { type: "sessionRequestClosed"; requestId: string; title: string; outcome: SessionRequestOutcome }
  /** The agent proposed to move this session to another project. It waits
   * for the user until a `moveDeclined` or any `projectMoved`. */
  | { type: "moveRequested"; request: MoveRequest }
  /** The user declined a proposed move. */
  | { type: "moveDeclined"; requestId: string; project: string; projectName: string }
  /** The agent asked to change the work type. It waits for the user until a
   * `workTypeDeclined` or any `userPrompt` whose origin is "workType". */
  | { type: "workTypeRequested"; request: WorkTypeRequest }
  /** The user declined a change of work type. */
  | { type: "workTypeDeclined"; requestId: string; workType: string; name: string }
  /** The agent asked to start a dev server. It waits for the user until its `serverStartClosed`. */
  | { type: "serverStartRequested"; request: ServerStartRequest }
  /** The user started the server, or declined. */
  | { type: "serverStartClosed"; requestId: string; serverId: string; name: string; started: boolean }
  /** Automatic allowed an action itself, because the session runs in Allow
   * all and the agent still asked. Shown in the transcript. */
  | { type: "permissionAutoAllowed"; title: string; detail: string }
  /** The mode changed. `nextTurn`: it applies from the next message. */
  | { type: "modeChanged"; mode: PermissionMode; nextTurn: boolean }
  /** The model or effort changed. Both fields hold the whole choice after
   * the change; null is the value the session started with. `nextTurn`: it
   * applies from the next message. */
  | { type: "choiceChanged"; model: string | null; effort: string | null; nextTurn: boolean }
  /** The session moved to another agent CLI, with this model and effort.
   * The next message carries the conversation so far. */
  | { type: "agentChanged"; agent: AgentId; plan?: string | null; model: string | null; effort: string | null }
  /** The user moved the session to another project. It now runs in
   * `folder`, and the next message carries the conversation so far.
   * `running` says it was started again there. Older transcripts lack it. */
  | { type: "projectMoved"; project: string; projectName: string; folder: string; running?: boolean }
  /** The user renamed the session. The list shows the new title. */
  | { type: "renamed"; title: string }
  /** A model named the session. It took `title` only if it still had the
   * title `replaces`. The list shows the result. Not shown in the chat. */
  | { type: "autoNamed"; title: string; replaces: string }
  /** The git work state the Next Step check found. Not shown in the chat. */
  | { type: "workStateChanged"; state: NextStepState }
  /** The user marked the session complete or not, or cleared the mark.
   * Null follows the detected state again. Not shown in the chat. */
  | { type: "completeMarked"; complete: boolean | null }
  /** The user linked the session to a tracker task, or removed the link. */
  | { type: "taskLinkChanged"; link: TaskLink | null }
  /** One step of a change of the status of the session's task in its
   * tracker. Not shown in the chat. */
  | ({ type: "taskStatusUpdated" } & TaskMove)
  /** The session messaged an orchestrator, or its agent said what it waits
   * for. The list shows it. Not shown in the chat. */
  | { type: "waitChanged"; wait: SessionWait }
  /** The number of open background tasks that are not subagents changed. */
  | { type: "backgroundTasksChanged"; count: number; tasks?: { id: string; description: string }[] }
  /** Plan limits or context use. A null field did not change. */
  | {
      type: "usageUpdated";
      plan: string | null;
      limits: UsageLimit[] | null;
      context: ContextUsage | null;
    }
  /** The agent started or stopped compacting the conversation. `compacted`
   * and `turnEnded` end it too. */
  | { type: "compactingChanged"; active: boolean }
  /** The agent replaced the conversation so far with a summary. The token
   * counts are the context size before and after, when the agent reports
   * them. `trigger`: the user asked, or the agent did it on its own. */
  | { type: "compacted"; trigger: CompactTrigger; tokensBefore: number | null; tokensAfter: number | null }
  | { type: "turnEnded"; stop: TurnStop; message: string | null }
  /** A failed turn will be retried after `delayMs`: retry `attempt` of `maxRetries`. */
  | { type: "retryScheduled"; attempt: number; maxRetries: number; delayMs: number }
  /** A waiting retry was dropped: the user acted, or the agent started a turn. */
  | { type: "retryCancelled" }
  | { type: "authRequired"; hint: string }
  | { type: "error"; message: string }
  /** What the user should know about how the agent was started. Not a failure. */
  | { type: "launchNotice"; message: string }
  /** `requested`: Automatic asked the CLI to stop. Absent in transcripts
   * saved before the field existed. */
  | { type: "exited"; code: number | null; requested?: boolean }
  /** Automatic restarted while the session ran, and resumed it.
   * `interruptedTurn`: a turn was running then, and can be restarted.
   * Absent in transcripts saved before the field existed. */
  | { type: "resumedAfterRestart"; interruptedTurn?: boolean }
  /** The user resumed the session after it had ended. */
  | { type: "resumed" }
  /** The session's removed worktree was made again so it could resume.
   * `branchRecreated`: the branch was gone too, so it starts again from
   * the main checkout's HEAD. `warnings`: setup steps that did not work. */
  | { type: "worktreeRestored"; branch: string; branchRecreated: boolean; warnings: string[] }
  /** The session was archived or unarchived. `by` is what did it. */
  | { type: "archiveChanged"; archived: boolean; by: ArchiveSource }
  /** An orchestrator sent the message that follows, or answered a question.
   * `orchestrator` is its name then. */
  | { type: "orchestratorActed"; orchestrator: string; action: OrchestratorAction; requestId?: string }
  /** The user committed, merged or pushed the session's work from
   * Automatic's git panels. `branch` is the branch committed on, the
   * session's branch that was merged, or the remote branch pushed to; null
   * for a commit on a detached HEAD. `into` is the branch merged into, or
   * the remote pushed to. `commit` is the commit the action left; null for
   * a push. `note` is what the user should know about the result. */
  | { type: "gitActed"; action: SessionGitAction; branch: string | null; into?: string; commit: string | null; note?: string }
  /** A git action from Automatic's git panels did not finish. `reason`
   * says why; `conflicts` counts conflicted files and `error` is git's or
   * Automatic's reason, where they apply. */
  | {
      type: "gitStopped";
      action: SessionGitAction;
      reason: GitStopReason;
      branch?: string;
      into?: string;
      conflicts?: number;
      /** For conflicts: the merge left nothing in progress, as the merge queue's do. */
      nothingMerged?: boolean;
      error?: string;
    }
  /** Archiving removed or kept the session's worktree, and deleted or kept
   * its branch. */
  | { type: "worktreeCleanedUp"; branchName: string; worktree: WorktreeRemoval; branch: BranchRemoval; problem?: string; keptFiles?: string[]; keptFileCount?: number; otherBranch?: string }
  /** `event`, about one repository of a session that works on several. */
  | { type: "inRepository"; repository: string; event: SessionEvent }
  /** The user added repositories to a session that works on several. */
  | { type: "repositoriesAdded"; repositories: SessionRepository[] };

/** One repository of a session that works on several. Mirrors `SessionRepository` in `agent_sessions/transcript.rs`. */
export interface SessionRepository {
  /** Its folder name in the project folder and in the session's folder. */
  name: string;
  /** The folder the session works on it in. */
  folder: string;
  /** The branch of the worktree Automatic made of it. Missing for a session in the project folder. */
  branch?: string | null;
}

/** What archived or unarchived a session. Mirrors `ArchiveSource` in `agent_sessions/events.rs`. */
export type ArchiveSource = "chat" | "sessionList" | "finished" | "orchestrator" | "mergeQueue" | "resume";

/** Where in the window the user archives or unarchives a session. Mirrors `ArchiveFrom`. */
export type ArchiveFrom = "chat" | "sessionList";

/** A git action a `gitActed` or `gitStopped` event records. Mirrors `SessionGitAction`. */
export type SessionGitAction = "commit" | "amend" | "merge" | "push";

/** Why a git action did not finish. Mirrors `GitStopReason` in `agent_sessions/events.rs`. */
export type GitStopReason = "conflicts" | "nothingToDo" | "detached" | "rejected" | "failed";

/**
 * What an orchestrator did in a session. `held` and `resumed` are its own
 * hold and release; `heldByPause` and `resumedAfterPause` are the user's
 * pause and resume of the orchestrator. Older transcripts use `held` and
 * `resumed` for both.
 */
export type OrchestratorAction = "sent" | "answered" | "held" | "resumed" | "heldByPause" | "resumedAfterPause";

export interface SessionEventPayload {
  sessionId: string;
  /** Increases by one per event in a session, across resumes. */
  seq: number;
  event: SessionEvent;
}

/** One event as saved in a session's transcript. */
export interface SavedEvent {
  seq: number;
  event: SessionEvent;
}

/** A status of a task, as a change names it. */
export interface TaskStatusName {
  id: string;
  name: string;
}

/** What changes the status of a session's task. */
export type TaskMoveTrigger = "start" | "pullRequest" | "merge" | "unknown";

/** Where a change stands. `sending` as the last step means that the result is not known. */
export type TaskMoveStep =
  | "pressed"
  | "withdrawn"
  | "offered"
  | "declined"
  | "sending"
  | "done"
  | "alreadyThere"
  | "skipped"
  | "failed"
  | "unconfirmed"
  | "undoing"
  | "undone"
  | "undoFailed"
  | "unknown";

/**
 * One step of a change of a task's status. Every step of one change has the
 * same `id`, and the last one is where it stands. Mirrors `TaskMove` in
 * `src-tauri/src/agent_sessions/task_move_log.rs`. `reason` is a code of
 * `MoveReason` in `src-tauri/src/core/tasks/status_rules.rs`.
 */
export interface TaskMove {
  id: string;
  trigger: TaskMoveTrigger;
  link: TaskLink;
  step: TaskMoveStep;
  reason?: string;
  from?: TaskStatusName;
  to?: TaskStatusName;
  mergeCommit?: string;
  commits?: { repository?: string; commit: string; into?: string }[];
  tick?: MoveTask;
  atMs: number;
}

/**
 * A ticked box that changes the task's status: what the user saw. The engine
 * makes it, and refuses one that no longer fits. Never build one in a screen.
 */
export interface MoveTask {
  taskId: string;
  statusId: string;
  evenIfOthersOpen?: boolean;
}

/** Marks a message as one of Automatic's own requests to merge. Without it a merge never changes the task. */
export interface MergePress {
  /** The box beside the button, when it was ticked. */
  moveTask?: MoveTask;
}

/** The tracker task a session is linked to. Mirrors `TaskLink` in
 * `core/tasks/link.rs`. It holds no text of the task. */
export interface TaskLink {
  /** `linear` is the only tracker so far. */
  tracker: string;
  account: string;
  taskId: string;
  /** The key people use, such as `SHOP-142`. */
  key: string;
}

/** A saved session. Mirrors `SessionSummary` in `commands/agent_sessions.rs`. */
export interface SessionSummary {
  id: string;
  agent: AgentId;
  /** The agent's plan, by id. Missing or null: the Default plan. */
  plan?: string | null;
  /** The project's local key or name. */
  project: string;
  folder: string;
  title: string | null;
  /** The CLI's own id. A session without one cannot be resumed. */
  agentSessionId: string | null;
  startedAt: string;
  updatedAt: string;
  /** The model the session last ran with. Null: the CLI's default. */
  model?: string | null;
  /** The effort the session last ran with. Null: the CLI's default. */
  effort?: string | null;
  /** The mode last in force. Missing in records saved before modes existed. */
  permissionMode?: PermissionMode;
  /** The session switched agent or moved project, and the next message
   * carries the conversation. Missing in records saved before switching existed. */
  handoverPending?: boolean;
  /** The folder the session ran in before it moved project, while the
   * handover is pending. Missing otherwise. */
  movedFrom?: string | null;
  /** The branch of the worktree Automatic made for this session, when
   * `folder` is that worktree. Missing or null for a project-folder session. */
  worktreeBranch?: string | null;
  /** The repositories the session works on, for a project folder that holds
   * several. Missing for any other session. `worktreeBranch` is then null,
   * and each repository names its own branch. */
  repositories?: SessionRepository[];
  /** The work type chosen at the start or switched to since, with its name as it was then.
   * Missing when the type adds no instructions, and in records saved before work types existed. */
  workType?: { name: string } | null;
  running: boolean;
  /** What a running session is doing. Null when it is not running. */
  activity: SessionActivity | null;
  /** When `activity` last changed. Null when it is not running. */
  activitySince: string | null;
  /** Open background tasks that are not subagents, such as shell commands.
   * The agent starts a turn by itself when one ends. 0 when not running. */
  backgroundTasks: number;
  /** How many of `backgroundTasks` the agent may be waiting for. The rest
   * are taken for servers it left running. Missing from builds before the
   * field existed. */
  awaitedBackgroundTasks?: number;
  /** What each open background task is, in the agent's words. Missing from
   * builds before the field existed. */
  backgroundTaskDescriptions?: string[];
  /** Whether a failed turn waits to be retried. Missing from builds before
   * the field existed. */
  retryPending?: boolean;
  /** Whether a turn is in progress. False when only a subagent runs on after
   * its turn. Missing from builds before the field existed. */
  turnActive?: boolean;
  /** The ids of the subagents running now, sorted. Empty when not running.
   * Missing from builds before the field existed. */
  runningSubagents?: string[];
  /** The user archived the session. Missing in records saved before archiving existed. */
  archived?: boolean;
  /** The user put the session On hold. Missing in records saved before holds existed. */
  onHold?: boolean;
  /** The user paused the session: its agent was asked to finish its step and
   * wait. Missing in records saved before pauses existed. */
  paused?: boolean;
  /** The orchestrator that started the session. Missing or null when none did. */
  orchestratorId?: string | null;
  /** The orchestrator's reference for the work, such as a task id. */
  externalRef?: string | null;
  /** The tracker task the session is linked to. Absent when it has none. */
  taskLink?: TaskLink | null;
  /** For a review worker: the id of the session whose work it reviews. */
  reviews?: string | null;
  /** For an orchestrator's worker: its work stage when it waits for a
   * review or a merge, or was merged. Null or missing otherwise, and while
   * the orchestrator service is not running. */
  workStage?: SessionWorkStage | null;
  /** The git work state the last Next Step check found. Null or missing until a check has run. */
  workState?: NextStepState | null;
  /** The user's complete mark: true, or false for not complete. Null or missing follows the work state. */
  completeOverride?: boolean | null;
  /** What the session waits for between turns, when Automatic or its agent
   * said more than "the user's next message". Null or missing otherwise. */
  wait?: SessionWait | null;
  /** Why the orchestrator's reply in `wait` can no longer come. Null or
   * missing when it still can. */
  waitLost?: WaitLoss | null;
  /** The session's 1-based place among the waiting requests of the queue in
   * `wait`. Null or missing when it waits in no queue. */
  queuePlace?: number | null;
}

/**
 * What a session waits for between turns. Mirrors `SessionWait` in
 * `agent_sessions/waiting.rs`. "user": the agent said why it needs the user.
 * "orchestrator": the session messaged one at `since` and awaits its reply.
 * "queue": the session asked for a turn in a queue at `since`.
 * A reason is in the agent's words.
 */
export type SessionWait =
  | { on: "user"; reason: string }
  | { on: "orchestrator"; orchestratorId: string; name: string; since: string; reason?: string | null }
  | { on: "queue"; queueId: string; name: string; since: string };

/** Why an awaited reply can no longer come. Mirrors `WaitLoss` in `agent_sessions/waiting.rs`. */
export type WaitLoss = "paused" | "wasPaused" | "deleted" | "cannotReply" | "off" | "missed" | "overdue" | "restarted";

/** What a running session is doing. Mirrors `SessionActivity` in `activity.rs`. */
export type SessionActivity = "question" | "needsApproval" | "working" | "waiting";

/**
 * The work stages the session list shows for an orchestrator's worker. The
 * matching `WorkStatus` values in `orchestrators/work_list.rs`.
 */
export type SessionWorkStage = "review" | "mergeQueue" | "done";

/** The badge each work stage shows on a session row. */
export const WORK_STAGE_LABELS: Record<SessionWorkStage, string> = {
  review: "In review",
  mergeQueue: "Ready to merge",
  done: "Merged",
};

/**
 * Whether a session's work waits on review or a merge, not on the user. Its
 * orchestrator moves it on, so `sessionState` counts it as working.
 * `waits_on_orchestrator` in `orchestrators/work_list.rs` is the same rule,
 * for the pinned orchestrators' worker counts.
 */
export function isStagedWork(session: SessionSummary): boolean {
  return session.workStage === "review" || session.workStage === "mergeQueue";
}

/** The session list, grouped by what each session needs from the user. */
export interface SessionGroups {
  /** Running, with a question or approval open. */
  needsYou: SessionSummary[];
  /** Running a turn, or going on by itself without the user (see `sessionState`). */
  working: SessionSummary[];
  /** Running and waiting for the user's next message. Shown as Your turn. */
  waiting: SessionSummary[];
  /** Running and waiting for an orchestrator's reply, or for a turn in a queue. */
  onOthers: SessionSummary[];
  /** Held by the user, whether or not it is running. */
  onHold: SessionSummary[];
  /** Paused by the user, whether or not it is running, with nothing open for the user. */
  paused: SessionSummary[];
  /** Not running, not held, and complete. */
  complete: SessionSummary[];
  /** Not running, not held and not complete. */
  earlier: SessionSummary[];
}

/** How many open background tasks the agent may be waiting for. */
export function awaitedTasks(session: SessionSummary): number {
  return session.awaitedBackgroundTasks ?? session.backgroundTasks;
}

/** What a running session is doing. The session list and the project column both rank by it. */
export type SessionState = "needsYou" | "waiting" | "working" | "onOthers";

/** The wait of a session that something other than the user ends: an orchestrator's reply that can still come, or a turn in a queue. Null otherwise. */
function waitOnOthers(session: SessionSummary): Exclude<SessionWait, { on: "user" }> | null {
  const wait = session.wait ?? null;
  switch (wait?.on) {
    case "orchestrator":
      return session.waitLost ? null : wait;
    case "queue":
      return wait;
    case "user":
    case undefined:
      return null;
  }
}

/**
 * The state of a running session, or null when the session has ended. Work
 * that waits on review or a merge (see `isStagedWork`) is working: its
 * orchestrator moves it on, not the user. So is a session that waits on a
 * background task: the agent goes on by itself when it ends. A session that
 * only left a server running waits for the user. One that awaits an
 * orchestrator's reply waits on others, until the reply can no longer come.
 * One that waits for its turn in a queue waits on others too.
 * An agent that says it needs the user is believed, also while a background
 * task or a request to an orchestrator is open. Every dot, count and grouping
 * reads the state from here, so they agree. `worker_counts` in
 * `commands/orchestrators.rs` follows the same rule for the workers of
 * orchestrators, which never have a wait.
 */
export function sessionState(session: SessionSummary): SessionState | null {
  if (!session.running) return null;
  if (session.activity === "question" || session.activity === "needsApproval") return "needsYou";
  if (session.activity === "working") return "working";
  if (session.wait?.on === "user") return "waiting";
  if (awaitedTasks(session) > 0 || isStagedWork(session)) return "working";
  return waitOnOthers(session) !== null ? "onOthers" : "waiting";
}

/**
 * Whether the session shows as paused. A hold wins over a pause, and so does
 * an open question or approval, which the agent waits on before it can pause.
 */
export function isPaused(session: SessionSummary): boolean {
  return session.paused === true && session.onHold !== true && sessionState(session) !== "needsYou";
}

/**
 * Whether the user set the session aside, with a hold or a pause. State dots
 * and counts for a project or a group leave such a session out.
 */
export function isSetAside(session: SessionSummary): boolean {
  return session.onHold === true || isPaused(session);
}

/** What a paused session is doing: "Pausing" until its turn and subagents end, then "Paused". */
export function pauseLabel(session: SessionSummary): "Pausing" | "Paused" {
  return session.running && session.activity === "working" ? "Pausing" : "Paused";
}

/**
 * Whether the session list offers Pause: the agent works on a turn, has
 * background tasks open, or waits to retry a failed turn. The backend checks again.
 */
export function canPause(session: SessionSummary): boolean {
  if (!session.running || session.onHold === true || session.paused === true) return false;
  return session.activity === "working" || session.backgroundTasks > 0 || session.retryPending === true;
}

/**
 * Whether Stop All cancels the session's work: a turn in progress, or a
 * failed turn waiting to be retried, which cancelling drops. Cancelling does
 * nothing for a subagent that runs on after its turn, so that session is left
 * out. The Stop button in the message box follows the open feed, which the
 * list does not hold, so this reads the summary instead.
 */
export function canStopTurn(session: SessionSummary): boolean {
  return session.running && (session.turnActive === true || session.retryPending === true);
}

/** The sessions and orchestrators that Pause All or Stop All acts on, by id. */
export interface BulkTargets {
  sessionIds: string[];
  orchestratorIds: string[];
}

/**
 * The orchestrators a bulk action pauses: each one in scope that is not
 * paused already. A null scope covers every project.
 */
function bulkOrchestrators(orchestrators: readonly OrchestratorSummary[], scope: ReadonlySet<string> | null): OrchestratorSummary[] {
  return orchestrators.filter((o) => !o.paused && (scope === null || o.projects.some((p) => scope.has(p))));
}

/**
 * The targets of a bulk action over the sessions in `shown`, where
 * `eligible` picks the sessions it acts on. A paused orchestrator holds the
 * workers it started, so those sessions are left to that pause.
 */
function bulkTargets(
  shown: readonly SessionSummary[],
  orchestrators: readonly OrchestratorSummary[],
  scope: ReadonlySet<string> | null,
  eligible: (session: SessionSummary) => boolean,
): BulkTargets {
  const paused = bulkOrchestrators(orchestrators, scope);
  const pausedIds = new Set(paused.map((o) => o.id));
  const sessionIds = shown
    .filter((s) => eligible(s) && !(s.orchestratorId && pausedIds.has(s.orchestratorId)))
    .map((s) => s.id);
  return { sessionIds, orchestratorIds: paused.map((o) => o.id) };
}

/** What Pause All acts on. `scope` is the shown sessions' scope, null for every project. */
export function pauseAllTargets(
  shown: readonly SessionSummary[],
  orchestrators: readonly OrchestratorSummary[],
  scope: ReadonlySet<string> | null,
): BulkTargets {
  return bulkTargets(shown, orchestrators, scope, canPause);
}

/** What Stop All acts on. It pauses the same orchestrators Pause All does. */
export function stopAllTargets(
  shown: readonly SessionSummary[],
  orchestrators: readonly OrchestratorSummary[],
  scope: ReadonlySet<string> | null,
): BulkTargets {
  return bulkTargets(shown, orchestrators, scope, canStopTurn);
}

/** The count with its noun, in the plural unless it is one. */
function counted(n: number, noun: string): string {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

/**
 * The confirm dialog for a bulk action: its title, body and button. The
 * counts come from the targets, so the user sees what happens before it does.
 */
export function bulkConfirmText(action: "pause" | "stop", targets: BulkTargets): { title: string; message: string; okLabel: string } {
  const sessions = targets.sessionIds.length;
  const orchestrators = targets.orchestratorIds.length;
  const parts = [sessions > 0 ? counted(sessions, "session") : null, orchestrators > 0 ? counted(orchestrators, "orchestrator") : null];
  const what = parts.filter((p): p is string => p !== null).join(" and ");
  const lines: string[] = [];
  if (sessions > 0) {
    lines.push(action === "pause" ? "Each session finishes its current step, then waits. Its CLI keeps running." : "Each running turn is cut off. The sessions stay open.");
  }
  if (orchestrators > 0) lines.push("Each orchestrator ends its run, starts no new work, and holds the sessions it started.");
  return {
    title: `${action === "pause" ? "Pause" : "Stop"} ${what}?`,
    message: lines.join(" "),
    okLabel: action === "pause" ? "Pause all" : "Stop all",
  };
}

/**
 * The state a session's dot shows. A held session shows On hold whatever it
 * is doing, because the user set it. A paused one shows Paused unless it
 * needs the user (see `isPaused`). Otherwise this is `sessionState`. The
 * session row and the open session's title both use it, so their dots match.
 */
export function sessionDotState(session: SessionSummary): SessionState | "onHold" | "paused" | null {
  if (session.onHold === true) return "onHold";
  return isPaused(session) ? "paused" : sessionState(session);
}

/**
 * Whether a session counts as complete: the user's mark when there is one,
 * else a detected work state of merged or finished. Mirrors
 * `SessionRecord::is_complete` in the backend.
 */
export function isCompleteSession(session: SessionSummary): boolean {
  if (typeof session.completeOverride === "boolean") return session.completeOverride;
  return session.workState === "merged" || session.workState === "finished";
}

/**
 * Sort sessions into groups by `sessionState`. A held session goes to On
 * hold whatever it is doing, because the user put it there. A paused session
 * goes to Paused unless it needs the user. A session that is not running and
 * is complete goes to Complete, and the rest that are not running go to
 * Earlier. Each group keeps the order it was given.
 */
export function groupSessions(sessions: SessionSummary[]): SessionGroups {
  const groups: SessionGroups = { needsYou: [], working: [], waiting: [], onOthers: [], onHold: [], paused: [], complete: [], earlier: [] };
  for (const session of sessions) {
    if (session.onHold === true) {
      groups.onHold.push(session);
      continue;
    }
    if (isPaused(session)) {
      groups.paused.push(session);
      continue;
    }
    const state = sessionState(session);
    if (state !== null) groups[state].push(session);
    else if (isCompleteSession(session)) groups.complete.push(session);
    else groups.earlier.push(session);
  }
  return groups;
}

/**
 * The sessions that ran in one project. A session names its project by
 * local_key, or by name for sessions saved before keys existed.
 */
export function sessionsForProject(
  sessions: readonly SessionSummary[],
  projectKey: string,
  projectName: string,
): SessionSummary[] {
  return sessions.filter((s) => s.project === projectKey || s.project === projectName);
}

/**
 * The sessions of any project in `projectKeys`, such as a group's members.
 * A session saved under a project name (before keys existed) matches that
 * project's name, as in `sessionsForProject`.
 *
 * @param projectName the name of the project with a key, or the key when unknown
 */
export function sessionsForProjects(
  sessions: readonly SessionSummary[],
  projectKeys: ReadonlySet<string>,
  projectName: (key: string) => string,
): SessionSummary[] {
  const names = new Set([...projectKeys].map(projectName));
  return sessions.filter((s) => projectKeys.has(s.project) || names.has(s.project));
}

/** How many of a project's sessions are in each running state, and in all. */
export interface SessionCounts {
  needsYou: number;
  working: number;
  waiting: number;
  onOthers: number;
  /** Every session, running or not, held or archived. */
  total: number;
}

/**
 * Count `sessions` by running state. A held or paused session is left out of
 * the state counts, because the user set it aside. It still counts in `total`.
 */
export function countSessions(sessions: readonly SessionSummary[]): SessionCounts {
  const counts: SessionCounts = { needsYou: 0, working: 0, waiting: 0, onOthers: 0, total: sessions.length };
  for (const session of sessions) {
    if (isSetAside(session)) continue;
    const state = sessionState(session);
    if (state !== null) counts[state] += 1;
  }
  return counts;
}

/** The running states, most urgent first. */
const URGENCY_ORDER: readonly SessionState[] = ["needsYou", "waiting", "working", "onOthers"];

/**
 * The most urgent of `states`, or null when none is set. A project or a
 * collapsed group shows this, so it reads the same as the session list.
 */
export function mostUrgentState(states: readonly (SessionState | null)[]): SessionState | null {
  return URGENCY_ORDER.find((state) => states.includes(state)) ?? null;
}

/**
 * Whether the session list keeps a session under Archived. A running
 * session is never kept out of view, so one that needs the user stays listed.
 */
export function isArchivedSession(session: SessionSummary): boolean {
  return session.archived === true && !session.running;
}

/** The groups in the order the session lists show them, with their titles. */
export const SESSION_GROUPS: readonly { key: keyof SessionGroups; title: string }[] = [
  { key: "needsYou", title: "Needs you" },
  { key: "waiting", title: "Your turn" },
  { key: "working", title: "Working" },
  { key: "onOthers", title: "Waiting on others" },
  { key: "paused", title: "Paused" },
  { key: "onHold", title: "On hold" },
  { key: "complete", title: "Complete" },
  { key: "earlier", title: "Earlier" },
];

/** How the All projects session list groups its sessions. */
export type SessionGrouping = "status" | "project" | "orchestrator";

/**
 * The groupings the session list offers, in menu order, with their labels.
 * The list offers Orchestrator only while orchestrators are on.
 */
export const SESSION_GROUPINGS: readonly { value: SessionGrouping; label: string }[] = [
  { value: "status", label: "Status" },
  { value: "project", label: "Project" },
  { value: "orchestrator", label: "Orchestrator" },
];

const DEFAULT_GROUPING: SessionGrouping = "status";
const GROUPING_KEY = "automatic.agentSessions.grouping";

/** The grouping last chosen for the All projects session list, or Status. */
export function savedGrouping(): SessionGrouping {
  try {
    const raw = localStorage.getItem(GROUPING_KEY);
    const known = SESSION_GROUPINGS.find((g) => g.value === raw)?.value;
    if (raw !== null && known === undefined) {
      console.warn("[agent-sessions] ignored an unknown saved grouping", raw);
    }
    return known ?? DEFAULT_GROUPING;
  } catch (e: unknown) {
    // Storage can be unavailable. Status is the default layout, so nothing is lost.
    console.warn("[agent-sessions] could not read the saved grouping", e);
    return DEFAULT_GROUPING;
  }
}

/** Remember the grouping for the All projects session list. */
export function saveGrouping(grouping: SessionGrouping): void {
  try {
    localStorage.setItem(GROUPING_KEY, grouping);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the grouping", e);
  }
}

/** One project's sessions in the list grouped by project. */
export interface ProjectSessionGroup {
  /** The project's local key or name, as sessions store it. */
  project: string;
  /** The name shown in the heading. */
  name: string;
  /** The most urgent state among the project's sessions, or null when none runs. Sessions the user set aside do not count. Orders the groups. */
  state: SessionState | null;
  sessions: SessionSummary[];
}

/**
 * Sort sessions into one group per project. Projects with a session that
 * needs the user come first, then the user's turn, then working, then
 * waiting on others, then the rest.
 * Ties sort by name. Each group keeps the order the sessions were given.
 */
export function groupSessionsByProject(
  sessions: SessionSummary[],
  projectName: (key: string) => string,
): ProjectSessionGroup[] {
  const byProject = new Map<string, SessionSummary[]>();
  for (const session of sessions) {
    const list = byProject.get(session.project);
    if (list) list.push(session);
    else byProject.set(session.project, [session]);
  }
  const groups = [...byProject].map(([project, list]) => ({
    project,
    name: projectName(project),
    state: mostUrgentState(list.filter((s) => !isSetAside(s)).map(sessionState)),
    sessions: list,
  }));
  const rank = (state: SessionState | null) => (state === null ? URGENCY_ORDER.length : URGENCY_ORDER.indexOf(state));
  return groups.sort((a, b) => rank(a.state) - rank(b.state) || a.name.localeCompare(b.name));
}

/**
 * One group in the list grouped by orchestrator: one orchestrator's
 * sessions, the sessions of orchestrators that no longer exist, or the
 * sessions the user started.
 */
export type OrchestratorSessionGroup =
  | { kind: "orchestrator"; orchestratorId: string; name: string; sessions: SessionSummary[] }
  | { kind: "removed"; sessions: SessionSummary[] }
  | { kind: "user"; sessions: SessionSummary[] };

/**
 * Sort sessions into one group per orchestrator, in the order each first
 * appears, named by `orchestratorName`. The sessions of every orchestrator
 * it does not know, such as a deleted one, share one group after those.
 * The sessions the user started come last. Each group keeps the order the
 * sessions were given. Groups with no sessions are left out.
 */
export function groupSessionsByOrchestrator(
  sessions: SessionSummary[],
  orchestratorName: (id: string) => string | null,
): OrchestratorSessionGroup[] {
  const known = new Map<string, { name: string; sessions: SessionSummary[] }>();
  const removed: SessionSummary[] = [];
  const own: SessionSummary[] = [];
  for (const session of sessions) {
    const id = session.orchestratorId ?? null;
    if (id === null) {
      own.push(session);
      continue;
    }
    const group = known.get(id);
    if (group) {
      group.sessions.push(session);
      continue;
    }
    const name = orchestratorName(id);
    if (name === null) removed.push(session);
    else known.set(id, { name, sessions: [session] });
  }
  const groups: OrchestratorSessionGroup[] = [...known].map(([orchestratorId, g]) => ({
    kind: "orchestrator",
    orchestratorId,
    name: g.name,
    sessions: g.sessions,
  }));
  if (removed.length > 0) groups.push({ kind: "removed", sessions: removed });
  if (own.length > 0) groups.push({ kind: "user", sessions: own });
  return groups;
}

/** A session listed in the session list, with the review sessions nested under it. */
export interface LinkedSession {
  session: SessionSummary;
  /** Sessions that review this session's work, in the order they were given. */
  reviewers: SessionSummary[];
}

/**
 * Nest each review session under the session whose work it reviews, when
 * that session is in `sessions`. A nested reviewer is not listed on its own,
 * so it goes wherever its author goes, whatever its own status. A reviewer
 * whose author is not in `sessions`, such as an archived or filtered-out
 * author, stays a top-level session.
 */
export function nestReviewers(sessions: readonly SessionSummary[]): {
  /** The sessions to list, without the nested reviewers. */
  top: SessionSummary[];
  /** The reviewers nested under each listed author, by the author's id. */
  reviewersOf: Map<string, SessionSummary[]>;
} {
  const ids = new Set(sessions.map((s) => s.id));
  const reviewersOf = new Map<string, SessionSummary[]>();
  const top: SessionSummary[] = [];
  for (const session of sessions) {
    const author = session.reviews;
    if (typeof author !== "string" || author === session.id || !ids.has(author)) {
      top.push(session);
      continue;
    }
    const list = reviewersOf.get(author);
    if (list) list.push(session);
    else reviewersOf.set(author, [session]);
  }
  return { top, reviewersOf };
}

/**
 * The ids of the sessions linked to `session` in the list: the author of the
 * work and every session that reviews it, `session` included. Hovering a row
 * highlights these.
 */
export function linkedSessionIds(session: SessionSummary, sessions: readonly SessionSummary[]): Set<string> {
  const author = session.reviews ?? session.id;
  const linked = new Set([author, session.id]);
  for (const s of sessions) if (s.reviews === author) linked.add(s.id);
  return linked;
}

/**
 * The pill colours for projects: the theme's chart palette, then its extra
 * project colours. Each class string is written out in full so Tailwind
 * generates it.
 */
const PROJECT_PILL_CLASSES = [
  "bg-chart-skills/20",
  "bg-chart-rules/20",
  "bg-chart-mcp/20",
  "bg-chart-agents/20",
  "bg-chart-commands/20",
  "bg-chart-hooks/20",
  "bg-project-1/20",
  "bg-project-2/20",
  "bg-project-3/20",
  "bg-project-4/20",
  "bg-project-5/20",
  "bg-project-6/20",
];

/**
 * The background class for a project's pill in the session list. The same
 * key always gets the same colour. With twelve colours, two projects can share
 * one; the name in the pill still tells them apart.
 */
export function projectPillClass(project: string): string {
  let hash = 0;
  for (let i = 0; i < project.length; i++) hash = (hash * 31 + project.charCodeAt(i)) | 0;
  return PROJECT_PILL_CLASSES[Math.abs(hash) % PROJECT_PILL_CLASSES.length]!;
}

/** A short label for what a session needs, or null when it needs nothing. */
export function attentionLabel(activity: SessionActivity | null): string | null {
  if (activity === "question") return "Question";
  if (activity === "needsApproval") return "Approval needed";
  return null;
}

/**
 * What a session between turns says about its open background tasks, or
 * null when it has none. "Waiting on background task" while the agent may be
 * waiting for one, since it goes on by itself when the task ends. "1
 * background task running" when all of them look like servers.
 */
export function backgroundTasksLabel(session: SessionSummary): string | null {
  if (!session.running || session.activity !== "waiting" || session.backgroundTasks < 1) return null;
  const awaited = awaitedTasks(session);
  if (awaited === 0) {
    return session.backgroundTasks === 1
      ? "1 background task running"
      : `${session.backgroundTasks} background tasks running`;
  }
  return awaited === 1 ? "Waiting on background task" : `Waiting on ${awaited} background tasks`;
}

/** Why the reply from orchestrator `name` can no longer come, for a session row. */
function waitLossText(name: string, loss: WaitLoss): string {
  switch (loss) {
    case "paused":
      return `${name} is paused`;
    case "wasPaused":
      return `${name} was paused before it replied`;
    case "deleted":
      return `${name} was deleted`;
    case "cannotReply":
      return `${name} may not message this session`;
    case "off":
      return `Orchestrators were turned off before ${name} replied`;
    case "overdue":
      return `${name} has not replied for 30 minutes`;
    case "missed":
      return `A message from ${name} could not be delivered`;
    case "restarted":
      return `Automatic restarted before ${name} replied`;
  }
}

/** An agent's own words on a session row, marked so they cannot pass as Automatic's or the orchestrator's. */
function agentWords(text: string): string {
  return `Agent: “${text}”`;
}

/**
 * What a session between turns waits for, or null when that is only the
 * user's next message: the orchestrator it asked, why that reply can no
 * longer come, its place in a queue, or the agent's own reason for needing
 * the user.
 */
export function waitLabel(session: SessionSummary): string | null {
  const wait = session.wait ?? null;
  if (!session.running || session.activity !== "waiting" || wait === null) return null;
  if (wait.on === "user") return agentWords(wait.reason);
  if (wait.on === "queue") return queuePlaceLabel(wait.name, session.queuePlace ?? null);
  if (session.waitLost) return waitLossText(wait.name, session.waitLost);
  return wait.reason ? `Waiting on ${wait.name}. ${agentWords(wait.reason)}` : `Waiting on ${wait.name}`;
}

/** Since when a session has been in its state between turns: when it asked the orchestrator or joined the queue it waits on, else when its turn ended. */
export function waitingSince(session: SessionSummary): string | null {
  if (!session.running || session.activity !== "waiting") return null;
  return sessionState(session) === "onOthers" ? (waitOnOthers(session)?.since ?? null) : session.activitySince;
}

/** What a model's effort values set. Mirrors `EffortKind` in `agent_sessions/choice.rs`. */
export type EffortKind = "effort" | "thinking";

/** Mirrors `ModelOption` in `agent_sessions/choice.rs`. */
export interface ModelOption {
  /** The value passed to the CLI. */
  id: string;
  label: string;
  /** The heading the picker lists the model under, such as "Opus" or "GPT". Null: none. */
  group: string | null;
  /** The effort levels this model accepts. */
  efforts: string[];
  /** "thinking": the efforts are "true" and "false", thinking on or off. */
  effortKind: EffortKind;
  /** The CLI uses this model when none is chosen. */
  isDefault: boolean;
  /** The effort the CLI uses with this model when none is chosen, if it says. */
  defaultEffort: string | null;
}

/** The model and effort for a new session. Null keeps the CLI's own setting. */
export interface ModelChoice {
  model: string | null;
  effort: string | null;
}

/**
 * The branch of the worktree Automatic made for `session`, or of its
 * worktrees when it works on several repositories. Null for a session in
 * the project folder. Pure.
 */
export function sessionBranch(session: Pick<SessionSummary, "worktreeBranch" | "repositories">): string | null {
  return session.worktreeBranch ?? session.repositories?.find((r) => r.branch)?.branch ?? null;
}

/** The names of the repositories `session` works on. Empty for a session with one checkout. Pure. */
export function repositoryNames(session: Pick<SessionSummary, "repositories">): string[] {
  return (session.repositories ?? []).map((r) => r.name);
}

export const DEFAULT_CHOICE: ModelChoice = { model: null, effort: null };

// ── Commands ─────────────────────────────────────────────────────────────────

export function listAgents(): Promise<AgentSetup[]> {
  return invoke<AgentSetup[]>("agent_session_list_agents");
}

/** The setup of `agent` on one plan. Rejects when the plan is no longer in the settings. */
export function checkAgent(agent: AgentId, plan: string | null = null): Promise<AgentSetup> {
  return invoke<AgentSetup>("agent_session_check_agent", { agent, plan });
}

/**
 * Whether new sessions offer `agent`, from settings.json as `read_settings`
 * returns it. Mirrors `AgentClis` in `core/settings.rs`: a missing entry or
 * field means on.
 */
export function agentEnabledIn(settings: Record<string, unknown>, agent: AgentId): boolean {
  const clis = settings.agent_clis;
  if (typeof clis !== "object" || clis === null) return true;
  const cli = (clis as Record<string, unknown>)[agent];
  if (typeof cli !== "object" || cli === null) return true;
  return (cli as Record<string, unknown>).enabled !== false;
}

/**
 * The plans of `agent` in settings.json as `read_settings` returns it,
 * without the Default plan. Mirrors `AgentCli.plans` in `core/settings.rs`.
 * An entry that does not fit is skipped.
 */
export function agentPlansIn(settings: Record<string, unknown>, agent: AgentId): AgentPlan[] {
  const clis = settings.agent_clis;
  if (typeof clis !== "object" || clis === null) return [];
  const cli = (clis as Record<string, unknown>)[agent];
  if (typeof cli !== "object" || cli === null) return [];
  const plans = (cli as Record<string, unknown>).plans;
  if (!Array.isArray(plans)) return [];
  return plans.filter(
    (p): p is AgentPlan =>
      typeof p === "object" &&
      p !== null &&
      typeof (p as Record<string, unknown>).id === "string" &&
      typeof (p as Record<string, unknown>).label === "string" &&
      typeof (p as Record<string, unknown>).home === "string",
  );
}

/**
 * The picker choices for the agents turned on in settings.json, each
 * agent's Default plan first and then its other plans, labelled as
 * {@link planChoiceLabel} does. Runs no CLI, so it does not say whether
 * each plan is signed in.
 */
export function agentChoicesIn(settings: Record<string, unknown>, labels: Record<AgentId, string>): AgentChoice[] {
  return AGENT_IDS.filter((agent) => agentEnabledIn(settings, agent)).flatMap((agent) => {
    const plans = agentPlansIn(settings, agent);
    const name = (planLabel: string | null) =>
      plans.length === 0 ? labels[agent] : `${labels[agent]} · ${planLabel ?? "Default"}`;
    return [
      { agent, plan: null, label: name(null) },
      ...plans.map((p) => ({ agent, plan: p.id, label: name(p.label) })),
    ];
  });
}

/** The account `agent`'s CLI is signed in to on `plan`, or null when signed out. Codex takes about a second. */
export function agentAccount(agent: AgentId, plan: string | null = null): Promise<AgentAccount | null> {
  return invoke<AgentAccount | null>("agent_session_agent_account", { agent, plan });
}

/**
 * How much of `agent`'s plan `plan` is used. Asks the CLI, which starts no
 * session and uses no quota, but takes several seconds. Rejects when the
 * CLI does not answer.
 */
export function planUsage(agent: AgentId, plan: string | null = null): Promise<PlanUsage> {
  return invoke<PlanUsage>("agent_session_plan_usage", { agent, plan });
}

/** Add a plan called `label` to `agent`. It starts signed out. Rejects with why a label cannot be used. */
export function addAgentPlan(agent: AgentId, label: string): Promise<AgentPlan> {
  return invoke<AgentPlan>("agent_session_add_plan", { agent, label });
}

/** Rename `agent`'s plan `plan`. Rejects with why a label cannot be used. */
export function renameAgentPlan(agent: AgentId, plan: string, label: string): Promise<void> {
  return invoke<void>("agent_session_rename_plan", { agent, plan, label });
}

/**
 * Remove `agent`'s plan `plan`. With `deleteFolder`, its folder goes too,
 * with the sign-in and the sessions the CLI kept there. Refused while a
 * running session uses it.
 */
export function removeAgentPlan(agent: AgentId, plan: string, deleteFolder: boolean): Promise<void> {
  return invoke<void>("agent_session_remove_plan", { agent, plan, deleteFolder });
}

/**
 * Save where `agent`'s CLI is. An empty `path` finds the CLI on PATH. Rejects
 * with the reason a location cannot be used. Leaves the on/off switch as it is.
 */
export function setAgentCliLocation(agent: AgentId, path: string | null): Promise<void> {
  return invoke<void>("agent_session_set_cli_location", { agent, path });
}

/** Save whether new sessions offer `agent`. Leaves its location as it is. */
export function setAgentCliEnabled(agent: AgentId, enabled: boolean): Promise<void> {
  return invoke<void>("agent_session_set_cli_enabled", { agent, enabled });
}

/** Where an update of one agent CLI is. Mirrors `cli_updates::UpdateStatus`. */
export type CliUpdateStatus =
  | { status: "idle" }
  | { status: "updating" }
  | { status: "updated"; version: string }
  | { status: "failed"; message: string };

/** One agent CLI's versions and update. Mirrors `cli_updates::CliUpdate`. */
export interface CliUpdate {
  agent: AgentId;
  /** The installed version as `x.y.z`, or null when not installed or not read yet. */
  installed: string | null;
  /** The latest version on the registry, or null when not checked. Always null for Cursor. */
  latest: string | null;
  updateAvailable: boolean;
  /** Why the last check could not read a version. */
  checkError: string | null;
  status: CliUpdateStatus;
}

/** Every agent CLI's versions and updates. Mirrors `cli_updates::CliUpdates`. */
export interface CliUpdates {
  /** Whether Automatic updates the CLIs by itself. */
  autoUpdate: boolean;
  /** When the registry was last checked, in Unix milliseconds. */
  checkedAt: number | null;
  agents: CliUpdate[];
}

/** The Tauri event that carries a new {@link CliUpdates} each time the update state changes. */
export const CLI_UPDATES_CHANGED_EVENT = "agent-cli-updates-changed";

/** The last versions read and each CLI's update state. Runs no check. */
export function getCliUpdates(): Promise<CliUpdates> {
  return invoke<CliUpdates>("get_cli_updates");
}

/** Read the installed and latest versions now. Takes a few seconds. */
export function checkCliUpdates(): Promise<CliUpdates> {
  return invoke<CliUpdates>("check_cli_updates");
}

/** Run `agent`'s own update command now. A failed update is in the returned state. */
export function updateAgentCli(agent: AgentId): Promise<CliUpdates> {
  return invoke<CliUpdates>("update_agent_cli", { agent });
}

/** Update every CLI with a newer version, one after another. */
export function updateAllAgentClis(): Promise<CliUpdates> {
  return invoke<CliUpdates>("update_all_agent_clis");
}

/** Save whether Automatic updates the agent CLIs by itself. */
export function setAutoUpdateAgentClis(enabled: boolean): Promise<void> {
  return invoke<void>("set_auto_update_agent_clis", { enabled });
}

/**
 * The window event Settings > Coding agents sends with the agents' setup
 * each time it checks them or saves a switch, so lists of agents elsewhere,
 * such as New Session's, match without running the CLIs again.
 */
export const AGENT_CLIS_CHANGED_EVENT = "agent-clis-changed";

/** Send {@link AGENT_CLIS_CHANGED_EVENT} with `agents`. */
export function announceAgentClis(agents: AgentSetup[]): void {
  window.dispatchEvent(new CustomEvent<AgentSetup[]>(AGENT_CLIS_CHANGED_EVENT, { detail: agents }));
}

/** The agents an {@link AGENT_CLIS_CHANGED_EVENT} carries, or null for any other event. */
export function announcedAgentClis(event: Event): AgentSetup[] | null {
  return event instanceof CustomEvent && Array.isArray(event.detail) ? (event.detail as AgentSetup[]) : null;
}

/**
 * Whether `project`'s folder is trusted for a session of `agent` (any agent
 * when null), and what its settings and git would do. A folder trusted before
 * Automatic showed Cursor's settings needs trust again for Cursor when it
 * holds any.
 */
export function folderTrust(project: string, agent: AgentId | null = null): Promise<FolderTrust> {
  return invoke<FolderTrust>("agent_session_folder_trust", { project, agent });
}

/** What `trust` showed the user of its folder, to send back. Leaves out the project folder. */
export function shownFolder({ fingerprint, git }: FolderTrust): ShownFolder {
  if (git === null) return { fingerprint, git: null };
  switch (git.state) {
    case "scanned":
      return { fingerprint, git: { state: "scanned", fingerprint: git.scan.fingerprint } };
    default:
      return { fingerprint, git: { state: git.state } };
  }
}

/** One text for everything `trust` showed, its project folder included, so two reviews can be compared. */
export function reviewFingerprint(trust: FolderTrust): string {
  return JSON.stringify([shownFolder(trust), trust.project ? shownFolder(trust.project) : null]);
}

/** Trust `project`'s folder for sessions and git actions. Fails if it changed since `trust` was read. */
export function trustFolder(project: string, trust: FolderTrust): Promise<void> {
  return invoke<void>("agent_session_trust_folder", { project, shown: shownFolder(trust) });
}

/** The models `agent` offers on `plan`, with the effort levels each accepts. */
export function listModels(agent: AgentId, plan: string | null = null): Promise<ModelOption[]> {
  return invoke<ModelOption[]>("agent_session_models", { agent, plan });
}

/**
 * The model and effort `agent`'s settings name for `project`'s folder on
 * `plan`, used when a session chooses none. Null where the settings name nothing.
 */
export function settingsDefaultChoice(project: string, agent: AgentId, plan: string | null = null): Promise<ModelChoice> {
  return invoke<ModelChoice>("agent_session_default_choice", { project, agent, plan });
}

/** A git worktree Automatic made for a session. Mirrors `SessionWorktree`. */
export interface SessionWorktree {
  /** The worktree folder. */
  folder: string;
  /** The new branch checked out in it. */
  branch: string;
  /** Steps after creating it that did not work. The worktree is usable. */
  warnings: string[];
  /** The branch Automatic started `branch` from, which the session merges back into. Null from a detached HEAD. */
  startBranch?: string | null;
  /** Already trusted when its settings add nothing to the trusted project folder's. */
  trust: FolderTrust;
}

/** The trust of one folder of a session set. Mirrors `SetFolderTrust` in `commands/session_sets.rs`. */
export interface SetFolderTrust {
  /** The repository, or null for the session's own folder around them. */
  repository: string | null;
  trust: FolderTrust;
}

/** A folder with a worktree per repository, made for a session. Mirrors `SessionSet`. */
export interface SessionSet {
  /** The folder the agent runs in. */
  folder: string;
  /** The new branch, the same in every repository. */
  branch: string;
  repositories: { name: string; folder: string; startBranch: string | null }[];
  /** Steps that did not work. The folder is usable. */
  warnings: string[];
  trust: SetFolderTrust[];
}

/** Make a folder with a worktree of each of `repositories` of `project`, on the new branch `branch`. All are made, or none. */
export function createSessionSet(project: string, branch: string, repositories: readonly string[], agent: AgentId | null = null): Promise<SessionSet> {
  return invoke<SessionSet>("agent_session_create_set", { project, branch, repositories, agent });
}

/** The trust now of the session folder `folder` and its worktrees `repositories`. */
export function sessionSetTrust(project: string, folder: string, repositories: readonly string[], agent: AgentId | null = null): Promise<SetFolderTrust[]> {
  return invoke<SetFolderTrust[]>("agent_session_set_trust", { project, folder, repositories, agent });
}

/** Trust each folder of `reviews` as shown. Trusts none of them when one changed since. */
export function trustSessionSet(project: string, folder: string, reviews: readonly SetFolderTrust[]): Promise<void> {
  return invoke<void>("agent_session_trust_set", {
    project,
    folder,
    accepted: reviews.map(acceptedFolder),
  });
}

/** The trust now of the project's own folders of `repositories`, before they are added to a session. */
export function reviewAddedRepositories(sessionId: string, repositories: readonly string[]): Promise<SetFolderTrust[]> {
  return invoke<SetFolderTrust[]>("agent_session_review_added", { sessionId, repositories });
}

/**
 * Add `repositories` to a session that runs in its own folder of worktrees.
 * `accepted` are the reviews of {@link reviewAddedRepositories} the user
 * trusted. Refused while one of them is not trusted. Returns the new
 * worktrees with their own trust.
 */
export function addSessionRepositories(sessionId: string, repositories: readonly string[], accepted: readonly SetFolderTrust[]): Promise<SessionSet> {
  return invoke<SessionSet>("agent_session_add_repositories", { sessionId, repositories, accepted: accepted.map(acceptedFolder) });
}

/** `review` as accepted by the user, for the backend to check. */
function acceptedFolder({ repository, trust }: SetFolderTrust) {
  return { repository, shown: shownFolder(trust), shownProject: trust.project ? shownFolder(trust.project) : null };
}

/** The folders of `reviews` the user must still trust. Pure. */
export function untrustedFolders(reviews: readonly SetFolderTrust[]): SetFolderTrust[] {
  return reviews.filter((r) => !r.trust.trusted);
}

/** Which repositories a session worktree can be made from. Mirrors `SessionRepositories`. */
export interface SessionRepositories {
  /** The project folder is a git repository, so worktrees are made from it. */
  projectIsRepository: boolean;
  /** When the folder is not a repository: the repositories directly inside it, by folder name. */
  repositories: string[];
}

/** Which repositories a session worktree of `project` can be made from. */
export function worktreeRepositories(project: string): Promise<SessionRepositories> {
  return invoke<SessionRepositories>("agent_session_worktree_repositories", { project });
}

/**
 * Create a worktree on the new branch `branch`, from `project`'s folder, or
 * from `repository` inside it when the folder is not a repository.
 */
export function createWorktree(
  project: string,
  branch: string,
  repository: string | null = null,
  agent: AgentId | null = null,
): Promise<SessionWorktree> {
  return invoke<SessionWorktree>("agent_session_create_worktree", { project, branch, repository, agent });
}

/** A worktree checked out for a session, before its agent config is copied. Mirrors `CreatedWorktree`. */
export interface CheckedOutWorktree {
  /** The worktree folder. */
  folder: string;
  /** The new branch checked out in it. */
  branch: string;
  /** Steps after checking it out that did not work. */
  warnings: string[];
  /** The branch Automatic started `branch` from. Null from a detached HEAD. */
  startBranch?: string | null;
}

/**
 * The first half of {@link createWorktree}: check out a worktree on the new
 * branch `branch`, with no agent config yet. Call {@link finishWorktree}
 * before a session starts in it.
 */
export function checkOutWorktree(
  project: string,
  branch: string,
  repository: string | null = null,
): Promise<CheckedOutWorktree> {
  return invoke<CheckedOutWorktree>("agent_session_check_out_worktree", { project, branch, repository });
}

/**
 * The second half of {@link createWorktree}: copy `project`'s agent config
 * into its worktree `worktree`, then read its trust for `agent`. The
 * result's warnings are the copy's only. Safe to repeat.
 */
export function finishWorktree(project: string, worktree: string, agent: AgentId | null = null): Promise<SessionWorktree> {
  return invoke<SessionWorktree>("agent_session_finish_worktree", { project, worktree, agent });
}

/** Whether a worktree of `project` is trusted for `agent` (any when null), and what its settings and git would do now. */
export function worktreeTrust(project: string, worktree: string, agent: AgentId | null = null): Promise<FolderTrust> {
  return invoke<FolderTrust>("agent_session_worktree_trust", { project, worktree, agent });
}

/**
 * Trust a worktree of `project` for sessions and git actions, and the
 * project folder when `trust` showed it. Fails, trusting neither, if either
 * changed since `trust` was read.
 */
export function trustWorktree(project: string, worktree: string, trust: FolderTrust): Promise<void> {
  return invoke<void>("agent_session_trust_worktree", {
    project,
    worktree,
    shown: shownFolder(trust),
    shownProject: trust.project ? shownFolder(trust.project) : null,
  });
}

/** A default branch name for a session worktree: `session/<date>-<4 hex>`. */
export function defaultWorktreeBranch(now: Date = new Date()): string {
  const date = now.toISOString().slice(0, 10).replace(/-/g, "");
  const suffix = Math.floor(Math.random() * 0x10000)
    .toString(16)
    .padStart(4, "0");
  return `session/${date}-${suffix}`;
}

/**
 * Start a session in `project`'s folder, or in `worktree` when given.
 * `project` is a local_key or name. `choice` sets the model and effort;
 * null parts keep the CLI's own. `permissionMode` sets how much the agent
 * asks before it acts; one `agent` does not offer changes as {@link modeFor} says.
 * `plan` is the agent's plan; null is its Default plan.
 * `labels.title` names the session instead of its first message, and
 * `labels.externalRef` names the work it is for, such as `owner/repo#12`.
 * `labels.taskLink` is the tracker task it is for, and `labels.moveTask` the
 * ticked box that changes its status.
 * `workType` is the id of the work type whose instructions the session gets;
 * null adds none, not even the user's own for General.
 * `set` starts it in a folder {@link createSessionSet} made, instead of `worktree`.
 * The backend refuses a title or reference that is not one short line.
 */
export function startSession(
  project: string,
  agent: AgentId,
  choice: ModelChoice = DEFAULT_CHOICE,
  permissionMode: PermissionMode = DEFAULT_MODE,
  worktree: { folder: string; branch: string; startBranch?: string | null } | null = null,
  plan: string | null = null,
  labels: { title?: string; externalRef?: string; taskLink?: TaskLink | null; moveTask?: MoveTask } = {},
  workType: string | null = null,
  set: SessionSet | null = null,
): Promise<string> {
  return invoke<string>("agent_session_start", {
    ...(set === null
      ? {}
      : { set: { folder: set.folder, branch: set.branch, repositories: set.repositories.map(({ name, startBranch }) => ({ name, startBranch })) } }),
    project,
    agent,
    plan,
    model: choice.model,
    effort: choice.effort,
    permissionMode: modeFor(agent, permissionMode),
    worktree,
    title: labels.title ?? null,
    externalRef: labels.externalRef ?? null,
    taskLink: labels.taskLink ?? null,
    ...(labels.moveTask === undefined ? {} : { moveTask: labels.moveTask }),
    workType,
  });
}

/**
 * The efforts on offer for `model`. With no model chosen, the efforts of
 * `defaultModel` (the model the session will use, when the caller knows it),
 * else of the model the CLI marks as its default, or when nothing says which
 * that is, only the efforts every model accepts.
 */
export function effortsFor(models: ModelOption[], model: string | null, defaultModel: string | null = null): string[] {
  if (model !== null) return models.find((m) => m.id === model)?.efforts ?? [];
  const known = defaultModel === null ? undefined : models.find((m) => m.id === defaultModel);
  if (known) return known.efforts;
  const fallback = models.find((m) => m.isDefault);
  if (fallback) return fallback.efforts;
  if (models.length === 0) return [];
  return models[0].efforts.filter((e) => models.every((m) => m.efforts.includes(e)));
}

/**
 * `choice` with any part the models no longer offer reset to the default.
 * A saved choice can name a model the account has lost. With no model,
 * the effort is checked against `defaultModel`'s, as {@link effortsFor}.
 */
export function fitChoice(choice: ModelChoice, models: ModelOption[], defaultModel: string | null = null): ModelChoice {
  const model = choice.model !== null && models.some((m) => m.id === choice.model) ? choice.model : null;
  const effort =
    choice.effort !== null && effortsFor(models, model, defaultModel).includes(choice.effort) ? choice.effort : null;
  return { model, effort };
}

/**
 * Effort names that capitalising alone would get wrong. A Map, so an effort
 * named like an Object member, such as "constructor", is not found in it.
 */
const EFFORT_LABELS: ReadonlyMap<string, string> = new Map([
  ["xhigh", "XHigh"],
  ["extra-high", "Extra high"],
  // Cursor's thinking setting, on some older models.
  ["true", "On"],
  ["false", "Off"],
]);

/** "xhigh" → "XHigh", "medium" → "Medium", "true" → "On". */
export function effortLabel(effort: string): string {
  return EFFORT_LABELS.get(effort) ?? effort.charAt(0).toUpperCase() + effort.slice(1);
}

/**
 * The label of `effort` with what it sets: "Thinking On" for a model whose
 * effort turns thinking on or off, else as {@link effortLabel}.
 */
export function effortChoiceLabel(effort: string, model: ModelOption | undefined): string {
  return model?.effortKind === "thinking" ? `Thinking ${effortLabel(effort)}` : effortLabel(effort);
}

const EFFORT_SHORT_LABELS: ReadonlyMap<string, string> = new Map([
  ["minimal", "XS"],
  ["low", "S"],
  ["medium", "M"],
  ["high", "L"],
  ["xhigh", "XL"],
  ["extra-high", "XL"],
  ["max", "Max"],
]);

/** The size label for `effort` in the session footer: "medium" → "M". */
export function effortShortLabel(effort: string): string {
  return EFFORT_SHORT_LABELS.get(effort) ?? effortLabel(effort);
}

/** The provider name for `agent` in the session footer. */
export function providerLabel(agent: AgentId): string {
  switch (agent) {
    case "claude":
      return "Claude";
    case "codex":
      return "Codex";
    case "cursor":
      return "Cursor";
  }
}

/** A Claude model id, with an optional date suffix: claude-opus-5-5-20261201. */
const CLAUDE_MODEL_ID = /^claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?$/;

/**
 * The short name for a model id in the session footer:
 * "claude-opus-5-5" → "Opus 5.5", "opus" → "Opus". Ids in any other form,
 * such as Codex's, are shown as they are.
 */
export function modelShortLabel(model: string): string {
  const match = CLAUDE_MODEL_ID.exec(model);
  if (match) {
    const [, family, major, minor] = match;
    const name = family.charAt(0).toUpperCase() + family.slice(1);
    return minor === undefined ? `${name} ${major}` : `${name} ${major}.${minor}`;
  }
  if (/^[a-z]+$/.test(model)) return model.charAt(0).toUpperCase() + model.slice(1);
  return model;
}

/**
 * The model family of a model name: "fable" for "fable" and "claude-fable-5",
 * "opus" for "claude-opus-5-5". Null for a name with no family, such as Codex's.
 */
export function modelFamily(model: string): string | null {
  const match = CLAUDE_MODEL_ID.exec(model);
  if (match) return match[1];
  if (/^[a-z]+$/.test(model)) return model;
  return null;
}

/**
 * Whether a plan limit shows while `selectedModel` is chosen. A limit for
 * every model always shows. A limit for one model shows only while a model
 * of that family is selected, so the Fable limit stays hidden for Haiku.
 */
export function limitApplies(limit: UsageLimit, selectedModel: string | null): boolean {
  if (limit.model === null) return true;
  if (selectedModel === null) return false;
  return modelFamily(selectedModel) === limit.model.toLowerCase();
}

// ── Model ids, groups and pins ───────────────────────────────────────────────

/**
 * A Cursor model id without the settings Cursor once put in brackets:
 * "claude-opus-5-5[effort=medium]" → "claude-opus-5-5", "default[]" →
 * "default". Cursor now takes the bare name and the effort apart, so a saved
 * bracketed id is read as its name. Mirrors `cursor_bare_model` in
 * `agent_sessions/choice.rs`.
 */
export function cursorBareModel(id: string): string {
  const at = id.indexOf("[");
  return at > 0 ? id.slice(0, at) : id;
}

/** The keys Cursor's bracketed ids used for the effort. */
const CURSOR_BRACKET_EFFORT_KEYS = ["effort", "reasoning", "reasoning_effort", "thinking"];

/**
 * The effort in a bracketed Cursor id: "max" for
 * "claude-opus-5-5[context=300k,effort=max]". Null when there is none.
 * Mirrors `cursor_bracket_effort` in `agent_sessions/choice.rs`.
 */
export function cursorBracketEffort(id: string): string | null {
  const match = /\[(.*)\]$/.exec(id);
  if (!match) return null;
  for (const pair of match[1].split(",")) {
    const [key, value] = pair.split("=");
    if (value && CURSOR_BRACKET_EFFORT_KEYS.includes(key)) return value;
  }
  return null;
}

/** `model` as `agent` takes it today: Cursor's bracketed ids become bare names. */
function currentModelId(agent: AgentId, model: string): string {
  return agent === "cursor" ? cursorBareModel(model) : model;
}

/** The group of models whose provider Automatic does not know. Listed last. */
export const OTHER_GROUP = "Other";

/** One heading of the All models list and its models. `group` null: no heading. */
export interface ModelGroup {
  group: string | null;
  models: ModelOption[];
}

/**
 * `models` by group, in the order each group first appears, with
 * {@link OTHER_GROUP} last. Models keep their order within a group.
 */
export function groupModels(models: ModelOption[]): ModelGroup[] {
  const groups: ModelGroup[] = [];
  for (const m of models) {
    const found = groups.find((g) => g.group === m.group);
    if (found) found.models.push(m);
    else groups.push({ group: m.group, models: [m] });
  }
  return [...groups.filter((g) => g.group !== OTHER_GROUP), ...groups.filter((g) => g.group === OTHER_GROUP)];
}

/** The models whose label, id or group holds `query`, ignoring case. Every model for a blank query. */
export function searchModels(models: ModelOption[], query: string): ModelOption[] {
  const q = query.trim().toLowerCase();
  if (q === "") return models;
  return models.filter(
    (m) => m.label.toLowerCase().includes(q) || m.id.toLowerCase().includes(q) || (m.group ?? "").toLowerCase().includes(q),
  );
}

/** Cursor's id for Auto, which picks a model for each request. */
const CURSOR_AUTO = "default";

/** The Cursor groups whose first model is pinned at the start, in this order. */
const CURSOR_STARTING_GROUPS = ["Claude", "GPT", "Gemini", "Grok", "Composer"];

/**
 * The models pinned to the picker's main list before the user changes the
 * pins: Claude Code's aliases (ids without a `claude-` prefix); Codex's
 * newest model of each line (the first of each group) and every model with
 * no line; Cursor's Auto, its CLI default `cliDefault`, and the first model
 * of each big provider. Only ids `models` holds, each once.
 */
export function startingPins(agent: AgentId, models: ModelOption[], cliDefault: string | null): string[] {
  const ids = (() => {
    switch (agent) {
      case "claude":
        return models.filter((m) => !m.id.startsWith("claude-")).map((m) => m.id);
      case "codex":
        return groupModels(models).flatMap((g) => (g.group === null ? g.models : g.models.slice(0, 1)).map((m) => m.id));
      case "cursor": {
        const firsts = CURSOR_STARTING_GROUPS.map((group) => models.find((m) => m.group === group)?.id);
        return [CURSOR_AUTO, cliDefault, ...firsts].filter((id): id is string => typeof id === "string");
      }
    }
  })();
  return [...new Set(ids)].filter((id) => models.some((m) => m.id === id));
}

const PINS_KEY = "automatic.agentSessions.pins";

/**
 * The models the user pinned for `agent`, or null when they never changed
 * the pins. Pins are kept on this machine, for every project.
 */
export function savedPins(agent: AgentId): string[] | null {
  try {
    const raw = localStorage.getItem(`${PINS_KEY}:${agent}`);
    if (raw === null) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed) || !parsed.every((id): id is string => typeof id === "string")) {
      console.warn(`[agent-sessions] ignored the saved ${agent} pins: not a list of model ids`);
      return null;
    }
    return parsed;
  } catch (e: unknown) {
    console.warn(`[agent-sessions] could not read the saved ${agent} pins`, e);
    return null;
  }
}

/** Remember the models pinned for `agent`. */
export function savePins(agent: AgentId, pins: readonly string[]): void {
  try {
    localStorage.setItem(`${PINS_KEY}:${agent}`, JSON.stringify(pins));
  } catch (e: unknown) {
    console.warn(`[agent-sessions] could not save the ${agent} pins`, e);
  }
}

/** `pins` with `id` added at the end, or removed when it is there. */
export function togglePin(pins: readonly string[], id: string): string[] {
  return pins.includes(id) ? pins.filter((p) => p !== id) : [...pins, id];
}

const MODEL_KEY = "automatic.agentSessions.model";
const EFFORT_KEY = "automatic.agentSessions.effort";

// JSON-encoded parts keep a project name with dots from colliding with
// another project's key.
function modelKey(project: string, agent: AgentId): string {
  return `${MODEL_KEY}:${JSON.stringify([project, agent])}`;
}

function effortKey(project: string, agent: AgentId, model: string | null): string {
  return `${EFFORT_KEY}:${JSON.stringify([project, agent, model ?? ""])}`;
}

/**
 * The model last chosen for `agent` in `project`, or null for the CLI's
 * default. `project` is a local_key or name.
 */
export function savedModel(project: string, agent: AgentId): string | null {
  return savedModelEntry(project, agent) ?? null;
}

/**
 * The model last chosen for `agent` in `project`: null for the CLI's
 * default, undefined when the user never chose one there.
 */
function savedModelEntry(project: string, agent: AgentId): string | null | undefined {
  try {
    const raw = localStorage.getItem(modelKey(project, agent));
    if (raw === null) return undefined;
    return raw === "" ? null : currentModelId(agent, raw);
  } catch (e: unknown) {
    // Storage can be unavailable. The next layer then decides.
    console.warn("[agent-sessions] could not read the saved model", e);
    return undefined;
  }
}

/** Remember the model chosen for `agent` in `project`. Null remembers the CLI's default. */
export function saveModel(project: string, agent: AgentId, model: string | null): void {
  try {
    localStorage.setItem(modelKey(project, agent), model ?? "");
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the model", e);
  }
}

const LAST_DEFAULT_MODEL_KEY = "automatic.agentSessions.lastDefaultModel";

function lastDefaultModelKey(project: string, agent: AgentId): string {
  return `${LAST_DEFAULT_MODEL_KEY}:${JSON.stringify([project, agent])}`;
}

/**
 * The model `agent` last reported in `project` for a session started with
 * no model chosen, or null. It is kept per project because a project's own
 * settings can name a model.
 */
export function lastDefaultModel(project: string, agent: AgentId): string | null {
  try {
    const raw = localStorage.getItem(lastDefaultModelKey(project, agent));
    return raw === null ? null : currentModelId(agent, raw);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not read the last default model", e);
    return null;
  }
}

/** Remember the model `agent` reported in `project` for a session with no model chosen. */
export function saveLastDefaultModel(project: string, agent: AgentId, model: string): void {
  try {
    localStorage.setItem(lastDefaultModelKey(project, agent), model);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the last default model", e);
  }
}

/**
 * The model and effort the CLI will use when a session chooses none, as far
 * as Automatic can tell. The model comes from the settings, else the model
 * the CLI marks as its default, else the model it last reported. The effort
 * comes from the settings, else the default effort of `model`, or of the
 * default model when `model` is null. Null where nothing says.
 */
export function cliDefaultChoice(
  models: ModelOption[],
  settings: ModelChoice,
  lastReported: string | null,
  model: string | null,
): ModelChoice {
  const defaultModel = settings.model ?? models.find((m) => m.isDefault)?.id ?? lastReported;
  const inUse = model ?? defaultModel;
  const effort = settings.effort ?? models.find((m) => m.id === inUse)?.defaultEffort ?? null;
  return { model: defaultModel, effort };
}

/**
 * The effort last chosen for `model` in `project`, or null for Default
 * effort. A model never used there has no entry, so it starts at Default.
 */
export function savedEffort(project: string, agent: AgentId, model: string | null): string | null {
  return savedEffortEntry(project, agent, model) ?? null;
}

/**
 * The effort last chosen for `model` in `project`: null for Default effort,
 * undefined when the user never chose one for that model there.
 */
function savedEffortEntry(project: string, agent: AgentId, model: string | null): string | null | undefined {
  try {
    const raw = localStorage.getItem(effortKey(project, agent, model));
    if (raw === null) return agent === "cursor" ? bracketEffortOfSavedModel(project, model) : undefined;
    return raw === "" ? null : raw;
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not read the saved effort", e);
    return undefined;
  }
}

/**
 * The effort a Cursor model saved in `project` before Cursor took bare names
 * carried in its brackets, when that saved model is `model`. Undefined when
 * there is none, so later layers decide. {@link fitChoice} drops it when the
 * model does not list it.
 */
function bracketEffortOfSavedModel(project: string, model: string | null): string | undefined {
  const raw = localStorage.getItem(modelKey(project, "cursor"));
  if (raw === null || model === null || cursorBareModel(raw) !== model) return undefined;
  return cursorBracketEffort(raw) ?? undefined;
}

/**
 * Remember the effort chosen for `model` in `project`. Default effort is
 * kept as an empty entry, so it still wins over the Settings default.
 */
export function saveEffort(project: string, agent: AgentId, model: string | null, effort: string | null): void {
  try {
    localStorage.setItem(effortKey(project, agent, model), effort ?? "");
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the effort", e);
  }
}

/**
 * The choice when `model` is picked in `project`: the effort that model last
 * used there, else the effort a later layer in `fallbacks` gives that model,
 * fitted to the models offered. Picking a model never carries over the
 * effort of the model before it.
 */
export function choiceForModel(
  project: string,
  agent: AgentId,
  model: string | null,
  models: ModelOption[],
  fallbacks: readonly StartLayer[] = [],
  defaultModel: string | null = null,
): ModelChoice {
  const picked: StartLayer = { [agent]: { model, effort: savedEffortEntry(project, agent, model) } };
  return fitChoice(resolveStart([picked, ...fallbacks])[agent], models, defaultModel);
}

/**
 * The model and effort a chat starts with in `project`: the project's last
 * pick, else the first layer in `fallbacks` that names one. A model the list
 * does not offer is skipped, so the next layer decides. Each model keeps its
 * own effort.
 */
export function startingChoice(
  project: string,
  agent: AgentId,
  models: ModelOption[],
  fallbacks: readonly StartLayer[] = [],
  defaultModel: string | null = null,
): ModelChoice {
  const layers = [lastPickLayer(project), ...fallbacks].map((layer) => offeredOnly(layer, agent, models));
  return fitChoice(resolveStart(layers)[agent], models, defaultModel);
}

/** `layer` without its choice for `agent` when it names a model the list does not offer. */
function offeredOnly(layer: StartLayer, agent: AgentId, models: ModelOption[]): StartLayer {
  const model = layer[agent]?.model;
  if (typeof model !== "string" || models.some((m) => m.id === model)) return layer;
  return { ...layer, [agent]: undefined };
}

/**
 * The project's last picks as a layer for {@link resolveStart}: each agent's
 * last model with that model's effort, and the last permission mode. A
 * project keeps no agent or worktree choice, so those defer to later layers.
 */
export function lastPickLayer(project: string): StartLayer {
  const layer: StartLayer = {};
  for (const agent of AGENT_IDS) {
    const model = savedModelEntry(project, agent);
    // Before Default effort was stored, choosing it removed the entry. A
    // missing effort for the last-picked model therefore means Default.
    if (model !== undefined) layer[agent] = { model, effort: savedEffortEntry(project, agent, model) ?? null };
  }
  const mode = savedModeEntry(project);
  if (mode !== undefined) layer.permission_mode = mode;
  return layer;
}

// ── New session defaults ─────────────────────────────────────────────────────

/** The agents a session can run, in picker order. */
export const AGENT_IDS: readonly AgentId[] = ["claude", "codex", "cursor"];

/** The full name of each agent. Mirrors `AgentKind::label`. */
export const AGENT_LABELS: Record<AgentId, string> = { claude: "Claude Code", codex: "Codex", cursor: "Cursor" };

/**
 * What a new chat starts with. Mirrors `SessionDefaults` in
 * `src-tauri/src/core/settings.rs`, field names included, because it is
 * stored in settings.json as `agent_session_defaults`. A project can later
 * hold its own.
 */
export interface SessionDefaults {
  agent: AgentId;
  /** The plan of `agent`, by id. Missing or null: its Default plan. */
  plan?: string | null;
  claude: ModelChoice;
  codex: ModelChoice;
  cursor: ModelChoice;
  /** Never "allowAll": the user confirms that for each session. A mode the
   * chosen agent does not offer starts in that agent's default instead. */
  permission_mode: PermissionMode;
  /** True to start in a new git worktree instead of the project folder. */
  worktree: boolean;
  /** The work type the New session screen starts with, by id. Missing: General. */
  work_type?: string;
}

/** What a chat starts with when no layer says otherwise. */
export const FALLBACK_SESSION_DEFAULTS: SessionDefaults = {
  agent: "claude",
  claude: DEFAULT_CHOICE,
  codex: DEFAULT_CHOICE,
  cursor: DEFAULT_CHOICE,
  permission_mode: DEFAULT_MODE,
  worktree: false,
};

/**
 * One source of what a new chat starts with, such as the project's last
 * pick or the Settings default. A missing field, or a missing model or
 * effort, leaves the choice to the next layer.
 */
export interface StartLayer {
  agent?: AgentId;
  /** The plan of this layer's `agent`. Counts only with `agent`. */
  plan?: string | null;
  claude?: Partial<ModelChoice>;
  codex?: Partial<ModelChoice>;
  cursor?: Partial<ModelChoice>;
  permission_mode?: PermissionMode;
  worktree?: boolean;
  work_type?: string;
}

/**
 * What a new chat starts with, from `layers` in priority order: for each
 * value, the first layer that sets it wins, then the fallback. An effort
 * belongs to a model, so a layer's effort counts only when that layer names
 * the chosen model or names no model. Allow all is skipped, so a chat never
 * starts with checks off. Pure: the caller reads storage and settings.
 */
export function resolveStart(layers: readonly StartLayer[]): SessionDefaults {
  const first = <T>(pick: (layer: StartLayer) => T | undefined, fallback: T): T => {
    for (const layer of layers) {
      const value = pick(layer);
      if (value !== undefined) return value;
    }
    return fallback;
  };
  const choice = (agent: AgentId): ModelChoice => {
    const model = first((layer) => layer[agent]?.model, null);
    const effort = first((layer) => {
      const named = layer[agent];
      if (named?.model !== undefined && named.model !== model) return undefined;
      return named?.effort;
    }, null);
    return { model, effort };
  };
  // A plan belongs to its agent, so it comes from the layer that set the agent.
  const agentLayer = layers.find((layer) => layer.agent !== undefined);
  const workType = first((layer) => layer.work_type, undefined);
  return {
    agent: agentLayer?.agent ?? FALLBACK_SESSION_DEFAULTS.agent,
    ...(agentLayer?.plan ? { plan: agentLayer.plan } : {}),
    claude: choice("claude"),
    codex: choice("codex"),
    cursor: choice("cursor"),
    permission_mode: first(
      (layer) => (layer.permission_mode === "allowAll" ? undefined : layer.permission_mode),
      FALLBACK_SESSION_DEFAULTS.permission_mode,
    ),
    worktree: first((layer) => layer.worktree, FALLBACK_SESSION_DEFAULTS.worktree),
    ...(workType === undefined ? {} : { work_type: workType }),
  };
}

/**
 * Parse `agent_session_defaults` from settings.json. The backend already
 * replaces values it does not accept, so this only guards the shape. Anything
 * unexpected reads as the fallback for that value.
 */
export function parseSessionDefaults(raw: unknown): SessionDefaults {
  const record = isRecord(raw) ? raw : {};
  const agent = AGENT_IDS.find((a) => a === record.agent) ?? FALLBACK_SESSION_DEFAULTS.agent;
  const mode =
    // Read only is Cursor's alone, so it is never a default for every agent.
    PERMISSION_MODES.find((m) => m === record.permission_mode && m !== "allowAll" && m !== "readOnly") ??
    FALLBACK_SESSION_DEFAULTS.permission_mode;
  return {
    agent,
    ...(typeof record.plan === "string" && /^[0-9a-f]{32}$/.test(record.plan) ? { plan: record.plan } : {}),
    claude: parseChoice(record.claude),
    codex: parseChoice(record.codex),
    cursor: parseCursorChoice(record.cursor),
    permission_mode: mode,
    worktree: record.worktree === true,
    ...(typeof record.work_type === "string" && /^[a-z0-9-]{1,100}$/.test(record.work_type) ? { work_type: record.work_type } : {}),
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseChoice(raw: unknown): ModelChoice {
  if (!isRecord(raw)) return DEFAULT_CHOICE;
  const text = (value: unknown) => (typeof value === "string" && value !== "" ? value : null);
  return { model: text(raw.model), effort: text(raw.effort) };
}

/** {@link parseChoice}, with a bracketed Cursor id saved before Cursor took bare names read as its name. */
function parseCursorChoice(raw: unknown): ModelChoice {
  const choice = parseChoice(raw);
  if (choice.model === null) return choice;
  // The bracket's effort, when no effort was saved apart from it. A start fits it to the model's efforts.
  return { model: cursorBareModel(choice.model), effort: choice.effort ?? cursorBracketEffort(choice.model) };
}

const MODE_KEY = "automatic.agentSessions.mode";

/**
 * The permission mode a new chat in `project` starts in: the last one the
 * user picked there, else the first layer in `fallbacks` that sets one,
 * else Ask. `project` is a local_key or name.
 *
 * Allow all is never saved, so it is never the starting mode. The user
 * confirms it for each session.
 */
export function savedMode(project: string, fallbacks: readonly StartLayer[] = []): PermissionMode {
  return resolveStart([lastPickLayer(project), ...fallbacks]).permission_mode;
}

/** The mode last picked in `project`, or undefined for none, an unknown one or Allow all. */
function savedModeEntry(project: string): PermissionMode | undefined {
  try {
    const raw = localStorage.getItem(`${MODE_KEY}.${project}`);
    const known = PERMISSION_MODES.find((m) => m === raw && m !== "allowAll");
    if (raw !== null && known === undefined) {
      console.warn("[agent-sessions] ignored an unknown saved permission mode", raw);
    }
    return known;
  } catch (e: unknown) {
    // Storage can be unavailable. The next layer then decides.
    console.warn("[agent-sessions] could not read the saved permission mode", e);
    return undefined;
  }
}

/**
 * Remember the mode the user picked in `project`. Allow all leaves the
 * saved mode as it was, so a later chat cannot start with checks off.
 */
export function saveMode(project: string, mode: PermissionMode): void {
  if (mode === "allowAll") return;
  try {
    localStorage.setItem(`${MODE_KEY}.${project}`, mode);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the permission mode", e);
  }
}

const QUEUE_ARCHIVE_KEY = "automatic.agentSessions.queueArchive";

/**
 * Whether "Add to merge queue" in `project` also archives the chat after
 * its merge: the last choice made there, else false. `project` is a
 * local_key or name.
 */
export function savedQueueArchive(project: string): boolean {
  try {
    return localStorage.getItem(`${QUEUE_ARCHIVE_KEY}.${project}`) === "true";
  } catch (e: unknown) {
    // Storage can be unavailable. Keeping the chat is the safe choice.
    console.warn("[agent-sessions] could not read the saved merge queue choice", e);
    return false;
  }
}

/** Remember whether the user chose to archive the chat after its merge in `project`. */
export function saveQueueArchive(project: string, archiveAfter: boolean): void {
  try {
    localStorage.setItem(`${QUEUE_ARCHIVE_KEY}.${project}`, String(archiveAfter));
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the merge queue choice", e);
  }
}

const COMMIT_CHOICE_KEY = "automatic.agentSessions.commitChoice";

/**
 * The id of the entry last picked in the Commit button's menu in `project`,
 * or null when none was. `project` is a local_key or name.
 */
export function savedCommitChoice(project: string): string | null {
  try {
    return localStorage.getItem(`${COMMIT_CHOICE_KEY}.${project}`);
  } catch (e: unknown) {
    // Storage can be unavailable. The button is then a plain Commit.
    console.warn("[agent-sessions] could not read the saved commit choice", e);
    return null;
  }
}

/** Remember the entry the user picked in the Commit button's menu in `project`. */
export function saveCommitChoice(project: string, choiceId: string): void {
  try {
    localStorage.setItem(`${COMMIT_CHOICE_KEY}.${project}`, choiceId);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the commit choice", e);
  }
}

/**
 * How much of a session's conversation to show. A display preference only:
 * the agent and the saved transcript are the same in every setting.
 */
export type Verbosity = "all" | "hideTools";

export const VERBOSITIES: readonly Verbosity[] = ["all", "hideTools"];

export const DEFAULT_VERBOSITY: Verbosity = "all";

/** The picker label for `verbosity`. */
export function verbosityLabel(verbosity: Verbosity): string {
  switch (verbosity) {
    case "all":
      return "All messages";
    case "hideTools":
      return "Hide tool calls";
  }
}

/**
 * Whether to draw `entry` at `verbosity`. Hiding tool calls hides failed
 * ones too: the agent's reply explains a failure. Permission requests are
 * not entries, so a pending request always shows.
 */
export function isEntryVisible(entry: TranscriptEntry, verbosity: Verbosity): boolean {
  return verbosity === "all" || entry.kind !== "tool";
}

const VERBOSITY_KEY = "automatic.agentSessions.verbosity";

/** The verbosity last chosen in any session, or the default. */
export function savedVerbosity(): Verbosity {
  try {
    const raw = localStorage.getItem(VERBOSITY_KEY);
    const known = VERBOSITIES.find((v) => v === raw);
    if (raw !== null && known === undefined) {
      console.warn("[agent-sessions] ignored an unknown saved verbosity", raw);
    }
    return known ?? DEFAULT_VERBOSITY;
  } catch (e: unknown) {
    // Storage can be unavailable. The default shows everything, so nothing
    // is hidden by mistake.
    console.warn("[agent-sessions] could not read the saved verbosity", e);
    return DEFAULT_VERBOSITY;
  }
}

/** Remember the verbosity for every session. */
export function saveVerbosity(verbosity: Verbosity): void {
  try {
    localStorage.setItem(VERBOSITY_KEY, verbosity);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the verbosity", e);
  }
}

const DETAILS_SIDEBAR_KEY = "automatic.agentSessions.detailsSidebarOpen";

/** Whether the session's right sidebar was left open. Closed by default. */
export function savedDetailsSidebarOpen(): boolean {
  try {
    const raw = localStorage.getItem(DETAILS_SIDEBAR_KEY);
    if (raw !== null && raw !== "true" && raw !== "false") {
      console.warn("[agent-sessions] ignored an unknown saved sidebar state", raw);
    }
    return raw === "true";
  } catch (e: unknown) {
    // Storage can be unavailable. Closed is the default, so nothing is lost.
    console.warn("[agent-sessions] could not read the saved sidebar state", e);
    return false;
  }
}

/** Remember whether the session's right sidebar is open, for every session. */
export function saveDetailsSidebarOpen(open: boolean): void {
  try {
    localStorage.setItem(DETAILS_SIDEBAR_KEY, String(open));
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the sidebar state", e);
  }
}

const DETAILS_SIDEBAR_WIDTH_KEY = "automatic.agentSessions.detailsSidebarWidth";

/** Width of the session's right sidebar, in px, before the user resizes it. */
export const DETAILS_SIDEBAR_DEFAULT_WIDTH = 300;
/** Narrowest the session's right sidebar may get, in px. */
export const DETAILS_SIDEBAR_MIN = 260;
/** Widest the session's right sidebar may get, in px, wide enough to read a diff. */
export const DETAILS_SIDEBAR_MAX = 1100;
/** Narrowest the conversation may get beside the sidebar, in px. */
export const SESSION_CONVERSATION_MIN = 420;

/**
 * The nearest sidebar width the layout allows. It stops at
 * DETAILS_SIDEBAR_MAX and leaves the conversation SESSION_CONVERSATION_MIN
 * of `available`.
 *
 * @param width proposed width in px
 * @param available the width the conversation and sidebar share, in px. Pass Infinity to ignore it.
 * @returns the allowed width in px
 */
export function clampDetailsSidebarWidth(width: number, available: number): number {
  const max = Math.max(DETAILS_SIDEBAR_MIN, Math.min(DETAILS_SIDEBAR_MAX, available - SESSION_CONVERSATION_MIN));
  return Math.min(Math.max(width, DETAILS_SIDEBAR_MIN), max);
}

/** The saved sidebar width, clamped to the limits. The default when none is saved or it is unreadable. */
export function savedDetailsSidebarWidth(): number {
  try {
    const raw = localStorage.getItem(DETAILS_SIDEBAR_WIDTH_KEY);
    if (raw === null) return DETAILS_SIDEBAR_DEFAULT_WIDTH;
    const width = Number(raw);
    if (!Number.isFinite(width)) {
      console.warn("[agent-sessions] ignored an unreadable saved sidebar width", raw);
      return DETAILS_SIDEBAR_DEFAULT_WIDTH;
    }
    return clampDetailsSidebarWidth(width, Infinity);
  } catch (e: unknown) {
    // Storage can be unavailable. The default width loses nothing.
    console.warn("[agent-sessions] could not read the saved sidebar width", e);
    return DETAILS_SIDEBAR_DEFAULT_WIDTH;
  }
}

/** Remember the session's right sidebar width, for every session. */
export function saveDetailsSidebarWidth(width: number): void {
  try {
    localStorage.setItem(DETAILS_SIDEBAR_WIDTH_KEY, String(Math.round(width)));
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the sidebar width", e);
  }
}

const CONTEXT_RESEND_CONFIRM_KEY ="automatic.agentSessions.contextResendConfirmOff";

/**
 * Whether to ask before a change that sends the whole conversation again:
 * a new model, or another agent, in a running session with messages.
 */
export function confirmsContextResend(): boolean {
  try {
    return localStorage.getItem(CONTEXT_RESEND_CONFIRM_KEY) !== "true";
  } catch (e: unknown) {
    // Storage can be unavailable. Asking is the safe side.
    console.warn("[agent-sessions] could not read the context resend setting", e);
    return true;
  }
}

/** Stop asking before a model or agent switch, on this machine. */
export function stopConfirmingContextResend(): void {
  try {
    localStorage.setItem(CONTEXT_RESEND_CONFIRM_KEY, "true");
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the context resend setting", e);
  }
}

const DRAFT_TEXT_KEY = "automatic.agentSessions.draft";
const DRAFT_FILES_KEY = "automatic.agentSessions.draftFiles";

/** A message the user started and has not sent. */
export interface Draft {
  text: string;
  /** Absolute paths of the attached files. */
  files: string[];
}

export const EMPTY_DRAFT: Draft = { text: "", files: [] };

/** The key an open session's unsent message is saved under, apart from the new-chat messages, which use the project. */
export function sessionDraftKey(sessionId: string): string {
  return `session:${sessionId}`;
}

/**
 * The unsent new-chat message for `project` (a local_key or name), or an
 * open session's for its {@link sessionDraftKey}.
 *
 * The text is kept in localStorage, so it survives a restart. The files are
 * kept in sessionStorage, which lasts as long as this run of the app. That
 * matches the app's list of offered files: after a restart the app refuses
 * a file until the user drops or picks it again, so the chips go too.
 */
export function savedDraft(project: string): Draft {
  return { text: savedDraftText(project), files: savedDraftFiles(project) };
}

function savedDraftText(project: string): string {
  try {
    return localStorage.getItem(`${DRAFT_TEXT_KEY}.${project}`) ?? "";
  } catch (e: unknown) {
    // Storage can be unavailable. The chat then starts empty.
    console.warn("[agent-sessions] could not read the unsent message", e);
    return "";
  }
}

function savedDraftFiles(project: string): string[] {
  let raw: string | null;
  try {
    raw = sessionStorage.getItem(`${DRAFT_FILES_KEY}.${project}`);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not read the unsent message's files", e);
    return [];
  }
  if (raw === null) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.every((p): p is string => typeof p === "string")) return parsed;
  } catch (e: unknown) {
    if (!(e instanceof SyntaxError)) throw e;
  }
  console.warn("[agent-sessions] ignored unreadable saved files for an unsent message", raw);
  return [];
}

/** Remember the unsent message {@link savedDraft} reads for `project`. An empty one is forgotten. */
export function saveDraft(project: string, draft: Draft): void {
  const textKey = `${DRAFT_TEXT_KEY}.${project}`;
  const filesKey = `${DRAFT_FILES_KEY}.${project}`;
  try {
    if (draft.text === "") localStorage.removeItem(textKey);
    else localStorage.setItem(textKey, draft.text);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the unsent message", e);
  }
  try {
    if (draft.files.length === 0) sessionStorage.removeItem(filesKey);
    else sessionStorage.setItem(filesKey, JSON.stringify(draft.files));
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not save the unsent message's files", e);
  }
}

/** True once the session has a message, so a new model must read it all. */
export function hasConversation(view: SessionView): boolean {
  return view.entries.some((e) => e.kind === "user" || e.kind === "engine" || e.kind === "orchestrator");
}

/**
 * Send a message. `attachments` are absolute paths of files to attach,
 * each dropped on the window or picked with `pickAttachmentFiles`. The
 * backend copies them into the session's folder first, and refuses any
 * other path, links, folders and files that are too large. `mergePress` is
 * for Automatic's own request to merge, and for no other message.
 */
export function sendPrompt(sessionId: string, text: string, attachments: string[] = [], mergePress?: MergePress): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_prompt", { sessionId, text, attachments, ...(mergePress === undefined ? {} : { mergePress }) });
}

/**
 * Compact the session's conversation: the agent replaces the messages so
 * far with a summary, which frees context. Refused while a turn runs.
 */
export function compactSession(sessionId: string): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_compact", { sessionId });
}

/** The message that compacts the conversation instead of reaching the agent. */
export const COMPACT_COMMAND = "/compact";

/**
 * Whether `text`, with no files attached, asks to compact the conversation.
 * Only the bare command counts: text after it is a message for the agent.
 */
export function isCompactCommand(text: string, attachmentCount: number): boolean {
  return attachmentCount === 0 && text.trim() === COMPACT_COMMAND;
}

/**
 * Why `text` cannot go to `agent`, when it is `/compact` with instructions
 * after it. Claude Code takes them as what to keep in its summary. Codex
 * has no such option and would read the text as a prompt.
 */
export function compactInstructionsRefusal(agent: AgentId, text: string): string | null {
  const trimmed = text.trim();
  if (agent === "cursor" && (trimmed === COMPACT_COMMAND || trimmed.startsWith(`${COMPACT_COMMAND} `))) {
    return "Cursor cannot compact the conversation.";
  }
  if (agent !== "codex" || !trimmed.startsWith(`${COMPACT_COMMAND} `)) return null;
  return "Codex cannot take instructions for a compaction. Send /compact on its own.";
}

/**
 * Restart the turn that Automatic stopped when it quit. The agent gets a
 * message that quotes the user's last one and asks it to carry on. Fails
 * when the session has no stopped turn, for example after a new message.
 */
export function restartTurn(sessionId: string): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_restart_turn", { sessionId });
}

/** "pending": the session did not answer in time and may still take the
 * message, so it must not be sent again. */
export type PromptStatus = "sent" | "pending";

/** Shown when a message is pending. */
export const PROMPT_PENDING_NOTICE =
  "The agent has not taken the message yet. It may still arrive, so wait before you send it again.";

/** Check files can be attached, without sending anything. */
export function checkAttachments(attachments: string[]): Promise<void> {
  return invoke<void>("agent_session_check_attachments", { attachments });
}

/** Open the file picker. Resolves to the picked paths, empty on cancel. */
export function pickAttachmentFiles(): Promise<string[]> {
  return invoke<string[]>("agent_session_pick_files");
}

/**
 * The image at `path` as a `data:` URL, or null when it is not an image.
 * `path` is a file attached to the next message, or the copy of a sent one.
 */
export function attachmentPreview(path: string): Promise<string | null> {
  return invoke<string | null>("agent_session_attachment_preview", { path });
}

/** Ask where to save a sent file's copy, then save it. False when the user cancels. */
export function saveAttachment(file: SentAttachment): Promise<boolean> {
  return invoke<boolean>("agent_session_save_attachment", { path: file.path, name: file.name });
}

export function cancelTurn(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_cancel", { sessionId });
}

export function respondPermission(sessionId: string, requestId: string, optionId: string): Promise<void> {
  return invoke<void>("agent_session_respond_permission", { sessionId, requestId, optionId });
}

/** Answer a question. `answers` null skips it. */
export function answerQuestion(sessionId: string, requestId: string, answers: Answers | null): Promise<void> {
  return invoke<void>("agent_session_answer_question", { sessionId, requestId, answers });
}

/**
 * Answer a session an agent asked to start. `shown` is the request as the
 * card showed it: the backend starts exactly that, and refuses when its own
 * copy differs. Resolves to the new session's id once it started, else to
 * null. Rejects when it could not start, and the request then stays open.
 */
export function answerSessionRequest(sessionId: string, shown: SessionRequest, answer: SessionRequestAnswerKind): Promise<string | null> {
  return invoke<string | null>("agent_session_answer_request", { sessionId, shown, answer });
}

/**
 * Change a running session's model and effort. A null part returns to the
 * value the session started with. A `choiceChanged` event confirms it.
 */
export function setChoice(sessionId: string, choice: ModelChoice): Promise<void> {
  return invoke<void>("agent_session_set_choice", { sessionId, model: choice.model, effort: choice.effort });
}

/**
 * Move a running session to `agent` on `plan` (null: its Default plan)
 * with `choice`. The old CLI stops and the new one starts; an
 * `agentChanged` event confirms it. Refused while a turn runs or a request
 * waits for the user.
 */
export function switchAgent(sessionId: string, agent: AgentId, choice: ModelChoice, plan: string | null = null): Promise<void> {
  return invoke<void>("agent_session_switch_agent", { sessionId, agent, plan, model: choice.model, effort: choice.effort });
}

/** Change a running session's mode. A `modeChanged` event confirms it. */
export function setPermissionMode(sessionId: string, mode: PermissionMode): Promise<void> {
  return invoke<void>("agent_session_set_permission_mode", { sessionId, mode });
}

/**
 * Answer a move the agent proposed. `shown` is the proposal as the card
 * showed it: the backend refuses when its own copy differs. `approve` moves
 * the session as {@link moveSessionToProject} does. Rejects when it could
 * not move, and the proposal then stays open.
 */
export function answerMoveRequest(sessionId: string, shown: MoveRequest, approve: boolean): Promise<void> {
  return invoke<void>("agent_session_answer_move", { sessionId, shown, approve });
}

/**
 * Answer a change of work type the agent asked for, as
 * {@link answerMoveRequest} does for a move. Rejects when the type could not
 * change, and when the agent has not taken the new instructions yet. The
 * request then stays open until the agent takes them.
 */
export async function answerWorkTypeRequest(sessionId: string, shown: WorkTypeRequest, approve: boolean): Promise<void> {
  const status = await invoke<PromptStatus | null>("agent_session_answer_work_type", { sessionId, shown, approve });
  if (status === "pending") throw new Error(PROMPT_PENDING_NOTICE);
}

/** Start the dev server `shown` that a session's agent asked for, or decline it. Rejects with why it did not start. */
export function answerServerStart(sessionId: string, shown: ServerStartRequest, approve: boolean): Promise<void> {
  return invoke<void>("agent_session_answer_server_start", { sessionId, shown, approve });
}

/**
 * Move a saved session to `project` (a project key). It then runs in that
 * project's folder, and the next message carries the conversation so far.
 * A running session restarts there; a stopped one stays stopped. Refused
 * while a turn runs or a request waits for the user.
 */
export function moveSessionToProject(sessionId: string, project: string): Promise<void> {
  return invoke<void>("agent_session_move_project", { sessionId, project });
}

/** Continue a saved session that is not running. */
export function resumeSession(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_resume", { sessionId });
}

/**
 * Restart a session whose chat reads as ended while its agent still runs.
 * Resolves to whether it restarted: the backend leaves alone a session that
 * is not running, is starting, or whose agent is busy.
 */
export function recoverSession(sessionId: string): Promise<boolean> {
  return invoke<boolean>("agent_session_recover", { sessionId });
}

/** Every saved session, most recently used first. */
export function listSessions(): Promise<SessionSummary[]> {
  return invoke<SessionSummary[]>("agent_session_list");
}

/** A session's saved events, in order. */
export function loadTranscript(sessionId: string): Promise<SavedEvent[]> {
  return invoke<SavedEvent[]>("agent_session_transcript", { sessionId });
}

/** Mirrors `WorktreeRemoval` in `sync/worktrees.rs`: what archiving did with the worktree folder. */
export type WorktreeRemoval =
  | "removed"
  | "already_gone"
  | "kept_changes"
  | "kept_off_branch"
  | "kept_operation"
  | "kept_unpushed_submodule"
  | "kept_nested_repository"
  | "gone_kept_unpushed_submodule"
  | "gone_kept_record"
  | "kept_in_use"
  | "stopped_part_way"
  | "failed";

/** Mirrors `BranchRemoval` in `sync/worktrees.rs`: what archiving did with the session's branch. */
export type BranchRemoval = "deleted" | "already_gone" | "kept_unmerged" | "kept_with_worktree" | "failed";

/** Mirrors `ArchiveCleanup` in `commands/agent_sessions.rs`. */
export interface ArchiveCleanup {
  /** The repository, for a session that works on several. Null otherwise. */
  repository: string | null;
  folder: string;
  branchName: string;
  worktree: WorktreeRemoval;
  branch: BranchRemoval;
  /** What went wrong, for the user. Null when nothing did. */
  problem: string | null;
  /** For "kept_changes", the first files that kept the worktree. Empty for every other outcome. */
  keptFiles: string[];
  /** How many files kept the worktree, those in `keptFiles` included. */
  keptFileCount: number;
  /** The branch checked out in a worktree git no longer knows, when it was not the session's. It is kept. Null otherwise. */
  otherBranch: string | null;
}

const WORKTREE_REMOVALS: readonly WorktreeRemoval[] = [
  "removed",
  "already_gone",
  "kept_changes",
  "kept_off_branch",
  "kept_operation",
  "kept_unpushed_submodule",
  "kept_nested_repository",
  "gone_kept_unpushed_submodule",
  "gone_kept_record",
  "kept_in_use",
  "stopped_part_way",
  "failed",
];

const BRANCH_REMOVALS: readonly BranchRemoval[] = ["deleted", "already_gone", "kept_unmerged", "kept_with_worktree", "failed"];

/**
 * Parse what `agent_session_set_archived` returns: one entry per worktree of
 * the session, and none when archiving left them alone. Throws on any other
 * shape, or on a variant this build does not know.
 */
export function parseArchiveCleanups(raw: unknown): ArchiveCleanup[] {
  if (!Array.isArray(raw)) throw new Error("Archive cleanup is not a list");
  return raw.map(parseArchiveCleanup);
}

function parseArchiveCleanup(raw: unknown): ArchiveCleanup {
  if (!isRecord(raw)) throw new Error("Archive cleanup is not an object");
  const { folder, branchName, worktree, branch, problem, keptFiles, keptFileCount, otherBranch = null, repository = null } = raw;
  if (typeof folder !== "string" || typeof branchName !== "string") {
    throw new Error("Archive cleanup has no folder or branch name");
  }
  if (repository !== null && typeof repository !== "string") {
    throw new Error("Archive cleanup has a repository that is not a name");
  }
  const worktreeRemoval = WORKTREE_REMOVALS.find((value) => value === worktree);
  if (worktreeRemoval === undefined) {
    throw new Error(`Archive cleanup has unknown worktree outcome ${String(worktree)}`);
  }
  const branchRemoval = BRANCH_REMOVALS.find((value) => value === branch);
  if (branchRemoval === undefined) {
    throw new Error(`Archive cleanup has unknown branch outcome ${String(branch)}`);
  }
  if (problem !== null && typeof problem !== "string") {
    throw new Error("Archive cleanup has a problem that is not text");
  }
  if (!Array.isArray(keptFiles) || !keptFiles.every((file): file is string => typeof file === "string")) {
    throw new Error("Archive cleanup has kept files that are not a list of names");
  }
  if (typeof keptFileCount !== "number") {
    throw new Error("Archive cleanup has a kept file count that is not a number");
  }
  if (otherBranch !== null && typeof otherBranch !== "string") {
    throw new Error("Archive cleanup has another branch that is not a name");
  }
  return { repository, folder, branchName, worktree: worktreeRemoval, branch: branchRemoval, problem, keptFiles, keptFileCount, otherBranch };
}

/**
 * Hide a saved session under Archived, or show it again. Its transcript is
 * kept. Archiving also removes the session's worktree when the setting and
 * the worktree allow it. Resolves to what happened to each worktree, and to
 * nothing when archiving left them alone.
 */
export async function setSessionArchived(
  sessionId: string,
  archived: boolean,
  from: ArchiveFrom,
): Promise<ArchiveCleanup[]> {
  const raw = await invoke<unknown>("agent_session_set_archived", { sessionId, archived, from });
  try {
    return parseArchiveCleanups(raw);
  } catch (e: unknown) {
    // The change is saved by now. Only the report about the worktree is
    // unreadable, so the caller must not say the archive failed.
    throw new ArchiveCleanupUnreadable(String(e));
  }
}

/**
 * The session was archived or unarchived, but the backend's report about
 * its worktree could not be read.
 */
export class ArchiveCleanupUnreadable extends Error {
  constructor(reason: string) {
    super(reason);
    this.name = "ArchiveCleanupUnreadable";
  }
}

/** Why a worktree with changes was kept, naming the files when they are known. */
function keptChangesSentence(files: string[], count: number): string {
  const reason = "Kept the worktree because it has changes that are not committed";
  if (files.length === 0) return `${reason}.`;
  const more = count - files.length;
  return `${reason}: ${files.join(", ")}${more > 0 ? ` and ${more} more` : ""}.`;
}

/** The worktree part of an archive message, or null when there is nothing to say. */
function worktreeSentence(cleanup: Pick<ArchiveCleanup, "worktree" | "keptFiles" | "keptFileCount" | "otherBranch">): string | null {
  const other = cleanup.otherBranch === null ? "" : ` Branch ${cleanup.otherBranch} was checked out in it and is kept.`;
  switch (cleanup.worktree) {
    // `git worktree remove --force` deletes ignored files too.
    case "removed":
      return `Removed the worktree.${other} Files git ignores in it, such as build output, went with it.`;
    case "already_gone":
      return other === "" ? null : `The worktree folder was already gone.${other}`;
    case "kept_changes":
      return keptChangesSentence(cleanup.keptFiles, cleanup.keptFileCount);
    case "kept_off_branch":
      return "Kept the worktree because no branch is checked out in it.";
    case "kept_operation":
      return "Kept the worktree because a git operation in it is not finished.";
    case "kept_unpushed_submodule":
      return "Kept the worktree because a submodule in it has commits that are not pushed.";
    case "kept_nested_repository":
      return "Kept the worktree because a git repository inside it has work that is not pushed or committed.";
    case "gone_kept_unpushed_submodule":
      return "The worktree folder was already gone. Kept git's record of it because a submodule in it has commits that are not pushed.";
    case "gone_kept_record":
      return "The worktree folder was already gone. Kept git's record of it because no branch was checked out in it or a git operation in it was not finished, so it may have the only trace of some commits.";
    case "kept_in_use":
      return "Kept the worktree because a session still uses it.";
    case "stopped_part_way":
      return `Removing the worktree did not finish, so some of its files may be left.${other}`;
    case "failed":
      // Chats saved before "stopped_part_way" existed name another branch
      // only when the removal stopped part way.
      return other === ""
        ? "Kept the worktree because removing it failed."
        : `Removing the worktree did not finish, so some of its files may be left.${other}`;
  }
}

/** The branch part of an archive message, or null when there is nothing to say. */
function branchSentence(branchName: string, removal: BranchRemoval, worktree: WorktreeRemoval): string | null {
  switch (removal) {
    case "deleted":
      return `Deleted branch ${branchName}.`;
    case "already_gone":
      return null;
    case "kept_unmerged":
      return `Kept branch ${branchName} because it is not merged.`;
    // When the session's worktree was kept, its own sentence says so.
    case "kept_with_worktree":
      return worktree === "removed" || worktree === "already_gone"
        ? `Kept branch ${branchName} because another worktree has it checked out.`
        : null;
    case "failed":
      return `Could not delete branch ${branchName}.`;
  }
}

/** `text` as a full sentence: it gets a full stop when it has none. */
function asSentence(text: string): string {
  return /[.!?]$/.test(text) ? text : `${text}.`;
}

/**
 * What to tell the user about what archiving did with the session's worktree
 * and branch, or null when there is nothing worth saying.
 */
export function archiveCleanupMessage(cleanup: Omit<ArchiveCleanup, "folder" | "repository">): string | null {
  const problem = cleanup.problem === null ? null : asSentence(cleanup.problem);
  const text = [worktreeSentence(cleanup), branchSentence(cleanup.branchName, cleanup.branch, cleanup.worktree), problem]
    .filter((part): part is string => part !== null)
    .join(" ");
  return text === "" ? null : text;
}

/** {@link archiveCleanupMessage} for every worktree of a session, one line each, with its repository's name when there are several. */
export function archiveCleanupsMessage(cleanups: readonly ArchiveCleanup[]): string | null {
  const lines = cleanups.flatMap((cleanup) => {
    const text = archiveCleanupMessage(cleanup);
    if (text === null) return [];
    return [cleanup.repository === null ? text : `${cleanup.repository}: ${text}`];
  });
  return lines.length === 0 ? null : lines.join("\n");
}

/**
 * Pause a session: its agent is asked to finish its step and wait. Its CLI
 * keeps running. Refused when the agent is not working on anything.
 */
export function pauseSession(sessionId: string): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_pause", { sessionId });
}

/** Ask a paused session to carry on. A session whose CLI has ended is resumed first. */
export function restartPausedSession(sessionId: string): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_restart_paused", { sessionId });
}

/** Switch a running session to the work type with id `workType`. Its agent is sent the new instructions. */
export function setSessionWorkType(sessionId: string, workType: string): Promise<PromptStatus> {
  return invoke<PromptStatus>("agent_session_set_work_type", { sessionId, workType });
}

/** Put a saved session On hold, or take it off hold. Holding ends a running session first. */
export function setSessionOnHold(sessionId: string, onHold: boolean): Promise<void> {
  return invoke<void>("agent_session_set_on_hold", { sessionId, onHold });
}

/** The longest session name, in characters. The backend refuses longer ones. */
export const SESSION_TITLE_MAX = 80;

/** Give a saved session a name. A running session keeps running. */
export function renameSession(sessionId: string, title: string): Promise<void> {
  return invoke<void>("agent_session_rename", { sessionId, title });
}

/**
 * Mark a saved session complete (true) or not complete (false), or clear the
 * mark (null) so it follows its detected state again.
 */
export function setSessionComplete(sessionId: string, complete: boolean | null): Promise<void> {
  return invoke<void>("agent_session_set_complete", { sessionId, complete });
}

/**
 * Check the saved sessions whose worktree and branch may be gone, and record
 * what their git state now says. Read the list again after it resolves.
 */
export function sweepCompleteSessions(): Promise<void> {
  return invoke<void>("agent_session_sweep_complete");
}

/** Delete a saved session: its record, transcript and attachment copies. Refused while it runs. */
export function deleteSession(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_delete", { sessionId });
}

/** Delete an archived session. Resolves to false, with nothing deleted, when it is no longer archived or is in use. */
export function deleteArchivedSession(sessionId: string): Promise<boolean> {
  return invoke<boolean>("agent_session_delete_archived", { sessionId });
}

/** What the clean-up of archived sessions would delete now. */
export interface ArchiveRetentionPreview {
  sessions: number;
  /** The size of their transcripts and attachments. */
  bytes: number;
}

/** What deleting archived sessions unused for `days` would delete now. Deletes nothing. */
export function previewArchiveRetention(days: number): Promise<ArchiveRetentionPreview> {
  return invoke<ArchiveRetentionPreview>("agent_session_archive_retention_preview", { days });
}

// ── Transcript state ─────────────────────────────────────────────────────────

/** A tool call's status in the transcript: running until its update arrives. */
export type ToolEntryStatus = ToolStatus | "running";

/** A file sent with a message: its original name, and the path of Automatic's copy. */
export interface SentAttachment {
  name: string;
  path: string;
}

export type TranscriptEntry =
  | { kind: "user"; text: string; attachments: SentAttachment[] }
  /** A message Automatic's orchestrator engine sent to a run: its
   * instructions, or the events that woke it. `message` is what the engine
   * recorded about it; null for a message it recorded nothing for. The
   * chat draws it from `message` only, never from `text`. */
  | { kind: "engine"; text: string; message: EngineMessage | null }
  /** A message an orchestrator sent to a worker: its brief, or a message. */
  | { kind: "orchestrator"; text: string; name: string }
  /** What the main agent told a subagent. Only in a subagent's own entries. */
  | { kind: "brief"; text: string }
  /** `closed`: its turn is over, so later text goes in a new entry. */
  | { kind: "assistant"; text: string; closed?: true }
  | { kind: "thought"; text: string; closed?: true }
  | { kind: "tool"; toolCallId: string; name: string; title: string; status: ToolEntryStatus; output: string }
  /** The agent's questions and what the user answered. */
  | { kind: "answers"; questions: AnsweredQuestion[]; skipped: boolean }
  | SubagentEntry
  | NoticeEntry;

/**
 * What a chat notice is about. It picks the notice's icon, and how the chat
 * draws it: a card for a result of the work or a problem, a divider for a
 * change to how the session runs from then on. See `noticeLayout`.
 */
export type NoticeTopic =
  | "git"
  | "gitStopped"
  | "worktree"
  | "problem"
  | "launch"
  | "permission"
  | "model"
  | "agent"
  | "project"
  | "workType"
  | "server"
  | "stopped"
  | "resumed"
  | "ended"
  | "compacted"
  | "retry"
  | "orchestrator"
  | "archive"
  | "sessionStarted"
  | "sessionDeclined"
  | "sessionKept";

/** The parts of a git notice the chat shows as chips. */
export interface GitNoticeDetail {
  action: SessionGitAction;
  branch: string | null;
  into: string | null;
  /** The start of the commit's hash. Null for a push, which reports none. */
  hash: string | null;
  /** What the user should know about the result. Null when there is nothing to add. */
  note: string | null;
  /** The repository, for a session that works on several. */
  repository?: string;
}

/** A line Automatic adds to the chat. `text` is the whole line as plain text. */
export type NoticeEntry =
  | { kind: "notice"; topic: Exclude<NoticeTopic, "permission" | "git" | "gitStopped" | "sessionStarted" | "sessionKept">; text: string }
  | { kind: "notice"; topic: "permission"; text: string; approval?: string }
  /** A session the agent asked for started, or was kept after it ended or failed. `sessionId` opens it. */
  | { kind: "notice"; topic: "sessionStarted" | "sessionKept"; text: string; sessionId: string }
  | { kind: "notice"; topic: "git"; text: string; git: GitNoticeDetail }
  | { kind: "notice"; topic: "gitStopped"; text: string; action: SessionGitAction };

/** How the chat draws a notice. */
export type NoticeLayout = "card" | "divider";

const NOTICE_LAYOUT: Record<NoticeTopic, NoticeLayout> = {
  git: "card",
  gitStopped: "card",
  worktree: "card",
  problem: "card",
  launch: "card",
  permission: "divider",
  model: "divider",
  agent: "divider",
  project: "divider",
  workType: "divider",
  stopped: "divider",
  resumed: "divider",
  ended: "divider",
  compacted: "divider",
  retry: "divider",
  orchestrator: "divider",
  archive: "divider",
  sessionStarted: "card",
  server: "divider",
  sessionDeclined: "divider",
  sessionKept: "card",
};

/**
 * Cards record the work and anything that needs the user, so they are easy
 * to scan back for. Dividers mark a change to the session itself.
 */
export function noticeLayout(topic: NoticeTopic): NoticeLayout {
  return NOTICE_LAYOUT[topic];
}

/** A subagent's running totals: tokens used and tool calls made so far. */
export interface SubagentUsage {
  totalTokens: number;
  toolUses: number;
}

/** A subagent the agent started, as the transcript shows it. */
export interface SubagentEntry {
  kind: "subagent";
  subagentId: string;
  /** The tool call that started it, whose result is the report. */
  toolCallId: string | null;
  title: string;
  agentType: string | null;
  /** What it does now, or last did. */
  activity: string | null;
  /** Its final reply. Empty until it has one. */
  report: string;
  /** Its tokens and tool calls so far. Null until Claude reports them. */
  usage: SubagentUsage | null;
  /** The model it ran on. Null until Claude reports it. */
  model: string | null;
  status: SubagentStatus;
  /** When it first started. */
  startedAtMs: number;
  /** When its current run started. A resumed subagent starts a new run. */
  runStartedAtMs: number;
  /** Time its finished runs took. Idle time between runs is not counted. */
  finishedRunsMs: number;
  /** Null while it runs, and when its end time is not known. */
  endedAtMs: number | null;
  /** Its own transcript: its brief, replies, thinking and tool calls. Built
   * from the events tagged with its id, the same way as the main one. */
  entries: TranscriptEntry[];
}

export interface PendingPermission {
  requestId: string;
  title: string;
  detail: string;
  reason: string | null;
  options: PermissionOption[];
  complete: boolean;
  /** The subagent that asked. Missing when the main agent asked. */
  subagentId?: string;
}

export interface PendingQuestion {
  requestId: string;
  questions: Question[];
  answerAsMessage: boolean;
  /** The subagent that asked. Missing when the main agent asked. */
  subagentId?: string;
}

/** A session request that waits for the user. */
export interface PendingSessionRequest {
  /** As the agent made it, and as it goes back to the backend. */
  request: SessionRequest;
  /** The user approved it, and its session runs but has not confirmed. */
  starting: boolean;
  /** Why the last approved start failed. Null: none failed. */
  error: string | null;
}

/**
 * A question split into the ask, shown as the card's title, and the
 * background under it. The ask is the first line, when it ends in a question
 * mark or a blank line or block follows it, or the whole of a one-paragraph
 * question. Text that does not split cleanly has no title: the two parts are
 * parsed apart, so neither may need markup from the other.
 */
export function splitQuestion(text: string): { title: string | null; detail: string | null } {
  const trimmed = text.trim();
  const [first, ...rest] = trimmed.split(/\r?\n/);
  const oneParagraph = !rest.some((line) => line.trim() === "" || OPENS_BLOCK.test(line));
  const endsAtFirstLine = first.trimEnd().endsWith("?") || rest[0]?.trim() === "" || OPENS_BLOCK.test(rest[0] ?? "");
  const title = endsAtFirstLine ? first.trimEnd() : oneParagraph ? trimmed : "";
  const cutsMarkup = title !== trimmed && (LINK_DEFINITION.test(trimmed) || /^(?:=+|-+)\s*$/.test(rest[0] ?? "") || hasOpenMarker(title));
  if (title === "" || title.length > MAX_QUESTION_TITLE || OPENS_BLOCK.test(title) || cutsMarkup) {
    return { title: null, detail: trimmed || null };
  }
  return { title, detail: trimmed.slice(title.length).replace(/^(?:[ \t]*\r?\n)+/, "") || null };
}

/** The longest first paragraph that still reads as a title, in characters. */
const MAX_QUESTION_TITLE = 240;

/** A line that starts a list, quote, table, heading or code block. */
const OPENS_BLOCK = /^ {0,3}(?:[-*+>]\s|\||#{1,6}\s|\d+[.)]\s|```|~~~)/;

/** A link or footnote definition, which a link elsewhere in the text needs. */
const LINK_DEFINITION = /^ {0,3}\[[^\]\n]+\]:/m;

/** Whether bold or inline code opens in `line` without closing in it. */
function hasOpenMarker(line: string): boolean {
  return line.split("`").length % 2 === 0 || line.split("**").length % 2 === 0;
}

/** What the user has picked or typed for one question on a question card. */
export interface QuestionDraft {
  chosen: string[];
  other: string;
}

/**
 * The answers to send from a card's drafts, or null while any question is
 * still unanswered. A typed answer counts alongside chosen options.
 */
export function draftAnswers(questions: Question[], drafts: Record<string, QuestionDraft>): Answers | null {
  const answers: Answers = {};
  for (const question of questions) {
    const draft = drafts[question.id];
    const other = draft?.other.trim() ?? "";
    const given = [...(draft?.chosen ?? []), ...(other ? [other] : [])];
    if (given.length === 0) return null;
    answers[question.id] = given;
  }
  return answers;
}

/** The draft after the user clicks `label` on `question`. */
export function toggleChoice(question: Question, draft: QuestionDraft, label: string): QuestionDraft {
  if (!question.multiSelect) {
    // One answer only: a choice replaces any typed answer too.
    return { chosen: [label], other: "" };
  }
  const chosen = draft.chosen.includes(label) ? draft.chosen.filter((c) => c !== label) : [...draft.chosen, label];
  return { ...draft, chosen };
}

/** The draft after the user types `text` as their own answer. */
export function typeOther(question: Question, draft: QuestionDraft, text: string): QuestionDraft {
  // One answer only: typing replaces a chosen option.
  return question.multiSelect ? { ...draft, other: text } : { chosen: [], other: text };
}

/**
 * The answers a permission card offers. When the action was cut short the
 * user cannot see all of it, so only the options that refuse remain.
 */
export function answerableOptions(permission: PendingPermission): PermissionOption[] {
  return permission.complete ? permission.options : permission.options.filter((o) => !o.allows);
}

export interface SessionView {
  model: string | null;
  /** The mode from the last `modeChanged` event. Null: none seen yet. */
  mode: PermissionMode | null;
  /** The model and effort from the last `choiceChanged` or `agentChanged`
   * event. Null: none seen yet. */
  choice: ModelChoice | null;
  /** The agent from the last `agentChanged` event. Null: none seen yet. */
  agent: AgentId | null;
  /** The plan from the last `agentChanged` event, null for the Default plan.
   * Missing: none seen yet. */
  agentPlan?: string | null;
  turnActive: boolean;
  /** The agent is compacting the conversation. Only true during a turn. */
  compacting: boolean;
  exited: boolean;
  /** Null until the CLI reports usage, and again once it exits: a saved
   * session's numbers are out of date. */
  usage: SessionUsage | null;
  entries: TranscriptEntry[];
  permissions: PendingPermission[];
  questions: PendingQuestion[];
  /** Sessions the agent asked the user to start. They stay open when the
   * turn or the session ends. */
  sessionRequests: PendingSessionRequest[];
  /** The move to another project the agent proposed. It stays open like
   * `sessionRequests`. Null: none waits. */
  moveRequest: MoveRequest | null;
  /** The change of work type the agent asked for. It stays open like
   * `sessionRequests`. Null: none waits. */
  workTypeRequest: WorkTypeRequest | null;
  /** The dev servers the agent asked to start. They stay open like `sessionRequests`. */
  serverStarts: ServerStartRequest[];
  /** Automatic quit while a turn ran, and the user has not restarted it or
   * sent anything since. Offers to restart the turn. */
  interruptedTurn: boolean;
  /** The last message the agent took was the pause message. The list record
   * says whether the session is paused now: a hold ends a pause too. */
  paused: boolean;
  /** Entries of subagents the transcript does not show yet, by subagent id.
   * The protocols report a subagent before its own events, but a subagent
   * entry that arrives late takes these when it is made. */
  unplacedSubagentEntries: Record<string, TranscriptEntry[]>;
}

export const EMPTY_SESSION: SessionView = {
  model: null,
  mode: null,
  choice: null,
  agent: null,
  turnActive: false,
  compacting: false,
  exited: false,
  usage: null,
  entries: [],
  permissions: [],
  questions: [],
  sessionRequests: [],
  moveRequest: null,
  workTypeRequest: null,
  serverStarts: [],
  interruptedTurn: false,
  paused: false,
  unplacedSubagentEntries: {},
};

/**
 * Apply one session event to the view. Pure: returns a new view.
 * Text and thought chunks join the entry before them when it is the same
 * kind and from the same turn, so a streamed reply shows as one block. An
 * event tagged with a subagent goes into that subagent's own entries, built
 * the same way.
 */
export function applyEvent(view: SessionView, event: SessionEvent): SessionView {
  switch (event.type) {
    case "started":
      // A resumed session starts again after its earlier end.
      return { ...view, model: event.model, exited: false };
    case "userPrompt":
      return {
        ...view,
        interruptedTurn: false,
        paused: event.origin?.kind === "pause",
        workTypeRequest: event.origin?.kind === "workType" ? null : view.workTypeRequest,
        entries: [
          ...view.entries,
          promptEntry(event),
        ],
      };
    case "turnStarted":
      return {
        ...view,
        turnActive: true,
        compacting: false,
        interruptedTurn: false,
        entries: closeLastText(view.entries),
      };
    case "messageChunk":
    case "thoughtChunk":
    case "toolCall":
    case "toolCallUpdate":
      return event.subagentId === undefined
        ? { ...view, entries: applyEntryEvent(view.entries, event) }
        : withSubagentEntries(view, event.subagentId, (entries) => applyEntryEvent(entries, event));
    case "subagentPrompt":
      return withSubagentEntries(view, event.subagentId, (entries) => applyEntryEvent(entries, event));
    case "subagentUpdated": {
      const { [event.subagentId]: unplaced = [], ...stillUnplaced } = view.unplacedSubagentEntries;
      return {
        ...view,
        entries: applySubagent(view.entries, event, unplaced),
        unplacedSubagentEntries: stillUnplaced,
      };
    }
    case "permissionRequested":
      return {
        ...view,
        permissions: [
          ...view.permissions.filter((p) => p.requestId !== event.requestId),
          {
            requestId: event.requestId,
            title: event.title,
            detail: event.detail,
            reason: event.reason,
            options: event.options,
            complete: event.complete,
            ...(event.subagentId === undefined ? {} : { subagentId: event.subagentId }),
          },
        ],
      };
    case "questionAsked":
      return {
        ...view,
        questions: [
          ...view.questions.filter((q) => q.requestId !== event.requestId),
          {
            requestId: event.requestId,
            questions: event.questions,
            answerAsMessage: event.answerAsMessage,
            ...(event.subagentId === undefined ? {} : { subagentId: event.subagentId }),
          },
        ],
      };
    case "questionAnswered": {
      // The answers go where the question was asked: a subagent's question
      // is answered in its own transcript.
      const answers: TranscriptEntry = { kind: "answers", questions: event.questions, skipped: event.skipped };
      const asker = view.questions.find((q) => q.requestId === event.requestId)?.subagentId;
      return asker === undefined
        ? { ...view, entries: [...view.entries, answers] }
        : withSubagentEntries(view, asker, (entries) => [...entries, answers]);
    }
    case "permissionResolved":
      return {
        ...view,
        permissions: view.permissions.filter((p) => p.requestId !== event.requestId),
        questions: view.questions.filter((q) => q.requestId !== event.requestId),
      };
    case "sessionRequested":
      return {
        ...view,
        sessionRequests: [
          ...view.sessionRequests.filter((r) => r.request.requestId !== event.request.requestId),
          { request: event.request, starting: false, error: null },
        ],
      };
    case "sessionRequestFailed":
      return {
        ...view,
        sessionRequests: view.sessionRequests.map((r) =>
          r.request.requestId === event.requestId ? { ...r, starting: false, error: event.error } : r,
        ),
      };
    case "sessionRequestStarting":
      return {
        ...view,
        sessionRequests: view.sessionRequests.map((r) =>
          r.request.requestId === event.requestId ? { ...r, starting: true, error: null } : r,
        ),
      };
    case "sessionRequestClosed":
      return {
        ...view,
        sessionRequests: view.sessionRequests.filter((r) => r.request.requestId !== event.requestId),
        entries: [...view.entries, sessionRequestNotice(event.title, event.outcome)],
      };
    case "moveRequested":
      return { ...view, moveRequest: event.request };
    case "moveDeclined":
      return {
        ...view,
        moveRequest: null,
        entries: [...view.entries, { kind: "notice", topic: "project", text: `You declined to move this session to ${event.projectName}.` }],
      };
    case "workTypeRequested":
      return { ...view, workTypeRequest: event.request };
    case "workTypeDeclined":
      return {
        ...view,
        workTypeRequest: null,
        entries: [...view.entries, { kind: "notice", topic: "workType", text: `You declined to change the work type to ${event.name}.` }],
      };
    case "serverStartRequested":
      return { ...view, serverStarts: [...view.serverStarts, event.request] };
    case "serverStartClosed": {
      const text = event.started ? `You started the dev server ${event.name}.` : `You declined to start the dev server ${event.name}.`;
      return {
        ...view,
        serverStarts: view.serverStarts.filter((request) => request.requestId !== event.requestId),
        entries: [...view.entries, { kind: "notice", topic: "server", text }],
      };
    }
    case "modeChanged":
      return { ...view, mode: event.mode, entries: [...view.entries, modeNotice(event.mode, event.nextTurn)] };
    case "choiceChanged": {
      const choice = { model: event.model, effort: event.effort };
      return { ...view, choice, entries: [...view.entries, choiceNotice(view.choice, choice, event.nextTurn)] };
    }
    case "agentChanged": {
      // The switch stopped the old agent; that end is part of the switch.
      const last = view.entries[view.entries.length - 1];
      const entries = last?.kind === "notice" && last.text === ENDED_TEXT ? view.entries.slice(0, -1) : view.entries;
      return {
        ...view,
        agent: event.agent,
        agentPlan: event.plan ?? null,
        choice: { model: event.model, effort: event.effort },
        // The new CLI reports its own model when it starts.
        model: null,
        exited: false,
        entries: [
          ...entries,
          {
            kind: "notice",
            topic: "agent",
            text: `Switched to ${providerLabel(event.agent)}. Your next message sends it the conversation so far.`,
          },
        ],
      };
    }
    case "projectMoved": {
      // A running session stops and starts again in the new folder. The CLI
      // may not report its start until a message, so this event clears the
      // ended state. A stopped session stays ended.
      const restarted = event.running ?? false;
      const last = view.entries[view.entries.length - 1];
      const dropEnded = restarted && last?.kind === "notice" && last.text === ENDED_TEXT;
      return {
        ...view,
        moveRequest: null,
        exited: restarted ? false : view.exited,
        entries: [
          ...(dropEnded ? view.entries.slice(0, -1) : view.entries),
          {
            kind: "notice",
            topic: "project",
            text: `Moved to ${event.projectName}. The agent now works in ${event.folder}. Your next message sends it the conversation so far.`,
          },
        ],
      };
    }
    case "renamed":
    case "autoNamed":
    case "backgroundTasksChanged":
    case "workStateChanged":
    case "completeMarked":
    case "taskLinkChanged":
    case "taskStatusUpdated":
    case "waitChanged":
      // The title, the background tasks, the work state, the complete
      // mark and the wait live in the session list, not in the conversation.
      return view;
    case "usageUpdated": {
      const before = view.usage ?? { plan: null, limits: [], context: null };
      return {
        ...view,
        usage: {
          plan: event.plan ?? before.plan,
          limits: event.limits ?? before.limits,
          context: event.context ?? before.context,
        },
      };
    }
    case "compactingChanged":
      return { ...view, compacting: event.active };
    case "compacted":
      return {
        ...view,
        compacting: false,
        entries: [...view.entries, compactNotice(event.trigger, event.tokensBefore, event.tokensAfter)],
      };
    case "turnEnded":
      return {
        ...view,
        turnActive: false,
        compacting: false,
        // Claude can speak again with no `turnStarted`, such as when
        // background work finishes, so the end of a turn closes its text too.
        entries:
          event.stop === "completed"
            ? closeLastText(view.entries)
            : [...view.entries, turnEndNotice(event.stop, event.message)],
      };
    case "retryScheduled":
      return {
        ...view,
        entries: [
          ...view.entries,
          {
            kind: "notice",
            topic: "retry",
            text: `Retrying in ${retryWait(event.delayMs)} (retry ${event.attempt} of ${event.maxRetries}).`,
          },
        ],
      };
    case "retryCancelled":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "retry", text: "Retry cancelled." }] };
    case "permissionAutoAllowed":
      return { ...view, entries: [...view.entries, autoAllowedNotice(event.title, view.mode === "allowAll" ? event.detail || event.title : undefined)] };
    case "authRequired":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "problem", text: event.hint }] };
    case "error":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "problem", text: event.message }] };
    case "launchNotice":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "launch", text: event.message }] };
    case "resumedAfterRestart": {
      // Whatever was open when the app quit is gone. A question Codex
      // takes as the next message can still be answered. An idle session
      // resumes at every app start, so one notice stands for a run of them.
      const interruptedTurn = event.interruptedTurn ?? false;
      const text = interruptedTurn ? INTERRUPTED_AFTER_RESTART_TEXT : RESUMED_AFTER_RESTART_TEXT;
      const last = view.entries[view.entries.length - 1];
      const repeated = last?.kind === "notice" && last.text === text;
      return {
        ...view,
        turnActive: false,
        compacting: false,
        exited: false,
        interruptedTurn,
        permissions: [],
        questions: view.questions.filter((q) => q.answerAsMessage),
        entries: repeated
          ? stopSubagents(view.entries)
          : [...stopSubagents(view.entries), { kind: "notice", topic: "resumed", text }],
      };
    }
    case "resumed":
      // The user resumed an ended session. The CLI may not report its
      // start until a message, so this event is what clears the ended state.
      return {
        ...view,
        exited: false,
        interruptedTurn: false,
        entries: [...view.entries, { kind: "notice", topic: "resumed", text: "Resumed this session." }],
      };
    case "worktreeRestored":
      return { ...view, entries: [...view.entries, ...worktreeRestoredNotices(event.branch, event.branchRecreated, event.warnings)] };
    case "archiveChanged":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "archive", text: archiveChangedText(event.archived, event.by) }] };
    case "orchestratorActed":
      return { ...view, entries: [...view.entries, orchestratorNotice(event.orchestrator, event.action)] };
    case "gitActed":
      return {
        ...view,
        entries: [...view.entries, gitActedNotice(event.action, event.branch, event.into ?? null, event.commit, event.note ?? null)],
      };
    case "gitStopped":
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "gitStopped", text: gitStoppedText(event), action: event.action }] };
    case "inRepository":
      return aboutRepository(event.repository, view, applyEvent(view, event.event));
    case "repositoriesAdded": {
      const names = event.repositories.map((r) => r.name).join(", ");
      return { ...view, entries: [...view.entries, { kind: "notice", topic: "worktree", text: `Added ${names} to this session.` }] };
    }
    case "worktreeCleanedUp": {
      const problem = event.problem ?? null;
      const text = archiveCleanupMessage({
        branchName: event.branchName,
        worktree: event.worktree,
        branch: event.branch,
        problem,
        // A cleanup saved before it named the files has neither.
        keptFiles: event.keptFiles ?? [],
        keptFileCount: event.keptFileCount ?? 0,
        otherBranch: event.otherBranch ?? null,
      });
      if (text === null) return view;
      return { ...view, entries: [...view.entries, { kind: "notice", topic: problem === null ? "worktree" : "problem", text }] };
    }
    case "exited":
      return {
        ...view,
        turnActive: false,
        compacting: false,
        exited: true,
        interruptedTurn: false,
        usage: null,
        permissions: [],
        questions: [],
        entries: [...stopSubagents(view.entries), { kind: "notice", topic: "ended", text: ENDED_TEXT }],
      };
  }
}

/** The chat line for how the user answered a session request. */
function sessionRequestNotice(title: string, outcome: SessionRequestOutcome): NoticeEntry {
  switch (outcome.kind) {
    case "started":
      return { kind: "notice", topic: "sessionStarted", text: `The agent named it "${title}".`, sessionId: outcome.sessionId };
    case "declined":
      return { kind: "notice", topic: "sessionDeclined", text: `You declined to start the session the agent named "${title}".` };
    case "kept":
      return { kind: "notice", topic: "sessionKept", text: `The agent named it "${title}". ${outcome.note}`, sessionId: outcome.sessionId };
  }
}

const ENDED_TEXT = "The session has ended.";

type SubagentUpdate = Extract<SessionEvent, { type: "subagentUpdated" }>;

/** The events that add to a transcript, the main one or a subagent's own. */
type EntryEvent = Extract<
  SessionEvent,
  { type: "messageChunk" | "thoughtChunk" | "toolCall" | "toolCallUpdate" | "subagentPrompt" }
>;

/**
 * The entries after an event that adds to a transcript. The main
 * conversation and each subagent's own transcript are built with this.
 */
function applyEntryEvent(entries: TranscriptEntry[], event: EntryEvent): TranscriptEntry[] {
  switch (event.type) {
    case "messageChunk":
      return appendText(entries, "assistant", event.text);
    case "thoughtChunk":
      return appendText(entries, "thought", event.text);
    case "subagentPrompt":
      return [...entries, { kind: "brief", text: event.text }];
    case "toolCall":
      return [
        ...entries,
        { kind: "tool", toolCallId: event.toolCallId, name: event.name, title: event.title, status: "running", output: "" },
      ];
    case "toolCallUpdate":
      return entries.map((entry) => {
        if (entry.kind === "tool" && entry.toolCallId === event.toolCallId) {
          return { ...entry, status: event.status, output: event.output };
        }
        // The call that started a subagent returns its reply once it has
        // stopped. A background subagent's call returns at once with a
        // launch note while it still runs, so a running subagent keeps
        // no report until its reply arrives.
        if (
          entry.kind === "subagent" &&
          entry.status !== "running" &&
          entry.toolCallId === event.toolCallId &&
          event.output.trim() !== ""
        ) {
          return { ...entry, report: event.output };
        }
        return entry;
      });
  }
}

/**
 * The view after `change` is applied to subagent `subagentId`'s own
 * entries. A subagent the transcript does not show yet keeps them in
 * `unplacedSubagentEntries` until its entry is made.
 */
function withSubagentEntries(
  view: SessionView,
  subagentId: string,
  change: (entries: TranscriptEntry[]) => TranscriptEntry[],
): SessionView {
  const index = view.entries.findIndex((e) => e.kind === "subagent" && e.subagentId === subagentId);
  if (index < 0) {
    const unplaced = view.unplacedSubagentEntries[subagentId] ?? [];
    return { ...view, unplacedSubagentEntries: { ...view.unplacedSubagentEntries, [subagentId]: change(unplaced) } };
  }
  return {
    ...view,
    entries: view.entries.map((entry, i) =>
      i === index && entry.kind === "subagent" ? { ...entry, entries: change(entry.entries) } : entry,
    ),
  };
}

/** The subagent entry with id `subagentId`, if the transcript shows it. */
export function findSubagent(entries: readonly TranscriptEntry[], subagentId: string): SubagentEntry | undefined {
  return entries.find((e): e is SubagentEntry => e.kind === "subagent" && e.subagentId === subagentId);
}

/**
 * Who asked a pending request, for its card: "Subagent: <task> (<type>)",
 * or "A subagent" when the transcript does not show it. Null when the main
 * agent asked.
 */
export function requestAskerLabel(
  entries: readonly TranscriptEntry[],
  request: { subagentId?: string },
): string | null {
  if (request.subagentId === undefined) return null;
  const subagent = findSubagent(entries, request.subagentId);
  if (subagent === undefined) return "A subagent";
  return subagent.agentType ? `Subagent: ${subagent.title} (${subagent.agentType})` : `Subagent: ${subagent.title}`;
}

/** Entries that carry something new into the agent. Its reply to them starts
 * a fresh stretch of text, so a plan written before one is out of date. */
const TURN_BOUNDARY_KINDS: ReadonlySet<TranscriptEntry["kind"]> = new Set([
  "user",
  "engine",
  "orchestrator",
  "brief",
  "answers",
]);

/** The two plan sections a question card quotes, in the order it shows them. */
const PLAN_SUMMARY_SECTIONS = ["Problem", "Solution"] as const;

/**
 * The Problem and Solution sections of the plan the agent wrote just before
 * it asked, as markdown, for the question card. The plan layout comes from
 * the shared process rule, which labels each section ("**Solution:** ...").
 * Only the asker's text since the last message into it counts: the main
 * transcript for the main agent, the subagent's own entries for a subagent.
 * Null when that text has no Solution section, so a card without a plan
 * looks as it did before.
 */
export function planSummaryFor(
  entries: readonly TranscriptEntry[],
  request: { subagentId?: string },
): string | null {
  const own = request.subagentId === undefined ? entries : findSubagent(entries, request.subagentId)?.entries;
  if (own === undefined) return null;
  for (let i = own.length - 1; i >= 0; i--) {
    const entry = own[i];
    if (TURN_BOUNDARY_KINDS.has(entry.kind)) return null;
    if (entry.kind !== "assistant") continue;
    const sections = planSections(entry.text);
    if (!sections.has("Solution")) continue;
    return PLAN_SUMMARY_SECTIONS.filter((name) => sections.has(name))
      .map((name) => sections.get(name))
      .join("\n\n");
  }
  return null;
}

/**
 * The Problem and Solution sections of one reply, keyed by name, each as
 * markdown that starts with its bold label. A section runs from its label to
 * the next labelled block. Blank lines inside a code fence do not split it.
 */
function planSections(text: string): Map<string, string> {
  const sections = new Map<string, string>();
  let current: { name: string; blocks: string[] } | null = null;
  const close = () => {
    if (current && !sections.has(current.name)) sections.set(current.name, current.blocks.join("\n\n").trim());
    current = null;
  };
  for (const block of markdownBlocks(text)) {
    const label = blockLabel(block);
    if (label === null) {
      current?.blocks.push(block);
      continue;
    }
    close();
    const name = PLAN_SUMMARY_SECTIONS.find((n) => n.toLowerCase() === label.name.toLowerCase());
    if (name === undefined) continue;
    current = { name, blocks: label.rest === "" ? [`**${name}:**`] : [`**${name}:** ${label.rest}`] };
  }
  close();
  for (const [name, body] of sections) {
    if (body === `**${name}:**`) sections.delete(name);
  }
  return sections;
}

/** A reply split at blank lines, keeping fenced code blocks whole. */
function markdownBlocks(text: string): string[] {
  const blocks: string[] = [];
  let lines: string[] = [];
  let inFence = false;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    if (/^\s*(```|~~~)/.test(line)) inFence = !inFence;
    if (!inFence && line.trim() === "") {
      if (lines.length > 0) blocks.push(lines.join("\n"));
      lines = [];
    } else {
      lines.push(line);
    }
  }
  if (lines.length > 0) blocks.push(lines.join("\n"));
  return blocks;
}

/**
 * The section label a block starts with, and the text after it on the same
 * line onwards. Accepts "**Name:** text", "**Name**: text", "Name: text"
 * and a "## Name" heading. Null for a block with no label.
 */
function blockLabel(block: string): { name: string; rest: string } | null {
  const heading = /^#{1,6}\s+(.+?)\s*:?\s*(?:\n|$)([\s\S]*)$/.exec(block);
  if (heading) return { name: stripEmphasis(heading[1]), rest: heading[2].trim() };
  const bold = /^(\*\*|__)([^*_\n]{1,40}?)(?::\1|\1:)\s*([\s\S]*)$/.exec(block);
  if (bold) return { name: bold[2].trim(), rest: bold[3].trim() };
  const plain = /^([A-Z][A-Za-z ]{0,30}):\s+([\s\S]*)$/.exec(block);
  if (plain) return { name: plain[1].trim(), rest: plain[2].trim() };
  return null;
}

/** A heading's text without bold or italic markers around it. */
function stripEmphasis(text: string): string {
  return text.replace(/^[*_]+|[*_]+$/g, "").replace(/:$/, "").trim();
}

/**
 * The entries after a subagent update. An update to a known subagent
 * changes its entry. A new subagent takes the place of the tool call that
 * started it, or else goes at the end. A new one starts with `unplaced`,
 * the entries of its own that arrived before it.
 */
function applySubagent(
  entries: TranscriptEntry[],
  event: SubagentUpdate,
  unplaced: TranscriptEntry[],
): TranscriptEntry[] {
  const known = entries.findIndex((e) => e.kind === "subagent" && e.subagentId === event.subagentId);
  if (known >= 0) {
    return entries.map((entry, i) => (i === known && entry.kind === "subagent" ? updatedSubagent(entry, event) : entry));
  }
  const call =
    event.toolCallId === null
      ? -1
      : entries.findIndex((e) => e.kind === "tool" && e.toolCallId === event.toolCallId);
  const tool = call >= 0 ? entries[call] : undefined;
  const fresh: SubagentEntry = updatedSubagent(
    {
      kind: "subagent",
      subagentId: event.subagentId,
      toolCallId: event.toolCallId,
      title: tool?.kind === "tool" && tool.title !== "" ? tool.title : "Subagent",
      agentType: null,
      activity: null,
      // While it runs, the call's output is at most a launch note.
      report: tool?.kind === "tool" && event.status !== "running" ? tool.output : "",
      usage: null,
      model: null,
      status: "running",
      startedAtMs: event.atMs,
      runStartedAtMs: event.atMs,
      finishedRunsMs: 0,
      endedAtMs: null,
      entries: unplaced,
    },
    event,
  );
  return call >= 0 ? entries.map((entry, i) => (i === call ? fresh : entry)) : [...entries, fresh];
}

function updatedSubagent(entry: SubagentEntry, event: SubagentUpdate): SubagentEntry {
  const ended = event.status !== "running";
  // Claude reports a stopped subagent as running again when it resumes it.
  const resumed = !ended && entry.status !== "running";
  // The first stop closes the run. Later stops repeat it, so they add no time.
  const closesRun = ended && entry.endedAtMs === null;
  return {
    ...entry,
    toolCallId: entry.toolCallId ?? event.toolCallId,
    title: event.title ?? entry.title,
    agentType: event.agentType ?? entry.agentType,
    activity: event.activity ?? entry.activity,
    report: event.report ?? entry.report,
    // `??` also keeps the value for a saved event from before these fields existed.
    usage: event.usage ?? entry.usage,
    model: event.model ?? entry.model,
    status: event.status,
    runStartedAtMs: resumed ? event.atMs : entry.runStartedAtMs,
    finishedRunsMs: closesRun
      ? entry.finishedRunsMs + Math.max(0, event.atMs - entry.runStartedAtMs)
      : entry.finishedRunsMs,
    // The first end counts: a later update only repeats it.
    endedAtMs: ended ? (entry.endedAtMs ?? event.atMs) : null,
  };
}

/** Running subagents end with their session. When is not known. */
function stopSubagents(entries: TranscriptEntry[]): TranscriptEntry[] {
  return entries.map((entry) =>
    entry.kind === "subagent" && entry.status === "running" ? { ...entry, status: "stopped" } : entry,
  );
}

/**
 * How long a subagent has worked across its runs, counting the run in
 * progress up to `now`. Idle time between runs is not counted. Null when
 * its end is not known, such as a subagent stopped when its session ended.
 */
export function subagentElapsedMs(subagent: SubagentEntry, now: number): number | null {
  if (subagent.status === "running") {
    return subagent.finishedRunsMs + Math.max(0, now - subagent.runStartedAtMs);
  }
  return subagent.endedAtMs === null ? null : subagent.finishedRunsMs;
}

/**
 * From the first subagent's start to the last known end, or to `now` while
 * any runs. Null when none runs and no end is known.
 */
export function subagentGroupElapsedMs(subagents: SubagentEntry[], now: number): number | null {
  const ends = subagents.some((s) => s.status === "running")
    ? [now]
    : subagents.flatMap((s) => (s.endedAtMs === null ? [] : [s.endedAtMs]));
  if (subagents.length === 0 || ends.length === 0) return null;
  const start = Math.min(...subagents.map((s) => s.startedAtMs));
  return Math.max(0, Math.max(...ends) - start);
}

/** A duration as "46s", "3m 05s" or "1h 02m". */
export function formatElapsed(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${String(seconds % 60).padStart(2, "0")}s`;
  return `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, "0")}m`;
}

/**
 * A token count as "34k tok". Counts under 1000 are shown as they are.
 * From 1000 to 9949 they get one decimal ("9.5k"). Up to 999,499 they are
 * rounded to whole thousands. From there they are millions with one
 * decimal ("1.2M"), so a session total stays short.
 */
export function formatTokenCount(tokens: number): string {
  let shown: string;
  if (tokens < 1000) shown = `${tokens}`;
  else if (tokens < 9950) shown = `${(tokens / 1000).toFixed(1)}k`;
  else if (tokens < 999_500) shown = `${Math.round(tokens / 1000)}k`;
  else shown = `${(tokens / 1_000_000).toFixed(1)}M`;
  return `${shown} tok`;
}

/** A subagent's usage as "34k tok · 2 tools". "1 tool" is singular. */
export function formatSubagentUsage(usage: SubagentUsage): string {
  const tools = usage.toolUses === 1 ? "1 tool" : `${usage.toolUses} tools`;
  return `${formatTokenCount(usage.totalTokens)} · ${tools}`;
}

/**
 * The tokens the subagents have used between them. Null when none has
 * reported usage yet, so the caller shows nothing rather than "0 tok".
 */
export function subagentTotalTokens(subagents: readonly SubagentEntry[]): number | null {
  const reported = subagents.filter((s) => s.usage !== null);
  if (reported.length === 0) return null;
  return reported.reduce((sum, s) => sum + (s.usage?.totalTokens ?? 0), 0);
}

/** One item in the transcript as shown: an entry, grouped approvals or grouped subagents. */
export type TranscriptItem =
  | { kind: "approvals"; actions: string[]; key: number }
  | { kind: "entry"; entry: TranscriptEntry; key: number }
  | { kind: "subagents"; subagents: SubagentEntry[]; key: number };

/**
 * Group subagents that follow each other into one item, so subagents
 * started together show as one block. `key` is the index of the item's
 * first entry, which stays the same as entries are added.
 */
export function groupSubagents(entries: { entry: TranscriptEntry; index: number }[]): TranscriptItem[] {
  const items: TranscriptItem[] = [];
  let actions: string[] | undefined;
  for (const { entry, index } of entries) {
    if (entry.kind === "notice" && entry.topic === "permission" && entry.approval !== undefined) {
      if (!actions) {
        actions = [];
        items.push({ kind: "approvals", actions, key: index });
      }
      actions.push(entry.approval);
      continue;
    }
    // Cursor emits the tool row before each approval. Keep the same group at both verbosity levels.
    if (entry.kind !== "tool") actions = undefined;
    const last = items[items.length - 1];
    if (entry.kind !== "subagent") {
      items.push({ kind: "entry", entry, key: index });
    } else if (last?.kind === "subagents") {
      last.subagents.push(entry);
    } else {
      items.push({ kind: "subagents", subagents: [entry], key: index });
    }
  }
  return items;
}

/** The subagents still working, in the order they started. */
export function runningSubagents(entries: readonly TranscriptEntry[]): SubagentEntry[] {
  return entries.filter((e): e is SubagentEntry => e.kind === "subagent" && e.status === "running");
}

/**
 * Every subagent of the session, as the sidebar lists them: the running
 * ones in the order they started, then the finished ones, the most
 * recently started first.
 */
export function sidebarSubagents(entries: readonly TranscriptEntry[]): SubagentEntry[] {
  const all = entries.filter((e): e is SubagentEntry => e.kind === "subagent");
  const finished = all.filter((s) => s.status !== "running").reverse();
  return [...all.filter((s) => s.status === "running"), ...finished];
}

/** How many subagents run and how many finished: "1 working · 3 done", "1 working" or "3 done". */
export function subagentCountLabel(subagents: readonly SubagentEntry[]): string {
  const working = subagents.filter((s) => s.status === "running").length;
  const done = subagents.length - working;
  return [working > 0 ? `${working} working` : null, done > 0 ? `${done} done` : null]
    .filter((part): part is string => part !== null)
    .join(" · ");
}

const RESUMED_AFTER_RESTART_TEXT =
  "Automatic restarted and resumed this session. Any turn or request that was in progress was stopped.";

const INTERRUPTED_AFTER_RESTART_TEXT =
  "Automatic restarted and resumed this session. The turn that was in progress was stopped.";

function appendText(entries: TranscriptEntry[], kind: "assistant" | "thought", text: string): TranscriptEntry[] {
  const last = entries[entries.length - 1];
  if (last !== undefined && last.kind === kind && last.closed !== true) {
    return [...entries.slice(0, -1), { kind, text: last.text + text }];
  }
  return [...entries, { kind, text }];
}

/**
 * Close a reply or thought at the end of the transcript, so later text does
 * not join it. Text can follow a turn with no user message before it, such
 * as for a message sent while the turn ran. Joined, a code fence
 * that ends one reply would run into the next and never close.
 */
function closeLastText(entries: TranscriptEntry[]): TranscriptEntry[] {
  const last = entries[entries.length - 1];
  if (last === undefined || (last.kind !== "assistant" && last.kind !== "thought")) return entries;
  return [...entries.slice(0, -1), { ...last, closed: true }];
}

/** The transcript line for an action Automatic allowed itself: under Allow all, or a call to a tool of its own. */
export function autoAllowedNotice(title: string, approval?: string): NoticeEntry {
  return { kind: "notice", topic: "permission", text: `Allowed without asking: ${title}`, approval };
}

function modeNotice(mode: PermissionMode, nextTurn: boolean): TranscriptEntry {
  const when = nextTurn ? " It applies from your next message." : "";
  return { kind: "notice", topic: "permission", text: `Permission mode: ${modeLabel(mode)}.${when}` };
}

/** Names the parts that changed: all of them when `before` is unknown. */
function choiceNotice(before: ModelChoice | null, after: ModelChoice, nextTurn: boolean): TranscriptEntry {
  const parts: string[] = [];
  if (before === null || before.model !== after.model) {
    parts.push(`Model: ${after.model === null ? "the session's default" : modelShortLabel(after.model)}.`);
  }
  if (before === null || before.effort !== after.effort) {
    parts.push(`Effort: ${after.effort === null ? "the session's default" : effortLabel(after.effort)}.`);
  }
  if (nextTurn) parts.push("It applies from your next message.");
  return { kind: "notice", topic: "model", text: parts.join(" ") };
}

/**
 * The transcript line for a compaction: who started it, and the context
 * size before and after when the agent reported both.
 */
export function compactNotice(
  trigger: CompactTrigger,
  tokensBefore: number | null,
  tokensAfter: number | null,
): TranscriptEntry {
  const what = trigger === "auto" ? "The agent compacted the conversation" : "Compacted the conversation";
  const sizes =
    tokensBefore !== null && tokensAfter !== null
      ? ` from ${formatTokens(tokensBefore)} to ${formatTokens(tokensAfter)} tokens`
      : "";
  return { kind: "notice", topic: "compacted", text: `${what}${sizes}.` };
}

/**
 * The transcript lines for a removed worktree made again on resume: what
 * the worktree now holds, then one line per setup step that did not work.
 */
/**
 * The notice for something an orchestrator did in a session. Mirrors
 * `OrchestratorAction::notice` in src-tauri/src/agent_sessions/events.rs.
 */
export function orchestratorNotice(orchestrator: string, action: OrchestratorAction): TranscriptEntry {
  return { kind: "notice", topic: "orchestrator", text: ORCHESTRATOR_ACTION_TEXT[action](orchestrator) };
}

const ORCHESTRATOR_ACTION_TEXT: Record<OrchestratorAction, (name: string) => string> = {
  sent: (name) => `Sent by ${name}`,
  answered: (name) => `Answered by ${name}`,
  held: (name) => `Held by ${name}`,
  resumed: (name) => `Resumed by ${name}`,
  heldByPause: (name) => `Held: ${name} paused by the user`,
  resumedAfterPause: (name) => `Resumed: ${name} resumed by the user`,
};

/**
 * The chat's line for a commit, merge or push the user made from
 * Automatic's git panels, such as "Merged session/x into main · 1a2b3c4".
 * `note`, when given, follows as its own sentence.
 */
export function gitActedNotice(
  action: SessionGitAction,
  branch: string | null,
  into: string | null,
  commit: string | null,
  note: string | null = null,
): TranscriptEntry {
  const on = branch === null ? "" : ` on ${branch}`;
  const text = {
    commit: `Committed${on}`,
    amend: `Changed the last commit${on}`,
    merge: `Merged ${branch ?? "this session's branch"} into ${into ?? "the main branch"}`,
    push: `Pushed ${branch ?? "this session's branch"}${into === null ? "" : ` to ${into}`}`,
  }[action];
  const hash = commit === null ? null : shortHash(commit);
  const line = [hash === null ? text : `${text} · ${hash}`, note].filter((part): part is string => part !== null).join(". ");
  return { kind: "notice", topic: "git", text: line, git: { action, branch, into, hash, note } };
}

/**
 * The chat's line for a git action from Automatic's git panels that did not
 * finish, in the words its panel used, such as "The merge of session/x into
 * main stopped on 2 files with conflicts. …".
 */
export function gitStoppedText(event: Extract<SessionEvent, { type: "gitStopped" }>): string {
  const branch = event.branch ?? null;
  const into = event.into ?? null;
  const subject = {
    commit: "The commit",
    amend: "The change to the last commit",
    merge: `The merge of ${branch ?? "this session's branch"} into ${into ?? "the main branch"}`,
    push: `The push of ${branch ?? "this session's branch"}${into === null ? "" : ` to ${into}`}`,
  }[event.action];
  switch (event.reason) {
    case "conflicts": {
      const count = event.conflicts ?? 0;
      const files = count === 1 ? "1 file" : `${count} files`;
      if (event.nothingMerged === true) {
        return `${subject} did not happen, because ${files} would conflict. Nothing was merged. Bring ${into ?? "the main branch"} into the session's branch, resolve the conflicts and commit, then add this session to the merge queue again.`;
      }
      return `${subject} stopped on ${files} with conflicts. Nothing is committed yet. Resolve them in the Changes tab, then continue.`;
    }
    case "nothingToDo":
      return `${subject} had nothing to bring in. Nothing changed.`;
    case "detached":
      return `${subject} finished on a detached HEAD, so no branch moved.`;
    case "rejected":
      return `${subject} was refused, because ${into ?? "the remote"} has commits this branch does not have.`;
    case "failed":
      return event.error === undefined ? `${subject} failed.` : `${subject} failed: ${asSentence(event.error)}`;
  }
}

/** `next`, with `repository` named on the notices it has and `before` does not. */
function aboutRepository(repository: string, before: SessionView, next: SessionView): SessionView {
  const known = before.entries.length;
  const entries = next.entries.map((entry, i): TranscriptEntry => {
    if (i < known || entry.kind !== "notice") return entry;
    const text = `${repository}: ${entry.text}`;
    return entry.topic === "git" ? { ...entry, text, git: { ...entry.git, repository } } : { ...entry, text };
  });
  return { ...next, entries };
}

/** The chat line for an archive or unarchive, naming what did it. */
export function archiveChangedText(archived: boolean, by: ArchiveSource): string {
  if (!archived) {
    return by === "resume" ? "Unarchived, because this session was resumed." : "Unarchived from the session list.";
  }
  switch (by) {
    case "chat":
      return "Archived from this chat.";
    case "sessionList":
      return "Archived from the session list.";
    case "finished":
      return "Archived by Automatic, because its work was finished.";
    case "orchestrator":
      return "Archived by an orchestrator.";
    case "mergeQueue":
      return "Archived by the merge queue, after its branch merged.";
    case "resume":
      return "Archived.";
  }
}

export function worktreeRestoredNotices(branch: string, branchRecreated: boolean, warnings: string[]): TranscriptEntry[] {
  const text = branchRecreated
    ? `Made the removed worktree again. Branch ${branch} was gone too, so it starts again from the main checkout's HEAD.`
    : `Made the removed worktree again on branch ${branch}.`;
  return [
    { kind: "notice", topic: "worktree", text },
    ...warnings.map((warning): TranscriptEntry => ({ kind: "notice", topic: "problem", text: warning })),
  ];
}

/** A retry wait as the user reads it: "10 s", or "60 min" from a minute up. */
function retryWait(delayMs: number): string {
  if (delayMs < 60_000) return `${Math.round(delayMs / 1000)} s`;
  return `${Math.round(delayMs / 60_000)} min`;
}

function turnEndNotice(stop: "cancelled" | "failed", message: string | null): TranscriptEntry {
  if (stop === "cancelled") return { kind: "notice", topic: "stopped", text: "Stopped." };
  return { kind: "notice", topic: "problem", text: message ?? "The turn failed." };
}

// ── Following one session ────────────────────────────────────────────────────

/**
 * The page's view of one session. Live events can arrive while its saved
 * transcript is still loading, so they wait in `buffer`. Once loaded, an
 * event applies only if its `seq` is past the last one applied, so the
 * overlap between the transcript and the live events counts once.
 */
export interface SessionFeed {
  sessionId: string;
  loaded: boolean;
  lastSeq: number;
  buffer: SessionEventPayload[];
  view: SessionView;
}

export function newFeed(sessionId: string): SessionFeed {
  return { sessionId, loaded: false, lastSeq: 0, buffer: [], view: EMPTY_SESSION };
}

function applyNumbered(feed: SessionFeed, seq: number, event: SessionEvent): SessionFeed {
  if (seq <= feed.lastSeq) return feed;
  return { ...feed, lastSeq: seq, view: applyEvent(feed.view, event) };
}

/** Apply the saved transcript, then every buffered live event after it. */
export function withTranscript(feed: SessionFeed, saved: SavedEvent[]): SessionFeed {
  const fromSaved = saved.reduce((f, e) => applyNumbered(f, e.seq, e.event), feed);
  const fromBuffer = [...feed.buffer]
    .sort((a, b) => a.seq - b.seq)
    .reduce((f, p) => applyNumbered(f, p.seq, p.event), fromSaved);
  return { ...fromBuffer, loaded: true, buffer: [] };
}

/** Take one live event. Events for other sessions leave the feed as it is. */
export function withLiveEvent(feed: SessionFeed, payload: SessionEventPayload): SessionFeed {
  if (payload.sessionId !== feed.sessionId) return feed;
  if (!feed.loaded) return { ...feed, buffer: [...feed.buffer, payload] };
  return applyNumbered(feed, payload.seq, payload.event);
}

// ── Folder trust ─────────────────────────────────────────────────────────────

export type SettingTone = "danger" | "warning" | "neutral";

/** A short label and a tone for one kind of folder setting. */
export function settingLabel(kind: SettingKind): { label: string; tone: SettingTone } {
  switch (kind) {
    case "hook":
      return { label: "Runs a command", tone: "danger" };
    case "helper":
      return { label: "Runs a command", tone: "danger" };
    case "allowedTool":
      return { label: "Skips approval", tone: "danger" };
    case "permissionMode":
      return { label: "Changes approvals", tone: "danger" };
    case "providerSwitch":
      return { label: "Changes billing", tone: "danger" };
    case "mcpServer":
      return { label: "Starts a server", tone: "warning" };
    case "env":
      return { label: "Sets a variable", tone: "warning" };
    case "unreadable":
      return { label: "Could not read", tone: "warning" };
    case "other":
      return { label: "Other settings", tone: "neutral" };
  }
}

/**
 * Every setting, riskiest first, in the order found within a tone. Hooks
 * marked as Automatic's stay in the list: the marker is in the folder's
 * own file, so the folder could set it on any hook.
 */
export function sortTrustSettings(settings: RepoSetting[]): RepoSetting[] {
  const rank: Record<SettingTone, number> = { danger: 0, warning: 1, neutral: 2 };
  return settings
    .map((s, i) => ({ s, i }))
    .sort((a, b) => rank[settingLabel(a.s.kind).tone] - rank[settingLabel(b.s.kind).tone] || a.i - b.i)
    .map(({ s }) => s);
}

/** The files a folder's settings came from, each once, in order. */
export function settingFiles(settings: RepoSetting[]): string[] {
  return [...new Set(settings.map((s) => s.file))];
}

// ── Labels ───────────────────────────────────────────────────────────────────

/** "just now", "5 min ago", "3 h ago", "yesterday", or a date. */
export function whenLabel(iso: string, now: Date = new Date()): string {
  const then = new Date(iso);
  const minutes = Math.floor((now.getTime() - then.getTime()) / 60_000);
  if (Number.isNaN(minutes)) return "";
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  if (hours < 48) return "yesterday";
  return then.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

// ── Messages from the orchestrator engine ────────────────────────────────────

/** The transcript entry for a prompt: the user's own, or one from Automatic or an orchestrator. */
function promptEntry(event: Extract<SessionEvent, { type: "userPrompt" }>): TranscriptEntry {
  switch (event.origin?.kind) {
    case "engine":
      return { kind: "engine", text: event.text, message: event.origin.message ?? null };
    case "orchestrator":
      return { kind: "orchestrator", text: event.text, name: event.origin.name };
    // Shown as a card from Automatic, never as the user's own message.
    case "automatic":
    case "mergeQueue":
    case "queue":
    case "pause":
    case "workType":
      return { kind: "orchestrator", text: event.text, name: "Automatic" };
    // The user approved it, but another session's agent wrote it.
    case "session":
      return {
        kind: "orchestrator",
        text: event.text,
        name: event.origin.title ? `the session "${event.origin.title}"` : "another session",
      };
    case undefined:
      return { kind: "user", text: event.text, attachments: event.attachments ?? [] };
  }
}

/**
 * One recorded event in plain words, such as "Fix the build asked a
 * question". `label` names its worker. Null for the user's own messages
 * and answers, which show as theirs.
 */
export function engineEventText(event: EngineEventNote, label: (event: EngineEventNote) => string): string | null {
  switch (event.kind) {
    case "question":
      return `${label(event)} asked a question`;
    case "approval":
      return `${label(event)} is waiting for you to approve an action`;
    case "turnEnded":
      return `${label(event)} finished a turn`;
    case "ended":
      return `${label(event)} ended`;
    case "enteredReview":
      return `The work of ${label(event)} is ready for review`;
    case "enteredMergeQueue":
      return `The work of ${label(event)} is ready to merge`;
    case "stalled":
      return `${label(event)} has stalled`;
    case "schedule":
      return "The schedule came round";
    case "runNow":
      return "You asked it to run now";
    case "userMessage":
    case "answer":
    case "orchestratorMessage":
    case "sessionMessage":
      return null;
  }
}
