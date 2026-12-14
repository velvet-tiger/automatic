import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  closeTerminal,
  sanitizeTerminalText,
  clampTerminalHeight,
  listTerminals,
  onTerminalExit,
  onTerminalOutput,
  openTerminal,
  parseTerminalHeight,
  writeFromChat,
  TERMINAL_HEIGHT_STORAGE_KEY,
  type TerminalExit,
} from "../../lib/terminal";

/** One tab of the terminal panel: one shell. */
export interface TerminalTab {
  /** Stable for the tab's life, including while its shell starts. */
  key: string;
  title: string;
  /** The folder the shell started in. Null for the home folder. */
  cwd: string | null;
  /** The agent session the tab belongs to, for tabs that chat opened. */
  sessionId: string | null;
  /** The backend terminal's id. Null while the shell starts, or when it failed to. */
  terminalId: string | null;
  /** How the shell ended. Null while it runs. */
  exit: TerminalExit | null;
  /** Why the shell could not start. */
  error: string | null;
}

/** Where a terminal view takes the shell's output. */
export interface TerminalSink {
  write: (data: string) => void;
}

/** A command from an agent session for that session's tab. */
export interface SessionCommand {
  sessionId: string;
  /** The session's working folder: its worktree, or the project folder. */
  folder: string;
  /** The tab's title when a new tab opens. */
  title: string;
  text: string;
  /**
   * True to empty the input line, type the text and press Enter. False
   * types it after whatever is on the line, for the user to review.
   */
  submit: boolean;
}

export interface TerminalState {
  isOpen: boolean;
  /** The panel height in pixels. */
  height: number;
  tabs: TerminalTab[];
  activeKey: string | null;
  /** Changes each time a tab should take keyboard focus. */
  focusNonce: number;
  show: () => void;
  hide: () => void;
  toggle: () => void;
  /** Set and save the panel height. */
  setHeight: (height: number) => void;
  /** Open a tab in the selected project's folder, or the home folder. */
  newTab: () => void;
  /** Close a tab and end its shell. */
  closeTab: (key: string) => void;
  focusTab: (key: string) => void;
  /**
   * Run or type `text` in the session's tab, opening the tab when it has
   * none or its shell ended. Shows the panel and focuses the tab. Resolves
   * to why the command was refused, or null once it was written. Text with
   * more than one line is refused, since each newline would run a line.
   * The backend also refuses while another program, such as vim, is in
   * the terminal's foreground, and refuses a submit on Windows.
   */
  sendToSession: (command: SessionCommand) => Promise<string | null>;
  /** Connect a view to the terminal `terminalId`. Returns the disconnect. */
  attachSink: (terminalId: string, sink: TerminalSink) => () => void;
}

const TerminalContext = createContext<TerminalState | null>(null);

/** Why a queued command was not sent: its shell ended first. */
const SHELL_ENDED = "The terminal's shell ended before the command was sent.";

/** Output kept for a terminal with no view yet, at most this many characters. */
const MAX_BUFFERED_OUTPUT = 1_000_000;

/** The size a shell starts at, before its view measures itself. */
const START_COLS = 100;
const START_ROWS = 24;

type PendingAction = {
  submit: boolean;
  text: string;
  /** Called once: with why the command was refused, or null once it was written. */
  settle: (refusal: string | null) => void;
};

function folderName(folder: string | null): string {
  if (folder === null) return "Home";
  const parts = folder.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? folder;
}

function loadHeight(): number {
  try {
    return parseTerminalHeight(localStorage.getItem(TERMINAL_HEIGHT_STORAGE_KEY));
  } catch (err) {
    // Storage that cannot be read only costs the saved height for this launch.
    console.warn("[terminal] could not read the panel height", err);
    return parseTerminalHeight(null);
  }
}

/**
 * Holds the terminal panel's tabs, visibility and height for the whole app,
 * so the panel and the agent session chat reach the same shells. Hiding
 * the panel keeps every shell running. Closing a tab ends its shell.
 *
 * `defaultFolder` gives the folder a new tab starts in: the selected
 * project's folder, or null for the home folder.
 */
