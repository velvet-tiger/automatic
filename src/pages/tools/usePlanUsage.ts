import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AGENT_IDS, AGENT_LABELS, agentChoicesIn, agentEnabledIn, checkAgent, type AgentChoice } from "../../lib/agentSessions";
import {
  askAgain,
  askAllAgain,
  canReadPlan,
  lastChoices,
  needsReading,
  planKey,
  readPlan,
  recall,
  remember,
  rememberChoices,
  rememberSetup,
  type PlanMemory,
} from "../../lib/planUsage";

/** One plan on the page: what is known of it, and whether it is being checked or read now. */
export interface PlanState extends PlanMemory {
  choice: AgentChoice;
  checking: boolean;
}

export interface PlanUsageList {
  /** The plans of the agents that are turned on, in Settings order. Null until the settings are first read. */
  plans: PlanState[] | null;
  /** Whether an agent is turned off in Settings, so its plans are left out. */
  someOff: boolean;
  /** Why the settings could not be read. */
  listError: string | null;
  /** Whether the settings are being read, or a plan is being checked. */
  busy: boolean;
  /** Check and read every plan again. */
  refresh: () => void;
  /** Check every plan, and read only those with no recent reading or a failed one. */
  reload: () => void;
  /** Check and read one plan again. */
  retry: (choice: AgentChoice) => void;
}

/**
 * The plans in the settings, with the setup and usage of each. Every plan is
 * checked and read on its own, so a slow or failed one holds up no other. A
 * failure keeps the last reading. Readings under 5 minutes old are reused
 * when the page opens, unless a refresh of an earlier visit is still running.
 */
export function usePlanUsage(): PlanUsageList {
  const [choices, setChoices] = useState<AgentChoice[] | null>(lastChoices);
  const [someOff, setSomeOff] = useState(false);
  const [listError, setListError] = useState<string | null>(null);
  const [listing, setListing] = useState(true);
  const [states, setStates] = useState<Record<string, PlanState>>({});
  /** Increases with each load, so an answer for an older one is dropped. */
  const loadId = useRef(0);

  const check = useCallback(async (choice: AgentChoice) => {
    const id = loadId.current;
    const show = (checking: boolean) => {
      if (id === loadId.current) setStates((all) => ({ ...all, [planKey(choice)]: { ...recall(choice), choice, checking } }));
    };
    show(true);
    try {
      const setup = await checkAgent(choice.agent, choice.plan);
      if (id !== loadId.current) return;
      rememberSetup(setup);
      if (!canReadPlan(setup)) remember(choice, { error: null });
      else if (needsReading(recall(choice))) {
        show(true);
        await readPlan(setup);
      }
    } catch (e: unknown) {
      if (id === loadId.current) remember(choice, { error: String(e) });
    }
    show(false);
  }, []);

  const load = useCallback(async () => {
    const id = ++loadId.current;
    setListing(true);
    setStates({});
    try {
      const settings = await invoke<Record<string, unknown>>("read_settings");
      if (id !== loadId.current) return;
      const found = agentChoicesIn(settings, AGENT_LABELS);
      rememberChoices(found);
      setChoices(found);
      setSomeOff(AGENT_IDS.some((agent) => !agentEnabledIn(settings, agent)));
      setListError(null);
      for (const choice of found) void check(choice);
    } catch (e: unknown) {
      if (id === loadId.current) setListError(String(e));
    }
    if (id === loadId.current) setListing(false);
  }, [check]);

  useEffect(() => {
    void load();
    return () => {
      loadId.current += 1;
    };
  }, [load]);

  const plans = choices?.map((choice) => states[planKey(choice)] ?? { ...recall(choice), choice, checking: false }) ?? null;
  const refresh = useCallback(() => {
    askAllAgain();
    void load();
  }, [load]);
  const reload = useCallback(() => void load(), [load]);
  const retry = useCallback(
    (choice: AgentChoice) => {
      askAgain(choice);
      void check(choice);
    },
    [check],
  );
  return { plans, someOff, listError, busy: listing || (plans ?? []).some((p) => p.checking), refresh, reload, retry };
}
