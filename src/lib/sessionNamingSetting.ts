/**
 * The model that names a new session after its first message and the start of the agent's reply. Set in
 * Settings > Coding agents, and stored in settings.json as
 * `agent_session_naming`.
 */

import { invoke } from "@tauri-apps/api/core";
import type { AgentId, ModelChoice } from "./agentSessions";

const FIELD = "agent_session_naming";

/** The agents that can name a session. Mirrors `NamingAgent` in `core/settings.rs`. */
export type NamingAgentId = Exclude<AgentId, "cursor">;

/** Mirrors `SessionNaming` in `core/settings.rs`, field names included. */
export interface SessionNaming {
  enabled: boolean;
  agent: NamingAgentId;
  /** The plan of `agent`, by id. Null: its Default plan. */
  plan: string | null;
  /** Null: the CLI's own default. */
  model: string | null;
  effort: string | null;
}

/** Whether `agent` can name sessions. */
export function canNameSessions(agent: AgentId): agent is NamingAgentId {
  return agent !== "cursor";
}

/**
 * The model naming starts with when the user picks `agent`: Claude's
 * smallest, or Codex's own default. Never another agent's model.
 */
export function startingNamingChoice(agent: NamingAgentId): ModelChoice {
  return { model: agent === "claude" ? "haiku" : null, effort: null };
}

/** What naming does before the user changes it. */
export const DEFAULT_SESSION_NAMING: SessionNaming = {
  enabled: true,
  agent: "claude",
  plan: null,
  ...startingNamingChoice("claude"),
};

/**
 * Parse `agent_session_naming`. The backend already checks each value and
 * turns naming off for one it does not accept, so this only guards the
 * shape, in the same way: missing is the default, malformed is off.
 */
export function parseSessionNaming(raw: unknown): SessionNaming {
  if (raw === undefined || raw === null) return DEFAULT_SESSION_NAMING;
  const off = { ...DEFAULT_SESSION_NAMING, enabled: false };
  if (typeof raw !== "object" || Array.isArray(raw)) return off;
  const { enabled = true, agent = "claude", plan = null, model, effort = null } = raw as Record<string, unknown>;
  const isName = (value: unknown): value is string | null => value === null || typeof value === "string";
  if (typeof enabled !== "boolean" || (agent !== "claude" && agent !== "codex")) return off;
  const named = model === undefined ? startingNamingChoice(agent).model : model;
  if (!isName(plan) || !isName(named) || !isName(effort)) return off;
  return { enabled, agent, plan, model: named, effort };
}

/** Read the setting from settings.json. Throws when the read fails. */
export async function loadSessionNaming(): Promise<SessionNaming> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  return parseSessionNaming(settings[FIELD]);
}

/**
 * Save `next`. The backend changes nothing else, and refuses a value it does
 * not accept. Throws when the save fails.
 */
export function saveSessionNaming(next: SessionNaming): Promise<void> {
  return invoke<void>("agent_session_set_naming", { naming: next });
}

/**
 * Why `agent`'s own configuration on `plan` keeps it from naming sessions,
 * such as a Codex config that sets another provider, or null.
 */
export function sessionNamingProblem(agent: NamingAgentId, plan: string | null): Promise<string | null> {
  return invoke<string | null>("agent_session_naming_problem", { agent, plan });
}