export function TerminalProvider({
  defaultFolder,
  children,
}: {
  defaultFolder: () => Promise<string | null>;
  children: ReactNode;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const [height, setHeightState] = useState(loadHeight);
  const [tabs, setTabs] = useState<TerminalTab[]>([]);
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const [focusNonce, setFocusNonce] = useState(0);

  // Read by callbacks that run after awaits, so they see the current tabs.
  const tabsRef = useRef<TerminalTab[]>([]);
  const nextKey = useRef(0);
  const sinks = useRef(new Map<string, TerminalSink>());
  const buffered = useRef(new Map<string, string>());
  /** Terminals whose shell has written something, so it is ready for input. */
  const ready = useRef(new Set<string>());
  const pending = useRef(new Map<string, PendingAction[]>());
  /** Exits of terminals whose tab did not know their id yet. */
  const earlyExits = useRef(new Map<string, TerminalExit>());
  const earlierShellsClosed = useRef<Promise<void>>(Promise.resolve());
  const defaultFolderRef = useRef(defaultFolder);
  defaultFolderRef.current = defaultFolder;

  const updateTabs = useCallback((change: (prev: TerminalTab[]) => TerminalTab[]) => {
    tabsRef.current = change(tabsRef.current);
    setTabs(tabsRef.current);
  }, []);

  const patchTab = useCallback(
    (key: string, patch: Partial<TerminalTab>) =>
      updateTabs((prev) => prev.map((tab) => (tab.key === key ? { ...tab, ...patch } : tab))),
    [updateTabs],
  );

  /** Send the tab's queued commands once its shell is ready. */
  const flush = useCallback((key: string) => {
    const tab = tabsRef.current.find((t) => t.key === key);
    const queue = pending.current.get(key);
    if (!tab || !queue || tab.terminalId === null || !ready.current.has(tab.terminalId)) return;
    const terminalId = tab.terminalId;
    pending.current.delete(key);
    for (const action of queue) {
      writeFromChat(terminalId, action.text, action.submit).then(
        () => action.settle(null),
        (e: unknown) => action.settle(String(e)),
      );
    }
  }, []);

  /** Refuse every command still queued for a tab, with `reason`. */
  const dropPending = useCallback((key: string, reason: string) => {
    const queue = pending.current.get(key);
    pending.current.delete(key);
    for (const action of queue ?? []) action.settle(reason);
  }, []);

  const flushTerminal = useCallback((terminalId: string) => {
    const tab = tabsRef.current.find((t) => t.terminalId === terminalId);
    if (tab) flush(tab.key);
  }, [flush]);

  // One listener for every terminal, from the start, so output that comes
  // before a tab knows its terminal id is kept.
  useEffect(() => {
    let disposed = false;
    const unlisteners = [
      onTerminalOutput(({ id, data }) => {
        const sink = sinks.current.get(id);
        if (sink) {
          sink.write(data);
        } else {
          const kept = (buffered.current.get(id) ?? "") + data;
          buffered.current.set(id, kept.length > MAX_BUFFERED_OUTPUT ? kept.slice(-MAX_BUFFERED_OUTPUT) : kept);
        }
        if (!ready.current.has(id)) {
          ready.current.add(id);
          flushTerminal(id);
        }
      }),
      onTerminalExit(({ id, exitCode, signal }) => {
        const tab = tabsRef.current.find((t) => t.terminalId === id);
        // A shell can end before its tab learns its id. startShell applies it then.
        if (tab) {
          patchTab(tab.key, { exit: { exitCode, signal } });
          dropPending(tab.key, SHELL_ENDED);
        } else {
          earlyExits.current.set(id, { exitCode, signal });
        }
      }),
    ];
    // Shells left by an earlier page load have no tab, and would run unseen.
    // New shells wait for this, so it cannot close one of them.
    earlierShellsClosed.current = listTerminals()
      .then(async (open) => {
        if (disposed) return;
        const known = new Set(tabsRef.current.map((t) => t.terminalId));
        const earlier = open.filter((terminal) => !known.has(terminal.id));
        for (const terminal of earlier) buffered.current.delete(terminal.id);
        await Promise.all(earlier.map((terminal) => closeTerminal(terminal.id)));
      })
      // A shell that could not be closed is logged. New tabs still open.
      .catch((e: unknown) => console.warn("[terminal] could not close the shells of an earlier page load", e));
    return () => {
      disposed = true;
      for (const unlisten of unlisteners) void unlisten.then((stop) => stop());
    };
  }, [dropPending, flushTerminal, patchTab]);

  const startShell = useCallback(async (key: string, cwd: string | null) => {
    try {
      await earlierShellsClosed.current;
      const terminalId = await openTerminal(cwd, START_COLS, START_ROWS);
      if (!tabsRef.current.some((t) => t.key === key)) {
        // The tab was closed while its shell started.
        await closeTerminal(terminalId);
        return;
      }
      const exit = earlyExits.current.get(terminalId) ?? null;
      earlyExits.current.delete(terminalId);
      patchTab(key, { terminalId, exit });
      if (exit === null) flush(key);
      else dropPending(key, SHELL_ENDED);
    } catch (e: unknown) {
      patchTab(key, { error: String(e) });
      dropPending(key, `The terminal could not start: ${String(e)}`);
    }
  }, [dropPending, flush, patchTab]);

  const focusTab = useCallback((key: string) => {
    setActiveKey(key);
    setFocusNonce((n) => n + 1);
  }, []);

  /** Add a tab and focus it. Its shell starts unless `error` says why it cannot. */
  const addTab = useCallback((cwd: string | null, title: string, sessionId: string | null, error: string | null = null): string => {
    nextKey.current += 1;
    const key = `tab-${nextKey.current}`;
    updateTabs((prev) => [...prev, { key, title, cwd, sessionId, terminalId: null, exit: null, error }]);
    focusTab(key);
    if (error === null) void startShell(key, cwd);
    return key;
  }, [focusTab, startShell, updateTabs]);

  const newTab = useCallback(() => {
    defaultFolderRef.current().then(
      (folder) => addTab(folder, folderName(folder), null),
      // Starting in the home folder instead would hide that the project's folder is unknown.
      (e: unknown) => addTab(null, "Terminal", null, `Could not find the selected project's folder: ${String(e)}`),
    );
  }, [addTab]);

  /** Forget everything held for a terminal and end its shell. */
  const dropTerminal = useCallback((terminalId: string) => {
    sinks.current.delete(terminalId);
    buffered.current.delete(terminalId);
    ready.current.delete(terminalId);
    closeTerminal(terminalId).catch((e: unknown) => console.warn(`[terminal] could not close ${terminalId}`, e));
  }, []);

  const closeTab = useCallback((key: string) => {
    const index = tabsRef.current.findIndex((t) => t.key === key);
    if (index < 0) return;
    const tab = tabsRef.current[index];
    dropPending(key, "The terminal was closed before the command was sent.");
    if (tab.terminalId !== null) dropTerminal(tab.terminalId);
    updateTabs((prev) => prev.filter((t) => t.key !== key));
    const rest = tabsRef.current;
    if (rest.length === 0) {
      setActiveKey(null);
      setIsOpen(false);
      return;
    }
    setActiveKey((current) => (current === key ? rest[Math.min(index, rest.length - 1)].key : current));
  }, [dropPending, dropTerminal, updateTabs]);

  const show = useCallback(() => {
    setIsOpen(true);
    if (tabsRef.current.length === 0) newTab();
    else setFocusNonce((n) => n + 1);
  }, [newTab]);

  const hide = useCallback(() => setIsOpen(false), []);

  const toggle = useCallback(() => {
    if (isOpen) hide();
    else show();
  }, [hide, isOpen, show]);

  const setHeight = useCallback((next: number) => {
    const clamped = clampTerminalHeight(next, window.innerHeight * 0.8);
    setHeightState(clamped);
    try {
      localStorage.setItem(TERMINAL_HEIGHT_STORAGE_KEY, String(clamped));
    } catch (err) {
      // The height still applies for this launch.
      console.warn("[terminal] could not save the panel height", err);
    }
  }, []);

  const sendToSession = useCallback((command: SessionCommand): Promise<string | null> => {
    const text = sanitizeTerminalText(command.text).trim();
    if (text === "") return Promise.resolve("There is no command to send to the terminal.");
    if (text.includes("\n")) return Promise.resolve("Only a single-line command can be sent to the terminal.");
    setIsOpen(true);
    let tab = tabsRef.current.find((t) => t.sessionId === command.sessionId);
    if (tab && (tab.exit !== null || tab.error !== null)) {
      // The shell ended, so the command needs a new one in the same place.
      closeTab(tab.key);
      tab = undefined;
      setIsOpen(true);
    }
    const key = tab ? tab.key : addTab(command.folder, command.title, command.sessionId);
    const result = new Promise<string | null>((settle) => {
      const queue = pending.current.get(key) ?? [];
      queue.push({ submit: command.submit, text, settle });
      pending.current.set(key, queue);
    });
    focusTab(key);
    flush(key);
    return result;
  }, [addTab, closeTab, flush, focusTab]);

  const attachSink = useCallback((terminalId: string, sink: TerminalSink) => {
    sinks.current.set(terminalId, sink);
    const kept = buffered.current.get(terminalId);
    if (kept) {
      buffered.current.delete(terminalId);
      sink.write(kept);
    }
    flushTerminal(terminalId);
    return () => {
      if (sinks.current.get(terminalId) === sink) sinks.current.delete(terminalId);
    };
  }, [flushTerminal]);

  const value = useMemo<TerminalState>(
    () => ({
      isOpen,
      height,
      tabs,
      activeKey,
      focusNonce,
      show,
      hide,
      toggle,
      setHeight,
      newTab,
      closeTab,
      focusTab,
      sendToSession,
      attachSink,
    }),
    [activeKey, attachSink, closeTab, focusNonce, focusTab, height, hide, isOpen, newTab, sendToSession, setHeight, show, tabs, toggle],
  );

  return <TerminalContext.Provider value={value}>{children}</TerminalContext.Provider>;
}

/** The terminal panel's state. Must be inside a TerminalProvider. */
export function useTerminal(): TerminalState {
  const state = useContext(TerminalContext);
  if (!state) throw new Error("useTerminal must be used inside a TerminalProvider");
  return state;
}

/** The terminal panel's state, or null outside a TerminalProvider. */
export function useOptionalTerminal(): TerminalState | null {
  return useContext(TerminalContext);
}
