/**
 * Builders for the Agent Map tests: a session summary and an orchestrator
 * summary with every required field set, overridden per test.
 */
import type { SessionSummary } from "../lib/agentSessions";
import type { OrchestratorSummary } from "../lib/orchestrators";

/** The time the fixtures treat as now. */
export const NOW = Date.parse("2026-12-16T12:00:00Z");

/** A running, working session in `project`, started `minute` minutes after 11:00. */
export function sessionFixture(id: string, project: string, over: Partial<SessionSummary> = {}, minute = 0): SessionSummary {
  const at = new Date(Date.parse("2026-12-16T11:00:00Z") + minute * 60_000).toISOString();
  return {
    id,
    agent: "claude",
    project,
    folder: `/work/${project}`,
    title: `Session ${id}`,
    agentSessionId: null,
    startedAt: at,
    updatedAt: at,
    running: true,
    activity: "working",
    activitySince: at,
    backgroundTasks: 0,
    ...over,
  };
}

/** A running orchestrator scoped to `projects`, with no run and nothing for the user. */
export function orchestratorFixture(id: string, projects: string[], over: Partial<OrchestratorSummary> = {}): OrchestratorSummary {
  return {
    id,
    name: `Orchestrator ${id}`,
    scope: { kind: "many", projects, groups: [] },
    playbook: "",
    preset: "dispatcher",
    agent: "claude",
    model: null,
    effort: null,
    policy: {
      limits: { maxLiveWorkers: 4, maxMessagesPerHour: 20, stallMinutes: 30 },
      startSession: { allow: true, projects },
      answerQuestion: { allow: true },
      sendMessage: { allow: true },
      actOnUserSessions: { allow: false },
      workerPermissionMode: "ask",
      merge: { allow: false, targets: ["main"] },
      handOffTo: [],
      messageOrchestrators: [],
      runChecksWithoutApproval: { allow: false },
      workersInMainCheckout: { allow: false },
    },
    paused: false,
    createdAt: "2026-12-12T00:00:00Z",
    projects,
    scopeName: projects.join(", "),
    workers: { working: 0, waiting: 0, question: 0, held: 0 },
    needsYou: 0,
    approvals: [],
    mcpServers: [],
    scheduleMinutes: null,
    checkCommands: {},
    run: null,
    ...over,
  };
}
