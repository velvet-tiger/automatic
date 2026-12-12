/**
 * Orchestrators: agent sessions that work on other sessions. Mirrors
 * `src-tauri/src/orchestrators/` and the commands in
 * `src-tauri/src/commands/orchestrators.rs`. Part of the agents beta
 * (`src/lib/agentSessionsSetting.ts`). See
 * automatic-meta/general/plans/orchestrators/plan.md.
 */
import { invoke } from "@tauri-apps/api/core";
import type { AgentId, SessionSummary } from "./agentSessions";

/** The window event sent when an orchestrator's state changes. Its payload is the orchestrator id. */
export const ORCHESTRATOR_CHANGED_EVENT = "orchestrator-changed";

/** Where an orchestrator may act. */
export type OrchestratorScope = { kind: "project"; key: string } | { kind: "group"; name: string };

/** The playbook an orchestrator started from. */
export type OrchestratorPreset = "triage" | "custom";

export interface OrchestratorPolicy {
  limits: { maxLiveWorkers: number; maxStartsPerHour: number };
  startSession: { allow: boolean; projects: string[] };
  answerQuestion: { allow: boolean };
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
  /** The live run, if any. */
  run: SessionSummary | null;
}

export type WorkStage = "working" | "waiting" | "question" | "ended";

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
