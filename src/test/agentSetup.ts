import type { AgentSetup } from "../lib/agentSessions";

/**
 * An agent CLI's setup for tests: a ready Claude Code found on PATH and
 * turned on, with `over` applied.
 */
export function agentSetup(over: Partial<AgentSetup> = {}): AgentSetup {
  return {
    agent: "claude",
    label: "Claude Code",
    state: "ready",
    version: "1.0.0",
    message: null,
    fix: null,
    program: "/usr/local/bin/claude",
    fromOverride: false,
    location: null,
    enabled: true,
    actions: [],
    actionsProblem: null,
    account: null,
    plan: null,
    planLabel: null,
    ...over,
  };
}
