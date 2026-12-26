import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { homeDir } from "@tauri-apps/api/path";
import { announceAgentClis, listAgents, type AgentId } from "../../lib/agentSessions";
import { forgetReading } from "../../lib/planUsage";
import { useTerminal, type TerminalTab } from "./TerminalContext";

/** The plan a command is for. */
interface CommandPlan {
  agent: AgentId;
  plan: string | null;
}

/**
 * A command started from a page: its plan, the tabs that already ran the
 * same command before it, and once seen, the key of the tab it runs in.
 */
interface WatchedCommand {
  choice: CommandPlan;
  before: Set<string>;
  tab: string | null;
}

/**
 * Whether the watched `command` has ended: its tab has an exit, or the tab
 * was seen and then closed. Records the tab's key the first time it shows.
 */
function commandEnded(watch: WatchedCommand, command: string, tabs: TerminalTab[]): boolean {
  if (watch.tab === null) {
    const started = tabs.find((t) => t.command === command && !watch.before.has(t.key));
    if (started === undefined) return false;
    watch.tab = started.key;
  }
  const tab = tabs.find((t) => t.key === watch.tab);
  return tab === undefined || tab.exit !== null;
}

/** Check every agent, and send the result to New session, which keeps its own list. */
export function recheckForNewSessions(): void {
  listAgents()
    .then(announceAgentClis)
    // New session keeps the list it has, and checks again when the app starts.
    .catch((e: unknown) => console.warn("[agent commands] could not check the agents again for new sessions", e));
}

interface AgentCommandsState {
  /** The commands that have not ended yet. */
  running: ReadonlySet<string>;
  /** Run `command`, of the plan `choice`, in a terminal tab in the home folder. Resolves to why it could not start, or null. */
  run: (command: string, choice: CommandPlan) => Promise<string | null>;
  /** Call `onEnded` each time commands end. Returns the unsubscribe. */
  subscribe: (onEnded: () => void) => () => void;
}

const AgentCommandsContext = createContext<AgentCommandsState | null>(null);

/**
 * Runs the agent CLIs' own commands, such as a sign-in, in terminal tabs, and
 * watches each until it ends or its tab is closed. It sits above the pages,
 * so a sign-in that ends after the user left the page still counts: the
 * plan's usage reading is dropped, since it can be of the account before.
 */
export function AgentCommandsProvider({ children }: { children: ReactNode }) {
  const { runCommand, tabs } = useTerminal();
  const watched = useRef(new Map<string, WatchedCommand>());
  const listeners = useRef(new Set<() => void>());
  const [running, setRunning] = useState<ReadonlySet<string>>(new Set());

  useEffect(() => {
    let ended = false;
    for (const [command, watch] of watched.current) {
      if (commandEnded(watch, command, tabs)) {
        watched.current.delete(command);
        forgetReading(watch.choice);
        ended = true;
      }
    }
    if (!ended) return;
    setRunning(new Set(watched.current.keys()));
    // An open page checks the agents itself, and tells New session.
    if (listeners.current.size === 0) recheckForNewSessions();
    for (const onEnded of [...listeners.current]) onEnded();
  }, [tabs]);

  const run = useCallback(
    async (command: string, choice: CommandPlan) => {
      const before = new Set(tabs.filter((t) => t.command === command).map((t) => t.key));
      watched.current.set(command, { choice, before, tab: null });
      setRunning(new Set(watched.current.keys()));
      let problem: string | null;
      try {
        problem = await runCommand({ command, folder: await homeDir() });
      } catch (e: unknown) {
        problem = String(e);
      }
      if (problem !== null) {
        watched.current.delete(command);
        setRunning(new Set(watched.current.keys()));
      }
      return problem;
    },
    [tabs, runCommand],
  );

  const subscribe = useCallback((onEnded: () => void) => {
    listeners.current.add(onEnded);
    return () => {
      listeners.current.delete(onEnded);
    };
  }, []);

  const value = useMemo(() => ({ running, run, subscribe }), [running, run, subscribe]);
  return <AgentCommandsContext.Provider value={value}>{children}</AgentCommandsContext.Provider>;
}

/**
 * The agent commands running now, and `run` to start one. `onEnded` is
 * called when one ends while the page is open, whichever page started it,
 * since the CLI may have changed. Pass a stable `onEnded`.
 */
export function useAgentCommands(onEnded: () => void): Pick<AgentCommandsState, "running" | "run"> {
  const state = useContext(AgentCommandsContext);
  if (!state) throw new Error("useAgentCommands must be used inside an AgentCommandsProvider");
  const { running, run, subscribe } = state;
  useEffect(() => subscribe(onEnded), [subscribe, onEnded]);
  return { running, run };
}
