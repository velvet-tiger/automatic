import { useCallback } from "react";
import {
  canStartWith,
  enabledAgentFor,
  knownPlan,
  lastPickLayer,
  listAgents,
  listModels,
  PROMPT_PENDING_NOTICE,
  resolveStart,
  sendPrompt,
  setupFor,
  startingChoice,
  startSession,
  type ModelOption,
  type PermissionMode,
} from "../../../../lib/agentSessions";
import { useSessionStartLayers } from "../../../../lib/sessionDefaultsSetting";
import { useAgentSessions } from "../../../utilities/agent-sessions/AgentSessionsProvider";

/** A session the Git area asks for: its title, its first message, and whether it may change files. */
export interface AgentRequest {
  title: string;
  prompt: string;
  /** False starts the session in Plan mode, which changes nothing without the user. */
  edits: boolean;
}

/**
 * Start an agent session in the project's own folder, the way "Review with
 * agent" does, send `request.prompt`, and open the session. Resolves with
 * a note when the session started but the message is still waiting, and
 * rejects with the reason when the session could not start. A request
 * that may change files starts in the user's default permission mode,
 * never Allow all; any other starts in Plan mode.
 *
 * Use it only while agent sessions are on.
 */
export function useAskAgent(projectKey: string, onOpened: () => void): (request: AgentRequest) => Promise<string | null> {
  const layers = useSessionStartLayers();
  const { open, refreshSessions } = useAgentSessions();
  return useCallback(
    async (request: AgentRequest) => {
      const agents = await listAgents();
      const start = resolveStart([lastPickLayer(projectKey), ...layers]);
      const agent = enabledAgentFor(agents, start.agent);
      if (agent === null) throw new Error("Every coding agent is turned off. Turn one on in Settings > Coding agents.");
      const plan = knownPlan(agents, agent, agent === start.agent ? (start.plan ?? null) : null);
      const setup = setupFor(agents, agent, plan);
      if (!setup || !canStartWith(setup)) throw new Error(setup?.message ?? `The ${agent} CLI is not ready. Check Agent Sessions for the fix.`);
      const models: ModelOption[] = await listModels(agent, plan).catch((e: unknown) => {
        console.warn(`[git] could not list the ${agent} models`, e);
        return [];
      });
      const choice = startingChoice(projectKey, agent, models, layers);
      // resolveStart never returns Allow all.
      const mode: PermissionMode = request.edits ? start.permission_mode : "plan";
      const id = await startSession(projectKey, agent, choice, mode, null, plan, { title: request.title });
      let note: string | null = null;
      try {
        if ((await sendPrompt(id, request.prompt, [])) === "pending") note = PROMPT_PENDING_NOTICE;
      } catch (e: unknown) {
        note = `The session started, but the request was not sent: ${String(e)}`;
      }
      await refreshSessions();
      await open(id);
      onOpened();
      return note;
    },
    [projectKey, layers, open, refreshSessions, onOpened],
  );
}
