import { useEffect, useRef, useState } from "react";
import { agentChoices, setupFor, type AgentSetup } from "../../lib/agentSessions";
import {
  canNameSessions,
  DEFAULT_SESSION_NAMING,
  loadSessionNaming,
  saveSessionNaming,
  startingNamingChoice,
  type SessionNaming,
} from "../../lib/sessionNamingSetting";
import ModelPicker, { useAgentModels } from "../utilities/agent-sessions/ModelPicker";
import Switch from "./Switch";

/**
 * Why the chosen agent cannot name sessions now, or null when it can.
 * `agents` is every agent and plan, as last checked.
 */
function namingProblem(naming: SessionNaming, agents: AgentSetup[]): string | null {
  const setup = setupFor(agents, naming.agent, naming.plan);
  const name = setup?.label ?? (naming.agent === "claude" ? "Claude Code" : "Codex");
  const result = "Sessions keep their first line as the name.";
  if (setup === undefined) {
    return naming.plan === null ? `${name} was not found. ${result}` : `The ${name} plan chosen here was removed. ${result}`;
  }
  if (!setup.enabled) return `${name} is turned off. ${result}`;
  if (setup.state !== "ready" && setup.state !== "apiKey") return `${name} is not ready. ${result}`;
  return null;
}

/**
 * The switch and model picker for naming new sessions. It offers the
 * Claude Code and Codex plans in `agents` that are turned on. Each change
 * saves at once, with every other setting unchanged.
 */
export default function SessionNamingRow({ agents }: { agents: AgentSetup[] }) {
  const [saved, setSaved] = useState<SessionNaming | null>(null);
  /** Changes not yet saved, shown at once. Null: show what is saved. */
  const [draft, setDraft] = useState<SessionNaming | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Saves run one after another, so a later change never lands first. */
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef(0);
  const shown = draft ?? saved;

  useEffect(() => {
    let cancelled = false;
    loadSessionNaming()
      .then((naming) => {
        if (!cancelled) setSaved(naming);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(`Could not read the setting: ${String(e)}`);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const change = (patch: Partial<SessionNaming>) => {
    if (shown === null) return;
    const next: SessionNaming = { ...shown, ...patch };
    const request = ++latest.current;
    setDraft(next);
    setError(null);
    queue.current = queue.current.then(async () => {
      try {
        await saveSessionNaming(next);
        setSaved(next);
        // `next` holds every earlier change, so an earlier failed save no longer matters.
        setError(null);
      } catch (e: unknown) {
        setError(`Could not save the setting: ${String(e)}`);
      }
      if (request === latest.current) setDraft(null);
    });
  };

  const naming = shown ?? DEFAULT_SESSION_NAMING;
  const offered = agentChoices(agents, (a) => a.enabled && canNameSessions(a.agent));
  const removedPlan = setupFor(agents, naming.agent, naming.plan) === undefined;
  const models = useAgentModels(naming.agent, removedPlan ? null : naming.plan);
  const problem = shown?.enabled ? namingProblem(shown, agents) : null;

  return (
    <section
      aria-labelledby="session-naming-heading"
      className="mb-4 rounded-lg border border-border-strong/40 bg-bg-input px-3.5 py-3"
    >
      <div className="flex items-center justify-between gap-4">
        <h3 id="session-naming-heading" className="text-[13px] font-medium text-text-base">
          Name new sessions
        </h3>
        <div className="flex min-w-0 items-center gap-3 text-[12px] text-text-muted">
          <ModelPicker
            agents={offered}
            agent={naming.agent}
            plan={naming.plan}
            onAgentChange={(agent, plan) => {
              // Another agent or account may not have the model, so it starts afresh.
              if (canNameSessions(agent)) change({ agent, plan, ...startingNamingChoice(agent) });
            }}
            models={models}
            value={{ model: naming.model, effort: naming.effort }}
            onChange={(choice) => change(choice)}
            disabled={!naming.enabled || shown === null || offered.length === 0}
            defaults="edited"
          />
          <Switch
            on={shown?.enabled === true}
            label="Name new sessions"
            labelShown
            disabled={shown === null}
            onToggle={() => change({ enabled: !naming.enabled })}
          />
        </div>
      </div>
      <p className="mt-1 text-[12px] text-text-muted leading-relaxed">
        Runs in the background on the plan you choose. Your first message goes to that model's provider, even when the
        session uses another agent.
      </p>
      {problem && <p className="mt-1 text-[12px] text-warning">{problem}</p>}
      {error && <p className="mt-1 text-[12px] text-danger">{error}</p>}
    </section>
  );
}
