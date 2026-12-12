/**
 * Orchestrators: agent sessions that work on other sessions. Mirrors
 * `src-tauri/src/orchestrators/` and the commands in
 * `src-tauri/src/commands/orchestrators.rs`. Part of the agents beta
 * (`src/lib/agentSessionsSetting.ts`). See
 * automatic-meta/general/plans/orchestrators/plan.md.
 */
import { invoke } from "@tauri-apps/api/core";
import type { AgentId, PermissionMode, SessionSummary } from "./agentSessions";

/** The window event sent when an orchestrator's state changes. Its payload is the orchestrator id. */
export const ORCHESTRATOR_CHANGED_EVENT = "orchestrator-changed";

/** Where an orchestrator may act. */
export type OrchestratorScope = { kind: "project"; key: string } | { kind: "group"; name: string };

/** The playbook an orchestrator started from. */
export type OrchestratorPreset = "triage" | "dispatcher" | "reviewer" | "mergeQueue" | "custom";

export interface OrchestratorPolicy {
  limits: { maxLiveWorkers: number; maxStartsPerHour: number };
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
}

/** What the user chooses when creating or editing an orchestrator. */
export interface OrchestratorDraft {
  name: string;
  scope: OrchestratorScope;
  playbook: string;
  preset: OrchestratorPreset;
  agent: AgentId;
  model: string | null;
  effort: string | null;
  policy: OrchestratorPolicy;
  /** Library MCP servers each run gets, such as a task manager's. */
  mcpServers: string[];
  /** Wake every this many minutes, or null for no schedule. */
  scheduleMinutes: number | null;
  /** The shell command that checks a project's work, by project key. */
  checkCommands: Record<string, string>;
}

/** A saved orchestrator. */
export interface Orchestrator extends OrchestratorDraft {
  id: string;
  paused: boolean;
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

export interface Approval {
  key: string;
  summary: string;
  detail: string | null;
  sessionId: string | null;
  since: string;
  updatedAt: string;
}

export interface Decision {
  at: string;
  tool: string;
  target: string | null;
  reason: string;
  outcome: string;
}

/** An orchestrator's state, written by Automatic. */
export interface Ledger {
  work: WorkItem[];
  approvals: Approval[];
  /** Oldest first. */
  decisions: Decision[];
  notes: Record<string, { text: string; at: string }>;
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

export async function loadLedger(id: string): Promise<Ledger> {
  const ledger = await invoke<Ledger | undefined>("orchestrator_ledger", { id });
  return ledger ?? { work: [], approvals: [], decisions: [], notes: {} };
}

/** Remove an item from the orchestrator's Needs you list. */
export function dismissApproval(id: string, key: string): Promise<void> {
  return invoke<void>("orchestrator_dismiss", { id, key });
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

/** One item waiting on the user, from an orchestrator, for the Needs you group. */
export interface OrchestratorNeed {
  orchestratorId: string;
  orchestratorName: string;
  approval: Approval;
}

/** The waiting items of `list`, for the session list's Needs you group. Paused orchestrators are left out. */
export function orchestratorNeeds(list: OrchestratorSummary[]): OrchestratorNeed[] {
  return list
    .filter((o) => !o.paused)
    .flatMap((o) => (o.approvals ?? []).map((approval) => ({ orchestratorId: o.id, orchestratorName: o.name, approval })));
}

/** A project in an orchestrator's scope. */
export interface ScopeProject {
  key: string;
  name: string;
}

/** The projects in `scope`, for the per-project check commands. */
export async function scopeProjects(scope: OrchestratorScope): Promise<ScopeProject[]> {
  return (await invoke<ScopeProject[] | undefined>("orchestrator_scope_projects", { scope })) ?? [];
}
